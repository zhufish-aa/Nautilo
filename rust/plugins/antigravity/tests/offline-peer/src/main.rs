//! Credential-free process for Nautilo's desktop integration smoke. No runtime launch,
//! disk access, networking, or user data. Deliberately not named like an installed CLI.
use serde_json::{json,Value};
use std::io::{BufRead,Write};
fn out(v:Value){let mut o=std::io::stdout().lock();writeln!(o,"{v}").unwrap();o.flush().unwrap();}
fn reply(id:&Value,result:Value){out(json!({"jsonrpc":"2.0","id":id,"result":result}));}
fn main(){
    let args=std::env::args().skip(1).collect::<Vec<_>>();
    assert!(args.first().is_some_and(|v|v=="acp"));
    let cfg=|current:&str| json!([{"id":"model","name":"Model","category":"model","type":"select","currentValue":current,"options":[{"name":"Fixture","value":"fixture"},{"name":"Neon","value":"fixture-neon"},{"name":"Carbon","value":"fixture-carbon"}]}]);
    let mut grade:Option<String>=None;
    let session="offline-steering-fixture";let mut turn:Option<Value>=None;let mut first:Option<Value>=None;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let v:Value=serde_json::from_str(&line).unwrap();let id=&v["id"];let m=v["method"].as_str().unwrap_or("");
        match m {
            "initialize"=>reply(id,json!({"protocolVersion":1,"agentInfo":{"name":"nautilo-offline-acp-fixture","version":"1.0.0"},"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}},"authMethods":[]})),
            "session/new"|"session/load"|"session/resume"=>reply(id,json!({"sessionId":session,"configOptions":cfg("fixture"),"models":{"currentModelId":"native-default","availableModels":[{"modelId":"native-default","name":"Fixture"},{"modelId":"explicit-neon-high-id","name":"Neon (High)"},{"modelId":"explicit-carbon-low-id","name":"Carbon (Low)"}]}})),
            "session/set_config_option"=>{assert_eq!(v["params"]["configId"],"model");grade=None;reply(id,json!({"configOptions":cfg(v["params"]["value"].as_str().unwrap())}));},
            "session/set_model"=>{assert_eq!(v["params"]["modelId"],"explicit-neon-high-id");grade=Some("high".into());reply(id,json!({}));},
            "session/prompt"=>{
                let text=v["params"]["prompt"].as_array().unwrap().iter().filter_map(|x|x["text"].as_str()).collect::<Vec<_>>().join("\n");
                let start=text.rfind("[nautilo-fixture:").expect("only synthetic inputs allowed")+"[nautilo-fixture:".len();
                let tag=text[start..].split(']').next().unwrap();
                match tag {
                    "check-high"|"check-default"=>{if tag=="check-high"{assert_eq!(grade.as_deref(),Some("high"));}else{assert!(grade.is_none());}
                        out(json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":tag}}}}));reply(id,json!({"stopReason":"end_turn"}));}
                    "wait"=>{assert!(turn.is_none(),"unexpected new primary");turn=Some(id.clone());out(json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Synthetic fixture running"}}}}));}
                    "steer-1"=>{assert!(turn.is_some()&&first.is_none());first=Some(id.clone());}
                    "steer-2"=>{let one=first.take().expect("first follow-up must precede second");reply(id,json!({"stopReason":"end_turn"}));reply(&one,json!({"stopReason":"end_turn"}));}
                    "steer-late"=>{reply(&turn.take().unwrap(),json!({"stopReason":"end_turn"}));reply(id,json!({"stopReason":"end_turn"}));}
                    "steer-no-ack"=>assert!(turn.is_some()),
                    _=>panic!("unexpected input (likely blind resend or wrong fixture)"),
                }
            }
            "session/cancel"=>{if let Some(primary)=turn.take(){reply(&primary,json!({"stopReason":"cancelled"}));}}
            "session/close"=>reply(id,json!({})),
            _ if !id.is_null()=>out(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unsupported synthetic call"}})),
            _=>{}
        }
    }
}
