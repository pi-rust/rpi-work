import test from 'node:test';
import assert from 'node:assert/strict';
import {setImmediate as turn} from 'node:timers/promises';
import {createWorkflow,inspectWorkflow,watchProject,watchSession,watchLifecycle} from './workflow.mjs';

const task = (id,extra={}) => ({id,role:'copy',needs:[],input:'ok',...extra});
const plan = (tasks=[task('one',{input:'{{event.text}}'})],extra={}) => ({
  trigger:'manual',parallel:2,vars:{},executors:{copy:['trim']},roles:{copy:{executor:'copy',template:'{{input}}'}},tasks,...extra
});
const options = extra => ({signal:new AbortController().signal,isCurrent:()=>true,...extra});
const manual = (text='Hello') => ({kind:'manual',text});
const effect = (extra={}) => plan([task('send',{effect:'notify',input:'{{event.text}}',...extra})]);
const callback = (invoke,approve=()=>true) => options({approve,notify:{target:'desktop',invoke}});
const code = code => error => error.code === code;

test('complete DAG validation, no prototype, accessor, invalid data or executable instructions', () => {
  const cycle = [task('a',{needs:['b']}),task('b',{needs:['a']})];
  for (const tasks of [[],[task('a'),task('a')],[task('a',{needs:['a']})],[task('a',{needs:['b']})],cycle,
    [task('x'),...cycle],[task('x'),task('y',{needs:['x','x']})], [task('x'),task('y',{input:'{{out.x}}'})],
    [task('x'),task('y',{when:{from:'x',equals:'1'}})], [task('a',{input:'{{event.paths}}'})],
    [task('a',{input:'{{event.text'} )],[task('a',{effect:'call'})],[task('a',{effect:'notify',arguments:{}})],
    [task('a',{role:'constructor'})],[task('toString')],[task('a',{delayMs:0})],[task('a',{repeat:9})],
    [task('a',{timeoutMs:Infinity})],[task('a',{input:'\u202e'})],Array(1)]) {
    assert.throws(() => inspectWorkflow(plan(tasks)));
  }
  let invoked = false;
  const getter = plan();
  Object.defineProperty(getter,'trigger',{get(){ invoked=true; return 'manual'; }});
  for (const source of [getter,plan(undefined,{parallel:5}),plan(undefined,{trigger:'timer',intervalMs:1}),
    plan(undefined,{vars:{x:'x'.repeat(2049)}}),plan(undefined,{executors:{copy:['eval']}}),
    plan(undefined,{executors:{copy:[{op:'replace',find:'',with:'x'}]}}),plan(undefined,{vars:{x:()=>1}}),
    '{"__proto__":{}}','{',' '.repeat(32769),plan(undefined,{trigger:'webhook'})]) assert.throws(() => inspectWorkflow(source));
  assert.equal(invoked,false);
  assert.throws(() => createWorkflow(effect(),options()),code('unsupported'));
  assert.throws(() => createWorkflow(effect(),options({approve:()=>true})),code('unsupported'));
});

test('Agent Graph sample vocabulary, forward dependencies, conditions, strict schemas, parallelism, immutable snapshot', async () => {
  const p = plan([
    task('report',{role:'reviewer',needs:['colors','count'],when:{from:'count',equals:'3'},input:'{{out.colors}} / {{out.count}}',schema:{summary:'string'},review:true}),
    task('colors',{role:'editor',input:'{{var.colors}}',delayMs:5}),task('count',{role:'counter',input:'0',repeat:5,until:'3',delayMs:5}),
    task('alternate',{needs:['count'],when:{from:'count',equals:'0'}}),task('skip',{needs:['alternate']}),
    task('publish',{needs:['report'],input:'{{out.report}}',contains:'summary'})
  ],{vars:{colors:' Jade\nAmber\nJade '}});
  for (const [key,ops] of Object.entries({editor:['unique','sort','upper'],counter:[{op:'add',by:1}],reviewer:[{op:'wrap',key:'summary'},'json']})) {
    p.executors[key]=ops; p.roles[key]={executor:key,template:'{{input}}'};
  }
  const log = [];
  const w = createWorkflow(p,options({approve:r=>r.effect==='review',onChange:s=>log.push(s)}));
  p.tasks[0].needs=[];
  assert.deepEqual(w.graph.layers,[['colors','count'],['report','alternate'],['skip','publish']]);
  assert.equal(w.getSnapshot().status,'stopped');
  const a = w.start();
  assert.throws(()=>w.start());
  const result = await a.emit(1,manual());
  assert.equal(result.status,'completed');
  assert(log.some(s=>s.nodes.filter(n=>n.status==='running').length===2));
  assert.equal(result.nodes[2].rounds,3);
  assert.deepEqual(result.nodes.map(n=>n.status),['done','done','done','skipped','skipped','done']);
  assert.equal(JSON.parse(result.nodes.at(-1).output).summary,'AMBER\nJADE / 3');
  assert.throws(()=>{result.nodes[0].id='x';});
  w.dispose();
});

test('typed projections never provide authorization and substitutions run once', async () => {
  const data = [manual('{{var.key}}'),{kind:'pr.status',status:'merged'},{kind:'build.finished',status:'failed'},
    {kind:'test.finished',status:'passed'},{kind:'agent.settled',failed:false},{kind:'tool.completed',name:'lint',failed:true},
    {kind:'budget.exceeded',spent:11,budget:10},{kind:'data.changed',key:'x',value:'a'},
    {kind:'service.failed',name:'api'},{kind:'files',change:'remove',paths:['docs/a']},
    {kind:'git',branch:'main',head:null,dirty:false,revision:'a'.repeat(64)},
    ...['session.opened','session.closed','network.restored','workspace.idle'].map(kind=>({kind}))];
  for (const event of data) {
    const key = event.kind === 'manual' ? 'text' : 'kind';
    const w = createWorkflow(plan([task('a',{input:`{{event.${key}}}`})],{trigger:event.kind}),options());
    const a = w.start();
    await assert.rejects(a.emit(1,{...event,approved:true}));
    await assert.rejects(a.emit(1,{...event,kind:'__proto__'}));
    const result = await a.emit(1,event);
    assert.equal(result.nodes[0].output,event[key]);
    await assert.rejects(a.emit(1,event),code('stale'));
    w.dispose();
  }
  for (const event of [{kind:'budget.exceeded',spent:0,budget:1},{kind:'files',change:'modify',paths:['../a']},
    {kind:'git',branch:'main',head:[],dirty:'yes',revision:'a'},manual('x'.repeat(4097))]) {
    const w = createWorkflow(plan([task('a')],{trigger:event.kind}),options());
    await assert.rejects(w.start().emit(1,event)); w.dispose();
  }
});

test('breakpoint tickets cannot cross steps or activations, busy sequence consumed', async () => {
  const w = createWorkflow(plan([task('a',{breakpoint:true}),task('b'),task('c')]),options());
  const a = w.start(), first = a.emit(1,manual()), ticket = w.getSnapshot().pause;
  assert.equal(ticket.task,'a');
  await assert.rejects(a.emit(2,manual()),code('busy'));
  assert.throws(()=>a.resume({...ticket}));
  a.resume(ticket,'step'); await turn();
  assert.equal(w.getSnapshot().pause.task,'b');
  assert.throws(()=>a.resume(ticket));
  a.resume(w.getSnapshot().pause);
  assert.equal((await first).status,'completed');
  await assert.rejects(a.emit(2,manual()),code('stale'));
  const second = a.emit(3,manual()); a.cancel();
  assert.equal((await second).status,'cancelled');
  a.stop(); const newer = w.start(); a.stop();
  await assert.rejects(a.emit(4,manual()),code('stale'));
  assert.equal(newer.signal.aborted,false); w.dispose(); assert.throws(()=>w.start());
});

test('each fixed effect needs a fresh exact approval, target and text', async () => {
  for (const kind of ['notify','saveReport','checkTool','reviewAgent','publishRecord']) {
    let approvals=0, calls=0;
    const w = createWorkflow(effect({effect:kind}),options({
      approve(request) {
        assert.deepEqual(request,{run:++approvals,task:'send',effect:kind,target:'fixed',text:'Hello'});
        assert(Object.isFrozen(request)); return approvals===1 || 'yes';
      },[kind]:{target:'fixed',invoke(text,signal){ assert.equal(text,'Hello'); assert(!signal.aborted); calls++; return true; }}
    }));
    const a = w.start();
    assert.equal((await a.emit(1,manual())).status,'completed');
    assert.equal((await a.emit(2,manual())).error,'denied');
    assert.equal(approvals,2); assert.equal(calls,1); w.dispose();
  }
});

test('revocation while approving, late delivery and failed authority checks fail closed', async () => {
  const mount = new AbortController(); let approve, invoked=false, late;
  const w = createWorkflow(effect(),{...callback(()=>{invoked=true;},(_,signal)=>{
    late=signal; return new Promise(resolve=>{approve=resolve;});
  }),signal:mount.signal});
  const p = w.start().emit(1,manual()); mount.abort(); approve(true);
  assert.equal((await p).status,'cancelled'); assert(late.aborted); assert(!invoked); assert.throws(()=>w.start());
  let reply;
  const v = createWorkflow(effect(),callback(()=>new Promise(resolve=>{reply=resolve;})));
  const old = v.start().emit(1,manual()); await turn(); v.stop(); v.start(); reply(true); await turn();
  assert.equal((await old).status,'cancelled'); assert.equal(v.getSnapshot().status,'ready'); v.dispose();
  let current=true;
  const x = createWorkflow(effect(),{...callback(()=>{invoked=true;},()=>{current=false;return true;}),isCurrent:()=>{if(!current)throw Error();return true;}});
  assert.equal((await x.start().emit(1,manual())).status,'cancelled'); assert(!invoked); assert.throws(()=>x.start());
});

test('timeouts, rejection, callback exceptions, notification bounds and local compensation', async () => {
  for (const [opts,expected,input] of [[callback(()=>false),'delivery'],[callback(()=>{throw Error('private');}),'callback'],
    [callback(()=>true,()=>new Promise(()=>{})),'timeout'],[callback(()=>new Promise(()=>{})),'timeout'],
    [callback(()=>true),'limit','文'.repeat(86)],[callback(()=>true),'limit','a\nb']]) {
    const w = createWorkflow(effect({timeoutMs:30}),opts);
    assert.equal((await w.start().emit(1,manual(input))).error,expected); w.dispose();
  }
  for (const [extra,expected] of [[{delayMs:5000,timeoutMs:10},'timeout'],[{repeat:2,until:'never'},'loop'],
    [{schema:{x:'number'},input:'{"x":"a"}'},'schema'],[{contains:'none'},'contains'],[{input:' '},'blank']]) {
    const w = createWorkflow(plan([task('a'),task('b',{needs:['a'],...extra}),task('c',{needs:['b']})],{rollback:true}),options());
    const result = await w.start().emit(1,manual());
    assert.equal(result.error,expected); assert.deepEqual(result.nodes.map(n=>n.status),['reverted','failed','cancelled']); w.dispose();
  }
});

test('interval starts explicitly, has no external emit, and clears after stop', async t => {
  t.mock.timers.enable({apis:['setInterval']});
  const w = createWorkflow(plan([task('tick',{input:'{{event.tick}}'})],{trigger:'timer',intervalMs:1000}),options());
  t.mock.timers.tick(2000); assert.equal(w.getSnapshot().run,0);
  const a = w.start(); assert.equal(a.emit,undefined);
  t.mock.timers.tick(1000); await turn(); assert.equal(w.getSnapshot().nodes[0].output,'1');
  a.stop(); t.mock.timers.tick(2000); await turn(); assert.equal(w.getSnapshot().status,'stopped'); w.dispose();
});

test('desktop feed handles early, wrong, reset, malformed, stale grant and late subscription', async () => {
  const id='aa82e025-b99d-4231-b937-b18daacb0e12';
  const frame=(subscription=id,event={kind:'files',change:'modify',paths:['docs/a']})=>({type:'hostState',field:'projectEvent',value:{subscription,event}});
  for (const mode of ['reset','late','invalid','denied','malformed','outside']) {
    const w = createWorkflow(plan([task('a',{input:'{{event.change}}'})],{trigger:'files'}),options());
    let listener, ack, removed=0, off=0;
    const a = w.start(), feed = watchProject(a,{
      directory:'docs',onEvent(fn){listener=fn;return ()=>off++;},files:()=>new Promise(resolve=>{ack=resolve;}),
      unsubscribe:async token=>{assert.equal(token,id);removed++;return {removed:mode!=='denied'};}
    });
    listener(frame('other')); listener(frame());
    if(mode==='late') a.stop();
    ack({subscription:mode==='invalid'?'bad':id});
    const live = !['late','invalid'].includes(mode);
    assert.equal(await feed.ready,live); await turn();
    if(live){
      assert.equal(w.getSnapshot().nodes[0].output,'modify');
      listener(frame('other',{kind:'reset'})); assert(!a.signal.aborted);
      listener(frame(id,mode==='outside'?{kind:'files',change:'modify',paths:['docs2/index.md']}:mode==='malformed'?{kind:'files',change:'modify',paths:['docs/../x']}:{kind:'reset'}));
    }
    assert.equal(await feed.closed,!['invalid','denied'].includes(mode));
    listener(frame());assert.equal(w.getSnapshot().status,'stopped');assert.equal(off,1);assert.equal(removed,mode==='invalid'?0:1);
    w.dispose();
  }
});

test('real PanelScope verifies handle, subscription and cursor, releases late requests and rejects reset', async () => {
  const {createClient}=await import('./work.mjs');
  const handle='e4baa68e-bb20-47be-8826-ec27f84920ee', subscription='ec3325cd-23a4-48b2-9a38-6fa4d72bcb48';
  for (const mode of ['agent','tool','late','revoked']) {
    const log=[], port={postMessage(m){log.push(m);},close(){}};
    const client=createClient(port), scope=client.scope();
    const tool=mode==='tool';
    const w=createWorkflow(plan([task('result',{input:'{{event.failed}}'})],{trigger:tool?'tool.completed':'agent.settled'}),options({signal:scope.signal}));
    const a=w.start(), ready=watchSession(a,scope,handle);
    assert.equal(log[0].action,tool?'tools':'runs');assert.deepEqual(log[0].arguments,{handle});
    const send=data=>port.onmessage({data});
    const event=cursor=>({cursor,runId:'r',...(tool?{kind:'tool_execution_end',name:'read',toolCallId:null,isError:null}:{kind:'agent_settled',failed:true})});
    const emit=(event,extra)=>send({type:'hostState',field:'sessionEvent',value:{handle,subscription,event,...extra}});
    emit(event(9),{handle:'other'});emit(event(9),{subscription:'other'});emit(event(1)); emit(event(4));
    if(mode==='late') a.stop();
    send({type:'result',id:'1',value:{subscription,cursor:2}});
    assert.equal(await ready,mode!=='late');await turn();
    if(mode!=='late') {
      assert.equal(w.getSnapshot().nodes[0].output,tool?'null':'true');
      emit(event(4));await turn();assert.equal(w.getSnapshot().run,1);
      if(mode==='revoked')scope.dispose();else emit({kind:'reset'});
    }
    assert.equal(w.getSnapshot().status,'stopped');assert.equal(log[1].action,'release');assert.deepEqual(log[1].arguments,{subscription});
    send({type:'result',id:'2',value:{removed:true}});emit(event(10));assert.equal(log.length,2);client.close();
  }
});

test('JSON mapping and literal replacement bound intermediate results and never execute data', async () => {
  const p=plan();
  p.executors.copy=[{op:'pick',key:'data'},'lower',{op:'replace',find:'!',with:'$&'},'unique','count',{op:'wrap',key:'rows'}];
  const w=createWorkflow(p,options()), a=w.start();
  assert.equal((await a.emit(1,manual(JSON.stringify({data:'A!\na$&\na!'})))).nodes[0].output,'{"rows":"1"}');
  assert.equal((await a.emit(2,manual('{"data":{"__proto__":true}}'))).error,'json');
  assert.equal((await a.emit(3,manual('{"data":"'+'!'.repeat(2500)+'"}'))).error,'limit');
  assert.equal((await a.emit(4,manual('{}'))).error,'schema');
  w.dispose();
});

test('git feed binds only its own UUID and never treats a snapshot as a commit action', async () => {
  const subscription='1fc6164e-5290-4b46-a95b-1eb07c8b9be2';
  const w=createWorkflow(plan([task('branch',{input:'{{event.branch}}'})],{trigger:'git'}),options());
  let receive;
  const feed=watchProject(w.start(),{onEvent(fn){receive=fn;return ()=>{};},git:async()=>({subscription}),unsubscribe:async()=>({removed:true})});
  assert(await feed.ready);
  receive({type:'hostState',field:'projectEvent',value:{subscription,event:{kind:'git',branch:'release',head:'a'.repeat(40),dirty:true,revision:'b'.repeat(64)}}});
  await turn(); assert.equal(w.getSnapshot().nodes[0].output,'release'); w.dispose(); assert(await feed.closed);
});

test('failed and successful effects release their signals, orphaned previews cannot publish after disposal', async () => {
  for (const allowed of [true,false]) {
    let life;
    const w=createWorkflow(effect(),callback((_,signal)=>{life=signal;return allowed;}));
    const r=await w.start().emit(1,manual());assert.equal(r.status,allowed?'completed':'failed');assert(life.aborted);w.dispose();
  }
  const w=createWorkflow(plan([task('x'),task('paused',{needs:['x'],breakpoint:true})]),options());
  const run=w.start().emit(1,manual()); await turn(); assert.equal(w.getSnapshot().nodes[0].output,'ok');
  w.dispose(); assert.equal((await run).nodes[0].output,undefined);assert.equal(w.getSnapshot().status,'stopped');
});

test('lifecycle receipts fence early events, missing cursors, replay and late activation',async()=>{
  for(const trigger of ['session.opened','session.closed','workspace.idle']){
    const calls=[],runs=[];let receive,ack,stops=0;
    const adapter={onEvent(fn){receive=fn;return ()=>stops++;},observe(subscribe){
      calls.push(subscribe);return subscribe?new Promise(resolve=>{ack=resolve;}):{subscribed:false};
    }};
    const emit=(seq,kind=trigger)=>receive({type:'hostState',field:'lifecycle',value:{events:[{kind,seq}],dropped:0}});
    const engine=createWorkflow(plan([task('one')],{trigger}),options({onChange:s=>{if(s.status==='completed')runs.push(s.run);}}));
    const active=engine.start(),feed=watchLifecycle(active,adapter);
    emit(1,'file.saved');emit(2);emit(3);await turn();assert.deepEqual(runs,[]);
    ack({subscribed:true});assert(await feed.ready);await turn();assert.deepEqual(runs,[1,2]);
    emit(3);assert.equal(await feed.closed,false);assert(active.signal.aborted);assert.equal(stops,1);
    emit(4);assert.deepEqual(calls,[true,false]);assert.deepEqual(runs,[1,2]);
    const again=engine.start();assert.throws(()=>watchLifecycle(again,adapter),/unsupported/);
    const late=watchLifecycle(again,{...adapter});again.stop();ack({subscribed:true});assert(!await late.ready);
    assert(await late.closed);assert.deepEqual(calls,[true,false,true,false]);
  }
});
test('lifecycle rejects denied, dropped, malformed and correlated batches before dispatch',async()=>{
  const event={kind:'workspace.idle',seq:1};
  for(const batch of [null,{events:[event],dropped:1},{events:[{...event,seq:2}],dropped:0},
    {events:[event,{...event,seq:2,turnId:'private'}],dropped:0},{events:Array(65).fill(event),dropped:0}]){
    let receive;const runs=[];
    const engine=createWorkflow(plan([task('one')],{trigger:event.kind}),options({onChange:s=>{if(s.run)runs.push(s.run);}}));
    const feed=watchLifecycle(engine.start(),{onEvent(fn){receive=fn;return ()=>{};},async observe(subscribed){if(!batch)throw Error('denied');return {subscribed};}});
    assert.equal(await feed.ready,!!batch);
    if(batch)receive({type:'hostState',field:'lifecycle',value:batch});
    assert.equal(await feed.closed,false);assert.deepEqual(runs,[]);
  }
});
