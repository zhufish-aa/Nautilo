use super::*;

pub(super) fn project(s: &Desktop) -> Option<&Value> {
    let id = s
        .new_project
        .as_deref()
        .or_else(|| s.current()?.get("projectId")?.as_str())?;
    items(&s.catalog["projects"]).iter().find(|p| p["id"] == id)
}
pub(super) fn draft_agent(s: &Desktop) -> Option<&Value> {
    items(&s.catalog["agents"])
        .iter()
        .find(|a| a["id"] == s.new_agent && a["enabled"] == true)
}
pub(super) fn starter_controls(s: &Desktop, p: &Pal) -> El {
    let select = |kind: Picker, lead: El, value: &str| {
        let project = kind == Picker::Project;
        let label_text = if project {
            "选择项目"
        } else {
            "选择 Harness"
        };
        let mut b = tactile(
            row()
                .key(if project {
                    "draft-project"
                } else {
                    "draft-agent"
                })
                .role("button")
                .focusable(true)
                .label(label_text)
                .help(format!("{label_text} · {value}"))
                .h(28.)
                .px(8.)
                .gap(6.)
                .radius(8.)
                .center_y()
                .min_w(0.)
                .shrink()
                .hover(p.hover)
                .fill(if s.picker == Some(kind) {
                    p.pressed
                } else {
                    Color::TRANSPARENT
                }),
        )
        .child(lead);
        {
            b = b
                .child(label(value, SMALL, p.muted))
                .child(icon(&g::CHEVRON_DOWN, 12.).color(p.faint))
        }
        b.on_press(move |s: &mut Desktop, tx: &mut Tx| {
            if project && items(&s.catalog["projects"]).is_empty() {
                add_project::open(s, tx);
                return;
            }
            if !project
                && !items(&s.catalog["agents"])
                    .iter()
                    .any(|a| a["enabled"] == true)
            {
                s.navigate("agents", "");
                return;
            }
            s.references.close();
            s.picker = if s.picker == Some(kind) {
                None
            } else {
                Some(kind)
            };
            tx.animated()
        })
    };
    let name = project(s).map(|v| str_at(v, "name")).unwrap_or("选择项目");
    let agent = draft_agent(s)
        .map(|a| str_at(a, "displayName"))
        .unwrap_or("选择 Harness");
    let lead = if draft_agent(s).is_some() {
        logo(s, p, &json!({"agentInstanceId":s.new_agent}), 15.)
    } else {
        icon(&g::BOX, 15.).color(p.faint)
    };
    row()
        .key("starter-context")
        .w_full()
        .min_h(44.)
        .px(14.)
        .py(6.)
        .center_y()
        .gap(6.)
        .flex_wrap()
        .fill(if p.dark {
            Color::srgb(0x080a0e)
        } else {
            p.layer2
        })
        .child(select(
            Picker::Project,
            icon(&g::FOLDER, 14.).color(p.info),
            name,
        ))
        .child(select(Picker::Agent, lead, agent))
        .children(controls::context(s, p))
}
fn picker(s: &Desktop, p: &Pal, kind: Picker) -> El {
    let is_project = kind == Picker::Project;
    let mut list = col().w_full().gap(2.).padding(6.);
    for item in items(&s.catalog[if is_project { "projects" } else { "agents" }]) {
        if !is_project && item["enabled"] != true {
            continue;
        }
        let id = str_at(item, "id").to_owned();
        let title = str_at(item, if is_project { "name" } else { "displayName" });
        let selected = if is_project {
            s.new_project.as_ref() == Some(&id)
        } else {
            s.new_agent == id
        };
        list = list.child(
            compact_option_row(p, format!("choice-{id}"), title.into(), selected, 8.)
                .focusable(true)
                .hover(p.hover)
                .child(if is_project {
                    icon(&g::FOLDER, 15.).color(p.icon)
                } else {
                    logo(s, p, &json!({"agentInstanceId":id}), 15.)
                })
                .child(label(title, NAV, p.text))
                .child(space())
                .children(selected.then(|| icon(&g::CHECK, 14.).color(p.info)))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    if (is_project && s.new_project.as_ref() != Some(&id))
                        || (!is_project && s.new_agent != id)
                    {
                        s.draft.selection = Value::Null;
                        let generation = s.models.generation + 1;
                        s.models = Default::default();
                        s.models.generation = generation;
                    }
                    if is_project {
                        s.new_project = Some(id.clone())
                    } else {
                        if s.new_agent != id {
                            s.draft.options = Value::Null;
                            s.draft.goal = false;
                        }
                        s.new_agent = id.clone()
                    }
                    s.picker = None;
                    controls::discover(s, false);
                    s.error.clear();
                    tx.focus("prompt", false);
                    tx.animated()
                }),
        );
    }
    list = list.child(link(
        p,
        if is_project {
            "管理项目"
        } else {
            "管理 Harness"
        },
        &g::SETTINGS,
        if is_project { "projects" } else { "agents" },
        true,
    ));
    let limit = rune::memo::window_size()
        .map(|(_, h)| (h * 0.35).clamp(112., 252.))
        .unwrap_or(240.);
    let pop = scroller("draft-options").build::<Desktop>(
        p,
        col().w_full().max_h(limit).shrink().min_h(0.),
        list,
    );
    col()
        .key(if is_project {
            "choose-project"
        } else {
            "choose-agent"
        })
        .w(268.)
        .max_w_frac(0.95)
        .radius(12.)
        .clip_soft(0.)
        .fill(p.layer1)
        .border(1., p.border)
        .box_shadow(shadow(p, 6., 20., 0.1, 0.32))
        .sequence(Sequence::new(motion::ACTIVE).release())
        .child(pop)
}
// A single small repeated texture, shared by every draft. The pointer only
// updates a live transform, without re-laying out the prompt or session list.
fn dots(dark: bool) -> rune::Pixels {
    let mut rgba = vec![0; 48 * 48 * 4];
    for x in 22..26 {
        for y in 22..26 {
            let dx = x as f32 - 23.5;
            let dy = y as f32 - 23.5;
            if dx * dx + dy * dy <= 4. {
                let i = (y * 48 + x) * 4;
                rgba[i..i + 4].copy_from_slice(if dark {
                    &[255, 255, 255, 13]
                } else {
                    &[15, 23, 42, 19]
                });
            }
        }
    }
    rune::Pixels::from_rgba(48, 48, rgba)
}
fn backdrop(s: &Desktop, p: &Pal) -> El {
    thread_local! { static TILE:[rune::Pixels;2]=[dots(false),dots(true)]; }
    let tile = TILE.with(|t| el().pixels_tile(&t[usize::from(p.dark)], [24., 24.]));
    let layer = || {
        el().inert()
            .a11y_hidden()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
    };
    let indigo = Color::srgb(0x6366f1);
    let sky = Color::srgb(0x38bdf8);
    let violet = Color::srgb(0xc084fc);
    let base = if p.dark {
        Color::srgb(0x080a0f)
    } else {
        p.bg_base
    };
    layer()
        .fill(base)
        .clip_soft(0.)
        .child(
            layer()
                .radial_gradient(
                    [0.53, 0.33],
                    [380., 230.],
                    [
                        (0., indigo.alpha(if p.dark { 0.06 } else { 0.07 })),
                        (0.34, sky.alpha(0.03)),
                        (0.68, sky.alpha(0.)),
                    ],
                )
                .sequence(Sequence::new(motion::GLOW_A).repeating().fps(20.)),
        )
        .child(
            layer()
                .radial_gradient(
                    [0.56, 0.42],
                    [340., 210.],
                    [
                        (0., sky.alpha(0.05)),
                        (0.36, violet.alpha(0.032)),
                        (0.68, violet.alpha(0.)),
                    ],
                )
                .sequence(Sequence::new(motion::GLOW_B).repeating().fps(20.)),
        )
        .child(
            layer().mask_fade_x(0.32, 0.32).child(
                tile.pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .mask_fade_y(0.3, 0.4),
            ),
        )
        .child(
            layer()
                .radial_gradient(
                    [0.5, 0.34],
                    [580., 360.],
                    [
                        (0., indigo.alpha(0.04)),
                        (0.46, sky.alpha(0.022)),
                        (0.74, sky.alpha(0.)),
                    ],
                )
                .opacity(if s.draft.edit.focused { 0.9 } else { 0.65 }),
        )
        .children((!s.reduce_motion).then(|| {
            el().size(460., 460.)
                .absolute(0., 0.)
                .live_offset(&s.spot)
                .radial_gradient(
                    [0.5, 0.5],
                    [230., 230.],
                    [(0., sky.alpha(0.065)), (1., sky.alpha(0.))],
                )
        }))
}
pub(super) fn starter(s: &Desktop, p: &Pal, small: bool) -> El {
    let name = project(s).map(|v| str_at(v, "name")).unwrap_or_default();
    let heading = if name.is_empty() {
        "准备开始什么任务？".to_owned()
    } else {
        format!("在 {name} 开始新任务")
    };
    let brand = el()
        .size(44., 44.)
        .radius(13.)
        .center()
        .border(1., p.border)
        .box_shadow(shadow(p, 8., 22., 0.08, 0.42))
        .linear_gradient(
            145_f32.to_radians(),
            [
                (
                    0.,
                    if p.dark {
                        Color::srgb(0x12151d)
                    } else {
                        Color::WHITE
                    },
                ),
                (1., Color::srgb(if p.dark { 0x0b0d13 } else { 0xf4f6fa })),
            ],
        )
        .child(icon(&g::MARK, 24.).color(p.text));
    let ready = !name.is_empty() && (s.new_project.is_none() || draft_agent(s).is_some());
    let color = if ready { p.success } else { p.faint };
    let dot = el()
        .size(7., 7.)
        .radius(4.)
        .fill(color)
        .children(ready.then(|| {
            el().size(7., 7.)
                .radius(4.)
                .fill(color)
                .sequence(Sequence::new(motion::DOT).repeating().fps(24.))
        }));
    let welcome = col()
        .key("welcome")
        .w_full()
        .px(20.)
        .center()
        .sequence(Sequence::new(motion::WELCOME).release())
        .child(brand)
        .child(
            label(
                &heading,
                TextStyle::new(if small { 23. } else { 26. }, 600.)
                    .lh(34.)
                    .tracking(-0.6),
                p.text,
            )
            .mt(16.),
        )
        .child(row().center_y().gap(7.).mt(9.).child(dot).child(label(
            if s.new_project.is_some() {
                "多 Agent 协同工作台 · 按 @ 快速引用技能、MCP 或工作流"
            } else {
                "多 Agent 协同工作台"
            },
            SMALL,
            p.faint,
        )));
    let mut page = col()
        .key("starter")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .clip_soft(0.)
        .center()
        .gap(20.)
        .pb(58.)
        .child(backdrop(s, p))
        .child(welcome)
        .child(
            composer_surface(s, p, true, small)
                .sequence(Sequence::new(motion::STARTER).delay(0.06)),
        );
    if !s.reduce_motion {
        page = page
            .on_pointer_move_local(|s: &mut Desktop, event, tx| {
                s.spot.set([event.x - 230., event.y - 230.]);
                tx.live_only()
            })
            .on_hover_change(|s: &mut Desktop, inside, tx| {
                if !inside {
                    s.spot.set([-1000., -1000.]);
                    tx.live_only()
                }
            })
    }
    if let Some(kind) = s.picker {
        // Anchor to the real control; a wrapped prompt can change its vertical position.
        let anchor = if kind == Picker::Project {
            "draft-project"
        } else {
            "draft-agent"
        };
        let a = rune::memo::layout(anchor);
        let root = rune::memo::layout("starter");
        let mut panel = picker(s, p, kind);
        panel = if let (Some([x, y, _, _]), Some([left, top, width, height])) = (a, root) {
            panel.pin(
                Some((x - left).clamp(8., (width - 276.).max(8.))),
                None,
                None,
                Some((height - (y - top) + 6.).max(0.)),
            )
        } else {
            row()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .center()
                .child(panel)
        };
        page = page
            .child(
                el().key("outside")
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .on_press(|s: &mut Desktop, _: &mut Tx| s.picker = None),
            )
            .child(panel);
    }
    page
}
