//! Native, offscreen reference frames using synthetic workspaces only.
use super::*;
fn fixture(page: &str) -> Desktop {
    let data = json!({"catalog":{"projects":[{"id":"proj","name":"Nautilo","sessions":[{"id":"chat-1","title":"排查启动时序","agentInstanceId":"codex","projectId":"proj"},{"id":"chat-2","title":"检查工作区变更","agentInstanceId":"dsh","projectId":"proj"}]}],"agents":[{"id":"codex","providerId":"codex","displayName":"Codex"},{"id":"dsh","providerId":"deepseek-harness","displayName":"DeepSeek Harness"}]}});
    let mut s = Desktop::from_initial(data, true);
    if page.starts_with("assistant") {
        s.panel.page = "assistant".into();
        let a = &mut s.assistant;
        a.config = json!({"model":"deepseek-v4.1-flash","reasoningEffort":"max"});
        a.model = json!({"displayName":"DeepSeek V4.1 Flash","reasoningEfforts":["low","medium","high","max"]});
        a.sessions = vec![
            json!({"id":"chat-1","title":"排查启动时序","harness":"Codex","project":"Nautilo","runStatus":"running","updatedAt":"2026-12-19T11:30:00Z"}),
            json!({"id":"chat-2","title":"检查工作区变更","harness":"DeepSeek Harness","project":"Nautilo","status":"waiting_approval","updatedAt":"2026-12-19T10:45:00Z"}),
        ];
        if page != "assistant-empty" {
            a.turns.insert(1,json!({"id":"one","text":"刚才的两个会话怎么样了？","reply":"有一个会话在等你审批。\n\n- **排查启动时序**  正在分析启动阶段的日志。\n- **检查工作区变更**  需要你确认验收命令。","usage":{"input":8642,"cached":7168},"status":"done","at":"2026-12-19T10:48:00Z"}));
            a.turns.insert(2,json!({"id":"two","text":"让第一个会话把分析结果整理一下。","reply":"已派发，完成后我会在这里回报。","usage":{"input":9766,"cached":8612},"status":"done","at":"2026-12-19T10:50:00Z","receipts":[{"title":"排查启动时序","project":"Nautilo","sessionId":"chat-1","task":"请整理本次启动时序的分析结果。","delivery":"sent","messageId":"msg1"}]}));
        }
        if page == "assistant-auto" {
            a.auto.visible = true;
            a.auto.adding = true;
            a.auto.project = "proj".into();
        }
    } else {
        s.panel.page = "workflows".into();
        let m = &mut s.workflows;
        m.width = 352.;
        m.ready = true;
        m.switch("__new", true);
        for (idx, def) in items(
            &serde_json::from_str(include_str!("../../../assets/workflow-starters.json")).unwrap(),
        )
        .iter()
        .enumerate()
        {
            let mut d = def.clone();
            d["id"] = json!(format!("w{idx}"));
            m.templates.push(json!({"definition":d,"name":d["name"],"id":d["id"],"layout":initial(&d),"revision":1}))
        }
        if page != "blank" {
            m.switch("w0", false);
            m.select("code");
        }
        match page {
            "output" => m.tab = "output",
            "environment" => m.tab = "environment",
            "json" => m.json_open(),
            "picker" => m.menu = "node-picker".into(),
            "motion" => {
                m.motion = playback::build(m.def());
                m.preview = true;
                m.motion.advance(1., false);
                m.motion.advance(1.6, false);
                m.motion.advance(1.95, false);
            }
            "add" => m.popup = "add",
            "overview" => m.select(""),
            "run" => {
                m.run_id = "run".into();
                m.observe(json!({"id":"run","definition":m.def(),"status":"running","instances":[{"id":"i","nodeId":"code","status":"completed","sessionId":"chat-1","result":{"summary":"启动阶段有两处同步检查。","evidence":["main.rs","setup.rs"]}}],"events":[{"type":"node.completed","nodeId":"code","instanceId":"i"}]}),false)
            }
            _ => (),
        }
    }
    s
}
#[test]
#[ignore = "Optional offscreen reference frames, no windows or user data"]
fn work_pages_preview() {
    rune::ensure_el_hooks();
    let dir = std::path::PathBuf::from(
        std::env::var_os("NAUTILO_RENDER_SETTINGS").expect("output directory"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let pages = std::env::var("NAUTILO_RENDER_PAGES").unwrap_or_default();
    let size = std::env::var("NAUTILO_RENDER_SIZE").unwrap_or_else(|_| "1440x824".into());
    let theme = std::env::var("NAUTILO_RENDER_THEME").unwrap_or_else(|_| "light".into());
    let scale = std::env::var("NAUTILO_RENDER_SCALE").unwrap_or_else(|_| "1.25".into());
    for name in pages.split(',') {
        let page = name.to_string();
        let selected = theme.clone();
        let init = move || {
            let mut state = fixture(&page);
            state.dark = Some(selected == "dark");
            state.reduce_motion = true;
            state
        };
        let spec = AppSpec {
            fonts: crate::desktop_fonts(),
            families: ("Inter", "OpenMono"),
            setup: Some(crate::setup),
            ..AppSpec::new("work", (1440., 824.), || fixture("blank"), ui::view)
        };
        let path = dir.join(format!("{name}-{size}-{theme}.png"));
        let at = "0";
        let argv = vec![
            "--at".to_string(),
            at.to_string(),
            "--theme".to_string(),
            theme.clone(),
            "--size".into(),
            size.clone(),
            "--scale".into(),
            scale.clone(),
            "--settle".into(),
            "--snap".into(),
            path.to_string_lossy().into_owned(),
        ];
        if let Err(e) = rune::tooling::try_headless(
            App::new(spec).with_state(init()),
            rune::tooling::Args::parse_from(argv),
        ) {
            panic!("work preview failed: {}", e.message())
        }
    }
}
