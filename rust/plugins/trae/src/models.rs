use super::native_api;
use agenthub_plugin_sdk::jsonrpc::JsonRpcClient;
use serde_json::{json, Value};
use std::collections::HashSet;

pub async fn read(instance: &Value, context: &Value) -> anyhow::Result<Value> {
    let mut args=super::base_args(instance);
    anyhow::ensure!(!args.iter().any(|a|matches!(a.as_str(),"-w"|"--worktree")||a.starts_with("--worktree=")||a.starts_with("-w=")),"模型目录探测不接受工作树参数。");
    let binary=super::selected_trae_binary(instance).await.ok_or_else(||anyhow::anyhow!("未找到该实例所选的 TRAE CLI；没有自动换用其他程序或账号。"))?;
    if binary.mode!="acp"{anyhow::bail!("当前选定的 TRAE CLI 仅支持 run，不提供原生模型目录。可继续用当前 CLI；如要查看目录，请在实例设置中明确选择支持 ACP 模型目录或 app-server 的版本。");}
    if !native_api::advertises(&binary,"app-server"){
        if native_api::advertises(&binary,"acp"){
            let mut help_args=args.clone();help_args.extend(["acp".into(),"--help".into()]);
            let (help,status)=super::capture(&binary.executable,&help_args).await;
            anyhow::ensure!(status==Some(0)&&help.lines().any(|l|l.split_whitespace().next()==Some("serve")),"当前 TRAE CLI 未公布已验证的 acp serve 模型目录入口。");
            args.extend(["acp".into(),"serve".into()]);
            return acp_read(&binary.executable,args,context).await;
        }
        anyhow::bail!("当前选定的 TRAE CLI 未公布已验证的模型目录入口；没有自动切换程序或账号。");
    }
    let rpc=native_api::open_selected(args,&binary,context).await?.ok_or_else(||anyhow::anyhow!("此 TRAE CLI 不支持 app-server 模型目录。"))?;
    let response = read_pages(&rpc).await;
    native_api::close(rpc).await;
    let entries = response.map_err(|error| {
        if native_api::needs_login(&error) {
            anyhow::anyhow!("请先登录 TRAE 企业版 CLI，再读取可用模型")
        } else {
            anyhow::anyhow!("TRAE 企业版 CLI 未能返回模型列表")
        }
    })?;
    Ok(catalog(&entries))
}

// The standard ACP server and app-server are different protocols; no model/list on ACP.
// Use only the selected executable's advertised command, in an empty metadata workspace.
async fn acp_read(executable:&str,args:Vec<String>,context:&Value)->anyhow::Result<Value>{
    use agenthub_plugin_sdk::{process::{self,ProcessRequest},jsonrpc::JsonRpcEvent};
    use std::time::{Duration,SystemTime,UNIX_EPOCH};
    use std::sync::atomic::{AtomicU64,Ordering};
    static COUNTER:AtomicU64=AtomicU64::new(0);
    struct Probe(std::path::PathBuf);
    impl Drop for Probe{fn drop(&mut self){let _=std::fs::remove_dir(&self.0);}}
    let dir=std::env::temp_dir().join(format!("nautilo-trae-catalog-{}-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos(),COUNTER.fetch_add(1,Ordering::Relaxed)));
    std::fs::create_dir(&dir).map_err(|_|anyhow::anyhow!("无法创建模型探测目录"))?;let _guard=Probe(dir.clone());
    let cwd=dir.to_string_lossy().into_owned();let env=context["env"].as_object().map(|v|v.iter().filter_map(|(k,v)|Some((k.clone(),v.as_str()?.into()))).collect());
    let started=process::start(&ProcessRequest{command:executable.into(),args,cwd:Some(cwd.clone()),inherit_env:env.is_none(),env,timeout_ms:Some(13_000),idle_timeout_ms:Some(11_000),max_output_bytes:Some(1024*1024),..Default::default()})
        .map_err(|_|anyhow::anyhow!("无法启动此 TRAE CLI 的原生目录探测。"))?;
    let rpc=JsonRpcClient::new(started.handle,started.events);
    let result=tokio::time::timeout(Duration::from_secs(10),async{
        let init=rpc.request("initialize",json!({"protocolVersion":1,"clientInfo":{"name":"nautilo","version":env!("CARGO_PKG_VERSION")},"clientCapabilities":{}})).await.map_err(|_|anyhow::anyhow!("TRAE ACP 模型目录握手失败。"))?;
        anyhow::ensure!(init["protocolVersion"]==1,"该 TRAE ACP 协议版本不兼容。");
        let mut session=rpc.request("session/new",json!({"cwd":cwd,"mcpServers":[]})).await.map_err(|_|anyhow::anyhow!("TRAE 未能创建目录探测会话；请核对所选 CLI 的登录状态。"))?;
        let id=session["sessionId"].as_str().ok_or_else(||anyhow::anyhow!("TRAE 未返回目录探测会话 ID。"))?.to_owned();
        let mut data=acp_catalog(&session);
        if data["models"].as_array().is_none_or(|v|v.is_empty()){
            let _=tokio::time::timeout(Duration::from_millis(750),async{
                while let Some(event)=rpc.next_event().await{
                    match event{
                        JsonRpcEvent::Notification{method,params} if method=="session/update" && params["sessionId"]==id && params["update"]["sessionUpdate"]=="config_option_update"=>{
                            session["configOptions"]=params["update"]["configOptions"].clone();data=acp_catalog(&session);if data["models"].as_array().is_some_and(|v|!v.is_empty()){break;}
                        }
                        JsonRpcEvent::Request{id,..}=>rpc.respond_error(&id,-32601,"Unavailable during capability discovery"),
                        _=>{}
                    }
                }
            }).await;
        }
        let _=tokio::time::timeout(Duration::from_millis(350),rpc.request("session/close",json!({"sessionId":id}))).await;
        Ok::<Value,anyhow::Error>(data)
    }).await;
    native_api::close(rpc).await;
    result.map_err(|_|anyhow::anyhow!("TRAE ACP 模型目录探测超时；未切换程序或账号。"))?
}
fn acp_catalog(session:&Value)->Value{
    fn choices(o:&Value)->Vec<Value>{o["options"].as_array().into_iter().flatten().flat_map(|v|v["options"].as_array().cloned().unwrap_or_else(||vec![v.clone()])).collect()}
    let opt=session["configOptions"].as_array().and_then(|v|super::acp_config_option(v,"model"));
    let current=opt.and_then(|v|v["currentValue"].as_str()).or_else(||session.pointer("/models/currentModelId")?.as_str()).unwrap_or("");
    let mut entries=Vec::new();
    for o in opt.map(choices).unwrap_or_default(){if let Some(id)=o["value"].as_str().filter(|s|!s.trim().is_empty()){entries.push(json!({"id":id,"displayName":o["name"].as_str().unwrap_or(id),"isDefault":current==id}));}}
    if entries.is_empty(){for m in session.pointer("/models/availableModels").and_then(Value::as_array).into_iter().flatten(){if let Some(id)=m["modelId"].as_str(){entries.push(json!({"id":id,"displayName":m["name"].as_str().unwrap_or(id),"isDefault":current==id}));}}}
    let mut result=catalog(&entries);
    if result["source"]=="unavailable"{result["warning"]=json!("此 TRAE CLI 已成功连接 ACP，但当前配置没有公布模型。请在原生 CLI 确认登录和模型配置后重试。");}
    result
}
async fn read_pages(rpc: &JsonRpcClient) -> anyhow::Result<Vec<Value>> {
    let mut entries = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = None::<String>;
    loop {
        let page = rpc.request("model/list", json!({"limit": 100, "includeHidden": false, "cursor": cursor})).await?;
        let data = page["data"].as_array().ok_or_else(|| anyhow::anyhow!("Invalid model page"))?;
        entries.extend(data.iter().cloned());
        let Some(next) = page["nextCursor"].as_str().filter(|next| !next.is_empty()) else {
            return Ok(entries);
        };
        anyhow::ensure!(visited.insert(next.to_owned()) && visited.len() < 20, "Invalid model pagination");
        cursor = Some(next.to_owned());
    }
}

fn catalog(entries: &[Value]) -> Value {
    let mut seen = HashSet::new();
    let models: Vec<_> = entries.iter().filter_map(|entry| {
        let id = entry["id"].as_str().filter(|id| !id.trim().is_empty())?;
        if entry["hidden"] == true || !seen.insert(id) { return None; }
        let display_name = entry["displayName"].as_str().filter(|name| !name.is_empty()).unwrap_or(id);
        let mut efforts = Vec::new();
        for effort in entry["supportedReasoningEfforts"].as_array().into_iter().flatten()
            .filter_map(|option| option["reasoningEffort"].as_str()).filter(|effort| !effort.is_empty()) {
            if !efforts.contains(&effort) { efforts.push(effort); }
        }
        let mut model = json!({
            "id": id, "displayName": display_name, "isDefault": entry["isDefault"] == true,
            "capabilities": if efforts.is_empty() { vec![] } else { vec!["reasoning"] },
            "reasoningEfforts": efforts, "serviceTiers": []
        });
        if let Some(effort) = entry["defaultReasoningEffort"].as_str().filter(|effort| efforts.contains(effort)) {
            model["defaultReasoningEffort"] = json!(effort);
        }
        if let Some(context) = entry["contextWindow"].as_u64().filter(|size| *size > 0) {
            model["contextWindow"] = json!(context);
        }
        if let Some(modalities) = entry["inputModalities"].as_array() {
            let supported: Vec<_> = modalities.iter().filter_map(Value::as_str)
                .filter(|value| matches!(*value, "text" | "image")).collect();
            if !supported.is_empty() { model["inputModalities"] = json!(supported); }
        }
        Some(model)
    }).collect();
    let default = models.iter().find(|item| item["isDefault"] == true).map(|item| item["id"].clone());
    let mut result = json!({
        "providerId": "trae",
        "models": models,
        "source": if models.is_empty() { "unavailable" } else { "provider_cli" },
        "fetchedAt": chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339(),
    });
    if let Some(default) = default { result["defaultModel"] = default; }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_trae_acp_catalog_accepts_only_native_model_choices_and_reports_absence(){
        let grouped=acp_catalog(&json!({"configOptions":[{"id":"model","currentValue":"actual","options":[{"group":"a","options":[{"value":"actual","name":"Native option"}]}]}]}));
        assert_eq!(grouped["defaultModel"],"actual");assert_eq!(grouped["models"][0]["id"],"actual");
        let legacy=acp_catalog(&json!({"configOptions":[{"category":"model","options":[]}],"models":{"availableModels":[{"modelId":"legacy","name":"Legacy"}]}}));assert_eq!(legacy["models"][0]["id"],"legacy");
        let blank=acp_catalog(&json!({"configOptions":[{"category":"model","options":[]}]}));assert_eq!(blank["source"],"unavailable");assert!(blank["warning"].as_str().unwrap().contains("没有公布模型"));
    }
    #[test]
    fn catalog_keeps_native_model_ids_and_model_specific_efforts() {
        let entries = json!([
            {"id":"enterprise/a","model":"upstream/a","displayName":"Model A","isDefault":true,"contextWindow":256000,
             "supportedReasoningEfforts":[{"reasoningEffort":"medium"},{"reasoningEffort":"high"}],
             "defaultReasoningEffort":"medium","inputModalities":["text","image"]},
            {"id":"enterprise/b","model":"upstream/b","displayName":"Model B","supportedReasoningEfforts":[]},
            {"id":"enterprise/hidden","hidden":true}
        ]);
        let result = catalog(entries.as_array().unwrap());
        let models = result["models"].as_array().unwrap();
        assert_eq!(result["defaultModel"], "enterprise/a");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0]["reasoningEfforts"], json!(["medium", "high"]));
        assert_eq!(models[0]["defaultReasoningEffort"], "medium");
        assert_eq!(models[0]["inputModalities"], json!(["text", "image"]));
        assert_eq!(models[1]["reasoningEfforts"], json!([]));
    }
}
