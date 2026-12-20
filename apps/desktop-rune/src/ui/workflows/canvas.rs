use super::*;
use rune::{Drag, Phase, Pixels, WheelEvent};
use std::cell::Cell;
pub(super) type Pt = (f32, f32);
#[derive(Clone, Copy, Default)]
struct View {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    h: f32,
}
impl View {
    fn screen(self, (x, y): Pt) -> Pt {
        (self.x + x * self.z, self.y + y * self.z)
    }
    fn world(self, (x, y): Pt) -> Pt {
        ((x - self.x) / self.z, (y - self.y) / self.z)
    }
}
#[derive(Default)]
pub(super) struct Camera {
    pub mode: &'static str,
    pub locked: bool,
    pub mini: bool,
    pub multi: Vec<String>,
    pub rename: String,
    view: Cell<View>,
    manual: bool,
    target: String,
    at: Pt,
    mouse: Option<Pt>,
    box_select: Option<(Pt, Pt)>,
    origin: Vec<(String, Pt)>,
    lineage: String,
    guides: [Option<f32>; 2],
    tile: std::cell::OnceCell<Pixels>,
}
impl Camera {
    pub fn fit(&mut self) {
        self.manual = false;
        self.target.clear();
        self.view.set(View::default())
    }
    pub fn reset(&mut self) {
        self.zoom(1., None)
    }
    pub(super) fn scale_by(&mut self, factor: f32) {
        self.zoom(self.view.get().z * factor, None)
    }
    pub fn locate(&mut self, id: &str) {
        self.target = id.into();
        self.manual = false
    }
    pub fn center(&self) -> Pt {
        let v = self.view.get();
        if v.z == 0. {
            return (180., 180.);
        }
        v.world((v.w * 0.5 - 60., v.h * 0.5 - 24.))
    }
    fn set(&mut self, v: View) {
        self.manual = true;
        self.target.clear();
        self.view.set(v)
    }
    fn zoom(&mut self, z: f32, anchor: Option<Pt>) {
        let v = self.view.get();
        let z = z.clamp(0.17, 2.);
        if v.z <= 0. {
            return;
        }
        let (x, y) = anchor.unwrap_or((v.w / 2., v.h / 2.));
        let r = z / v.z;
        self.set(View {
            x: x - (x - v.x) * r,
            y: y - (y - v.y) * r,
            z,
            ..v
        })
    }
    fn resolve(&self, w: f32, h: f32, nodes: &[Placed]) -> View {
        let prev = self.view.get();
        let mut v = View { w, h, ..prev };
        if !self.manual || prev.z == 0. {
            let (a, b, r, t) = bounds(nodes);
            let z = ((w - 84.) / (r - a).max(1.))
                .min((h - 120.) / (t - b).max(1.))
                .clamp(0.17, 1.15);
            v.z = z;
            v.x = (w - (a + r) * z) / 2.;
            v.y = (h - (b + t) * z) / 2.;
            if let Some(n) = nodes.iter().find(|n| n.id == self.target) {
                v.z = prev.z.max(0.8);
                v.x = w * 0.5 - (n.x + n.w / 2.) * v.z;
                v.y = h * 0.5 - (n.y + n.h / 2.) * v.z;
            }
        }
        self.view.set(v);
        v
    }
}
#[derive(Clone)]
struct Placed {
    n: Value,
    id: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
fn bounds(nodes: &[Placed]) -> (f32, f32, f32, f32) {
    nodes.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(a, b, c, d), n| (a.min(n.x), b.min(n.y), c.max(n.x + n.w), d.max(n.y + n.h)),
    )
}
fn positions(d: &Value, layout: &Value) -> Vec<Placed> {
    let mut all = items(&d["nodes"]).to_vec();
    for (id, title) in RETURNS {
        if items(&d["edges"])
            .iter()
            .any(|e| e["to"] == id || e["onLimit"] == id)
        {
            all.push(json!({"id":id,"name":title,"kind":"main","exits":[]}))
        }
    }
    let mut fallback = Value::Null;
    all.into_iter()
        .map(|n| {
            let id = id_of(&n).to_owned();
            let (w, h) = size(&n);
            let mut pos = &layout["nodes"][&id];
            if !pos["x"].is_number() {
                if fallback.is_null() {
                    fallback = initial(d)
                }
                pos = &fallback["nodes"][&id]
            }
            Placed {
                id,
                x: float(pos, "x"),
                y: float(pos, "y"),
                w,
                h,
                n,
            }
        })
        .collect()
}
pub(super) fn tone(p: &Pal, n: &Value) -> Color {
    let kind = st(n, "kind");
    let role = st(n, "role");
    if id_of(n).starts_with('$') || kind == "join" {
        return pair(p, 0x059669, 0x34d399);
    }
    match (kind, role) {
        ("main", _) | ("agent", "Analyst") => pair(p, 0x4f46e5, 0x9695ff),
        ("dispatch", _) | ("agent", "Explorer") => pair(p, 0x087d9b, 0x38bde0),
        ("condition", _) | ("agent", "Verifier" | "Reviewer") => pair(p, 0xd97706, 0xfbbf24),
        _ => sub(p),
    }
}
pub(super) fn glyph(k: &str) -> &'static Icon {
    match k {
        "main" => &g::SPARKLES,
        "agent" => &g::BOT,
        "dispatch" => &g::GIT_FORK,
        "condition" => &g::DIAMOND,
        "join" => &g::GIT_MERGE,
        "call" => &g::WORKFLOW,
        _ => &g::CORNER_UP_LEFT,
    }
}
fn pan(m: &mut State, d: &mut Drag, v: View) {
    if d.phase == Phase::Down {
        d.data_xy = [v.x, v.y]
    }
    m.canvas.set(View {
        x: d.data_xy[0] + d.dx,
        y: d.data_xy[1] + d.dy,
        ..v
    })
}
fn wheel(s: &mut Desktop, e: WheelEvent, tx: &mut Tx) -> bool {
    let c = &mut s.workflows.canvas;
    let v = c.view.get();
    if e.mods.ctrl || e.mods.cmd {
        c.zoom(v.z * if e.dy < 0. { 0.93 } else { 1.075 }, Some((e.x, e.y)))
    } else {
        c.set(View {
            x: v.x + if e.mods.shift { e.dy } else { e.dx },
            y: v.y + if e.mods.shift { 0. } else { e.dy },
            ..v
        })
    }
    tx.instant();
    true
}
fn canvas_drag(s: &mut Desktop, d: &mut Drag, tx: &mut Tx) {
    let m = &mut s.workflows;
    let v = m.canvas.view.get();
    if d.phase == Phase::Down {
        tx.blur();
        m.canvas.rename.clear();
        m.popup = "";
        m.menu.clear()
    }
    if m.canvas.mode == "pan" || m.locked() {
        pan(m, d, v)
    } else if !d.escaped && !d.cancelled {
        let a = (d.start_x, d.start_y);
        let b = (d.x, d.y);
        if d.phase == Phase::Up {
            m.canvas.box_select = None;
            if d.dx.abs() + d.dy.abs() < 5. {
                if d.clicks >= 2 || m.link.is_some() {
                    m.canvas.at = v.world(b);
                    m.popup = "add"
                } else {
                    m.select("");
                    m.inspector_open = false
                }
            } else {
                let (a, b) = (v.world(a), v.world(b));
                let nodes = positions(m.def(), m.layout());
                m.canvas.multi = nodes
                    .iter()
                    .filter(|n| {
                        !n.id.starts_with('$')
                            && n.x < a.0.max(b.0)
                            && n.x + n.w > a.0.min(b.0)
                            && n.y < a.1.max(b.1)
                            && n.y + n.h > a.1.min(b.1)
                    })
                    .map(|n| n.id.clone())
                    .collect();
                if m.canvas.multi.len() == 1 {
                    let id = m.canvas.multi[0].clone();
                    m.select(&id)
                }
            }
        } else {
            m.canvas.box_select = Some((a, b))
        }
    } else {
        m.canvas.box_select = None
    }
    tx.instant()
}
fn node_drag(s: &mut Desktop, d: &mut Drag, tx: &mut Tx, id: &str) {
    let m = &mut s.workflows;
    let v = m.canvas.view.get();
    if m.canvas.mode == "pan" || m.canvas.locked && !m.running() {
        pan(m, d, v);
        tx.instant();
        return;
    }
    if d.phase == Phase::Down {
        tx.blur();
        m.popup = "";
        m.canvas.rename.clear();
        m.canvas.origin.clear();
        if m.link.is_some() {
            return;
        }
        if (tx.mods().shift || tx.mods().ctrl || tx.mods().cmd) && !m.locked() {
            if m.canvas.multi.is_empty() && !m.selected.is_empty() {
                m.canvas.multi.push(m.selected.clone())
            }
            if let Some(i) = m.canvas.multi.iter().position(|x| x == id) {
                m.canvas.multi.remove(i);
            } else {
                m.canvas.multi.push(id.into())
            }
            return;
        }
        if !m.canvas.multi.iter().any(|x| x == id) {
            m.select(id)
        }
        if m.locked() {
            return;
        }
        let ids = m.ids();
        m.canvas.origin = positions(m.def(), m.layout())
            .iter()
            .filter(|n| ids.contains(&n.id))
            .map(|n| (n.id.clone(), (n.x, n.y)))
            .collect();
        d.data = 0.;
    }
    if m.locked() {
        return;
    }
    if d.cancelled || d.escaped {
        if d.data == 1. {
            m.undo(false)
        }
        m.canvas.origin.clear();
        m.canvas.guides = [None, None];
        return;
    }
    if d.phase == Phase::Up
        && let Some((src, exit, limit)) = m.link.take()
    {
        if id != st(m.def(), "entry") {
            m.change(|v| {
                connect(&mut v["definition"], &src, &exit, id, limit);
            });
            m.select(id)
        }
        return;
    }
    if m.canvas.origin.is_empty() {
        return;
    }
    if d.dx.abs() + d.dy.abs() > 3. || d.data == 1. {
        if d.data != 1. {
            m.checkpoint("");
            m.canvas.set(v);
            d.data = 1.
        }
        let (mut dx, mut dy) = (d.dx / v.z, d.dy / v.z);
        m.canvas.guides = [None, None];
        if !tx.mods().alt && m.canvas.origin.len() == 1 {
            let (_, pos) = &m.canvas.origin[0];
            let start = (pos.0 + dx, pos.1 + dy);
            for n in positions(m.def(), m.layout()).iter().filter(|n| n.id != id) {
                if (start.0 - n.x).abs() * v.z < 5. {
                    dx = n.x - pos.0;
                    m.canvas.guides[0] = Some(n.x)
                }
                if (start.1 - n.y).abs() * v.z < 5. {
                    dy = n.y - pos.1;
                    m.canvas.guides[1] = Some(n.y)
                }
            }
        }
        for (id, (x, y)) in &m.canvas.origin {
            m.draft["layout"]["nodes"][id] = json!({"x":(x+dx).round(),"y":(y+dy).round()})
        }
        if d.phase == Phase::Up {
            m.canvas.guides = [None, None];
            m.changed(s.clock)
        }
    } else if d.phase == Phase::Up {
        if d.clicks >= 2 && node(m.def(), id).is_some() {
            m.canvas.rename = id.to_owned();
            tx.focus("wf-input-inline", false)
        } else if m.canvas.mode == "connect" && !id.starts_with('$') {
            let port = node(m.def(), id)
                .and_then(|n| {
                    items(&n["exits"]).iter().find(|p| {
                        !items(&m.def()["edges"])
                            .iter()
                            .any(|e| e["from"][0] == id && e["from"][1] == p["id"])
                    })
                })
                .map(id_of)
                .unwrap_or("")
                .to_owned();
            m.link = Some((id.into(), port, false))
        }
    }
    if d.phase == Phase::Up {
        m.canvas.origin.clear()
    }
    tx.instant()
}
fn port(s: &Desktop, p: &Pal, n: &Placed, v: View, k: &str, y: f32, ink: Color) -> El {
    let a = &s.workflows;
    let add = k.is_empty();
    let id = n.id.clone();
    let key = k.to_string();
    let x = n.w * v.z;
    let at = (n.x + n.w, n.y + y);
    let radius = if add {
        8. * v.z.max(0.65)
    } else {
        (5. * v.z).max(1.6)
    };
    let linked = items(&a.def()["edges"])
        .iter()
        .any(|e| e["from"][0] == id && e["from"][1] == key);
    let title = if add {
        "添加下一步"
    } else {
        items(&n.n["exits"])
            .iter()
            .find(|e| e["id"] == key)
            .map(|v| st(v, "name"))
            .unwrap_or("")
    };
    let mut b = el()
        .key(format!("port-{k}"))
        .role("button")
        .label(title.to_owned())
        .help(title.to_owned())
        .size(radius * 2., radius * 2.)
        .radius(radius)
        .absolute(x - radius, y * v.z - radius)
        .fill(if linked { ink } else { chrome(p) })
        .border((1.4 * v.z).max(0.7), if add { p.info } else { ink })
        .center()
        .hover(ink.alpha(0.4));
    if add {
        b = b.child(icon(&g::PLUS, 11. * v.z.max(0.65)).color(p.info))
    }
    b.on_drag(move |s: &mut Desktop, d: &mut Drag, tx: &mut Tx| {
        let m = &mut s.workflows;
        if m.locked() {
            return;
        }
        if d.phase == Phase::Down {
            m.popup = "";
            m.link = Some((id.clone(), key.clone(), false))
        }
        let end = (at.0 + d.dx / v.z, at.1 + d.dy / v.z);
        m.canvas.mouse = Some(end);
        if d.phase == Phase::Up || d.cancelled || d.escaped {
            m.canvas.mouse = None;
            if d.cancelled || d.escaped {
                m.link = None;
                return;
            }
            if let Some(target) = positions(m.def(), m.layout())
                .iter()
                .find(|n| {
                    n.id != id
                        && n.id != st(m.def(), "entry")
                        && end.0 >= n.x - 12.
                        && end.0 <= n.x + n.w + 12.
                        && end.1 >= n.y - 10.
                        && end.1 <= n.y + n.h + 10.
                })
                .map(|n| n.id.clone())
            {
                m.change(|v| {
                    connect(&mut v["definition"], &id, &key, &target, false);
                });
                m.link = None;
                m.select(&target)
            } else if d.dx.abs() + d.dy.abs() > 5. || add {
                m.canvas.at = if d.dx.abs() + d.dy.abs() < 5. {
                    (at.0 + 158., at.1 - 31.)
                } else {
                    (end.0, end.1 - 31.)
                };
                m.popup = "add"
            }
        }
        tx.instant()
    })
}
fn line(a: Pt, b: Pt, ink: Color, thick: f32) -> El {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let length = dx.hypot(dy);
    el().absolute((a.0 + b.0 - length) / 2., (a.1 + b.1 - thick) / 2.)
        .size(length + 0.6, thick)
        .radius(thick * 0.5)
        .rotate(dy.atan2(dx))
        .fill(ink)
        .inert()
}
fn curve(start: Pt, end: Pt) -> Vec<Pt> {
    let dx = (end.0 - start.0).abs() / 2.;
    let steps = if (end.1 - start.1).abs() < 0.5 { 1 } else { 18 };
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1. - t;
            let r = t * t * (3. - 2. * t);
            (
                start.0 + (end.0 - start.0) * r + 3. * dx * (u * u * t - u * t * t),
                start.1 + (end.1 - start.1) * r,
            )
        })
        .collect()
}
fn connect_line(mut root: El, path: &[Pt], ink: Color, weight: f32) -> El {
    for p in path.windows(2) {
        root = root.child(line(p[0], p[1], ink, weight))
    }
    root
}
fn wires(mut root: El, m: &State, p: &Pal, v: View, nodes: &[Placed]) -> El {
    let bottom = bounds(nodes).3;
    let mut lane = 0.;
    for (i, e) in items(&m.def()["edges"]).iter().enumerate() {
        let Some(src) = nodes.iter().find(|n| e["from"][0] == n.id) else {
            continue;
        };
        let exits = items(&src.n["exits"]);
        let Some(port) = exits.iter().position(|x| x["id"] == e["from"][1]) else {
            continue;
        };
        let start = v.screen((
            src.x + src.w,
            src.y + src.h * (port + 1) as f32 / (exits.len() + 1) as f32,
        ));
        for limit in [false, true] {
            let to = st(e, if limit { "onLimit" } else { "to" });
            let Some(target) = nodes.iter().find(|n| n.id == to) else {
                continue;
            };
            let key = edge_key(e, limit);
            let fixed = &m.layout()["edgeRoutes"][&key];
            let reverse = !limit && e["maxTraversals"].is_number()
                || target.x + 12. <= src.x && !to.starts_with('$');
            let end = if reverse {
                v.screen((target.x + target.w / 2., target.y + target.h))
            } else {
                v.screen((target.x, target.y + target.h / 2.))
            };
            let mut anchor = ((start.0 + end.0) / 2., (start.1 + end.1) / 2.);
            let path = if fixed["x"].is_number() {
                anchor = v.screen((float(fixed, "x"), float(fixed, "y")));
                let mut pts = curve(start, anchor);
                pts.extend(curve(anchor, end));
                pts
            } else if reverse {
                let y = v.screen((0., bottom + 34. + lane)).1;
                lane += 28.;
                anchor = (anchor.0, y);
                vec![
                    start,
                    (start.0 + 38. * v.z, start.1),
                    (start.0 + 38. * v.z, y),
                    (end.0, y),
                    end,
                ]
            } else {
                let obstacle = nodes.iter().find(|n| {
                    n.id != src.id
                        && n.id != to
                        && n.x > src.x
                        && n.x + n.w <= target.x
                        && v.screen((0., n.y)).1 < start.1.max(end.1) + 8.
                        && v.screen((0., n.y + n.h)).1 > start.1.min(end.1) - 8.
                });
                if let Some(n) = obstacle {
                    let y = v
                        .screen((
                            0.,
                            if to == "$return" || end.1 < start.1 {
                                n.y - 48.
                            } else {
                                n.y + n.h + 48.
                            },
                        ))
                        .1;
                    anchor = (anchor.0, y);
                    let mut pts = curve(start, (start.0 + 85. * v.z, y));
                    pts.extend(curve((end.0 - 85. * v.z, y), end));
                    pts
                } else {
                    curve(start, end)
                }
            };
            let selected = m.edge == Some((i, limit));
            let active = m.motion.active(i, limit);
            let ink = if selected || active {
                p.info
            } else if m.motion.visited(i, limit) {
                p.success
            } else if limit {
                p.warning
            } else {
                pair(p, 0x97a7bb, 0x687791)
            };
            root = connect_line(
                root,
                &path,
                ink,
                (v.z * if active || selected { 2.35 } else { 1.45 }).max(0.8),
            );
            root = root.child(
                icon(&g::CHEVRON_RIGHT, 12. * v.z)
                    .color(ink)
                    .absolute(end.0 - 10. * v.z, end.1 - 6. * v.z)
                    .rotate(if reverse {
                        -std::f32::consts::FRAC_PI_2
                    } else {
                        0.
                    })
                    .inert(),
            );
            if active {
                let f = m.motion.fraction * (path.len() - 1) as f32;
                let j = f as usize;
                let t = f.fract();
                let a = path[j];
                let b = path[j + 1];
                root = root.child(
                    el().size(9., 9.)
                        .radius(5.)
                        .absolute(a.0 + (b.0 - a.0) * t - 4., a.1 + (b.1 - a.1) * t - 4.)
                        .fill(ink)
                        .border(1., Color::WHITE)
                        .inert(),
                )
            }
            let desc = if limit {
                "超限后".into()
            } else if let Some(n) = e["maxTraversals"].as_u64() {
                format!("{} · ≤{n}轮", st(&exits[port], "name"))
            } else {
                st(&exits[port], "name").to_owned()
            };
            let width = (desc.chars().count() as f32 * 11. + 22.).clamp(44., 122.) * v.z;
            let height = 22. * v.z;
            let route = key.clone();
            let mut tag = row()
                .key(key.clone())
                .absolute(anchor.0 - width / 2., anchor.1 - height / 2.)
                .size(width, height)
                .radius(6. * v.z)
                .center()
                .fill(chrome(p))
                .border(v.z.max(0.5), if selected { p.info } else { p.border })
                .hover(p.hover)
                .help(desc.clone());
            if m.canvas.rename == key
                && let Some(n) = index(m.def(), &src.id)
            {
                tag = tag.child(inspector::inline(
                    m,
                    p,
                    &format!("/definition/nodes/{n}/exits/{port}/name"),
                    &desc,
                ))
            } else {
                tag = tag
                    .child(label(
                        &desc,
                        font(11. * v.z, 470.),
                        if selected { p.info } else { sub(p) },
                    ))
                    .on_drag(move |s: &mut Desktop, d: &mut Drag, tx: &mut Tx| {
                        let m = &mut s.workflows;
                        if m.locked() {
                            return;
                        }
                        if d.phase == Phase::Down {
                            tx.blur();
                            m.select_edge(i, limit);
                            d.data = 0.;
                            d.data_xy = [anchor.0, anchor.1];
                        }
                        if d.dx.abs() + d.dy.abs() > 3. || d.data == 1. {
                            if d.data != 1. {
                                m.checkpoint("");
                                d.data = 1.
                            }
                            let pt = v.world((d.data_xy[0] + d.dx, d.data_xy[1] + d.dy));
                            m.draft["layout"]["edgeRoutes"][&route] = json!({"x":pt.0,"y":pt.1});
                            if d.phase == Phase::Up {
                                m.changed(s.clock)
                            }
                        } else if d.phase == Phase::Up && d.clicks >= 2 {
                            m.canvas.rename = route.clone();
                            tx.focus("wf-input-inline", false)
                        }
                        tx.instant()
                    })
                    .on_secondary_press_local(move |s: &mut Desktop, _, _| {
                        let m = &mut s.workflows;
                        if !m.locked() {
                            m.select_edge(i, limit);
                            m.canvas.at = v.world(anchor);
                            m.popup = "edge"
                        }
                    })
            }
            root = root.child(tag)
        }
    }
    if let (Some((src, exit, _)), Some(pt)) = (&m.link, m.canvas.mouse)
        && let Some(n) = nodes.iter().find(|n| n.id == *src)
    {
        let exits = items(&n.n["exits"]);
        let offset = exits
            .iter()
            .position(|e| e["id"] == *exit)
            .map(|i| n.h * (i + 1) as f32 / (exits.len() + 1) as f32)
            .unwrap_or(if exits.is_empty() {
                n.h / 2.
            } else {
                n.h - 13.
            });
        root = connect_line(
            root,
            &curve(v.screen((n.x + n.w, n.y + offset)), v.screen(pt)),
            p.info,
            2.,
        )
    }
    root
}
fn plate(s: &Desktop, p: &Pal, n: &Placed, v: View, dim: bool) -> El {
    let m = &s.workflows;
    let id = n.id.clone();
    let name = st(&n.n, "name");
    let k = st(&n.n, "kind");
    let role = st(&n.n, "role");
    let ret = id.starts_with('$');
    let icon_g = if ret { &g::CORNER_UP_LEFT } else { glyph(k) };
    let selected = m.selected == id || m.canvas.multi.contains(&id);
    let diamond = matches!(k, "join" | "condition");
    let color = tone(p, &n.n);
    let (x, y) = v.screen((n.x, n.y));
    let z = v.z;
    let (w, h) = (n.w * z, n.h * z);
    let (gx, gy) = (w / 2., h / 2.);
    let status = m
        .projection
        .iter()
        .rev()
        .find(|v| v["nodeId"] == id)
        .map(|r| st(r, "status"))
        .unwrap_or_default();
    let status = m.motion.status(&id).unwrap_or(status);
    let highlight = if selected && !m.motion.present() {
        p.info
    } else if status == "completed" {
        p.success
    } else if status == "running" {
        p.info
    } else if matches!(status, "waiting_join" | "looping") {
        p.warning
    } else if status == "failed" {
        p.danger
    } else {
        p.border
    };
    let mut root = el()
        .key(format!("wf-node-{id}"))
        .absolute(x, y)
        .size(w, h)
        .hover_group();
    let mut face = row()
        .role("button")
        .label(name.to_owned())
        .help(name.to_owned())
        .focusable(true)
        .center_y()
        .gap(10. * z)
        .size(w, h)
        .radius(13. * z)
        .px(13. * z)
        .linear_gradient(
            180_f32.to_radians(),
            [(0., chrome(p)), (1., pair(p, 0xfafcff, 0x1b212c))],
        )
        .border(if selected { 1.8 } else { 1. }, highlight)
        .box_shadow(shadow(p, 4., 13., 0.10, 0.36))
        .hover(p.info.alpha(0.09));
    if diamond {
        face = face
            .size(w * 0.82, h * 0.82)
            .absolute(w * 0.09, h * 0.09)
            .radius(9. * z)
            .px(0.)
            .center()
            .rotate(std::f32::consts::FRAC_PI_4)
            .child(
                icon(icon_g, 18. * z)
                    .color(color)
                    .rotate(-std::f32::consts::FRAC_PI_4),
            );
        root = root.child(
            row()
                .w(118. * z)
                .absolute(gx - 59. * z, h + 8. * z)
                .center()
                .child(label(name, font(12. * z, 570.), p.text)),
        )
    } else {
        let subtitle = if !status.is_empty() {
            runs::status(status)
        } else if n.n["bypass"] == true {
            "已跳过"
        } else if !role.is_empty() {
            role
        } else if ret {
            "结束分支"
        } else {
            match k {
                "main" => "当前会话",
                "dispatch" => "自动分发",
                _ => kind_label(k),
            }
        };
        let mut titles = col()
            .grow(1.)
            .min_w(0.)
            .gap(1.)
            .child(label(
                name,
                font(13.5 * z, 590.),
                pair(p, 0x172033, 0xeaf0fb),
            ))
            .child(label(subtitle, font(11. * z, 450.), sub(p)));
        if m.canvas.rename == id
            && let Some(i) = index(m.def(), &id)
        {
            titles = col().grow(1.).min_w(0.).child(inspector::inline(
                m,
                p,
                &format!("/definition/nodes/{i}/name"),
                name,
            ))
        }
        face = face
            .child(
                el().size(34. * z, 34. * z)
                    .radius(10. * z)
                    .center()
                    .fill(color.alpha(0.09))
                    .child(icon(icon_g, 19. * z).color(color)),
            )
            .child(titles)
    }
    let right = id.clone();
    if m.canvas.rename != id {
        face = face
            .on_drag(move |s: &mut Desktop, d: &mut Drag, tx: &mut Tx| node_drag(s, d, tx, &right))
            .on_secondary_press_local(move |s: &mut Desktop, pt, _| {
                let m = &mut s.workflows;
                if !m.locked() && !ret {
                    m.select(&id);
                    m.canvas.at = v.world((x + pt.x, y + pt.y));
                    m.popup = "node"
                }
            })
    }
    root = root.child(face);
    if matches!(status, "running" | "verifying" | "looping") {
        let mut spinner = icon(&g::LOADER_CIRCLE, 16. * z)
            .color(p.info)
            .absolute(w - 23. * z, 7. * z);
        if !s.reduce_motion {
            spinner = spinner.sequence(Sequence::new(motion::SPIN).repeating().fps(24.))
        }
        root = root.child(spinner)
    }
    if !m.locked() && !ret {
        let exits = items(&n.n["exits"]);
        for (i, e) in exits.iter().enumerate() {
            root = root.child(port(
                s,
                p,
                n,
                v,
                id_of(e),
                n.h * (i + 1) as f32 / (exits.len() + 1) as f32,
                color,
            ))
        }
        if k != "join" || exits.is_empty() {
            let mut add = port(
                s,
                p,
                n,
                v,
                "",
                if exits.is_empty() {
                    n.h / 2.
                } else {
                    n.h - 13.
                },
                color,
            );
            if !exits.is_empty() {
                add = add
                    .absolute(w + 7. * z, (n.h - 13.) * z - 8. * z.max(0.65))
                    .group_opacity(0., 1.)
            }
            root = root.child(add)
        }
        if k == "agent" && z > 0.54 {
            let mut tools = row()
                .gap(1.)
                .absolute(w - 91., -26.)
                .radius(7.)
                .fill(chrome(p))
                .border(1., p.border)
                .group_opacity(0., 1.);
            for (action, g) in [
                ("克隆", &g::COPY),
                ("跳过执行", &g::CHEVRON_LAST),
                ("查看上下游血缘", &g::GIT_FORK),
                ("删除节点", &g::TRASH_2),
            ] {
                if action == "跳过执行" && (exits.len() != 1 || n.n["forEach"].is_object()) {
                    continue;
                }
                let id = n.id.clone();
                tools = tools.child(
                    tool(p, action, action, g, move |s, _| {
                        let m = &mut s.workflows;
                        m.select(&id);
                        match action {
                            "克隆" => m.duplicate(),
                            "跳过执行" => m.toggle_bypass(),
                            "查看上下游血缘" => {
                                m.canvas.lineage = if m.canvas.lineage == id {
                                    String::new()
                                } else {
                                    id.clone()
                                }
                            }
                            _ => m.delete(),
                        }
                    })
                    .size(22., 23.),
                )
            }
            root = root.child(tools)
        }
    }
    if dim {
        root = root.opacity(0.31)
    } else if n.n["bypass"] == true {
        root = root.opacity(0.62)
    }
    if !s.reduce_motion && !m.canvas.manual {
        root = root.sequence(Sequence::new(motion::ENTER).release())
    }
    let _ = gy;
    root
}
impl State {
    fn batch(&mut self, kind: &str) {
        let ids = self.ids();
        if ids.len() < 2 {
            return;
        }
        if kind == "parallel" {
            let d = self.def();
            let edges: Vec<_> = items(&d["edges"])
                .iter()
                .filter(|e| ids.iter().any(|x| e["to"] == *x))
                .collect();
            let src = edges
                .first()
                .and_then(|e| e["from"][0].as_str())
                .unwrap_or("")
                .to_string();
            let Some(i) = index(d, &src) else {
                self.error = "请选择从同一个并行入口发出的分支。".into();
                return;
            };
            let n = &d["nodes"][i];
            if !matches!(st(n, "kind"), "main" | "dispatch")
                || edges.len() != ids.len()
                || edges.iter().any(|e| e["from"][0] != src)
                || ids.contains(&src)
                || ids.iter().any(|id| !edges.iter().any(|e| e["to"] == *id))
            {
                self.error = "请选择从同一个并行入口发出的分支。".into();
                return;
            }
            if items(&d["nodes"])
                .iter()
                .any(|x| x["kind"] == "join" && x["scope"] == src)
                && items(&n["exits"]).len() != ids.len()
            {
                self.error = "这个入口有汇合节点。请选中该汇合等待的全部分支。".into();
                return;
            }
            let ports: Vec<_> = edges.iter().map(|e| e["from"][1].clone()).collect();
            let mut group = make("dispatch", d);
            group["name"] = json!("并行分工");
            let id = id_of(&group).to_owned();
            self.change(|v| {
                let d = &mut v["definition"];
                let exits = d["nodes"][i]["exits"].as_array_mut().unwrap();
                group["exits"] = Value::Array(
                    exits
                        .iter()
                        .filter(|x| ports.contains(&x["id"]))
                        .cloned()
                        .collect(),
                );
                exits.retain(|x| !ports.contains(&x["id"]));
                for e in d["edges"].as_array_mut().unwrap() {
                    if e["from"][0] == src && ports.contains(&e["from"][1]) {
                        e["from"][0] = json!(id)
                    }
                }
                for n in d["nodes"].as_array_mut().unwrap() {
                    if n["kind"] == "join" && n["scope"] == src {
                        n["scope"] = json!(id)
                    }
                }
                d["nodes"].as_array_mut().unwrap().push(group);
                connect(d, &src, "", &id, false);
                v["layout"] = initial(d)
            });
            self.select(&id);
            self.canvas.fit()
        } else {
            self.change(|v| {
                let nodes = &mut v["layout"]["nodes"];
                let axis = if kind == "horizontal" { "y" } else { "x" };
                let refpt = nodes[&ids[0]][axis].clone();
                for id in ids {
                    nodes[id][axis] = refpt.clone()
                }
            })
        }
    }
}
fn dockbar(m: &State, p: &Pal, w: f32) -> El {
    let history = m.history.get(&m.id);
    let locked = m.locked();
    let mut controls = row()
        .key("wf-tools")
        .h(46.)
        .center_y()
        .gap(if w < 475. { 1. } else { 3. })
        .px(6.)
        .radius(15.)
        .border(1., p.border)
        .fill(chrome(p))
        .box_shadow(shadow(p, 7., 22., 0.14, 0.36));
    let compact = w < 430.;
    let side = if w < 355. { 23. } else { 30. };
    for (mode, title, g) in [
        ("", "选择  V", &g::MOUSE_POINTER2),
        ("pan", "抓手拖动  H", &g::HAND),
        ("connect", "快捷连线  C", &g::LINK2),
    ] {
        let mut b = tool(p, title, title, g, move |s, _| {
            s.workflows.canvas.mode = mode;
            s.workflows.link = None;
            s.workflows.popup = ""
        })
        .size(side, 30.);
        if m.canvas.mode == mode {
            b = b.fill(p.info.alpha(0.1)).border(1., p.info.alpha(0.14))
        }
        controls = controls.child(show(!locked || mode == "pan", b))
    }
    controls = controls
        .child(divider(p))
        .child(
            tool(
                p,
                "lock",
                if m.canvas.locked {
                    "解锁画布  L"
                } else {
                    "锁定画布  L"
                },
                if m.canvas.locked {
                    &g::LOCK
                } else {
                    &g::UNLOCK
                },
                |s, _| s.workflows.canvas.locked = !s.workflows.canvas.locked,
            )
            .size(side, 30.),
        )
        .child(divider(p))
        .child(show(
            !locked && history.is_some_and(|h| !h.past.is_empty()),
            tool(p, "undo", "撤销  Ctrl+Z", &g::UNDO2, |s, _| {
                s.workflows.undo(false)
            })
            .size(side, 30.),
        ))
        .child(show(
            !locked && history.is_some_and(|h| !h.future.is_empty()),
            tool(p, "redo", "重做  Ctrl+Y", &g::REDO2, |s, _| {
                s.workflows.undo(true)
            })
            .size(side, 30.),
        ))
        .child(divider(p))
        .child(show(
            !locked,
            if compact {
                tool(p, "arrange", "自动排列节点", &g::SCAN, |s, _| {
                    s.workflows.arrange()
                })
                .size(side, 30.)
            } else {
                chip(p, "arrange", "整理", Some(&g::SCAN), false, |s, _| {
                    s.workflows.arrange()
                })
            },
        ))
        .child(
            tool(p, "find", "查找节点  Ctrl+K", &g::SEARCH, |s, tx| {
                s.workflows.search(tx)
            })
            .size(side, 30.),
        )
        .child(divider(p))
        .child(show(
            !locked,
            strong(
                p,
                "add",
                if compact { "" } else { "添加节点" },
                &g::PLUS,
                |s, _| {
                    let m = &mut s.workflows;
                    m.canvas.at = m.canvas.center();
                    m.popup = "add";
                    m.insert = None
                },
            )
            .h(34.)
            .radius(9.)
            .px(if compact { 6. } else { 12. }),
        ));
    row()
        .key("wf-dockbar")
        .motion(Spring::NONE)
        .pin(Some(0.), None, Some(0.), Some(18.))
        .center()
        .child(controls)
}
fn zoom_panel(m: &State, p: &Pal, v: View, blank: bool) -> El {
    let mut panel = row()
        .key("wf-zoom")
        .motion(Spring::NONE)
        .h(36.)
        .px(4.)
        .gap(1.)
        .center_y()
        .radius(11.)
        .border(1., p.border)
        .fill(chrome(p))
        .box_shadow(shadow(p, 5., 16., 0.09, 0.3))
        .child(
            tool(p, "minus", "缩小", &g::MINUS, |s, _| {
                let c = &mut s.workflows.canvas;
                c.zoom(c.view.get().z / 1.2, None)
            })
            .size(25., 26.),
        )
        .child(
            chip(
                p,
                "reset",
                &format!("{:.0}%", v.z * 100.),
                None,
                false,
                |s, _| s.workflows.canvas.reset(),
            )
            .h(26.)
            .w(50.)
            .center()
            .px(0.),
        )
        .child(
            tool(p, "plus", "放大", &g::PLUS, |s, _| {
                let c = &mut s.workflows.canvas;
                c.zoom(c.view.get().z * 1.2, None)
            })
            .size(25., 26.),
        )
        .child(divider(p))
        .child(
            tool(p, "fit", "适应画布  F", &g::SCAN, |s, _| {
                s.workflows.canvas.fit()
            })
            .size(25., 26.),
        );
    if !m.running() {
        if !blank {
            panel = panel.child(
                tool(p, "mini", "小地图  M", &g::LAYERS3, |s, _| {
                    s.workflows.canvas.mini = !s.workflows.canvas.mini
                })
                .size(25., 26.),
            )
        }
        panel = panel.child(
            tool(
                p,
                "help",
                "操作指南与快捷键",
                &g::HELP_CIRCLE,
                |s, _| s.workflows.popup = "help",
            )
            .size(25., 26.),
        )
    }
    if v.w < 866. && !m.running() {
        panel.absolute(12., 12.)
    } else {
        panel.pin(Some(13.), None, None, Some(20.))
    }
}
fn menu(m: &State, p: &Pal, v: View) -> El {
    let pos = m.canvas.at;
    let at = v.screen(pos);
    let mut list = pop(p, "actions", 224.);
    let mut h = 0.;
    if m.popup == "help" {
        list = list
            .w(279.)
            .padding(11.)
            .gap(6.)
            .child(label("画布操作与快捷键", NAV, p.text));
        for (a, b) in [
            ("双击空白", "在光标处快速添加节点"),
            ("双击节点 / 线", "行内重命名"),
            ("拖出 ＋", "连线或空白处建下游"),
            ("Shift + 点击", "选择多个节点"),
            ("V / H / C", "选择 / 抓手 / 连线"),
            ("F / 0", "适应画布 / 重置缩放"),
            ("M / L", "小地图 / 锁定画布"),
            ("Ctrl + K", "搜索画布节点与连线"),
            ("Ctrl + Z / Y", "撤销 / 重做"),
        ] {
            list = list.child(
                row()
                    .w_full()
                    .center_y()
                    .child(label(a, SMALL, p.info).w(100.))
                    .child(muted_label(p, b)),
            )
        }
        return list.absolute(12., 54.);
    }
    if m.popup == "add" {
        list = list.child(
            label(
                if m.insert.is_some() {
                    "在线上插入节点"
                } else if m.link.is_some() {
                    "添加下一步"
                } else {
                    "添加节点"
                },
                SMALL,
                sub(p),
            )
            .padding(7.),
        );
        h = 44.;
        for ((k, title), desc) in KINDS.into_iter().zip([
            "派发子 Agent 执行具体任务",
            "按输出字段或条件规则分流",
            "并行向多路下游同时派发",
            "等待并行分支结果汇齐",
            "嵌套调用其他已保存流程",
        ]) {
            let ink = tone(p, &json!({"kind":k}));
            list = list.child(
                action(p, k, title, move |s, _| s.workflows.add(k, pos))
                    .w_full()
                    .h(48.)
                    .gap(10.)
                    .child(
                        el().size(26., 26.)
                            .radius(8.)
                            .center()
                            .fill(ink.alpha(0.09))
                            .child(icon(glyph(k), 15.).color(ink)),
                    )
                    .child(
                        col()
                            .child(label(title, NAV, p.text))
                            .child(label(desc, META, sub(p))),
                    ),
            );
            h += 48.
        }
        if m.link.is_some() {
            for (k, t) in RETURNS {
                list = list.child(
                    chip(p, k, t, Some(&g::CORNER_UP_LEFT), false, move |s, _| {
                        s.workflows.add(k, pos)
                    })
                    .w_full(),
                );
                h += 30.
            }
        } else if m.clipboard.is_object() {
            list = list.child(
                chip(
                    p,
                    "paste",
                    "粘贴节点",
                    Some(&g::CLIPBOARD),
                    false,
                    move |s, _| s.workflows.add("paste", pos),
                )
                .w_full(),
            );
            h += 30.
        }
    } else if m.popup == "node" {
        let n = node(m.def(), &m.selected).unwrap_or(&Value::Null);
        for (k, t, g) in [
            ("after", "添加下一步", &g::PLUS),
            ("copy", "复制节点", &g::COPY),
            ("clone", "克隆节点", &g::COPY_PLUS),
            (
                "skip",
                if n["bypass"] == true {
                    "恢复执行"
                } else {
                    "跳过执行"
                },
                &g::CHEVRON_LAST,
            ),
            ("lineage", "查看上下游血缘", &g::GIT_FORK),
            ("delete", "删除节点", &g::TRASH_2),
        ] {
            if k == "skip"
                && (n["kind"] != "agent"
                    || items(&n["exits"]).len() != 1
                    || n["forEach"].is_object())
                || n["kind"] == "main" && matches!(k, "clone" | "delete" | "copy")
            {
                continue;
            }
            list = list.child(
                chip(p, k, t, Some(g), false, move |s, _| {
                    let m = &mut s.workflows;
                    m.popup = "";
                    match k {
                        "after" => {
                            let id = m.selected.clone();
                            let pt = &m.layout()["nodes"][&id];
                            m.canvas.at = (float(pt, "x") + 332., float(pt, "y"));
                            m.link = Some((id, String::new(), false));
                            m.popup = "add"
                        }
                        "copy" => {
                            m.clipboard = node(m.def(), &m.selected).cloned().unwrap_or_default()
                        }
                        "clone" => m.duplicate(),
                        "skip" => m.toggle_bypass(),
                        "lineage" => m.canvas.lineage = m.selected.clone(),
                        _ => m.delete(),
                    }
                })
                .w_full(),
            );
            h += 30.
        }
    } else if let Some((i, limit)) = m.edge {
        for (key, t, g) in [
            ("target", "改接目标", &g::LINK2),
            ("insert", "插入节点", &g::PLUS),
            ("reset", "恢复自动走线", &g::ROTATE_CCW),
            ("delete", "删除连线", &g::TRASH_2),
        ] {
            if key == "insert" && limit {
                continue;
            }
            list = list.child(
                chip(p, key, t, Some(g), false, move |s, _| {
                    let m = &mut s.workflows;
                    m.popup = "";
                    let e = &m.def()["edges"][i];
                    match key {
                        "target" => {
                            m.link = Some((
                                e["from"][0].as_str().unwrap_or("").into(),
                                e["from"][1].as_str().unwrap_or("").into(),
                                limit,
                            ))
                        }
                        "insert" => {
                            m.insert = Some(i);
                            m.popup = "add"
                        }
                        "reset" => {
                            let key = edge_key(e, limit);
                            m.change(|d| remove(&mut d["layout"]["edgeRoutes"], &key))
                        }
                        _ => m.delete(),
                    }
                })
                .w_full(),
            );
            h += 30.
        }
    }
    list.absolute(
        at.0.clamp(6., (v.w - 231.).max(6.)),
        at.1.clamp(6., (v.h - h - 22.).max(6.)),
    )
}
fn mini(nodes: &[Placed], p: &Pal, v: View) -> El {
    let (x, y, r, b) = bounds(nodes);
    let z = (144. / (r - x).max(1.)).min(88. / (b - y).max(1.));
    let mut body = el()
        .size(164., 106.)
        .pin(None, None, Some(14.), Some(78.))
        .clip_soft(0.)
        .radius(12.)
        .fill(chrome(p))
        .border(1., p.border);
    for n in nodes {
        body = body.child(
            el().absolute(10. + (n.x - x) * z, 9. + (n.y - y) * z)
                .size(n.w * z, n.h * z)
                .radius(3.)
                .fill(tone(p, &n.n).alpha(0.48))
                .inert(),
        )
    }
    let origin = v.world((0., 0.));
    body.child(
        el().absolute(10. + (origin.0 - x) * z, 9. + (origin.1 - y) * z)
            .size(v.w * z / v.z, v.h * z / v.z)
            .border(1., p.info)
            .fill(p.info.alpha(0.04))
            .inert(),
    )
    .on_drag(move |s: &mut Desktop, d: &mut Drag, tx: &mut Tx| {
        s.workflows.canvas.set(View {
            x: v.w / 2. - ((d.x - 10.) / z + x) * v.z,
            y: v.h / 2. - ((d.y - 9.) / z + y) * v.z,
            ..v
        });
        tx.instant()
    })
}
fn dots() -> Pixels {
    let mut rgba = vec![0; 96 * 96 * 4];
    for y in 0..96 {
        for x in 0..96 {
            let a = (x % 24) as i32 - 12;
            let b = (y % 24) as i32 - 12;
            let r = a * a + b * b;
            if r <= 1 || x < 24 && y < 24 && r == 2 {
                let i = (x + 96 * y) * 4;
                rgba[i..i + 4].copy_from_slice(&[
                    104,
                    124,
                    151,
                    if r == 0 {
                        75
                    } else if x < 24 && y < 24 {
                        44
                    } else {
                        12
                    },
                ])
            }
        }
    }
    Pixels::from_rgba(96, 96, rgba)
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32, h: f32) -> El {
    let m = &s.workflows;
    let nodes = positions(m.def(), m.layout());
    let v = m.canvas.resolve(
        w,
        (h - if m.running() { 140. } else { 0. }).max(110.),
        &nodes,
    );
    let blank = nodes.len() == 1 && items(&m.def()["edges"]).is_empty();
    let mut root = el()
        .key("wf-board")
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .w_full()
        .clip_soft(0.)
        .fill(pair(p, 0xf4f6f9, 0x101318))
        .on_wheel(wheel)
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .pixels_tile(m.canvas.tile.get_or_init(dots), [96., 96.])
                .on_drag(canvas_drag)
                .on_secondary_press_local(move |s: &mut Desktop, pt, _| {
                    let m = &mut s.workflows;
                    if !m.locked() {
                        m.canvas.at = v.world((pt.x, pt.y));
                        m.popup = "add"
                    }
                }),
        );
    for n in nodes
        .iter()
        .filter(|n| n.n["kind"] == "dispatch" || n.n["kind"] == "main" || n.n["dispatch"] == "all")
    {
        let members: Vec<_> = nodes
            .iter()
            .filter(|v| {
                items(&m.def()["edges"])
                    .iter()
                    .any(|e| e["from"][0] == n.id && e["to"] == v.id)
                    && v.n["kind"] == "agent"
            })
            .cloned()
            .collect();
        if members.len() > 1 {
            let (x, y, r, b) = bounds(&members);
            let (x0, y0) = v.screen((x - 23., y - 35.));
            root = root.child(
                el().absolute(x0, y0)
                    .size((r - x + 46.) * v.z, (b - y + 60.) * v.z)
                    .radius(18. * v.z)
                    .fill(p.info.alpha(0.035))
                    .border(1., p.info.alpha(0.13))
                    .child(
                        label("并行分工", font(11. * v.z, 510.), p.info)
                            .absolute(10. * v.z, 7. * v.z),
                    )
                    .inert(),
            )
        }
    }
    root = wires(root, m, p, v, &nodes);
    let lineage = &m.canvas.lineage;
    let mut around = HashSet::new();
    if !lineage.is_empty() {
        around = reachable(m.def(), lineage, false);
        around.extend(reachable(m.def(), lineage, true));
        around.insert(lineage.clone());
    }
    for n in &nodes {
        root = root.child(plate(
            s,
            p,
            n,
            v,
            !around.is_empty() && !around.contains(&n.id),
        ))
    }
    if let Some((a, b)) = m.canvas.box_select {
        root = root.child(
            el().key("wf-box-select")
                .motion(Spring::NONE)
                .absolute(a.0.min(b.0), a.1.min(b.1))
                .size((a.0 - b.0).abs(), (a.1 - b.1).abs())
                .fill(p.info.alpha(0.11))
                .border(1., p.info)
                .inert(),
        )
    }
    if let Some(x) = m.canvas.guides[0] {
        root = root.child(
            line((v.x + x * v.z, 0.), (v.x + x * v.z, h), p.info, 1.)
                .key("wf-guide-x")
                .motion(Spring::NONE),
        )
    }
    if let Some(y) = m.canvas.guides[1] {
        root = root.child(
            line((0., v.y + y * v.z), (w, v.y + y * v.z), p.info, 1.)
                .key("wf-guide-y")
                .motion(Spring::NONE),
        )
    }
    if !m.running() {
        if blank && !m.locked() && m.link.is_none() && m.popup.is_empty() {
            let mut group = if w < 448. { col() } else { row() }.gap(6.).center();
            for (idx, title) in ["并行探索 + 交叉汇总", "执行 + 独立复核", "条件意图分流"]
                .into_iter()
                .enumerate()
            {
                group = group.child(
                    chip(p, title, title, Some(&g::WORKFLOW), false, move |s, _| {
                        s.workflows.start(idx)
                    })
                    .fill(chrome(p))
                    .border(1., p.border)
                    .h(29.)
                    .radius(7.),
                )
            }
            root = root.child(
                row()
                    .key("wf-starter-chips")
                    .motion(Spring::NONE)
                    .pin(Some(0.), None, Some(0.), Some(76.))
                    .center()
                    .child(group),
            )
        }
        if m.link.is_some() && m.popup.is_empty() {
            root = root.child(
                row()
                    .key("wf-link-hint")
                    .motion(Spring::NONE)
                    .pin(Some(0.), Some(58.), Some(0.), None)
                    .center()
                    .child(
                        chip(
                            p,
                            "link",
                            "选择目标节点，或在空白处添加下一步  ·  取消 Esc",
                            Some(&g::LINK2),
                            false,
                            |s, _| s.workflows.link = None,
                        )
                        .fill(chrome(p)),
                    ),
            )
        }
        if m.canvas.multi.len() > 1 {
            let mut bar = row()
                .padding(5.)
                .center_y()
                .radius(10.)
                .fill(chrome(p))
                .border(1., p.border);
            for (k, title) in [
                ("vertical", "垂直对齐"),
                ("horizontal", "水平对齐"),
                ("parallel", "并行分组"),
                ("skip", "跳过"),
                ("delete", "删除"),
            ] {
                bar = bar.child(chip(p, k, title, None, false, move |s, _| match k {
                    "delete" => s.workflows.delete(),
                    "skip" => s.workflows.toggle_bypass(),
                    _ => s.workflows.batch(k),
                }))
            }
            root = root.child(
                row()
                    .key("wf-batch-bar")
                    .motion(Spring::NONE)
                    .pin(Some(0.), None, Some(0.), Some(76.))
                    .center()
                    .child(bar),
            )
        }
        root = root.child(dockbar(m, p, w))
    }
    root = root.child(zoom_panel(m, p, v, blank));
    if !blank && m.canvas.mini {
        root = root.child(mini(&nodes, p, v).key("wf-minimap").motion(Spring::NONE))
    }
    if m.motion.present() {
        root = root.child(
            label(
                if m.preview {
                    "正在预览"
                } else {
                    "预览完成"
                },
                SMALL,
                p.info,
            )
            .key("wf-preview-badge")
            .motion(Spring::NONE)
            .padding(8.)
            .radius(9.)
            .fill(chrome(p))
            .pin(None, Some(14.), Some(14.), None),
        )
    }
    if !m.popup.is_empty() {
        root = root
            .child(scrim(|s, _| {
                let m = &mut s.workflows;
                m.popup = "";
                m.insert = None;
                m.link = None
            }))
            .child(appear(s, menu(m, p, v)))
    }
    let mut stage = col().key("wf-stage").grow(1.).w(0.).min_w(0.).h_full();
    if m.running() {
        stage = stage.child(runs::bar(m, p))
    }
    stage = stage.child(root);
    if m.running() {
        stage = stage.child(runs::timeline(m, p))
    }
    stage
}
pub(super) fn thumbnail(t: &Value, p: &Pal) -> El {
    let nodes = positions(&t["definition"], &t["layout"]);
    let (x, y, r, b) = bounds(&nodes);
    let z = (148. / (r - x).max(1.)).min(60. / (b - y).max(1.));
    let mut body = el()
        .w_full()
        .h(78.)
        .radius(6.)
        .clip_soft(0.)
        .fill(pair(p, 0xf4f6f9, 0x101318))
        .inert();
    let point = |n: &Placed| {
        (
            91. + (n.x - (x + r) * 0.5) * z,
            39. + (n.y - (y + b) * 0.5) * z,
        )
    };
    for e in items(&t["definition"]["edges"]) {
        if let Some(a) = nodes.iter().find(|n| n.id == e["from"][0]) {
            for k in ["to", "onLimit"] {
                if let Some(c) = nodes.iter().find(|n| n.id == e[k]) {
                    let (x, y) = point(a);
                    let (end, t) = point(c);
                    body = body.child(line(
                        (x + a.w * z, y + a.h * z * 0.5),
                        (end, t + c.h * z * 0.5),
                        sub(p).alpha(0.6),
                        1.,
                    ))
                }
            }
        }
    }
    for n in &nodes {
        let (a, b) = point(n);
        let ink = tone(p, &n.n);
        let mut plate = el()
            .absolute(a, b)
            .size(n.w * z, n.h * z)
            .radius(2.)
            .fill(chrome(p))
            .border(1., sub(p).alpha(0.64));
        if n.w < 70. {
            plate = plate.rotate(0.7854)
        } else {
            plate = plate
                .child(
                    el().absolute(23. * z, 22. * z)
                        .size(18. * z, 18. * z)
                        .radius(5.)
                        .fill(ink),
                )
                .child(
                    el().absolute(52. * z, 30. * z)
                        .size(56. * z, 1.)
                        .fill(sub(p)),
                )
        }
        body = body.child(plate)
    }
    body
}
