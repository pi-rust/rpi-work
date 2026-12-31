import {test} from 'node:test';
import assert from 'node:assert/strict';
import {MessageChannel} from 'node:worker_threads';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import {createClient,migrateState,createServiceClient} from './work.mjs';
import {mockHost} from './devtools.mjs';

test('theme and translations follow the panel port, including old host messages', () => {
  const host = mockHost({}, {});
  const {theme} = host.panel;
  const i18n = host.panel.i18n({en:{title:'Hi {name}', help:'Help'}, 'zh-CN':{title:'你好，{name}'}});
  const changes = [];
  const stop = theme.subscribe(snapshot => changes.push(snapshot));
  const values = {'--accent':'#00ff00ff','--bg':'url(https://invalid)','--other':'#000000'};
  host.emit({type:'theme',values});
  assert.equal(i18n.tr('title',{name:'A'}),'Hi A');
  assert.equal(i18n.tr('constructor'),'constructor');
  assert.equal(theme.getSnapshot().mode,null);
  assert.deepEqual(theme.getSnapshot().values,{'--accent':'#00ff00ff'});
  host.emit({type:'theme',id:'d',mode:'dark',locale:'zh-CN',values});
  assert.equal(i18n.locale,'zh-CN');
  assert.equal(i18n.tr('title',{name:'$& {name}'}),'你好，$& {name}');
  assert.equal(i18n.tr('help'),'Help');
  assert.equal(theme.getSnapshot().mode,'dark');
  assert.throws(()=>{ theme.getSnapshot().values['--accent']='black'; });
  stop();
  const count = changes.length;
  host.emit({type:'theme',id:'l',mode:'light',locale:'en',values:{}});
  assert.equal(i18n.locale,'en');
  assert.equal(changes.length,count);
  const fallback = host.panel.i18n({'zh-CN':{key:'值'}},'zh-CN');
  host.emit({type:'theme',id:42,mode:'auto',locale:'unsupported',values:null});
  assert.equal(fallback.locale,'zh-CN');
  assert.equal(fallback.tr('key'),'值');
  assert.deepEqual(theme.getSnapshot(),{id:null,mode:null,locale:null,values:{}});
  assert.deepEqual(theme.getSnapshot().values,{});
  host.close();
  host.emit({type:'theme',locale:'zh-CN',values});
  assert.throws(()=>theme.getSnapshot(),/closed/);
});

test('real MessagePort statistics are local, bounded and never contain action IDs or payloads',async t=>{
  const {port1,port2} = new MessageChannel();
  const panel = createClient(port1);
  t.after(()=>{ panel.close(); port2.close(); });
  let requests = 0;
  port2.on('message',({id,action})=>{
    requests++;
    if (action === 'private-hang') return;
    const reply = action === 'private-failure' ? {error:'private-denial'} : {value:'private-result'};
    port2.postMessage({type:'result',id,...reply});
  });
  const scope = panel.scope();
  for (let i=0;i<66;i++) assert.equal(await scope.call('private-action',{token:'private-token'}),'private-result');
  await assert.rejects(panel.call('private-failure'),/private-denial/);
  await assert.rejects(panel.call('private-hang',{},10),/timed out/);
  await assert.rejects(panel.call('private-action',{fn(){}}),/clone/);
  const text = panel.exportDiagnostics();
  assert.doesNotMatch(text,/private|token|action|errorMessage/);
  const report = JSON.parse(text);
  assert.equal(report.schema,1);
  assert.equal(report.recent.length,64);
  assert.equal(report.recent[0].sequence,6);
  assert.deepEqual(report.recent.slice(-3).map(row=>row.outcome),['rejected','timeout','transport']);
  const {calls,errors,peakMs,totalMs} = panel.metrics();
  assert.deepEqual([calls,errors],[69,3]);
  assert.ok(totalMs>=peakMs && peakMs>=0);
  assert.equal(requests,68);
  panel.clearDiagnostics();
  assert.deepEqual(JSON.parse(panel.exportDiagnostics()),{schema:1,calls:0,errors:0,totalMs:0,peakMs:0,recent:[]});
  panel.close();
  assert.throws(()=>panel.exportDiagnostics(),/closed/);
});

const read = 'desktop.state.get', write = 'desktop.state.transaction';
const actions = {get:'read',transaction:'commit'};
const plan = {keys:['old','items'],versionKey:'recordSchema',steps:[
  draft=>{ draft.items = [draft.old]; delete draft.old; },
  async draft=>{ draft.items.push('v2'); }
]};
function stateHost(t, data={old:null,other:'untouched'}, options={}) {
  const state = {revision:7,data:structuredClone(data),writes:[],reads:[]};
  const host = mockHost({read:{capability:read,localOnly:true},commit:{capability:write,localOnly:true}}, {
    [read]:({key})=>{
      state.reads.push(key);
      if (options.onRead) options.onRead(state);
      return {revision:state.revision,found:Object.hasOwn(state.data,key),value:state.data[key]??null};
    },
    [write]:async args=>{
      state.writes.push(args);
      if (args.revision!==state.revision) throw Error('conflict');
      Object.assign(state.data,args.values);
      for (const key of args.remove) delete state.data[key];
      const revision = ++state.revision;
      if (options.onWrite) return options.onWrite(state,revision);
      return {revision};
    }
  }, {grants:[read,write],local:options.local});
  t.after(host.close);
  return {...host,state};
}

test('a legacy unversioned key migrates atomically and an upgrade rerun is a no-op',async t=>{
  const {panel,state} = stateHost(t);
  assert.deepEqual(await migrateState(panel,actions,{...plan,verify:({items})=>items[1]==='v2'}),
    {changed:true,version:2,revision:8});
  assert.deepEqual(state.data,{items:[null,'v2'],recordSchema:2,other:'untouched'});
  assert.deepEqual(state.writes,[{revision:7,remove:['old'],values:{items:[null,'v2'],recordSchema:2}}]);
  assert.deepEqual(await migrateState(panel,actions,plan),{changed:false,version:2,revision:8});
  assert.equal(state.writes.length,1);
  assert.ok(!state.reads.includes('other'));
  await assert.rejects(migrateState(panel,actions,{...plan,steps:[]}),{code:'downgrade'});
});

test('failed verification restores exact legacy state and removes new keys after readback',async t=>{
  const original = {old:{title:'private'},other:42};
  const {panel,state} = stateHost(t,original);
  await assert.rejects(migrateState(panel,actions,{...plan,verify(){ throw Error('private'); }}),{code:'rolledBack'});
  assert.deepEqual(state.data,original);
  assert.equal(state.revision,9);
  assert.deepEqual(state.writes[1],{revision:8,values:{old:original.old},remove:['recordSchema','items']});
  assert.equal(state.reads.length,9);
  assert.doesNotMatch(panel.exportDiagnostics(),/private|recordSchema|items/);
});

test('missing import, oversized rollback, invalid values and failed transforms never write',async t=>{
  for (const [data,changes,code] of [
    [{},{},'missingState'],[{old:true,recordSchema:'0'},{},'invalidState'],
    [{old:'大'.repeat(6000)},{steps:[d=>{ d.old=0; }]},'transactionLimit'],
    [{old:true},{steps:[d=>{ d.other=5; }]},'stepFailed'],
    [{old:true},{steps:[()=>{ throw Error('private'); }]},'stepFailed'],
    [{old:true},{keys:['recordSchema']},'invalidPlan']
  ]) {
    const {panel,state} = stateHost(t,data);
    await assert.rejects(migrateState(panel,actions,{...plan,...changes}),{code});
    assert.equal(state.writes.length,0);
  }
});

test('mixed revisions, competing commits and rollback conflicts leave newer values intact',async t=>{
  const mixed = stateHost(t,undefined,{onRead(state){ if (state.reads.length===2) state.revision++; }});
  await assert.rejects(migrateState(mixed.panel,actions,plan),{code:'conflict'});
  assert.equal(mixed.state.writes.length,0);
  for (const duringRollback of [false,true]) {
    const {panel,state} = stateHost(t);
    const compete = ()=>{ state.data.items = ['newer']; state.revision++; };
    const changes = duringRollback ? {verify(){ compete(); return false; }} : {steps:[compete]};
    await assert.rejects(migrateState(panel,actions,{...plan,...changes}),
      {code:duringRollback?'rollbackUnconfirmed':'commitUnconfirmed'});
    assert.deepEqual(state.data.items,['newer']);
    assert.equal(state.writes.length,duringRollback?2:1);
  }
});

test('denied grants and late or malformed write receipts never trigger a speculative rollback',async t=>{
  const remote = stateHost(t,undefined,{local:false});
  await assert.rejects(migrateState(remote.panel,actions,plan),{code:'readFailed'});
  assert.equal(remote.state.reads.length,0);
  const denied = stateHost(t);
  denied.revoke(write);
  await assert.rejects(migrateState(denied.panel,actions,plan),{code:'commitUnconfirmed'});
  assert.equal(denied.state.writes.length,0);
  for (const reason of ['revoked','disposed','malformed']) {
    const host = stateHost(t,undefined,{onWrite(_,revision){
      if (reason==='revoked') host.revoke(write);
      if (reason==='disposed') scope.dispose();
      return {revision:reason==='malformed'?0:revision};
    }});
    const scope = host.panel.scope();
    await assert.rejects(migrateState(scope,actions,{...plan,verify:()=>false}),{code:'commitUnconfirmed'});
    assert.equal(host.state.writes.length,1);
  }
});

// Exercise the repository's actual device worker adapter with a local JSON bridge.
function workerFixture(bridge) {
  const context = vm.createContext({});
  const source = readFileSync(new URL('../../../host/work-host/src/plugins/background/worker.js',import.meta.url),'utf8');
  const init = vm.runInContext(source,context);
  init(raw=>JSON.stringify(bridge(JSON.parse(raw))),'example.consumer');
  return createServiceClient(context.work);
}

test('worker services rediscover versions and surface faults without forwarding host errors or retrying',()=>{
  const sent = [];
  let version = '2.0.0-rc.1+test', allowed = true, failCall = false;
  const services = workerFixture(request=>{
    sent.push(request);
    if (!allowed || (request.op==='call' && failCall)) return {error:'private-grant-detail'};
    if (request.op==='discover') return {value:{count:version}};
    return {value:{length:request.input.length}};
  });
  const peer='example.provider';
  const call = () => services.call(peer,'count','2.0.0-rc.1+test',['private']);
  assert.deepEqual(services.discover(peer),{ok:true,services:{count:version}});
  assert.deepEqual(call(),{ok:true,value:{length:1}});
  assert.deepEqual(sent.pop(),{op:'call',provider:peer,name:'count',version,input:['private']});
  version = '2.0.0';
  assert.deepEqual(call(),{ok:false,code:'versionMismatch',available:version});
  assert.deepEqual(services.call(peer,'constructor',version,null),{ok:false,code:'missingService'});
  assert.equal(sent.every(request=>request.op==='discover'),true);
  version = '2.0.0-rc.1+test';
  failCall = true;
  assert.deepEqual(call(),{ok:false,code:'callFailed'});
  allowed = false;
  assert.deepEqual(call(),{ok:false,code:'discoveryFailed'});
  assert.equal(sent.filter(request=>request.op==='call').length,1);
  assert.equal(sent.at(-1).op,'discover');
});

test('old workers, invalid service data and bad requests fail closed',()=>{
  assert.deepEqual(createServiceClient({}).discover('provider'),{ok:false,code:'unsupported'});
  let calls = 0;
  const worker = workerFixture(()=>{ calls++; return {value:{counter:'01.0.0'}}; });
  for (const version of ['^1','0.1.0-a..b','1.0.0-01','v1.2.3','1.0.0+a_b']) {
    assert.deepEqual(worker.call('provider','counter',version,null),{ok:false,code:'invalidRequest'});
  }
  assert.deepEqual(worker.call('provider','counter','1.0.0',{value:NaN}),{ok:false,code:'invalidRequest'});
  assert.deepEqual(worker.discover('../other'),{ok:false,code:'invalidRequest'});
  assert.equal(calls,0);
  assert.deepEqual(worker.call('provider','counter','1.0.0',null),{ok:false,code:'invalidCatalog'});
  assert.equal(calls,1);
});

test('legacy controls package still handshakes and registers using only its original action',async t=>{
  const sdk = readFileSync(new URL('./work.mjs',import.meta.url),'utf8');
  const entry = readFileSync(new URL('../../../../examples/work-plugin-controls/counter.mjs',import.meta.url),'utf8');
  const window = new EventTarget();
  const sent = [];
  const port = {postMessage:m=>sent.push(m),close(){}};
  const parent = {postMessage:m=>assert.deepEqual(m,{type:'rpi-component-ready',protocol:1})};
  const ui = {'#add':{textContent:'add'},'#publish':{click(){ this.onclick(); }},output:{value:'0'},'[role=status]':{}};
  const document = {querySelector:key=>ui[key]};
  for (const [name,value] of Object.entries({window,parent,document})) {
    const previous = Object.getOwnPropertyDescriptor(globalThis,name);
    Object.defineProperty(globalThis,name,{value,configurable:true});
    t.after(()=>{ if (previous) Object.defineProperty(globalThis,name,previous); else delete globalThis[name]; });
  }
  await import(`data:text/javascript;base64,${Buffer.from(sdk+'\n'+entry).toString('base64')}`);
  const init = source=>window.dispatchEvent(Object.assign(new Event('message'),{
    source,data:{type:'rpi-component-init',protocol:1},ports:[port]
  }));
  init({});
  assert.equal(sent.length,0);
  init(parent);
  assert.deepEqual(sent,[{type:'call',id:'1',action:'publish',arguments:{items:[{id:'increment',label:'add'}]}}]);
  port.onmessage({data:{type:'theme',id:'old',mode:'light',values:{}}});
  port.onmessage({data:{type:'result',id:'1',value:{registration:'ok'}}});
  await Promise.resolve();
  ui['#add'].onclick();
  assert.equal(ui.output.value,'1');
  assert.equal(sent.length,1);
  window.dispatchEvent(new Event('pagehide'));
});

test('busy calls and failing callbacks cannot leak content to diagnostics or console',async t=>{
  const sent = [];
  const client = createClient({postMessage:m=>sent.push(m),close(){}});
  const log = t.mock.method(console,'error',()=>{});
  const port = {close(){}};
  const listener = createClient(port);
  listener.theme.subscribe(({mode})=>{ if (mode) throw Error('private-callback'); });
  port.onmessage({data:{type:'theme',mode:'light',values:{}}});
  assert.deepEqual(log.mock.calls.map(row=>row.arguments),[['panelEventFailed']]);
  listener.close();
  const pending = Array.from({length:8},()=>client.call('private').catch(()=>{}));
  await assert.rejects(client.call('private'),/Too many/);
  assert.equal(sent.length,8);
  assert.equal(JSON.parse(client.exportDiagnostics()).recent[0].outcome,'busy');
  assert.doesNotMatch(client.exportDiagnostics(),/private/);
  client.close();
  await Promise.all(pending);
});
