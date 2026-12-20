//! Settings regression fixtures never connect to the daemon, use real profiles or open a window.
use super::*;

fn fixture(page: &str) -> Desktop {
    let providers = [
        ("codex", "Codex", "codex"),
        ("custom-cli", "Custom CLI", ""),
        ("claude-code", "Claude Code", "claude"),
        ("kimi-code", "Kimi Code", "kimi"),
        ("deepseek", "DeepSeek Harness", "dsh"),
    ];
    let catalog=providers.map(|(k,n,cmd)|json!({"name":n,"providerId":k,"vendor":match k{"codex"=>"OpenAI","custom-cli"=>"Custom","claude-code"=>"Anthropic","kimi-code"=>"Moonshot AI",_=>"DeepSeek"},"capabilities":["headless_structured","pty_interactive","native_resume","tool_streaming"],"permissionModes":[{"value":"workspace-write","name":{"zh-CN":"工作区内修改"},"description":{"zh-CN":"允许修改当前工作区内的文件。"}}],"defaultExecutable":cmd,"harnessPlugins":matches!(k,"codex"|"deepseek")}));
    let agents=providers.map(|(k,n,cmd)|json!({"displayName":n,"id":format!("harness-{k}"),"providerOptions":{"configurationKind":"harness","permissionMode":"workspace-write"},"providerId":k,"enabled":k!="kimi-code","executable":cmd,"status":"available"}));
    let accounts = json!([
        {"name":"DeepSeek","kind":"api","protocol":"chat","id":"api-one","enabled":true,"revision":3,"hasCredential":true,"baseUrl":"https://api.example.com/v1","models":[{"id":"deepseek-v4.1-flash","displayName":"DeepSeek V4.1 Flash","reasoningEfforts":["high","max"],"enabled":true}]},
        {"name":"Codex 账号 2","kind":"login","id":"conn-two","loginProfileDirectory":"D:/Demo/account-profiles/codex/conn-two","accountMeta":{"subscriptionPlan":"Plus","authStatus":"valid","accountEmail":"user@example.com","localUsage":{"tokens7d":65240,"requestsToday":10,"cacheHitRate7d":82},"storageMeta":{"configDir":"D:/Demo/account-profiles/codex/conn-two","authMethod":"oauth"}},"harness":"codex","revision":2,"accountGateway":true,"enabled":true,"hasCredential":true,"models":[]},
        {"name":"Codex 账号 1","kind":"login","id":"conn-one","harness":"codex","revision":1,"enabled":true,"hasCredential":true,"models":[]}
    ]);
    let tools = json!([
        {"id":"review","name":"code-review","kind":"skill","description":"审查代码变更并给出具体建议。","origin":{"kind":"builtin","label":"Nautilo"},"enabled":true,"providerIds":["codex","deepseek"],"tags":["review","code"],"skill":{"instructions":"# 代码审查\n\n检查改动的范围、风险和验证结果。\n\n- 阅读相关模块\n- 按优先级列出问题"}},{"id":"notes","name":"project-notes","kind":"skill","description":"汇总项目结构和运行入口","origin":{"kind":"local","label":"Codex","path":"D:/Example/skills/project-notes/SKILL.md"},"enabled":true,"providerIds":["codex"],"skill":{"instructions":"总结模块职责。"}},
        {"id":"tool","name":"pdf","kind":"skill","description":"阅读 PDF 文档和表单，提取文本和图表","origin":{"kind":"plugin","label":"documents"},"enabled":true,"providerIds":["deepseek"],"skill":{"instructions":"阅读文件。"}},
        {"id":"z","name":"test-skill","kind":"skill","description":"","enabled":false,"providerIds":[],"skill":{"source":"custom","instructions":"测试。"}},
        {"id":"context","name":"Context7","kind":"mcp","origin":{"kind":"custom"},"enabled":true,"description":"查询依赖文档","providerIds":["codex","deepseek"],"tags":["docs"],"mcp":{"transport":"stdio","command":"npx","args":["-y","@upstash/context7-mcp"],"env":{"API_KEY":"demo"}}},
        {"id":"local","name":"Filesystem","kind":"mcp","enabled":true,"origin":{"kind":"local","label":"Codex"},"description":"读写指定目录下的文件","providerIds":["codex"],"mcp":{"transport":"stdio","command":"npx","args":["-y","@modelcontextprotocol/server-filesystem","D:/Example"],"env":{"DATA_DIR":"demo"}}},
        {"id":"remote","name":"文档查询","kind":"mcp","enabled":false,"origin":{"kind":"local"},"providerIds":[],"mcp":{"transport":"http","url":"https://example.com/mcp"}}]);
    let sessions = [
        "检查浏览器的自动化功能",
        "优化会话切换性能",
        "更新项目文档",
        "新建任务",
        "修复测试用例",
        "查看当前目录结构",
    ]
    .iter()
    .enumerate()
    .map(|(i, title)| json!({"id":format!("s{i}"),"title":title,"projectId":"p"}))
    .collect::<Vec<_>>();
    let logs=sessions.iter().enumerate().map(|(i,v)|json!({"id":format!("request-{i}"),"sessionId":v["id"],"runId":format!("run-{i}"),"providerId":"codex","model":if i==0{"gpt-6-luna"}else{"gpt-6.3-astra"},"status":if i==2{"failed"}else{"completed"},"connectionId":"conn-two","createdAt":format!("2026-12-19T14:{:02}:48.732Z",29-i),"milestones":{"queued":0,"preparing":12,"prepared":40,"dispatched":89,"runtimeReady":135,"firstEvent":150,"firstThinking":420,"firstText":if i==3{9215}else{950+i*280},"ended":15443+i*2000},"runtime":{"reused":i!=1,"pid":14323+i}})).collect::<Vec<_>>();
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[{"id":"p","name":"Nautilo","sessions":sessions}],"agents":agents},"appearance":{"dark":false}}),
        true,
    );
    let category = match page {
        "skill-edit" | "skill-dir" | "skill-import" | "skill-drawer" | "skill-copy"
        | "skill-sync" | "skill-matrix" => "skills",
        "mcp-verified" | "mcp-failure" | "mcp-edit" | "mcp-add" | "mcp-preview" | "mcp-import"
        | "mcp-matrix" | "mcp-drawer" => "mcp",
        "discover" | "install" => "plugins",
        "rule" => "permissions",
        "audit" => "advanced",
        "connected" | "relay" | "review" | "pending" | "pair-expired" => "remote",
        "member" | "role" | "roster" | "newteam" => "teams",
        "logs" | "log-drawer" | "log-raw" | "log-live" => "usage",
        "api-result" | "login" | "add" | "pricing" | "import" | "models" => "accounts",
        "more-themes" | "theme-aurora" => "appearance",
        "tour" | "dropdown" => "general",
        "silent" => "notifications",
        "agent" | "harness-enabled" => "agents",
        v => v,
    };
    open(&mut s, SECTIONS.iter().find(|e| e.0 == category).unwrap().0);
    let m = &mut s.settings;
    if matches!(page, "more-themes" | "theme-aurora") {
        m.more = true;
    }
    if category == "accounts" && matches!(page, "login" | "add") {
        m.tab = "login".into()
    }
    let data = match category {
        "agents" => {
            json!({"providers":catalog,"rows":agents,"accounts":accounts,"capabilities":tools})
        }
        "assistant" => json!({
            "rows":[{"id":"test-connection", "name":"本地 API", "enabled":true, "hasCredential":true,
                "kind":"api", "protocol":"responses", "revision":1,
                "models":[{"id":"coding","displayName":"Coding","reasoningEfforts":["low","medium","high"],"defaultReasoningEffort":"medium"},
                {"id":"review","displayName":"Review","reasoningEfforts":["low","high"]}]}],
            "settings":{"connectionId":"test-connection","model":"coding","maxSteps":0,"proactiveTopics":false}
        }),
        "accounts" => {
            json!({"agents":agents,"rows":accounts,"settings":{"enabled":true,"connectionId":"api-one","model":"deepseek-v4.1-flash","maxSteps":12,"reasoningEffort":"high"}})
        }
        "teams" => {
            json!({"agents":agents,"accounts":accounts,"rows":[{"name":"开发团队","id":"team","delegationPolicy":"autonomous","roles":[{"id":"role","name":"代码审查","description":"检查代码质量","permissionPolicyId":"default","systemInstructions":"请先查看当前改动，再给出评审意见。","strengths":{"代码审查":5,"重构":4},"responsibilities":["代码评审"]}],"members":[{"id":"one","displayName":"审查员","enabled":true,"roleId":"role","agentInstanceId":"harness-codex","connectionId":"conn-one","connectionRevision":1,"model":"gpt-6-luna","allowedTaskTypes":["code","review"]}]}]})
        }
        "skills" | "mcp" => json!({"providers":catalog,"agents":agents,"rows":tools}),
        "plugins" => {
            json!({"rows":[{"id":"deepseek","enabled":true,"status":"loaded","manifest":{"version":"0.2.20","descriptor":{"providerId":"deepseek","name":"DeepSeek Harness","vendor":"DeepSeek"}}},{"id":"opencode","enabled":false,"status":"disabled","manifest":{"version":"1.2.7","descriptor":{"providerId":"opencode","name":"OpenCode","vendor":"Anomaly"}}}]})
        }
        "usage" => {
            json!({"rows":sessions.iter().enumerate().map(|(i,v)|json!({"sessionId":v["id"],"title":v["title"],"projectName":"Nautilo","model":"gpt-6-luna","harness":"codex","totalTokens":23000+i*2340,"cacheBase":13500,"cacheRead":10741,"cost":0.072})).collect::<Vec<_>>(),"accounts":accounts,"logs":logs,"summary":{"totalTokens":173100,"inputTokens":64200,"outputTokens":18480,"cacheBase":154620,"cacheRead":90420,"recorded":6,"runs":40,"priced":6,"cost":0.43},"rank":{"model":[{"name":"gpt-6-luna","total":10534}]},"trend":(0..12).map(|i|json!({"total":(i*14331+2350)%103456,"inputTokens":((i*14331+2350)%103456)/4,"cacheRead":((i*14331+2350)%103456)/2,"outputTokens":((i*14331+2350)%103456)/4,"label":format!("12/{}",i+5)})).collect::<Vec<_>>()})
        }
        "permissions" => {
            json!({"rows":[{"id":"default","name":"Default local safety policy","defaultCommandAction":"approval","commandRules":[{"id":"s","action":"safe","executable":"git","argsPrefix":["status"]},{"id":"t","action":"approval","executable":"git","argsPrefix":["push"]},{"id":"b","action":"blocked","executable":"rm","argsPrefix":["-rf"]}],"environmentAllowlist":["HOME","USERPROFILE","PATH","TEMP","LANG","SystemRoot"],"allowedPaths":["D:\\Nautilo"]}]})
        }
        "advanced" => {
            json!({"metrics":{"totalRuns":23,"completedRuns":20,"verificationTotal":5,"verificationPassed":4},"audit":[{"actorId":"dev","resourceType":"project","action":"team.update","outcome":"success"}]})
        }
        "remote" => {
            json!({"supported":true,"state":if page=="remote"{"off"}else{"listening"},"settings":{"enabled":page!="remote","deviceName":"Workstation","keepAwake":false,"relayMode":if page=="relay"{"custom"}else{"automatic"},"relayUrls":[]},"internetReady":page!="remote","devices":if page=="remote"{json!([])}else{json!([{"id":"phone","name":"Pixel 9","connected":true,"connectionType":"direct","latencyMs":24},{"id":"old","name":"iPhone","connected":false,"lastSeenAt":"2026-12-19T14:29:48Z"}])}})
        }
        _ => json!({}),
    };
    let n = m.serial;
    receive(&mut s, n, json!({"data":{"operation":"list","value":data}}));
    for (k, _, cmd) in providers {
        let id = crate::settings_api::daemon(k);
        s.settings.detections[id] = json!({"installed":!cmd.is_empty(),"compatible":k!="claude-code","version":"v2.3.8","executable":cmd})
    }
    if matches!(category, "skills" | "mcp") {
        management::fixture(&mut s, page)
    }
    if category == "plugins" {
        s.settings.market.registry = json!([{"id":"deepseek","name":"DeepSeek Harness","vendor":"DeepSeek","description":{"zh-CN":"通过 DeepSeek Harness 在本地运行编程任务和自定义工具。"},"version":"0.3.0"},{"id":"opencode","name":"OpenCode","vendor":"Anomaly","description":{"zh-CN":"开源编程助手，支持多种模型与服务。"},"version":"1.2.7"},{"id":"test","name":"Harness CLI","vendor":"Local","description":{"zh-CN":"连接本地编程助手。"},"version":"0.1.0"}]);
        if page != "plugins" {
            s.settings.tab = "discover".into()
        }
        if page == "install" {
            s.settings.confirm = "update".into();
            s.settings.draft = json!({"kind":"registry","pluginId":"deepseek"})
        }
    }
    if page == "harness-enabled" {
        toasts::push(&mut s, toasts::Tone::Success, "已启用 Harness");
    }
    if page == "rule" {
        s.settings.confirm = "options-0".into()
    }
    if page == "audit" {
        s.settings.put("audit", "open");
        s.settings.put("metrics", "open")
    }
    if page == "pending" {
        s.settings.data["pending"] = json!([{"id":"pending","name":"测试设备","code":"345067"}]);
        s.settings.data["devices"] = json!([]);
    }
    if page == "pair-expired" {
        s.settings.remote.modal = "pair".into()
    }
    if page == "review" {
        s.settings.remote.modal = "review".into();
        s.settings.remote.selected = json!({"name":"测试设备","code":"345067","id":"test"})
    }
    if page == "relay" {
        s.settings.data["relays"] = json!([{"url":"https://eu.example.com","connected":true},{"url":"https://us.example.com","connected":false}]);
        s.settings.confirm = "relay-menu".into();
        s.settings.remote.catalog = json!({"nodes":[{"source":"public","id":"eu","region":"europe","url":"https://eu.example.com","latencyMs":126}]})
    }
    if matches!(page, "role" | "member") {
        teams::member::open(&mut s, Some(0), &mut Tx::default());
        if page == "role" {
            s.settings.team.tab = "role".into()
        }
    }
    if page == "roster" {
        s.settings.put("expanded-team-one", "1")
    }
    if page == "newteam" {
        s.settings.team.modal = "create".into()
    }
    if matches!(page, "logs" | "log-drawer" | "log-raw" | "log-live") {
        s.settings.logs.drawer = page == "log-drawer";
        s.settings.logs.raw = page == "log-raw";
        s.settings.logs.live = page == "log-live";
        s.settings.tab = "logs".into()
    }
    if page == "add" {
        s.settings.account.modal = "add".into()
    }
    if page == "login" {
        s.settings.account_cache.last_quota["conn-two:2"] =
            json!({"windows":[{"windowMinutes":300,"usedPercent":24}]});
        s.settings
            .account_cache
            .quota
            .insert("conn-two:2".into(), (s.clock + 120., "ready"));
    }
    if page == "mcp-verified" || page == "mcp-failure" {
        let m = &mut s.settings;
        m.selected = "local".into();
        let key = diagnostics::store::Target::for_row(&m.data["rows"][5]);
        let result = if page == "mcp-failure" {
            json!({"state":"failed","elapsedMs":75,"steps":[{"id":"launch","state":"passed","elapsedMs":35},{"id":"initialize","state":"failed","elapsedMs":40,"code":"AUTH_REQUIRED","message":"Access denied"}]})
        } else {
            json!({"state":"passed","toolCount":2,"elapsedMs":145,"serverName":"Filesystem","steps":[{"id":"launch","state":"passed","elapsedMs":115},{"id":"initialize","state":"passed","elapsedMs":20,"message":"文件服务已就绪"},{"id":"tools","state":"passed","elapsedMs":10}],"tools":[{"name":"read_file","description":"读取文件内容"},{"name":"list_directory","description":"列出目录下的文件"}]})
        };
        m.checks.record(key, result);
    }
    if page == "api-result" {
        let m = &mut s.settings;
        m.diag.open = true;
        let key = diagnostics::store::Target::for_row(&m.draft);
        m.checks.record(key,json!({"state":"passed","elapsedMs":192,"checkedAt":"2026-12-18T14:29:00Z","scope":"api_catalog","modelCount":2,"steps":[{"id":"configuration","state":"passed","elapsedMs":1},{"id":"credential","state":"passed","elapsedMs":2},{"id":"catalog","state":"passed","elapsedMs":189}]}));
    }
    if page == "pricing" {
        connections::preview_price(&mut s.settings)
    }
    if page == "models" || page == "pricing" {
        s.settings.detail = "models".into()
    }
    if page == "agent" {
        harness::fixture(&mut s.settings)
    }
    if page == "import" {
        s.settings.account.modal = "import".into();
        connections::scan(
            &mut s.settings,
            json!({"scanId":"scan","candidates":[{"id":"imp","protocol":"responses","sources":[{"harness":"commandcode","path":"D:/Demo"}],"name":"CommandCode","models":[{"id":"gpt-6-luna"}],"hasCredential":true,"baseUrl":"https://api.example.com/v1"}]}),
        )
    }
    if page == "silent" {
        s.settings.prefs["notificationsEnabled"] = json!(false);
    }
    if page == "dropdown" {
        Menu::show(
            &mut s,
            &mut Tx::default(),
            "pref-language",
            &options(&[("zh-CN", "简体中文"), ("en-US", "English")]),
            &[],
            Some(0),
            std::rc::Rc::new(|_, _| {}),
        );
    }
    if page == "tour" {
        close(&mut s);
        ui::new_task(&mut s, &mut Tx::default());
        s.settings.tour = 1;
    }
    s
}

#[test]
fn settings_session_usage_scope() {
    let mut s = fixture("general");
    s.session = "example-session".into();
    s.navigate("session-requests", "");
    assert_eq!(s.settings.page, "usage");
    assert_eq!(s.settings.tab, "logs");
    assert_eq!(s.settings.operation, "logs");
    assert_eq!(s.settings.usage_session, s.session);
    s.navigate("session-usage", "");
    assert_eq!(s.settings.operation, "list");
    assert_eq!(s.settings.usage_session, s.session);
    open(&mut s, "usage");
    assert!(s.settings.usage_session.is_empty());
    assert_eq!(s.session, "example-session");
}
#[test]
fn settings_new_user_and_upgrades() {
    let mut new_user = Desktop::from_initial(json!({"catalog":{"projects":[],"agents":[]}}), true);
    first_run(&mut new_user);
    assert_eq!(new_user.settings.tour, 1);
    finish_tour(&mut new_user);
    first_run(&mut new_user);
    assert_eq!(new_user.settings.tour, 0);
    let mut existing = fixture("general");
    first_run(&mut existing);
    assert_eq!(existing.settings.tour, 0);
    existing.settings.prefs["hiddenNav"] = json!(["tasks", "sessions"]);
    existing.settings.set_nav("tasks", true);
    assert!(existing.settings.show_nav("tasks"));
    assert!(!existing.settings.show_nav("sessions"));
}
#[test]
fn settings_motion() {
    rune::ensure_el_hooks();
    let size = (1440., 824.);
    let mut rt = App::new(AppSpec::new("motion", size, || fixture("teams"), ui::view))
        .headless_runtime(size, rune::Env::new(false, 1.25));
    rt.frame(0.);
    let positions = |list: Vec<rune::ElementInfo>| {
        let mut current = HashMap::new();
        for el in list {
            let Some(key) = el.key else { continue };
            if key.starts_with("settings-icon-") || key.starts_with("settings-label-") {
                assert!(
                    el.opacity > 0.99 && !el.exiting && !el.flying,
                    "Navigation item {key} faded or left its row"
                );
                assert!(
                    current.insert(key.clone(), el.rect).is_none(),
                    "Duplicate navigation item: {key}"
                );
            }
        }
        assert_eq!(current.len(), SECTIONS.len() * 2);
        current
    };
    let stable = positions(rt.elements());
    assert_eq!(stable.len(), SECTIONS.len() * 2);
    // Reproduce the short Teams → MCP switch, then visit every other section
    // while the selection indicator and the page below it are still moving.
    for k in ["mcp", "teams"]
        .into_iter()
        .chain(SECTIONS.iter().map(|entry| entry.0))
    {
        rt.click(&format!("settings-{k}"));
        assert_eq!(rt.state.settings.page, k);
        for _ in 0..4 {
            rt.frame(1. / 60.);
            let current = positions(rt.elements());
            for (key, [x, y, _, _]) in &stable {
                let [cx, cy, _, _] = current[key];
                assert!(
                    (cx - x).abs() < 0.6 && (cy - y).abs() < 0.6,
                    "{key} moved at {k}: {cx} {cy} vs {x} {y}"
                );
            }
        }
    }
}

#[test]
fn settings_account_layout() {
    rune::ensure_el_hooks();
    for size in [(952., 720.), (1440., 824.)] {
        let mut rt = App::new(AppSpec::new("layout", size, || fixture("login"), ui::view))
            .headless_runtime(size, rune::Env::new(false, 1.25));
        rt.frame(0.);
        let elements = rt.elements();
        let rect = |key| {
            elements
                .iter()
                .find(|v| v.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect
        };
        let [x, y, w, h] = rect("connection-sidebar");
        let [fx, fy, fw, fh] = rect("connection-save-bar");
        let [sx, sy, sw, sh] = rect("pref-save-account");
        assert!(
            x + w <= fx + 1. || y + h <= fy + 1.,
            "sidebar overlaps footer at {size:?}"
        );
        assert!(
            fx + fw <= size.0 + 1. && fy + fh <= size.1 + 1.,
            "footer clipped at {size:?}: {fx} {fy} {fw} {fh}"
        );
        assert!(
            sx >= fx && sy >= fy && sx + sw <= fx + fw + 1. && sy + sh <= fy + fh + 1.,
            "save button clipped at {size:?}"
        );
    }
}

#[test]
#[ignore = "Optional offscreen reference frames, no windows or user data"]
fn settings_preview() {
    rune::ensure_el_hooks();
    let dir = std::path::PathBuf::from(
        std::env::var_os("NAUTILO_RENDER_SETTINGS").expect("output directory"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let pages = std::env::var("NAUTILO_RENDER_PAGES").unwrap_or_default();
    let size = std::env::var("NAUTILO_RENDER_SIZE").unwrap_or_else(|_| "1440x824".into());
    let theme = std::env::var("NAUTILO_RENDER_THEME").unwrap_or_else(|_| "light".into());
    let scale = std::env::var("NAUTILO_RENDER_SCALE").unwrap_or_else(|_| "1.25".into());
    let compact = size == "390x840";
    for name in pages.split(',') {
        let page = name.to_string();
        let selected = theme.clone();
        let init = move || {
            let mut state = fixture(&page);
            if state.settings.page == "appearance" {
                state.settings.prefs["theme"] = if page == "theme-aurora" {
                    json!("aurora")
                } else {
                    json!(selected)
                };
            }
            if compact && page == "assistant" {
                state.settings.put("steps", "7");
                state.settings.draft["proactiveTopics"] = json!(true);
            }
            state.dark = None;
            state.reduce_motion = state.settings.page != "appearance";
            state
        };
        let spec = AppSpec {
            fonts: crate::desktop_fonts(),
            families: ("Inter", "OpenMono"),
            setup: Some(crate::setup),
            ..AppSpec::new("settings", (1440., 824.), || fixture("general"), ui::view)
        };
        let path = dir.join(format!("{name}-{size}-{theme}.png"));
        // Capture the resting appearance page after its entrance transition. Keep
        // the actual reduced-motion preference visible in the preview.
        let at = if matches!(name, "appearance" | "theme-aurora" | "more-themes") {
            "0.75"
        } else {
            "0"
        };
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
            panic!("settings preview failed: {}", e.message())
        }
    }
}
