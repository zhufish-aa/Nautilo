#!/usr/bin/env node
const fs = require('node:fs');
const readline = require('node:readline');

const args = process.argv.slice(2);
const config = process.env.COMMAND_CODE_FIXTURE;
const log = (method, data = {}) => fs.appendFileSync('acp.jsonl', JSON.stringify({method, pid: process.pid, ...data}) + '\n');
const send = value => process.stdout.write(JSON.stringify(value) + '\n');

if (args.includes('--help')) {
  log('help');
  console.log('command-code -p --print --output-format');
  if (config !== 'legacy') console.log('command-code acp  Run as an ACP agent over stdio');
} else if (args.includes('-p')) {
  const parts = [];
  process.stdin.on('data', part => parts.push(part));
  process.stdin.on('end', () => {
    log('headless');
    let id = args.includes('--resume') ? args[args.indexOf('--resume') + 1] : 'fixture-session';
    process.stdout.write(JSON.stringify({type: 'result', subtype: 'success', sessionId: id,
      finalText: 'headless:' + Buffer.concat(parts).toString(), usage: {inputTokens: 10}}));
  });
} else if (args[0] === 'acp') {
  let sessionId = 'fixture-session';
  let model = 'initial';
  let effort = 'default';
  let active;
  const permissions = new Map();
  const options = () => [
    {id: 'model', category: 'model', currentValue: model},
    {id: 'effort', category: 'thought_level', currentValue: effort},
  ];
  const result = (id, result) => send({jsonrpc: '2.0', id, result});
  const update = (sessionUpdate, details) => send({jsonrpc: '2.0', method: 'session/update',
    params: {sessionId, update: {sessionUpdate, ...details}}});
  const chunk = (kind, text) => update(kind, {content: {type: 'text', text}});
  const reply = (id, text) => {
    chunk('agent_message_chunk', 'reply:');
    chunk('agent_message_chunk', text);
    result(id, {stopReason: 'end_turn', _meta: {usage: {inputTokens: 10, outputTokens: 3, cacheReadTokens: 1}}});
  };
  const ask = (id, toolCall, options) => send({jsonrpc: '2.0', id, method: 'session/request_permission',
    params: {sessionId, toolCall, options}});

  readline.createInterface({input: process.stdin}).on('line', line => {
    const {id, method, params, result: response} = JSON.parse(line);
    if (method) log(method, {params});
    switch (method) {
      case 'initialize':
        result(id, {protocolVersion: config === 'old-protocol' ? 2 : 1,
          agentCapabilities: {loadSession: true, mcpCapabilities: {http: true},
            sessionCapabilities: config === 'load-only' ? {list: {}, close: {}} : {list: {}, resume: {}, close: {}}}});
        break;
      case 'session/list':
        result(id, {sessions: params.cwd ? [] : ['fixture-session', 'saved'].map(sessionId => ({sessionId,cwd:process.cwd()}))});
        break;
      case 'session/new':
      case 'session/resume':
      case 'session/load':
        sessionId = params.sessionId || sessionId;
        if (method === 'session/load') chunk('agent_message_chunk', 'HISTORY MUST NOT REPLAY');
        update('available_commands_update', {availableCommands: [{name: 'compact', description: 'Compact'}]});
        result(id, {sessionId, configOptions: options(), modes: {currentModeId: 'default'}});
        break;
      case 'session/set_mode':
        result(id, {});
        break;
      case 'session/set_config_option':
        if (params.configId === 'model') model = params.value;
        else effort = params.value;
        result(id, {configOptions: options()});
        break;
      case 'session/prompt': {
        const text = params.prompt[0].text;
        if (text === 'disconnect') process.exit(2);
        if (text === 'overflow') {
          process.stdout.write('x'.repeat(32768));
          break;
        }
        if (text === 'wait' || text === 'stall') {
          active = {id, text};
          chunk('agent_thought_chunk', 'Waiting');
        } else if (text === 'interact') {
          active = {id};
          ask(100, {title: 'Edit file', kind: 'edit', rawInput: {path: 'fixture.txt'}},
            [{optionId: 'allow_once', name: 'Allow once', kind: 'allow_once'},
              {optionId: 'reject_once', name: 'Reject once', kind: 'reject_once'}]);
          ask(101, {title: 'Choose a colour', kind: 'other', rawInput: {question: 'Which colour?', options: ['Blue', 'Green']}},
            [{optionId: 'option_0', name: 'Blue', kind: 'allow_once'},
              {optionId: 'option_1', name: 'Green: Use the default', kind: 'allow_once'}]);
        } else {
          reply(id, text);
          if (text === 'background') update('tool_call', {toolCallId: 'background-1', title: 'Background tool', status: 'completed'});
        }
        break;
      }
      case 'session/cancel':
        if (active && active.text !== 'stall') {
          result(active.id, {stopReason: 'cancelled'});
          active = undefined;
        }
        break;
      case 'session/close':
        result(id, {});
        break;
      case undefined:
        permissions.set(id, response?.outcome?.optionId);
        if (active && permissions.size === 2) {
          reply(active.id, [permissions.get(100), permissions.get(101)].join(','));
          active = undefined;
          permissions.clear();
        }
        break;
    }
  });
} else {
  process.exitCode = 2;
}
