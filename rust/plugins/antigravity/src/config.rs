//! Only the official ACP transport changes. Native configuration and auth stay owned by agy.
use crate::rpc::Client;
use agenthub_plugin_sdk::process::ProcessRequest;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn descriptor() -> Value {
    serde_json::from_str::<Value>(include_str!("../agenthub-plugin.json")).unwrap()["descriptor"]
        .clone()
}

pub fn process_request(request: &Value) -> anyhow::Result<ProcessRequest> {
    let instance = &request["instance"];
    anyhow::ensure!(instance.pointer("/providerOptions/accountGateway") != Some(&Value::Bool(true)),
        "Antigravity cannot accept account gateway routes");
    // Official agy currently supports Gemini and native Google accounts, not OpenAI-compatible providers.
    anyhow::ensure!(instance.pointer("/providerOptions/baseUrl").and_then(Value::as_str).is_none_or(str::is_empty),
        "Antigravity uses its official Google account. Select an Antigravity login account instead of an OpenAI-compatible API connection.");
    anyhow::ensure!(instance["profile"].as_str().is_none_or(str::is_empty), "A custom CLI profile is not supported for Antigravity native ACP");
    let mut args: Vec<String> = instance["baseArgs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    // Never allow callers to replace ACP with another subcommand or inject an endpoint.
    #[cfg(not(test))]
    let allowed = args.is_empty();
    #[cfg(test)]
    let allowed = args.is_empty() || (instance["executable"] == "node" && args == [format!("{}/tests/fake-agy.mjs", env!("CARGO_MANIFEST_DIR"))]);
    anyhow::ensure!(allowed, "Antigravity requires standard native ACP arguments");
    args.push("acp".into());
    // HTTP MCP supplied by the client requires an isolated session worker in official agy.
    if request["mcpServers"]
        .as_array()
        .is_some_and(|s| s.iter().any(|s| s["transport"] == "http"))
        || request["runtimeTools"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
    {
        args.push("--process-per-session".into());
    }
    if let Some(mode) = request["permissionMode"].as_str().or_else(|| {
        instance
            .pointer("/providerOptions/permissionMode")
            .and_then(Value::as_str)
    }) {
        match mode {
            "bypassPermissions" => args.push("--dangerously-skip-permissions".into()),
            "default" | "manual" | "standard" => {}
            // These are session modes, applied through advertised ACP options below.
            "accept-edits" | "plan" | "auto" => {}
            other => anyhow::bail!("Unknown Antigravity permission mode: {other}"),
        }
    }
    let mut env: HashMap<String, String> = request["env"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned())))
        .collect();
    if instance
        .pointer("/providerOptions/nativeLogin")
        .and_then(Value::as_bool)
        == Some(true)
    {
        env.retain(|k, _| {
            ![
                "GEMINI_API_KEY",
                "GOOGLE_API_KEY",
                "AGY_ADC_AUTH",
                "GOOGLE_APPLICATION_CREDENTIALS",
                "GOOGLE_GEMINI_BASE_URL",
            ]
            .iter()
            .any(|v| k.eq_ignore_ascii_case(v))
        });
    }
    let command = instance["executable"].as_str().filter(|s| !s.is_empty()).unwrap_or("agy");
    #[cfg(windows)]
    let command = if command.eq_ignore_ascii_case("agy") { "agy.exe" } else { command };
    #[cfg(windows)]
    if let Some(extension) = std::path::Path::new(command).extension().and_then(|v| v.to_str()) {
        anyhow::ensure!(extension.eq_ignore_ascii_case("exe"), "Antigravity requires its native executable, not a shell wrapper");
    }
    Ok(ProcessRequest {
        command: command.into(),
        args,
        cwd: request["cwd"].as_str().map(str::to_owned),
        env: Some(env),
        // Keep the process alive across turns. Limits belong to each turn.
        inherit_env: false,
        ..Default::default()
    })
}

pub fn initialize() -> Value {
    json!({"protocolVersion":1,"clientInfo":{"name":"nautilo","title":"Nautilo","version":env!("CARGO_PKG_VERSION")},
        "clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false,
            "elicitation":{"form":{}},"session":{"list":{}}}})
}

pub fn mcp_servers(request: &Value) -> anyhow::Result<Vec<Value>> {
    request["mcpServers"].as_array().into_iter().flatten().map(|s| {
        let name = s["name"].as_str().ok_or_else(||anyhow::anyhow!("MCP server name is missing"))?;
        let pairs = |value: &Value| value.as_object().into_iter().flatten().map(|(n,v)|json!({"name":n,"value":v})).collect::<Vec<_>>();
        Ok(match s["transport"].as_str().unwrap_or("stdio") {
            "http" | "sse" => json!({"type":s["transport"],"name":name,"url":s["url"],"headers":pairs(&s["headers"])}),
            "stdio" => json!({"name":name,"command":s["command"],"args":s.get("args").cloned().unwrap_or(json!([])),"env":pairs(&s["env"])}),
            other => anyhow::bail!("Unsupported Antigravity MCP transport: {other}"),
        })
    }).collect()
}

pub fn choices(option: &Value) -> Vec<Value> {
    option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            entry["options"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![entry.clone()])
        })
        .collect()
}

pub fn option<'a>(session: &'a Value, category: &str) -> Option<&'a Value> {
    session["configOptions"].as_array()?.iter().find(|o| {
        o["category"] == category
            || o["id"] == category
            || (category == "thought_level"
                && ["thinking", "effort", "reasoning"]
                    .iter()
                    .any(|hint| o["id"].as_str().unwrap_or("").to_lowercase().contains(hint)))
    })
}

fn grade(s:&str)->Option<String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "low"|"medium"|"high"|"xhigh"|"minimal"|"max"=>Some(s.trim().to_ascii_lowercase()),
        "extra"|"extra high"=>Some("xhigh".into()), _=>None,
    }
}
// agy can expose both newer family IDs and older family+effort variants.
// Return only combinations actually advertised by this native account. Never synthesize IDs.
fn family_variants(session:&Value,family:&str)->Option<Vec<(String,String)>> {
    let modern=option(session,"model").map(choices).unwrap_or_default();
    let name=modern.iter().find(|o|o["value"]==family).and_then(|o|o["name"].as_str());
    let legacy=session.pointer("/models/availableModels")?.as_array()?;
    let mut options=Vec::new();let mut known=false;
    for m in legacy {
        let (Some(id),Some(label))=(m["modelId"].as_str(),m["name"].as_str())else{continue};
        if id==family || name.is_some_and(|n|label==n) {known=true;}
        let Some((display,g))=label.strip_suffix(')').and_then(|v|v.rsplit_once(" (")) else{continue};
        let Some(g)=grade(g)else{continue};
        if name.is_some_and(|n|n==display) || id.rsplit_once('-').is_some_and(|(prefix,suffix)|prefix==family && grade(suffix).as_ref()==Some(&g)){
            known=true;if !options.iter().any(|(v,_)|v==&g){options.push((g,id.to_owned()));}
        }
    }
    known.then_some(options)
}
pub async fn apply(rpc: &Client, session: &mut Value, request: &Value) -> anyhow::Result<()> {
    apply_live(rpc,session,request,None).await
}
pub async fn apply_live(rpc:&Client,session:&mut Value,request:&Value,mut updates:Option<&mut tokio::sync::watch::Receiver<Option<(String,Value)>>>)->anyhow::Result<()> {
    let id = session["sessionId"].as_str().unwrap_or("").to_owned();
    for (key, category) in [("model", "model"), ("reasoningEffort", "thought_level")] {
        let Some(selected) = request[key].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        // The same advertised surface must be used for selection as for listing. A
        // draft modern option with no values does not overshadow valid legacy choices.
        let selected_family=request["model"].as_str().filter(|v|!v.is_empty()).or_else(||option(session,"model").and_then(|v|v["currentValue"].as_str())).unwrap_or("").to_string();
        let variants=family_variants(session,&selected_family);
        let selected_grade=grade(selected);
        let variant=selected_grade.as_ref().and_then(|g|variants.as_ref()?.iter().find(|(v,_)|v==g).map(|(_,id)|id.clone()));
        let unsupported=||{
            let prefix=if request.pointer("/instance/providerOptions/nautiloEffortMode").and_then(Value::as_str)==Some("explicit") {"你选的推理档位"}else{"会话保存的推理档位"};
            anyhow::anyhow!("{prefix} {selected} 在此模型的原生 ACP 目录中不可用。请在模型菜单的「推理强度」里选「原生默认」或已公布的档位；消息尚未发送。")
        };
        if key=="reasoningEffort" && variants.is_some() && selected_grade.is_some() && variant.is_none(){return Err(unsupported());}
        let opt = option(session, category).filter(|opt| key != "model" || choices(opt).iter().any(|v|
            v["value"].as_str().is_some_and(|s| !s.trim().is_empty()))).cloned();
        let native_has=opt.as_ref().is_some_and(|o|choices(o).iter().any(|v|v["value"]==selected || v["name"].as_str().is_some_and(|s|s.eq_ignore_ascii_case(selected)) ||
            selected=="xhigh" && (v["value"]=="extra" || v["name"]=="Extra")));
        if key=="reasoningEffort" && !native_has {
            if let Some(id_to_set)=variant {
                rpc.request("session/set_model",json!({"sessionId":id,"modelId":id_to_set})).await?;
                session["models"]["currentModelId"]=json!(id_to_set);
                continue;
            }
            return Err(unsupported());
        }
        if let Some(opt) = opt {
            let values = choices(&opt);
            // Native effort IDs are model-dependent. Use the advertised ID or exact label only.
            let chosen = values
                .iter()
                .find(|v| {
                    v["value"] == selected
                        || v["name"]
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(selected))
                })
                .or_else(|| {
                    if selected == "xhigh" {
                        values
                            .iter()
                            .find(|v| v["value"] == "extra" || v["name"] == "Extra")
                    } else {
                        None
                    }
                })
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "Antigravity does not offer {key}={selected} for this account/model"
                    )
                })?;
            let value = chosen["value"].clone();
            if opt["currentValue"] != value {
                let update = rpc
                    .request(
                        "session/set_config_option",
                        json!({"sessionId":id,"configId":opt["id"],"value":value}),
                    )
                    .await?;
                if update["configOptions"].is_array() {
                    session["configOptions"] = update["configOptions"].clone();
                }else if key=="model" {
                    // Previous family's effort selector is no longer authoritative.
                    if let Some(v)=session["configOptions"].as_array_mut(){v.retain(|x|x["category"]!="thought_level"&&x["id"]!="thought_level");}
                }
                if key=="model"{
                    if let Some(feed)=updates.as_mut(){
                        if update["configOptions"].is_array() {
                            let _=feed.borrow_and_update();
                        } else {
                            let changed=feed.has_changed().unwrap_or(false) || matches!(tokio::time::timeout(std::time::Duration::from_millis(475),feed.changed()).await,Ok(Ok(())));
                            if changed { if let Some((owner,opts))=feed.borrow_and_update().as_ref(){ if owner==&id {session["configOptions"]=opts.clone();} } }
                        }
                    }
                }
            }
        } else if key=="model" && !selected_family.is_empty() && family_variants(session,&selected_family).is_some_and(|v|!v.is_empty()) && request["reasoningEffort"].as_str().and_then(grade).is_some() {
            // Legacy resume may expose only variants. The next loop selects the actual pair.
        } else if key=="model" && family_variants(session,selected).is_some_and(|opts| opts.iter().any(|(_,native_id)|session.pointer("/models/currentModelId").and_then(Value::as_str)==Some(native_id.as_str()))) {
            // Already the correct native family. No effort override was requested.
        } else if key == "model"
            && session
                .pointer("/models/currentModelId")
                .and_then(Value::as_str)
                == Some(selected)
        {
        } else if key == "model"
            && session
                .pointer("/models/availableModels")
                .and_then(Value::as_array)
                .is_some_and(|m| m.iter().any(|m| m["modelId"] == selected))
        {
            rpc.request(
                "session/set_model",
                json!({"sessionId":id,"modelId":selected}),
            )
            .await?;
        } else {
            anyhow::bail!("Antigravity did not advertise a way to apply {key}={selected}");
        }
    }
    let mode = request["permissionMode"]
        .as_str()
        .filter(|m| matches!(*m, "accept-edits" | "plan" | "auto"));
    if let Some(mode) = mode {
        let offered = session
            .pointer("/modes/availableModes")
            .and_then(Value::as_array)
            .is_some_and(|m| m.iter().any(|m| m["id"] == mode));
        anyhow::ensure!(offered, "Antigravity does not offer mode {mode}");
        if session
            .pointer("/modes/currentModeId")
            .and_then(Value::as_str)
            != Some(mode)
        {
            rpc.request("session/set_mode", json!({"sessionId":id,"modeId":mode}))
                .await?;
            session["modes"]["currentModeId"] = json!(mode);
        }
    }
    Ok(())
}

pub fn catalog(session: &Value) -> Value {
    let effort = option(session, "thought_level");
    let efforts: Vec<Value> = effort
        .map(choices)
        .unwrap_or_default()
        .iter()
        .filter_map(|o| o.get("value").cloned())
        .collect();
    let selected = effort.and_then(|o| o.get("currentValue")).cloned();
    let options = option(session, "model").map(choices)
        .filter(|items| items.iter().any(|v| v["value"].as_str().is_some_and(|s| !s.trim().is_empty())))
        .unwrap_or_else(|| {
        session
            .pointer("/models/availableModels")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    });
    let models:Vec<Value>=options.iter().filter_map(|o|{
        let id=o.get("value").or_else(||o.get("modelId"))?.as_str()?.trim();
        if id.is_empty() { return None; }
        let mut model=json!({"id":id,"displayName":o.get("name").or_else(||o.get("displayName")).and_then(Value::as_str).unwrap_or(id),"reasoningEfforts":efforts,"isDefault":option(session,"model").is_some_and(|opt|opt["currentValue"]==id)||session.pointer("/models/currentModelId").and_then(Value::as_str)==Some(id),"capabilities":[],"serviceTiers":[]});
        if let Some(native)=family_variants(session,id) {
            let mut grades:Vec<_>=native.into_iter().map(|(g,_)|g).collect();
            let ranks=["minimal","low","medium","high","xhigh","max"];grades.sort_by_key(|g|ranks.iter().position(|r|r==g).unwrap_or(10));model["reasoningEfforts"]=json!(grades);
        } else if model["isDefault"]!=true {model["reasoningEfforts"]=json!([]);}
        if model["isDefault"]==true {if let Some(value)=&selected {if model["reasoningEfforts"].as_array().is_some_and(|v|v.contains(value)){model["defaultReasoningEffort"]=value.clone();}}}
        Some(model)
    }).collect();
    let default = models.iter().find(|m| m["isDefault"] == true).and_then(|m|m["id"].as_str()).map(str::to_owned);
    let mut result=json!({"providerId":"antigravity","models":models,"source":"provider_cli","fetchedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true)});
    if let Some(id)=default {result["defaultModel"]=json!(id);}
    if models.is_empty() {
        result["source"]=json!("unavailable");
        result["warning"]=json!("Antigravity ACP did not advertise any selectable models for this session.");
    }
    result
}
