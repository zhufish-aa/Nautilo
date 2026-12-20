// End-to-end desktop socket smoke using a private workspace and a synthetic, offline ACP peer.
// Usage: node scripts/test-antigravity-native-steering.mjs <staged core.exe> <staged plugin manifests> <fixture/nautilo-offline-acp-fixture.exe>
import {spawn} from 'node:child_process';
import {mkdtempSync,mkdirSync,copyFileSync,readFileSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import net from 'node:net';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import assert from 'node:assert/strict';
const [core,plugins,fake]=process.argv.slice(2).map(x=>path.resolve(x));
assert(core && plugins && fake && path.basename(fake)==='nautilo-offline-acp-fixture.exe');
assert(existsSync(fake)); // named test-only mock, never the native Google executable
const work=mkdtempSync(path.join(tmpdir(),'nautilo-steering-e2e-')),project=path.join(work,'fixture-project');
const pipe='\\\\.\\pipe\\nautilo-steering-test-'+process.pid;
const app=path.join(work,'private-appdata');mkdirSync(app,{recursive:true});mkdirSync(project);
const nativeBin=path.dirname(fake), nodeBin=path.dirname(process.execPath), win=process.env.SystemRoot||'C:\\Windows';
const env={PATH:[nativeBin,nodeBin,path.join(win,'System32'),win].join(path.delimiter),PATHEXT:'.COM;.EXE;.BAT;.CMD',SystemRoot:win,WINDIR:win,ComSpec:path.join(win,'System32','cmd.exe'),
  TEMP:tmpdir(), TMP:tmpdir(),USERPROFILE:work,HOME:work,APPDATA:app,LOCALAPPDATA:app,
  AGENTHUB_DATA_DIR:work,AGENTHUB_SOCKET:pipe,AGENTHUB_DEV_PLUGIN_DIR:plugins,AGENTHUB_NODE_PATH:process.execPath};
const pdir=path.join(work,'plugins','antigravity');mkdirSync(pdir,{recursive:true});
copyFileSync(path.join(plugins,'antigravity','agenthub-plugin.json'),path.join(pdir,'agenthub-plugin.json'));
const child=spawn(core,['--serve'],{cwd:project,env,stdio:['ignore','pipe','pipe'],windowsHide:true});
child.stderr.on('data',()=>{}); const sleep=ms=>new Promise(r=>setTimeout(r,ms)); let sock;
const timeout=setTimeout(()=>{console.error('stage-only smoke deadline');sock?.destroy();child.kill();process.exitCode=1;},50000);
try {
  await once(createInterface({input:child.stdout}),'line');
  sock=net.connect(pipe);await once(sock,'connect');
  const lines=createInterface({input:sock})[Symbol.asyncIterator]();
  const send=x=>sock.write(JSON.stringify(x)+'\n');send({token:readFileSync(path.join(work,'core.token'),'utf8').trim()});await lines.next();
  let seq=0;
  const call=async(method,input={})=>{send({request:{requestId:String(++seq),method,input}});const next=await lines.next();assert(!next.done,method+' transport closed');const v=JSON.parse(next.value);
    assert.equal(v.ok,true,method+': '+String(v.error?.details?.reason||v.error?.message||''));return v.data};
  const now=new Date().toISOString(),id='harness-antigravity';
  await call('agent.upsert',{id,providerId:'antigravity',displayName:'Offline fixture',executable:fake,baseArgs:[],capabilities:[],enabled:true,status:'available',createdAt:now,updatedAt:now,providerOptions:{configurationKind:'harness',nativeLogin:true}});
  const p=await call('project.add',{rootPath:project,name:'Test'});
  const session=await call('session.create',{projectId:p.id,memberId:id,agentInstanceId:id,title:'Offline native steering fixture'});
  const sessionId=session.id;
  const snapshot=()=>call('session.timeline.open',{sessionId});
  const until=async(desc,pred)=>{let last;for(let i=0;i<150;i++){last=await snapshot();if(pred(last))return last;const failure=last.blocks.findLast(b=>b.content?.type==="run.failed");if(failure)throw Error(desc+': '+JSON.stringify(failure.content.payload));await sleep(60);}
    console.log('last block kinds:',last?.blocks?.map(b=>[b.kind,b.content?.type,b.status]).slice(-10));throw Error('timed out: '+desc)};
  const run=(await call('session.send',{sessionId,messageId:'u0',text:'[nautilo-fixture:wait]'})).runId;
  await until('first prompt is running',s=>s.blocks.some(b=>b.kind==='thinking'));
  const steer=(messageId,code)=>call('session.followUp',{sessionId,afterRunId:run,messageId,mode:'steer',text:'[nautilo-fixture:'+code+']'});
  const first=await steer('u1','steer-1'); assert.equal(first.delivery,'pending'); assert.equal(first.accepted,false);
  const second=await steer('u2','steer-2');assert.equal(second.delivery,'pending');
  const rows=s=>s.blocks.filter(b=>b.kind==='user_append');
  await until('two independent reverse receipts',s=>rows(s).length===2 && rows(s).every(b=>b.result?.delivery==='accepted'));
  const dupe=await steer('u2','steer-2');assert.equal(dupe.delivery,'accepted');
  const old=await steer('u3','steer-late');assert.equal(old.delivery,'pending');
  const closed=await until('primary ended before third native receipt',s=>rows(s).some(b=>b.content?.id==='u3'&&b.result?.delivery==='unconfirmed'));
  assert.deepEqual(rows(closed).map(b=>[b.content.id,b.runId]),[['u1',run],['u2',run],['u3',run]]);
  const blocked=await steer('u4','steer-ok');assert.equal(blocked.mode,'steer');
  await until('expired original turn is not resent',s=>rows(s).some(b=>b.content?.id==='u4'&&b.result?.delivery==='not_sent'));
  const run2=(await call('session.send',{sessionId,messageId:'u5',text:'[nautilo-fixture:wait]'})).runId;
  await until('second primary started',s=>s.blocks.some(b=>b.runId===run2&&b.kind==='thinking'));
  await call('session.followUp',{sessionId,afterRunId:run2,messageId:'u6',text:'[nautilo-fixture:steer-no-ack]',mode:'steer'});
  await call('session.followUp',{sessionId,afterRunId:run2,messageId:'u7',text:'[nautilo-fixture:wait]',mode:'queue'});
  await call('run.cancel',{runId:run2});
  await until('manual stop with outstanding native input',s=>rows(s).some(b=>b.content?.id==='u6'&&b.result?.delivery==='unconfirmed'));
  const runs=await call('run.list',{sessionId});assert.equal(runs.length,2,'stop / uncertainty must not start another run');
  const page=await until('stopped queued message remains visible without starting a run',s=>s.blocks.some(b=>b.kind==='user_prompt'&&b.content?.id==='u7'&&b.content?.nativeQueue==='stopped'));
  let queued=[];for(let i=0;i<20;i++){queued=(await call('session.followUp.list',{sessionId})).items;if(!queued.length)break;await sleep(50);}assert.equal(queued.length,0);
  assert.equal((await call('run.list',{sessionId})).length,2);
  assert.deepEqual(rows(page).map(b=>b.content.id),['u1','u2','u3','u4','u6']);
  if(process.argv.includes('--effort')){
    for(const [model,intent,expected] of [['fixture-neon','explicit','check-high'],['fixture-carbon','native','check-default'],['fixture-carbon','explicit',undefined],['fixture-carbon',undefined,undefined]]){
      const fsess=await call('session.create',{projectId:p.id,memberId:id,agentInstanceId:id,title:'Offline native settings fixture',model,reasoningEffort:'high',...(intent?{antigravityEffortMode:intent}:{})});
      const result=await call('session.send',{sessionId:fsess.id,text:'[nautilo-fixture:'+(expected||'must-not-send')+']'});
      let outcome;for(let n=0;n<130;n++){const view=await call('session.timeline.open',{sessionId:fsess.id});outcome=JSON.stringify(view.blocks);const list=await call('run.list',{sessionId:fsess.id});if(list.some(r=>['completed','failed','cancelled'].includes(r.status))){break;}await sleep(55);}
      const list=await call('run.list',{sessionId:fsess.id});const runRecord=list.find(r=>r.id===result.runId);assert.ok(runRecord,JSON.stringify(list)); 
      if(expected){assert.equal(runRecord.status,'completed',outcome);assert.ok(outcome.includes(expected));}
      else{assert.equal(runRecord.status,'failed');assert.ok(outcome.includes(intent?'你选的推理档位':'会话保存的推理档位'),outcome);}
    }
    console.log('PASS: session.create/send + ACP native family-specific High, explicit clear survives stale stored High, unsupported old and explicit choices have distinct errors before prompt.');
  }
  console.log('PASS: real session.create/send/followUp/timeline/cancel endpoints, ordered double steering, reverse receipts, deduplicated retry, late reply unknown, closed target no send, cancel with pending input and queue, no extra run.');
} finally {clearTimeout(timeout);sock?.destroy();child.kill();}
