use super::*;
pub(super) const KINDS: [(&str, &str); 5] = [
    ("agent", "Agent"),
    ("condition", "条件判断"),
    ("dispatch", "分发"),
    ("join", "汇合"),
    ("call", "子流程"),
];
pub(super) const RETURNS: [(&str, &str); 2] = [
    ("$return", "交回主会话"),
    ("$return_needs_decision", "交回判断"),
];
pub(super) fn kind_label(k: &str) -> &str {
    KINDS
        .iter()
        .chain(RETURNS.iter())
        .find(|x| x.0 == k)
        .map(|x| x.1)
        .unwrap_or(if k == "main" { "主 Agent" } else { k })
}
pub(super) fn blank() -> Value {
    json!({"definition":{"schemaVersion":1,"id":uuid::Uuid::new_v4().to_string(),"name":"未命名流程","entry":"main","inputs":{"question":"text"},"nodes":[{"id":"main","name":"主 Agent","kind":"main","dispatch":"all","exits":[]}],"edges":[]},"layout":{"nodes":{"main":{"x":100,"y":180}}},"revision":0})
}
pub(super) fn valid(v: &Value) -> bool {
    v["schemaVersion"] == 1
        && v["edges"].is_array()
        && v["nodes"].is_array()
        && v["entry"].is_string()
        && items(&v["nodes"])
            .iter()
            .all(|n| n["id"].is_string() && n["exits"].is_array())
}
pub(super) fn new_id(k: &str) -> String {
    format!("{k}-{}", &uuid::Uuid::new_v4().to_string()[..8])
}
pub(super) fn make(k: &str, d: &Value) -> Value {
    let mut n =
        json!({"id":new_id(k),"name":kind_label(k),"kind":k,"exits":[{"id":"done","name":"完成"}]});
    match k {
        "agent" => {
            n["role"] = json!("Explorer");
            n["prompt"] = json!(if d["inputs"]["question"].is_string() {
                "处理 {{input.question}}，并提交结果。"
            } else {
                "处理交给你的任务，并提交结果。"
            });
            n["outputs"] = json!({"summary":"text"});
            n["outputDescriptions"] = json!({"summary":"简要写明完成了什么，以及最重要的结论。"})
        }
        "join" => {
            n["scope"] = d["entry"].clone();
            n["wait"] = json!("all")
        }
        "dispatch" => n["dispatch"] = json!("all"),
        "condition" => {
            n["cases"] = json!([]);
            n["otherwise"] = json!("done")
        }
        "call" => {
            n["input"] = json!({});
            n["exitMap"] = json!({})
        }
        _ => (),
    }
    n
}
pub(super) fn outlet(n: &mut Value) -> Option<String> {
    if n["kind"] == "join" && !items(&n["exits"]).is_empty() {
        return None;
    }
    let list = n["exits"].as_array_mut()?;
    let mut i = list.len() + 1;
    let mut title = if list.is_empty() {
        "下一步".to_string()
    } else {
        format!("出口 {i}")
    };
    while list.iter().any(|v| v["name"] == title) {
        i += 1;
        title = format!("出口 {i}")
    }
    let key = new_id("exit");
    list.push(json!({"id":key,"name":title}));
    Some(key)
}
pub(super) fn can_remove(n: &Value, k: &str) -> bool {
    n["otherwise"] != k
        && n["onError"] != k
        && n["forEach"]["emptyExit"] != k
        && !items(&n["cases"]).iter().any(|v| v["exit"] == k)
        && !n["exitMap"]
            .as_object()
            .is_some_and(|m| m.values().any(|v| v == k))
        && !st(n, "prompt").contains(&format!("exit.{k}"))
}
pub(super) fn node<'a>(d: &'a Value, id: &str) -> Option<&'a Value> {
    items(&d["nodes"]).iter().find(|v| v["id"] == id)
}
pub(super) fn name<'a>(d: &'a Value, id: &'a str) -> &'a str {
    node(d, id)
        .map(|n| st(n, "name"))
        .filter(|v| !v.is_empty())
        .unwrap_or(if id.is_empty() {
            "未连接"
        } else {
            kind_label(id)
        })
}
pub(super) fn index(d: &Value, id: &str) -> Option<usize> {
    items(&d["nodes"]).iter().position(|n| n["id"] == id)
}
pub(super) fn id_of(v: &Value) -> &str {
    st(v, "id")
}
pub(super) fn edge_key(e: &Value, limit: bool) -> String {
    json!([e["from"][0], e["from"][1], limit]).to_string()
}
pub(super) fn connect(
    d: &mut Value,
    source: &str,
    port: &str,
    to: &str,
    limit: bool,
) -> Option<usize> {
    if d["entry"] == to
        || !to.is_empty() && node(d, to).is_none() && !RETURNS.iter().any(|r| r.0 == to)
    {
        return None;
    }
    let i = index(d, source)?;
    let n = &mut d["nodes"][i];
    let exit = if port.is_empty() && !to.is_empty() && !limit {
        outlet(n)?
    } else {
        port.to_owned()
    };
    if !items(&n["exits"]).iter().any(|p| p["id"] == exit) {
        return None;
    }
    let edges = d["edges"].as_array_mut()?;
    if let Some(i) = edges
        .iter()
        .position(|e| e["from"][0] == source && e["from"][1] == exit)
    {
        if to.is_empty() {
            if limit {
                remove(&mut edges[i], "onLimit");
                remove(&mut edges[i], "maxTraversals")
            } else {
                edges.remove(i);
            }
            return None;
        }
        edges[i][if limit { "onLimit" } else { "to" }] = json!(to);
        return Some(i);
    }
    if limit || to.is_empty() {
        return None;
    }
    edges.push(json!({"from":[source,exit],"to":to}));
    Some(edges.len() - 1)
}
pub(super) fn remove(v: &mut Value, k: &str) {
    if let Some(o) = v.as_object_mut() {
        o.remove(k);
    }
}
pub(super) fn size(n: &Value) -> (f32, f32) {
    match st(n, "kind") {
        "join" | "condition" => (44., 44.),
        k => (
            if k == "agent" { 204. } else { 162. },
            62_f32.max(22. + 14. * items(&n["exits"]).len() as f32),
        ),
    }
}
pub(super) fn initial(d: &Value) -> Value {
    let mut ids: Vec<_> = items(&d["nodes"]).iter().map(id_of).collect();
    for (id, _) in RETURNS {
        if items(&d["edges"])
            .iter()
            .any(|e| e["to"] == id || e["onLimit"] == id)
        {
            ids.push(id)
        }
    }
    let mut adj = vec![vec![]; ids.len()];
    for (i, n) in items(&d["nodes"]).iter().enumerate() {
        for p in items(&n["exits"]) {
            if let Some(e) = items(&d["edges"])
                .iter()
                .find(|e| e["from"][0] == n["id"] && e["from"][1] == p["id"])
            {
                let target = if e["maxTraversals"].is_number() {
                    &e["onLimit"]
                } else {
                    &e["to"]
                };
                if let Some(k) = ids.iter().position(|x| target == *x)
                    && !adj[i].contains(&k)
                {
                    adj[i].push(k)
                }
            }
        }
    }
    // Iterative postorder drops back edges before propagating depth and desired lanes.
    let mut order = vec![];
    let mut seen = vec![0; ids.len()];
    for start in (0..ids.len()).rev() {
        if seen[start] != 0 {
            continue;
        }
        let mut stack = vec![(start, 0)];
        while let Some((i, k)) = stack.pop() {
            seen[i] = 1;
            if k == adj[i].len() {
                seen[i] = 2;
                order.push(i);
                continue;
            }
            let j = adj[i][k];
            if seen[j] == 1 {
                adj[i].remove(k);
                stack.push((i, k));
                continue;
            }
            stack.push((i, k + 1));
            if seen[j] == 0 {
                stack.push((j, 0))
            }
        }
    }
    let mut level = vec![0usize; ids.len()];
    let mut lanes = vec![Vec::<f32>::new(); ids.len()];
    let mut columns = vec![Vec::<(usize, f32, f32)>::new(); ids.len()];
    let mut widths = vec![0_f32; ids.len()];
    let mut top = 0_f32;
    for i in order.into_iter().rev() {
        let l = level[i];
        let (w, h) = size(&d["nodes"][i]);
        let rows = &mut columns[l];
        let aim = lanes[i].iter().sum::<f32>() / (lanes[i].len().max(1) as f32);
        let sep = |height: f32| (height + h) / 2. + 70.;
        let mut choices = vec![aim];
        for &(_, c, y) in rows.iter() {
            choices.extend([c - sep(y), c + sep(y)])
        }
        let center = choices
            .into_iter()
            .filter(|x| rows.iter().all(|(_, c, y)| (x - c).abs() >= sep(*y)))
            .min_by(|a, b| (a - aim).abs().total_cmp(&(b - aim).abs()))
            .unwrap_or(aim);
        top = top.min(center - h / 2.);
        rows.push((i, center, h));
        widths[l] = widths[l].max(w);
        for (k, &target) in adj[i].iter().enumerate() {
            level[target] = level[target].max(l + 1);
            lanes[target].push(center + (k as f32 - (adj[i].len() - 1) as f32 / 2.) * 156.)
        }
    }
    let mut layout = json!({"nodes":{}});
    let mut x = 30.;
    for (rows, w) in columns.into_iter().zip(widths) {
        for (i, c, h) in rows {
            layout["nodes"][ids[i]] = json!({"x":x,"y":(c-h/2.-top+65.).round()})
        }
        x += w + 158.;
    }
    layout
}
pub(super) fn reachable(d: &Value, start: &str, reverse: bool) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut todo = vec![start.to_owned()];
    while let Some(id) = todo.pop() {
        for edge in items(&d["edges"]) {
            for k in ["to", "onLimit"] {
                let (a, b) = (edge["from"][0].as_str().unwrap_or(""), st(edge, k));
                let (a, b) = if reverse { (b, a) } else { (a, b) };
                if a == id && !b.is_empty() && seen.insert(b.to_owned()) {
                    todo.push(b.to_owned())
                }
            }
        }
    }
    seen
}
fn missing_paths<'a>(d: &Value, n: &'a Value) -> Vec<&'a str> {
    let mut prompt = st(n, "prompt");
    let mut missing = Vec::new();
    let mut parents = None;
    while let Some((before, after)) = prompt.split_once("{{") {
        prompt = after;
        if before.ends_with('\\') {
            continue;
        }
        let Some((binding, rest)) = after.split_once("}}") else {
            break;
        };
        if binding.contains(['{', '}']) {
            continue;
        }
        prompt = rest;
        let path = binding.trim();
        let mut parts = path.split('.');
        let root = parts.next().unwrap_or_default();
        let key = parts.next().unwrap_or_default();
        if matches!(root, "input" | "incoming" | "item" | "steps")
            && n["fallbacks"].get(path).is_some()
        {
            continue;
        }
        if matches!(path, "input" | "steps" | "exit" | "incoming") {
            continue;
        }
        let valid = match root {
            "incoming" => true,
            "item" => n["forEach"].is_object(),
            "input" => d["inputs"].get(key).is_some(),
            "exit" => items(&n["exits"]).iter().any(|e| e["id"] == key),
            "steps"
                if key != id_of(n)
                    && parents
                        .get_or_insert_with(|| reachable(d, id_of(n), true))
                        .contains(key) =>
            {
                match (parts.next(), parts.next(), parts.next()) {
                    (Some("latest"), Some("result"), Some(field)) if !field.is_empty() => {
                        node(d, key).is_some_and(|up| {
                            up["bypass"] != true
                                && (up["kind"] != "agent" || up["outputs"].get(field).is_some())
                        })
                    }
                    _ => true,
                }
            }
            _ => false,
        };
        if !valid && !missing.contains(&path) {
            missing.push(path);
        }
    }
    missing
}
pub(super) fn issues(d: &Value, backend: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let nodes = items(&d["nodes"]);
    let edges = items(&d["edges"]);
    let mut routes: HashMap<(&str, &str), Vec<&Value>> = HashMap::new();
    for e in edges {
        routes
            .entry((
                e["from"][0].as_str().unwrap_or(""),
                e["from"][1].as_str().unwrap_or(""),
            ))
            .or_default()
            .push(e);
    }
    let mut targets: HashSet<_> = nodes.iter().map(id_of).collect();
    targets.extend(RETURNS.iter().map(|r| r.0));
    for n in nodes {
        let id = id_of(n);
        let label = name(d, id);
        let exits = items(&n["exits"]);
        if exits.is_empty() {
            out.push(json!({"path":"exits","nodeId":id,"message":format!("「{label}」还没有下一步。拖动节点旁的 + 添加连线。")}))
        }
        for e in exits {
            let branches = routes
                .get(&(id, id_of(e)))
                .map(Vec::as_slice)
                .unwrap_or_default();
            let title = st(e, "name").trim();
            let place = format!(
                "「{label}」的「{}」",
                if title.is_empty() {
                    "未命名出口"
                } else {
                    title
                }
            );
            let (path, message) = match branches {
                [] => (
                    "destination",
                    format!("{place}还没连线。把这个出口拖到下一步。"),
                ),
                [x] if !targets.contains(st(x, "to"))
                    || !st(x, "onLimit").is_empty() && !targets.contains(st(x, "onLimit")) =>
                {
                    (
                        "destination",
                        format!("{place}的目标已不存在。请重新连接。"),
                    )
                }
                [_] if title.is_empty() => (
                    "exit.name",
                    format!("请给「{label}」的这个出口起一个名字。"),
                ),
                [_] if exits
                    .iter()
                    .filter(|v| st(v, "name").trim() == title)
                    .count()
                    > 1 =>
                {
                    (
                        "exit.name",
                        format!("{place}重名了。请给它一个不同的名称。"),
                    )
                }
                [_] => continue,
                _ => (
                    "destination",
                    format!("{place}连到了多个目标。请只保留一个。"),
                ),
            };
            out.push(json!({"path":path,"nodeId":id,"exitId":e["id"],"message":message}))
        }
    }
    let reached = reachable(d, st(d, "entry"), false);
    for n in nodes
        .iter()
        .filter(|v| v["id"] != d["entry"] && !reached.contains(id_of(v)))
    {
        out.push(json!({"nodeId":n["id"],"path":"incoming","message":format!("「{}」还没有接入流程。从前一步拖线连接到它。",name(d,id_of(n)))}))
    }
    for n in nodes {
        let id = id_of(n);
        let label = name(d, id);
        if n["kind"] == "agent" && n["bypass"] != true {
            for binding in missing_paths(d, n) {
                out.push(json!({"path":"prompt","nodeId":id,"message":format!("「{label}」的 {{{{{binding}}}}} 未声明，可能导致运行时缺失。")}));
            }
            let prompt = st(n, "prompt").to_lowercase();
            if n["outputs"].as_object().is_some_and(|o| !o.is_empty())
                && !["提交", "交付", "返回", "submit", "deliver", "return"]
                    .iter()
                    .any(|s| prompt.contains(s))
            {
                out.push(json!({"path":"prompt","nodeId":id,"warning":true,"message":format!("「{label}」的提示词未提及提交结果。")}));
            }
        }
        if n["kind"] == "condition" && st(n, "otherwise").is_empty() {
            out.push(json!({"path":"otherwise","nodeId":id,"warning":true,"message":format!("「{label}」缺少默认出口。")}));
        }
    }
    let cycles = playback::loops(edges);
    for (i, e) in edges.iter().enumerate() {
        if cycles.contains(&i) && e["maxTraversals"].as_u64().unwrap_or(0) == 0 {
            out.push(json!({"path":"loop","nodeId":e["from"][0],"exitId":e["from"][1],"warning":true,"message":"回环需要设置轮次上限和超限去向。"}));
        }
    }
    for v in items(&backend["issues"]) {
        let raw = st(v, "message").trim();
        let destination = raw
            .split_once(" must have one connected destination")
            .and_then(|(s, _)| s.split_whitespace().last()?.split_once('.'));
        let id = v["nodeId"]
            .as_str()
            .or(destination.map(|p| p.0))
            .unwrap_or("");
        let port = v["exitId"]
            .as_str()
            .or(destination.map(|p| p.1))
            .unwrap_or("");
        if !port.is_empty() && out.iter().any(|i| i["nodeId"] == id && i["exitId"] == port) {
            continue;
        }
        if [
            ("Every node must be reachable", "incoming"),
            ("requires at least one named exit", "exits"),
            ("has duplicate or empty exits", "exit.name"),
        ]
        .iter()
        .any(|(error, path)| raw.contains(error) && out.iter().any(|i| i["path"] == *path))
        {
            continue;
        }
        let mut place = "流程".to_owned();
        let mut issue = v.clone();
        if let Some(n) = node(d, id) {
            issue["nodeId"] = json!(id);
            place = format!("「{}」", name(d, id));
            if let Some(e) = items(&n["exits"]).iter().find(|e| e["id"] == port) {
                issue["exitId"] = json!(port);
                place.push_str(&format!("的「{}」", st(e, "name")));
            }
        }
        let lower = raw.to_lowercase();
        let text = if let Some(binding) = raw
            .split_once("may receive no value for ")
            .and_then(|(_, r)| r.split_once(". Use a required field"))
            .map(|v| v.0)
        {
            let pattern = format!("{{{{{binding}}}}}");
            if out.iter().any(|i| {
                i["nodeId"] == id && i["path"] == "prompt" && st(i, "message").contains(&pattern)
            }) {
                continue;
            }
            format!("{place}的 {pattern} 在部分路线中可能没有值。请检查上游字段或填写默认值。")
        } else if destination.is_some() {
            format!("{place}需要连接到一个目标。")
        } else if ["cycle", "loop", "traversal"]
            .iter()
            .any(|s| lower.contains(s))
        {
            "回环需要设置通过次数和次数用尽后的下一步。".into()
        } else if lower.contains("reachable") {
            "有节点还没有接入流程。".into()
        } else if lower.contains("role") || lower.contains("prompt") {
            format!("{place}需要填写角色和任务提示词。")
        } else if raw.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            raw.to_owned()
        } else {
            format!("{place}有一项配置需要检查。")
        };
        issue["message"] = json!(text);
        out.push(issue)
    }
    out
}
#[test]
fn bindings_and_cycle_diagnostics() {
    let mut d = blank()["definition"].clone();
    d["nodes"][0]["exits"] = json!([{"id":"next","name":"下一步"}]);
    let worker = json!({"id":"worker","kind":"agent","exits":[{"id":"done","name":"已完成"}],"prompt":r"提交 {{input.question}} \{{ignored}} {{input.typo}} {{exit.done}}"});
    d["nodes"].as_array_mut().unwrap().push(worker);
    d["edges"] =
        json!([{"from":["main","next"],"to":"worker"},{"from":["worker","done"],"to":"main"}]);
    let list = issues(&d, &Value::Null);
    assert_eq!(list.len(), 2);
    assert!(st(&list[0], "message").contains("{{input.typo}}"));
    assert_eq!(list[1]["exitId"], "done");
}
#[test]
fn starters_and_routing() {
    for d in items(
        &serde_json::from_str(include_str!("../../../assets/workflow-starters.json")).unwrap(),
    ) {
        assert!(valid(d));
        let l = initial(d);
        for n in items(&d["nodes"]) {
            assert!(l["nodes"][id_of(n)]["x"].is_number())
        }
    }
    let mut draft = blank();
    let def = &mut draft["definition"];
    let i = connect(def, "main", "", "$return", false).unwrap();
    let port = def["edges"][i]["from"][1].as_str().unwrap().to_owned();
    connect(def, "main", &port, "$return_needs_decision", true);
    assert_eq!(items(&def["edges"]).len(), 1);
    connect(def, "main", &port, "", true);
    assert_eq!(def["edges"][0]["to"], "$return");
    assert!(def["edges"][0]["onLimit"].is_null())
}
