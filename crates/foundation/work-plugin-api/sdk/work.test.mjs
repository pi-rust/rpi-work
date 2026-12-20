import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createClient} from './work.mjs';
test('requests correlate out of order, events unsubscribe and close rejects',async()=>{
  const sent=[];
  const port={postMessage:message=>sent.push(message),close(){}};
  const client=createClient(port);
  const a=client.call('status');
  const b=client.call('diff',{path:'one'});
  assert.deepEqual(sent[0],{type:'call',id:'1',action:'status',arguments:{}});
  port.onmessage({data:{type:'result',id:'2',error:'denied'}});
  port.onmessage({data:{type:'result',id:'1',value:'ok'}});
  await assert.rejects(b,/denied/);
  assert.equal(await a,'ok');
  const events=[];
  const stop=client.onEvent(data=>events.push(data));
  port.onmessage({data:{type:'hostState',field:'tools'}});
  stop();
  port.onmessage({data:{type:'theme'}});
  assert.equal(events.length,1);
  await assert.rejects(client.call('slow',{},1),/timed out/);
  const pending = client.call('read');
  client.close();
  await assert.rejects(pending,/closed/);
});

test('late responses cannot complete newer calls and queue pressure is bounded', async () => {
  const sent = [];
  const port = {postMessage: message => sent.push(message), close() {}};
  const client = createClient(port);
  await assert.rejects(client.call('read', {}, 1), /timed out/);
  const calls = Array.from({length:8}, () => client.call('status'));
  await assert.rejects(client.call('status'), /Too many/);
  port.onmessage({data:{type:'result', id:sent[0].id, value:'stale'}});
  for (const {id} of sent.slice(1)) port.onmessage({data:{type:'result', id, value:id}});
  assert.deepEqual(await Promise.all(calls), sent.slice(1).map(message => message.id));
  client.close();
  await assert.rejects(client.call('status'), /closed/);
});

test('session events retain subscription identity without resolving a pending operation', async () => {
  const sent = [];
  const port = {postMessage: message => sent.push(message), close() {}};
  const client = createClient(port);
  const events = [];
  const off = client.onEvent(event => events.push(event));
  const pending = client.call('watch', {handle:'h', after:3});
  const value = {subscription:'s', handle:'h', event:{kind:'agent_settled', cursor:7, runId:'r'}};
  port.onmessage({data:{type:'hostState', field:'sessionEvent', value}});
  assert.deepEqual(events.map(item => item.value), [value]);
  port.onmessage({data:{type:'result', id:sent[0].id, value:{subscription:'s', cursor:3}}});
  assert.deepEqual(await pending, {subscription:'s', cursor:3});
  off();
  client.close();
});

test('early tool results and cancellation receipts keep their separate identities', async () => {
  const sent = [];
  const port = {postMessage: message => sent.push(message), close() {}};
  const client = createClient(port);
  const events = [];
  client.onEvent(event => events.push(event));
  const pending = client.call('read', {handle:'h', generation:'g', schemaId:'s', arguments:{path:'note.txt'}});
  const value = {handle:'h', result:{callId:'c', text:'ok', isError:false, truncated:false}};
  port.onmessage({data:{type:'hostState', field:'toolResult', value}});
  port.onmessage({data:{type:'result', id:sent[0].id, value:{callId:'c'}}});
  const {callId} = await pending;
  assert.equal(events[0].value.result.callId, callId);
  const cancel = client.call('cancel', {handle:'h', callId});
  assert.deepEqual(sent[1].arguments, {handle:'h', callId:'c'});
  port.onmessage({data:{type:'result', id:sent[1].id, value:{requested:false}}});
  assert.deepEqual(await cancel, {requested:false});
  client.close();
});

test('a lost submission reply is recovered by requestId without sending a second write', async () => {
  const sent = [];
  const port = {postMessage: message => sent.push(message), close() {}};
  const client = createClient(port);
  const key = {handle:'h', requestId:'6c158371-6ab9-45ea-8589-b82800f6fd9f'};
  await assert.rejects(client.call('write', {...key, arguments:{path:'note'}}, 1), /timed out/);
  const pending = client.call('receipt', key);
  port.onmessage({data:{type:'result', id:sent[0].id, value:{callId:'late'}}});
  const receipt = {state:'completed',callId:'c',result:{callId:'c',isError:false,text:'ok',truncated:false}};
  port.onmessage({data:{type:'result', id:sent[1].id, value:receipt}});
  assert.deepEqual(await pending, receipt);
  assert.deepEqual(sent.map(m => m.action), ['write','receipt']);
  assert.deepEqual(sent[1].arguments, key);
  client.close();
});

test('scopes release children and effects once and fence late replies', async () => {
  const sent = [], log = [];
  const port = {postMessage:m=>sent.push(m),close:()=>log.push('closed')};
  const client = createClient(port);
  const parent = client.scope();
  parent.effect(signal => () => log.push(signal.aborted ? 'parent' : 'live'));
  const child = parent.child();
  child.effect(() => () => log.push('child'));
  child.onEvent(() => log.push('unexpected'));
  const pending = child.call('read');
  parent.dispose();
  parent.dispose();
  port.onmessage({data:{type:'theme'}});
  port.onmessage({data:{type:'result',id:sent[0].id,value:'late'}});
  await assert.rejects(pending,/disposed/);
  await assert.rejects(child.call('read'),/disposed/);
  client.scope().effect(() => () => log.push('second'));
  client.close();
  assert.deepEqual(log,['child','parent','second','closed']);
});

test('scope associates early events and releases a late subscription after disposal', async () => {
  const sent = [], seen = [];
  const port = {postMessage:m=>sent.push(m),close(){}};
  const client = createClient(port);
  const scope = client.scope();
  const event = (subscription,handle='h') => port.onmessage({data:{type:'hostState',field:'sessionEvent',
    value:{subscription,handle,event:{kind:'turn_start',cursor:2,runId:'r'}}}});
  const reply = (i, value) => port.onmessage({data:{type:'result',id:sent[i].id,value}});
  const pending = scope.subscribe('turns','off',{handle:'h'},e=>seen.push(e.cursor));
  event('other'); event('sub','other'); event('sub');
  reply(0,{subscription:'sub',cursor:1});
  const registration = await pending;
  registration.dispose(); registration.dispose(); event('sub');
  reply(1,{removed:true});
  assert.deepEqual(seen,[2]);
  const late = scope.subscribe('tools','off',{handle:'h'},()=>assert.fail());
  scope.dispose();
  reply(2,{subscription:'late',cursor:2});
  await Promise.resolve();
  reply(3,{removed:true});
  await assert.rejects(late,/disposed/);
  assert.deepEqual(sent.map(m=>[m.action,m.arguments.subscription]),[
    ['turns',undefined], ['off','sub'], ['tools',undefined], ['off','late']]);
  client.close();
});

test('streamText uses node byte cursors and releases interrupted streams', async () => {
  const {streamText} = await import('./work.mjs');
  const calls = [];
  const client = {async call(action, arg) {
    calls.push([action, arg]);
    if (action === 'generate') return {stream:'one'};
    if (action === 'read') return arg.offset ? {delta:'!',offset:4,done:true} : {delta:'鱼',offset:3,done:false};
  }};
  const actions = {stream:'generate',read:'read',cancel:'stop'};
  let output = '';
  for await (const frame of streamText(client,actions,{})) output += frame.delta;
  assert.equal(output, '鱼!');
  assert.deepEqual(calls.at(-1),['read',{stream:'one',offset:3}]);
  for await (const frame of streamText(client,actions,{})) { assert.equal(frame.delta,'鱼'); break; }
  assert.deepEqual(calls.at(-1),['stop',{stream:'one'}]);
});
