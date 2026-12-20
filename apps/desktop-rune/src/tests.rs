use super::*;
use opencode_kit::model::{Message, Part};
fn sample() -> Value {
    json!({"revision":3,"turns":[{"runId":"a","status":"running"}],
        "blocks":[{"seq":1,"blockId":"user-z","runId":"a","kind":"user_prompt","sealed":true,"content":{"text":"测试"}},
            {"seq":2,"blockId":"msg-1","runId":"a","kind":"assistant_text","sealed":false,"content":{"text":"Na"}}]})
}
fn changes(ops: Value) -> Value {
    json!({"reset":false,"revision":4,"changes":[{"operations":ops,"turn":null}]})
}
#[test]
fn live_append_and_finish_are_ordered() {
    let mut t = Timeline::open("s", sample()).unwrap();
    assert!(matches!(&t.talk.messages[0], Message::User { .. }));
    let delta = changes(json!([{"type":"block_delta","blockId":"msg-1","text":"utilo"}]));
    assert_eq!(t.apply(delta.clone()), Some(true));
    assert_eq!(t.apply(delta), Some(false));
    assert_eq!(t.active_run(), Some("a"));
    let Message::Assistant(msg) = &t.talk.messages[1] else {
        panic!()
    };
    let Part::Text { text } = &msg.parts[0] else {
        panic!()
    };
    assert_eq!(text.as_cow(), "Nautilo");
    let last = json!({"reset":false,"revision":5,"changes":[{"operations":[{"type":"block_updated","blockId":"msg-1","sealed":true}],"turn":{"runId":"a","status":"completed","durationMs":2000}}]});
    assert_eq!(t.apply(last), Some(true));
    assert_eq!(t.status(), "completed");
    assert!(t.active_run().is_none())
}
#[test]
fn bad_cursor_or_delta_requires_another_snapshot() {
    for page in [
        json!({"reset":true,"revision":3,"changes":[]}),
        changes(json!([{"type":"block_delta","blockId":"user-z","text":"oops"}])),
        changes(json!([{"type":"block_updated","blockId":"no-such-block","sealed":true}])),
        changes(json!([{"type":"block_created","block":sample()["blocks"][0]}])),
    ] {
        let mut t = Timeline::open("s", sample()).unwrap();
        assert_eq!(t.apply(page), None);
        assert_eq!(t.revision, 3);
    }
}
#[test]
fn retains_tools_thinking_and_legacy_messages() {
    let mut page = sample();
    for (i, kind) in [
        "thinking",
        "assistant_note",
        "tool_call",
        "late_result",
        "approval",
        "interaction",
        "notice",
        "legacy",
        "user_append",
    ]
    .iter()
    .enumerate()
    {
        page["blocks"].as_array_mut().unwrap().push(json!({"seq":3+i,"blockId":format!("b{i}"),"kind":kind,"status":"done","sealed":true,
            "content":{"text":"测试","payload":{"toolName":"read","inputSummary":"file"}},"result":{"payload":{"outputSummary":"ok"}}}));
    }
    let t = Timeline::open("s", page).unwrap();
    assert_eq!(t.talk.messages.len(), 11);
    assert!(
        matches!(&t.talk.messages[2],Message::Assistant(a) if matches!(a.parts[0],Part::Reasoning{..}))
    );
    assert!(
        matches!(&t.talk.messages[4],Message::Assistant(a) if matches!(a.parts[0],Part::Tool(_)))
    );
}
#[test]
fn ignores_late_updates_and_keeps_drafts_separate() {
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[{"sessions":[{"id":"a"},{"id":"b"}]}]},"snapshot":sample()}),
        true,
    );
    s.draft.edit = TextEdit::new("A");
    s.requests.insert(
        1,
        Ticket {
            epoch: s.epoch,
            action: Action::Open,
        },
    );
    s.select("b".into());
    s.draft.edit = TextEdit::new("B");
    assert!(!s.reply(json!({"id":1,"data":sample()}), &mut Tx::default()));
    assert!(s.timeline.is_none());
    s.select("a".into());
    assert_eq!(s.draft.edit.text, "A");
    s.select("b".into());
    assert_eq!(s.draft.edit.text, "B");
}

#[test]
fn old_catalog_cannot_remove_a_just_created_session() {
    let old = json!({"projects":[{"id":"p","sessions":[{"id":"a"}]}]});
    let mut s = Desktop::from_initial(json!({"catalog":old}), true);
    s.requests.insert(
        1,
        Ticket {
            epoch: s.epoch,
            action: Action::Catalog,
        },
    );
    s.requests.insert(
        2,
        Ticket {
            epoch: s.epoch,
            action: Action::Create,
        },
    );
    let mut tx = Tx::default();
    s.reply(json!({"id":2,"data":{"id":"new","projectId":"p"}}), &mut tx);
    assert_eq!(s.session, "new");
    assert!(!s.reply(json!({"id":1,"data":old}), &mut tx));
    assert_eq!(s.current().unwrap()["id"], "new");
}

fn workbench() -> (Desktop, std::sync::mpsc::Receiver<Value>) {
    let mut s = Desktop::from_initial(
        json!({"catalog":{
        "projects":[{"id":"p","name":"Project","sessions":[{"id":"s","agentInstanceId":"a","projectId":"p"}]}],
        "agents":[{"id":"off","enabled":false},{"id":"a","enabled":true,"displayName":"My Agent"}]
    },"sessionId":"s","snapshot":sample()}),
        false,
    );
    let (scheduler, rx) = Scheduler::mock();
    s.link = Some(scheduler);
    (s, rx)
}

#[test]
fn local_motion_uses_message_identity_and_expires() {
    let mut page = sample();
    page["blocks"][0]["content"]["id"] = json!("sent");
    let t = Timeline::open("s", page).unwrap();
    let mut fx = motion::Effects::default();
    assert!(!fx.observe(&t, true, true, 0.));
    fx.sent("unrelated".into(), 0.);
    assert!(!fx.observe(&t, true, true, 0.01));
    fx.sent("sent".into(), 0.05);
    assert!(fx.observe(&t, true, true, 0.06));
    assert!(fx.entering("s:user-z"));
    assert!(!fx.entering("other:user-z"));
    assert!(fx.launching());
    assert!(!fx.observe(&t, true, true, 0.3));
    assert!(fx.poll(0.53, &mut Tx::default()));
    assert!(!fx.launching());
    assert!(fx.entering("s:user-z"));
    assert!(fx.poll(0.65, &mut Tx::default()));
    assert!(!fx.entering("s:user-z"));
    assert!(!fx.observe(&t, true, true, 0.66));
    fx.sent("sent".into(), 1.);
    assert!(!fx.observe(&t, true, true, 7.));
}

#[test]
fn turn_only_update_refreshes_summary_and_exits_once() {
    let (mut s, _) = workbench();
    let key = "s:user-z";
    let before = s.user_status_version(key);
    assert!(
        s.timeline
            .as_ref()
            .unwrap()
            .prompt_turn("s:msg-1")
            .is_none()
    );
    s.requests.insert(
        1,
        Ticket {
            epoch: s.epoch,
            action: Action::Wait,
        },
    );
    let mut tx = Tx::default();
    let delta = json!({"reset":false,"revision":4,"changes":[{"operations":[],"turn":{"runId":"a","status":"completed","durationMs":2000}}]});
    assert!(s.reply(json!({"id":1,"data":delta}), &mut tx));
    assert_ne!(before, s.user_status_version(key));
    assert_eq!(
        ui::summary_text(s.timeline.as_ref().unwrap().prompt_turn(key).unwrap()).as_deref(),
        Some("已完成，用时 2秒")
    );
    assert!(s.fx.completed());
    assert!(s.fx.poll(0.47, &mut tx));
    assert!(!s.fx.completed());
    assert_eq!(
        ui::summary_text(&json!({"status":"cancelled"})).as_deref(),
        Some("已中断")
    );
}

#[test]
fn appearance_can_disable_motion_without_touching_the_session() {
    let (mut s, _) = workbench();
    s.fx.sent("message".into(), 0.);
    s.set_appearance(Some(true), true);
    assert!(s.reduced_motion() && !s.smooth_timeline() && !s.fx.launching());
    assert_eq!(s.dark, Some(true));
    assert!(s.busy());
    s.set_appearance(Some(false), false);
    assert_eq!(s.dark, Some(false));
    assert!(s.smooth_timeline());
    assert_eq!(s.session, "s");
}

#[test]
fn sidebar_clamps_at_the_original_breakpoints() {
    assert_eq!(ui::sidebar_size(1440., None).0, 280.);
    assert_eq!(ui::sidebar_size(1100., None).0, 240.);
    assert_eq!(ui::sidebar_size(780., None).0, 180.);
    assert_eq!(ui::sidebar_size(800., Some(510.)).0, 340.);
    assert_eq!(ui::sidebar_size(1440., Some(-1.)).0, 180.);
    assert_eq!(ui::relative_time(999, Some(1000)), "刚刚");
    assert_eq!(ui::relative_time(60000, Some(0)), "1m");
    assert_eq!(ui::relative_time(3600000, Some(0)), "1h");
    assert_eq!(ui::relative_time(0, None), "");
}

#[test]
fn first_message_waits_for_the_matching_session_and_keeps_attachments() {
    let (mut s, rx) = workbench();
    let mut tx = Tx::default();
    s.draft.edit = TextEdit::new("untouched");
    ui::new_task(&mut s, &mut tx);
    assert!(rx.try_recv().is_err());
    assert!(!s.busy());
    s.draft.edit = TextEdit::new("new task");
    s.attachments(&[PathBuf::from("test.txt")]);
    s.composer_send(&mut tx);
    s.composer_send(&mut tx);
    let create = rx.try_recv().unwrap();
    assert_eq!(create["method"], "create");
    assert_eq!(create["input"]["title"], "new task");
    assert!(rx.try_recv().is_err());
    assert!(s.reply(
        json!({"id":create["id"],"data":{"id":"n","projectId":"p","agentInstanceId":"a"}}),
        &mut tx
    ));
    assert!(s.first_message);
    let pending: Vec<_> = rx.try_iter().collect();
    assert!(!pending.iter().any(|c| c["method"] == "send"));
    let open = pending.iter().find(|c| c["method"] == "open").unwrap();
    assert_eq!(open["input"]["sessionId"], "n");
    assert!(s.reply(
        json!({"id":open["id"],"data":{"revision":0,"blocks":[],"turns":[]}}),
        &mut tx
    ));
    let sends: Vec<_> = rx.try_iter().filter(|c| c["method"] == "send").collect();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["input"]["text"], "new task");
    assert_eq!(sends[0]["input"]["sessionId"], "n");
    assert_eq!(sends[0]["input"]["projectId"], "p");
    assert_eq!(sends[0]["input"]["paths"], json!(["test.txt"]));
    assert!(!s.first_message);
    assert!(s.reply(json!({"id":sends[0]["id"],"error":"failed"}), &mut tx));
    assert_eq!(s.draft.edit.text, "new task");
    assert!(!s.fx.launching());
    s.select("s".into());
    assert_eq!(s.draft.edit.text, "untouched");
}

#[test]
fn late_or_mismatched_session_creation_never_sends_a_draft() {
    for switch in [false, true] {
        let (mut s, rx) = workbench();
        let mut tx = Tx::default();
        ui::new_task(&mut s, &mut tx);
        s.draft.edit = TextEdit::new("private");
        s.composer_send(&mut tx);
        let create = rx.try_recv().unwrap();
        if switch {
            s.select("s".into());
        }
        let agent = if switch { "a" } else { "wrong" };
        s.reply(
            json!({"id":create["id"],"data":{"id":"n","agentInstanceId":agent,"projectId":"p"}}),
            &mut tx,
        );
        assert_ne!(s.session, "n");
        assert!(!s.first_message);
        if switch {
            assert_eq!(s.session, "s");
            ui::new_task(&mut s, &mut tx);
        }
        assert_eq!(s.draft.edit.text, "private");
        assert!(!rx.try_iter().any(|cmd| cmd["method"] == "send"));
    }
}

// Run manually to compare the same synthetic workload across build profiles.
// No native window, disk-backed workspace or Core connection.
#[test]
#[ignore]
fn desktop_session_render_cost() {
    use std::time::Instant;
    rune::ensure_el_hooks();
    opencode_i18n::set_locale("zh");
    let size = (1360., 800.);
    let mut rt = App::new(AppSpec::new("perf", size, || {
        let rows:Vec<_> = (0..40).map(|i| json!({"id":i.to_string(),"title":format!("测试会话 {i}"),"projectId":"p","status":"completed"})).collect();
        Desktop::from_initial(json!({"catalog":{"projects":[{"id":"p","name":"项目","sessions":rows}]}}),true)
    }, ui::view)).headless_runtime(size, rune::Env::new(false,1.));
    rt.frame(0.);
    let mut blocks = vec![];
    let mut turns = vec![];
    for i in 0..80 {
        let done = format!("answer-{i}");
        let run = i.to_string();
        turns.push(json!({"runId":run,"status":"completed","durationMs":5200,"finalBlockId":done}));
        blocks.push(json!({"seq":2*i+1,"runId":run,"blockId":format!("question-{i}"),"kind":"user_prompt","content":{"text":"查看当前目录"},"sealed":true}));
        blocks.push(json!({"seq":2*i+2,"runId":run,"blockId":done,"kind":"assistant_text","content":{"text":"已经完成检查。工作区中包含 **三个项目**，其中 `src` 目录存放源文件。"},"sealed":true}));
    }
    let page = json!({"revision":1,"turns":turns,"blocks":blocks});
    let mut samples = vec![];
    for i in 0..8 {
        let data = page.clone();
        let id = (i % 2).to_string();
        let start = Instant::now();
        rt.update(move |s: &mut Desktop, _: &mut Tx| {
            s.select(id.clone());
            s.timeline = Timeline::open(&id, data);
        });
        rt.frame(1. / 60.);
        assert_eq!(rt.state.timeline.as_ref().unwrap().talk.messages.len(), 160);
        if i >= 1 {
            samples.push(start.elapsed().as_micros());
        }
    }
    samples.sort();
    eprintln!(
        "headless switch + first frame median {} us (7 samples {:?})",
        samples[3], samples
    );
}

#[test]
fn repro_dock_open_scroll_drift() {
    rune::ensure_el_hooks();
    opencode_i18n::set_locale("zh");
    let size = (1280., 800.);
    let mut blocks = vec![];
    let mut turns = vec![];
    let mut long_md = String::from("# 仓库目录结构详解\n\n");
    for sec in 0..16 {
        long_md.push_str(&format!(
            "## 模块 {sec}\n\n| 层级 | 路径 | 说明 |\n|---|---|---|\n| Electron API 暴露 | `apps/desktop/src/preload/index.ts` | 核对 `src/main/` 暴露给前端的 IPC 白名单与桥接层细节 |\n| Rust daemon 应用逻辑 | `rust/nautilo-core/src/application/` | 负责会话调度、运行生命周期、工具路由、审批和工作流编排 |\n| Provider 插件 | `rust/plugins/` 或 `packages/provider-plugin-*` | 支持 Codex / Claude / OpenCode / Trae / DeepSeek 等多引擎 |\n\n这次核对到的实际目录比最初那份概览更丰富，包含了完整的 Rust 与 Electron 两条线以及多种运行时能力模块，段落文本在窄屏下会自动折行显示更多行。\n\n"
        ));
    }
    assert!(long_md.len() > 8_000);
    for i in 0..8 {
        let done = format!("answer-{i}");
        let run = format!("r-{i}");
        turns.push(json!({"runId":run,"status":"completed","durationMs":3200,"finalBlockId":done}));
        blocks.push(json!({"seq":2*i+1,"runId":run,"blockId":format!("question-{i}"),"kind":"user_prompt","content":{"text":"请帮我整理一下项目目录结构和关键入口文件"},"sealed":true}));
        blocks.push(json!({"seq":2*i+2,"runId":run,"blockId":done,"kind":"assistant_text","content":{"text":long_md},"sealed":true}));
    }
    let page = json!({"revision":1,"turns":turns,"blocks":blocks});
    let state = Desktop::from_initial(json!({
        "catalog": {
            "projects": [{"id": "p", "name": "Nautilo", "rootPath": "D:\\Nautilo", "sessions": [{"id": "s1", "title": "测试", "projectId": "p", "agentInstanceId": "a1"}]}],
            "agents": [{"id": "a1", "enabled": true, "displayName": "Codex", "providerId": "codex"}]
        },
        "sessionId": "s1",
        "snapshot": page
    }), true);
    let mut rt = App::new(AppSpec {
        fonts: crate::desktop_fonts(),
        families: ("Inter", "OpenMono"),
        setup: Some(crate::setup),
        poll: Some(crate::poll),
        on_key: Some(crate::on_key),
        ..AppSpec::new("repro-scroll", size, || Desktop::from_initial(json!({}), true), ui::view)
    })
    .with_state(state)
    .headless_runtime(size, rune::Env::new(false, 1.));

    for _ in 0..10 {
        rt.frame(1. / 60.);
    }

    rt.update(|s: &mut Desktop, _tx: &mut Tx| {
        s.dock.open = true;
        s.dock.launcher = true;
    });

    let mut offsets = Vec::new();
    for _ in 0..40 {
        rt.frame(1. / 60.);
        offsets.push(rt.scroll_offset_f64(ui::session_timeline::SCROLL_KEY));
    }
    let settled = offsets.windows(2).all(|w| match (w[0], w[1]) {
        (Some((ay, am)), Some((by, bm))) => (ay - by).abs() < 0.5 && (am - bm).abs() < 0.5,
        _ => true,
    });
    assert!(settled, "Timeline scroll kept drifting after opening dock! offsets={offsets:?}");
}

#[test]
fn inspector_centers_content_between_sidebar_and_card() {
    rune::ensure_el_hooks();
    opencode_i18n::set_locale("zh");
    let size = (1536., 900.);
    let page = json!({
        "revision": 1,
        "turns": [{"runId": "r1", "status": "completed", "durationMs": 1200, "finalBlockId": "a1"}],
        "blocks": [
            {"seq": 1, "runId": "r1", "blockId": "q1", "kind": "user_prompt", "content": {"text": "你好"}, "sealed": true},
            {"seq": 2, "runId": "r1", "blockId": "a1", "kind": "assistant_text", "content": {"text": "你好，这是居中测试。"}, "sealed": true}
        ]
    });
    let state = Desktop::from_initial(json!({
        "catalog": {
            "projects": [{"id": "p", "name": "Nautilo", "rootPath": "D:\\Nautilo", "sessions": [{"id": "s1", "title": "测试", "projectId": "p", "agentInstanceId": "a1"}]}],
            "agents": [{"id": "a1", "enabled": true, "displayName": "Codex", "providerId": "codex"}]
        },
        "sessionId": "s1",
        "snapshot": page
    }), true);
    let mut rt = App::new(AppSpec {
        fonts: crate::desktop_fonts(),
        families: ("Inter", "OpenMono"),
        setup: Some(crate::setup),
        poll: Some(crate::poll),
        on_key: Some(crate::on_key),
        ..AppSpec::new("inspector-center", size, || Desktop::from_initial(json!({}), true), ui::view)
    })
    .with_state(state)
    .headless_runtime(size, rune::Env::new(false, 1.));

    rt.frame(1. / 60.);
    let closed_els = rt.elements();
    let chat_closed = closed_els
        .iter()
        .find(|e| e.key.as_deref() == Some("session-chat-column"))
        .unwrap()
        .rect;
    let composer_closed = closed_els
        .iter()
        .find(|e| e.key.as_deref() == Some("composer-rim"))
        .unwrap()
        .rect;
    let closed_center = composer_closed[0] + composer_closed[2] * 0.5;
    let chat_mid = chat_closed[0] + chat_closed[2] * 0.5;
    assert!(
        (closed_center - chat_mid).abs() < 2.0,
        "closed composer should center in chat column: composer={composer_closed:?} chat={chat_closed:?}"
    );

    rt.update(|s: &mut Desktop, _tx: &mut Tx| {
        s.dock.inspector = true;
    });
    for _ in 0..5 {
        rt.frame(1. / 60.);
    }

    let open_els = rt.elements();
    let find_open = |key: &str| {
        open_els
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect
    };
    let chat_open = find_open("session-chat-column");
    let inspector_rect = find_open("session-inspector");
    let composer_open = find_open("composer-rim");
    let timeline_open = find_open("nautilo-timeline-region-s1");

    let left_edge = chat_open[0];
    let right_edge = inspector_rect[0];
    let target_mid = (left_edge + right_edge) * 0.5;
    let composer_mid = composer_open[0] + composer_open[2] * 0.5;
    let timeline_mid = timeline_open[0] + timeline_open[2] * 0.5;

    assert!(
        composer_open[0] + composer_open[2] < inspector_rect[0],
        "composer should not overlap inspector: composer={composer_open:?} inspector={inspector_rect:?}"
    );
    assert!(
        (composer_mid - target_mid).abs() < 2.0,
        "composer should center between sidebar and inspector: composer_mid={composer_mid} target_mid={target_mid} left={left_edge} right={right_edge}"
    );
    assert!(
        (timeline_mid - target_mid).abs() < 2.0,
        "timeline should center between sidebar and inspector: timeline_mid={timeline_mid} target_mid={target_mid} left={left_edge} right={right_edge}"
    );
}
