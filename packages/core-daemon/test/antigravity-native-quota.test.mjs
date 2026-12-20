import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { parseAntigravityUsage } from '../dist/application/antigravity-quota.js';
import { assertConnectionCompatible } from '../dist/runtime/runtime-connection.js';

test('native quota fixture matches the Rust adapter and never turns a raw count into a percentage', async()=>{
 const fixture=JSON.parse(await readFile(new URL('../../../rust/plugins/antigravity/tests/fixtures/usage.json',import.meta.url)));
 const {windows,counts}=parseAntigravityUsage(fixture);
 assert.deepEqual(windows.map(w=>w.usedPercent),[35,100,0]);
 assert.equal(windows[0].resetsAt,'2030-01-02T03:04:05.000Z'); assert.equal(counts[0].remainingQuota,'28'); assert.equal(counts[0].usedPercent,undefined);
 assert.throws(()=>parseAntigravityUsage({totalTokens:100}));
 assert.deepEqual(parseAntigravityUsage({status:'SUCCESS',command:{name:'usage',data:{groups:[]}}}),{windows:[],unavailableReason:'no_data'});
});
test('legacy account relay permission cannot enable an Antigravity login on another harness',()=>{
 const login={id:'google',enabled:true,kind:'login',harness:'antigravity',nativeLogin:true,accountGateway:true};
 for(const providerId of ['codex','deepseek','pi','opencode']) assert.throws(()=>assertConnectionCompatible(login,{providerId,baseArgs:[]}));
 assert.doesNotThrow(()=>assertConnectionCompatible(login,{providerId:'antigravity',baseArgs:[]}));
 assert.throws(()=>assertConnectionCompatible({enabled:true,kind:'api',protocol:'chat'},{providerId:'antigravity',baseArgs:[]}));
});
