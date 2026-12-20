// Offline ACP peer. No credentials, network inference, or user files.
import {createInterface} from 'node:readline';
import assert from 'node:assert/strict';
if(process.argv[2]==='usage') {
  assert.deepEqual(process.argv.slice(2),['usage','--json']);
  assert.equal(process.env.GEMINI_API_KEY, undefined);
  const {readFileSync} = await import('node:fs');
  process.stdout.write(readFileSync(new URL('./fixtures/usage.json',import.meta.url)));
  process.exit(0);
}
assert.equal(process.argv[2], 'acp');
let steerOne;
let sessionId='native-fixture', turns=0, waiting, runtimeUrl;
const pending=new Map(); let nextId=100;
const options=[{id:'model',category:'model',name:'Model',type:'select',currentValue:'gemini-fixture',options:[{value:'gemini-fixture',name:'Gemini fixture'}]},
 {id:'thought',category:'thought_level',name:'Thinking',type:'select',currentValue:'low',options:[{value:'low',name:'Low'},{value:'extra',name:'Extra'}]}];
const families=[{value:'family-neon',name:'Neon'},{value:'family-carbon',name:'Carbon'},{value:'orchestrator',name:'Orchestrator'}];
const nativeVariants=[{modelId:'opaque-native-high',name:'Neon (High)'},{modelId:'family-carbon-low',name:'Carbon (Low)'},{modelId:'orchestrator',name:'Orchestrator'}];
const makeFamilies=(currentValue='family-neon')=>[{...options[0],currentValue,options:families}];
const gate=process.env.FIXTURE_CATALOG;
const send=v=>process.stdout.write(JSON.stringify({jsonrpc:'2.0',...v})+'\n');
const result=(id,result)=>send({id,result});
const update=update=>send({method:'session/update',params:{sessionId,update}});
const call=(method,params)=>new Promise(resolve=>{const id=++nextId;pending.set(id,resolve);send({id,method,params});});
createInterface({input:process.stdin}).on('line',async line=>{
 const v=JSON.parse(line);
 if(!v.method){pending.get(v.id)?.(v.result);pending.delete(v.id);return;}
 if(v.method==='initialize' && process.env.FIXTURE_CATALOG==='stall-init')return;
 if(v.method==='initialize'){result(v.id,{protocolVersion:1,agentCapabilities:{loadSession:true,sessionCapabilities:{resume:{}}},authMethods:[{id:'oauth-personal'}]});return;}
 if(['session/new','session/resume','session/load'].includes(v.method)){
  if(process.env.FIXTURE_PID_FILE){const fs=await import('node:fs');fs.writeFileSync(process.env.FIXTURE_PID_FILE,String(process.pid));}
  if(process.env.FIXTURE_EXPECT_CWD){
    const p=await import('node:path'),fs=await import('node:fs');
    assert.equal(p.resolve(process.cwd()),p.resolve(v.params.cwd));
    if(process.env.FIXTURE_EXPECT_CWD==='catalog') {
      assert.match(p.basename(v.params.cwd),/^nautilo-acp-catalog-/);assert.equal(fs.readdirSync(v.params.cwd).length,0);
      assert.equal(process.env.GEMINI_API_KEY,undefined);
    } else assert.equal(p.resolve(v.params.cwd),p.resolve(process.env.FIXTURE_EXPECT_CWD));
  }
  if(gate==='effort-pairs'){
    result(v.id,{sessionId,configOptions:makeFamilies(),models:{currentModelId:'opaque-native-high',availableModels:nativeVariants}});return;
  }
  if(gate==='effort-update'){
    result(v.id,{sessionId,configOptions:makeFamilies('family-carbon')});return;
  }
  if(process.env.FIXTURE_CATALOG==='stall-new')return;
  if(process.env.FIXTURE_CATALOG==='exit-new')return process.exit(2);
  if(process.env.FIXTURE_CATALOG==='none'){result(v.id,{sessionId,configOptions:[]});return;}
  if(process.env.FIXTURE_CATALOG==='delayed'){
    result(v.id,{sessionId,configOptions:[]});setTimeout(()=>update({sessionUpdate:'config_option_update',configOptions:options}),80);return;
  }
  if(process.env.FIXTURE_CATALOG==='legacy'){
    result(v.id,{sessionId,configOptions:[{...options[0],options:[]}],models:{currentModelId:'legacy',availableModels:[{modelId:'legacy',name:'Legacy choice'},{modelId:'legacy-other',name:'Other legacy choice'}]}});return;
  }
  if(process.env.FIXTURE_CATALOG==='grouped'){
    result(v.id,{sessionId,configOptions:[{...options[0],options:[{group:'g',name:'G',options:options[0].options}]}]});return;
  }
  if(process.env.FIXTURE_AUTH==='required'){send({id:v.id,error:{code:-32000,message:'Authentication required'}});return;}
  if(v.method==='session/resume' && v.params.sessionId==='requires-load'){
   send({id:v.id,error:{code:-32603,message:'Failed to read session requires-load; retry, or load it with session/load'}});return;
  }
  if(v.params.sessionId)sessionId=v.params.sessionId;
  runtimeUrl=v.params.mcpServers?.find(server=>server.name==='nautilo-runtime')?.url;
  if(v.method==='session/load')update({sessionUpdate:'agent_message_chunk',content:{type:'text',text:'HISTORY MUST NOT REPLAY'}});
  result(v.id,{sessionId,configOptions:options});return;
 }
 if(v.method==='session/set_model' && gate==='effort-pairs'){
  assert.equal(v.params.modelId,'opaque-native-high');result(v.id,{});return;
 }
 if(v.method==='session/set_config_option' && gate==='effort-update'){
  if(v.params.configId==='model'){assert.equal(v.params.value,'family-neon');result(v.id,{});setTimeout(()=>update({sessionUpdate:'config_option_update',configOptions:[...makeFamilies(),{id:'native_t',category:'thought_level',currentValue:'low',options:[{value:'effort-3',name:'High'}]}]}),45);}
  else{assert.equal(v.params.configId,'native_t');assert.equal(v.params.value,'effort-3');result(v.id,{});}return;
 }
 if(v.method==='session/set_model' && process.env.FIXTURE_CATALOG==='legacy'){
  assert.equal(v.params.modelId,'legacy-other');result(v.id,{});return;
 }
 if(v.method==='session/set_config_option'){options.find(o=>o.id===v.params.configId).currentValue=v.params.value;result(v.id,{configOptions:options});return;}
 if(v.method==='session/cancel'){if(waiting){result(waiting,{stopReason:'cancelled'});waiting=undefined;}return;}
 if(v.method==='session/close'){result(v.id,{});return;}
 if(v.method==='session/prompt'){
  ++turns;
  const raw=v.params.prompt.map(p=>p.text||'').join('\n');
  const marker=raw.match(/\[nautilo-fixture:(wait|steer-1|steer-2|steer-late|steer-no-ack|steer-ok)\]/);
  const prompt=marker ? (marker[1]==='wait'?'wait':'fixture-'+marker[1]) : raw;
  update({sessionUpdate:'agent_thought_chunk',content:{type:'text',text:'Working'}});
  if(prompt==='wait'){waiting=v.id;return;}
  if(prompt.startsWith('fixture-steer-')){
   assert.ok(waiting,'steering sent without live original prompt');
   if(prompt==='fixture-steer-1'){assert.equal(steerOne,undefined);steerOne=v.id;return;}
   if(prompt==='fixture-steer-2'){assert.ok(steerOne,'expected first follow-up before the second');result(v.id,{stopReason:'end_turn'});result(steerOne,{stopReason:'end_turn'});steerOne=undefined;return;}
   if(prompt==='fixture-steer-late'){result(waiting,{stopReason:'end_turn'});waiting=undefined;result(v.id,{stopReason:'end_turn'});return;}
   if(prompt==='fixture-steer-no-ack')return;
   if(prompt==='fixture-steer-unknown'){result(v.id,{stopReason:'cancelled'});return;}
   assert.equal(prompt,'fixture-steer-ok');result(v.id,{stopReason:'end_turn'});return;
  }
  if(prompt==='upstream-error'){
   update({sessionUpdate:'agent_message_chunk',content:{type:'text',text:'⚠ NOT_FOUND (code 404): Requested entity was not found.'}});
   result(v.id,{stopReason:'end_turn'});return;
  }
  if(prompt==='delegate'){
   const rpc=async (method,params={})=>{
    const response=await fetch(runtimeUrl,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({jsonrpc:'2.0',id:1,method,params})});
    return (await response.json()).result;
   };
   const {tools}=await rpc('tools/list');
   const delegate=tools.find(tool=>tool.name==='agenthub_delegate');
   assert.deepEqual(delegate.inputSchema.properties.memberId.enum,['worker']);
   assert.equal(delegate._meta['antigravity/alwaysLoad'],true);
   assert.equal(tools.find(tool=>tool.name==='agenthub_plan')._meta['antigravity/alwaysLoad'],true);
   assert.equal(tools.find(tool=>tool.name==='agenthub_workflow_status')._meta,undefined);
   const dispatched=await rpc('tools/call',{name:delegate.name,arguments:{memberId:'worker',task:'Inspect the fixture'}});
   assert.equal(dispatched.isError,false);
   assert.equal(dispatched.content[0].text,'fixture');
  }
  if(prompt==='interact'){
   const permit=await call('session/request_permission',{sessionId,toolCall:{toolCallId:'tool-a',title:'Read file'},options:[{optionId:'once',name:'Allow once',kind:'allow_once'},{optionId:'no',name:'Reject',kind:'reject_once'}]});
   update({sessionUpdate:'tool_call',toolCallId:'tool-a',title:'Read file',status:'in_progress',rawInput:{permit:permit.outcome.optionId}});
   const answer=await call('elicitation/create',{mode:'form',sessionId,message:'Pick a destination',requestedSchema:{type:'object',required:['choice'],properties:{choice:{type:'string',oneOf:[{const:'a',title:'Alpha'},{const:'b',title:'Beta'}]}}}});
   update({sessionUpdate:'tool_call_update',toolCallId:'tool-a',status:'completed',rawOutput:answer.content});
  }
  update({sessionUpdate:'usage_update',used:127,size:200000});
  update({sessionUpdate:'agent_message_chunk',content:{type:'text',text:`Turn ${turns}; effort=${options[1].currentValue}`}});
  // Response follows the final chunk in the same pipe read: exposes projection races.
  result(v.id,{stopReason:'end_turn'});
 }
});
