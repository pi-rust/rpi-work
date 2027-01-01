import test from 'node:test';
import assert from 'node:assert/strict';
import {createInference,eligibleModels,estimateMicros,inferenceLimits} from './inference.mjs';
import {createClient} from './work.mjs';

const actions = {catalog:'inspect',stream:'start',read:'next',cancel:'stop'};
const model = {provider:'local',id:'a',text:true,reasoning:false,contextWindow:1024,maxTokens:64};
const catalog = {revision:'a'.repeat(64),truncated:false,models:[model]};
const stream = '11111111-1111-1111-1111-111111111111';
const limits = {maxOutputTokens:64,maxTotalTokens:1024};
const draft = {...limits,prompt:'鱼',maxCostMicros:2048};
const usage = {inputTokens:1,outputTokens:2,costMicros:5};
const frame = {delta:'鱼',offset:3,done:true,error:null,usage};
const tick = () => new Promise(resolve => setImmediate(resolve));
function setup(overrides={}) {
  const calls = [];
  const controller = new AbortController();
  const port = {
    scope:() => ({signal:controller.signal,dispose:() => controller.abort()}),
    async call(action,args) {
      calls.push([action,args]);
      return overrides[action] ? overrides[action](args) : {inspect:catalog,start:{stream},next:frame,stop:{cancelled:true}}[action];
    }
  };
  const api = createInference(port,actions);
  async function review() {
    const {models} = await api.load();
    return api.prepare({...draft,model:models[0]});
  }
  return {api,calls,review,port};
}

test('no automatic calls, immutable per-instance ticket, exact request projection and byte cursor',async () => {
  const {api,calls,review} = setup({next:({offset}) => offset ? {...frame,offset:4,delta:'!'} : {...frame,done:false,usage:null}});
  assert.deepEqual(calls,[]);
  const ticket = await review();
  assert.throws(() => { ticket.request.model.id = 'other'; });
  assert.deepEqual(await setup().api.confirm(ticket),{status:'stale'});
  assert.deepEqual(await api.confirm({...ticket}),{status:'stale'});
  assert.deepEqual(calls,[['inspect',{}]]);
  const run = api.confirm(ticket);
  assert.deepEqual(await api.confirm(ticket),{status:'stale'});
  assert.deepEqual(await run,{status:'completed',text:'鱼!',usage});
  assert.deepEqual(calls,[['inspect',{}],['start',{...draft,model:{provider:'local',id:'a'},revision:catalog.revision}],
    ['next',{stream,offset:0}],['next',{stream,offset:3}]]);
  assert.throws(() => api.prepare({...draft,model}));
});

test('explicit capability filters exclude unknown text and limits, stale choices and ambiguous identities',async () => {
  const variants = [{},{text:null},{text:false},{reasoning:true},{maxTokens:63},{contextWindow:1023},{contextWindow:null},{maxTokens:null}];
  const {api} = setup({inspect:() => ({...catalog,truncated:true,models:variants.map((v,i) => ({...model,...v,id:String(i)}))})});
  const loaded = await api.load();
  assert(loaded.truncated);
  assert.deepEqual(eligibleModels(loaded,limits).map(m => m.id),['0','3']);
  assert.deepEqual(eligibleModels(loaded,limits,true).map(m => m.id),['3']);
  for (const m of loaded.models.filter(m => !m.reasoning)) assert.throws(() => api.prepare({...draft,model:m,reasoning:true}));
  await api.load();
  assert.throws(() => api.prepare({...draft,model:loaded.models[0]}));
  for (const invalid of [{revision:'bad'},{truncated:null},{models:[model,model]},...[
    {id:' '},{provider:'p\u202e'},{text:1},{maxTokens:-1},{reasoning:undefined},{id:'鱼'.repeat(65)}
  ].map(fields => ({models:[{...model,...fields}]}))]) {
    await assert.rejects(setup({inspect:() => ({...catalog,...invalid})}).api.load(),/catalogUnavailable/);
  }
  assert.throws(() => createInference(setup().port,{...actions,cancel:'start'}));
});

test('exact local worst-case prices, zero is explicit, missing and unaffordable budgets stop locally',async () => {
  const rates = {input:'1',output:'2'};
  assert.equal(estimateMicros(limits,rates),1088);
  assert.equal(estimateMicros(limits,{input:'2',output:'1'}),2048);
  assert.equal(estimateMicros(limits,{input:'0',output:'0.000001'}),1);
  assert.equal(estimateMicros(limits,{input:'0',output:'0'}),0);
  for (const input of ['',null,0,'-1','1e3','0.0000001','1000000.000001']) assert.throws(() => estimateMicros(limits,{...rates,input}));
  const {api,calls} = setup();
  const selected = (await api.load()).models[0];
  const prepare = changes => api.prepare({...draft,model:selected,...changes});
  const ticket = prepare({rates,maxCostMicros:1088});
  assert.equal(ticket.estimate,1088);
  assert(!Object.hasOwn(ticket.request,'rates'));
  for (const fields of [{rates,maxCostMicros:1087},{maxCostMicros:undefined},{maxCostMicros:1e9+1},{maxCostMicros:-1},
    {maxOutputTokens:0},{maxOutputTokens:1.5},{maxTotalTokens:322},{prompt:'x\r'},{prompt:'\ud800'},{prompt:' '},{prompt:'x\u202e'}]) {
    assert.throws(() => prepare(fields));
  }
  assert.deepEqual(await api.confirm(ticket),{status:'stale'});
  assert.equal(prepare({maxTotalTokens:323,maxCostMicros:0}).request.maxCostMicros,0);
  assert.equal(calls.length,1);
});

test('UTF-8, JSON envelope and node maxima are enforced independently', async () => {
  const {api} = setup({inspect:() => ({...catalog,models:[{...model,maxTokens:9000,contextWindow:200000}]})});
  const selected = (await api.load()).models[0];
  const prepare = changes => api.prepare({model:selected,prompt:'a'.repeat(8192),maxTotalTokens:128000,maxOutputTokens:8192,maxCostMicros:1e9,...changes});
  assert(prepare({}));
  for (const fields of [{prompt:'鱼'.repeat(2731)},{prompt:'"'.repeat(8192)},{maxOutputTokens:8193},{maxTotalTokens:128001}]) assert.throws(() => prepare(fields));
});

test('denial, stale version, malformed or over-budget reads never retry or expose partial text or host errors',async () => {
  const denied = () => { throw new Error('private host error'); };
  for (const overrides of [{start:denied},{start:() => ({stream:'raw'})},{next:denied},...[
    {usage:{...usage,inputTokens:1024}},{usage:{...usage,outputTokens:65}},{usage:{...usage,costMicros:2049}},
    {error:'private error'},{done:1},{delta:null},{offset:0},{offset:65537},{delta:'x'.repeat(65537)},
    {done:false,delta:'',offset:0,usage:undefined}
  ].map(change => ({next:() => ({...frame,...change})}))]) {
    const {api,calls,review} = setup(overrides);
    assert.deepEqual(await api.confirm(await review()),{status:'failed'});
    assert.deepEqual(calls.map(([action]) => action),overrides.start ? ['inspect','start'] : ['inspect','start','next','stop']);
  }
  for (const value of [null,{...usage,costMicros:null}]) {
    const {api,review} = setup({next:() => ({...frame,usage:value})});
    assert.deepEqual(await api.confirm(await review()),{status:'completed',text:'鱼',usage:value});
  }
});

test('cancel during approval and dispose during read release exactly once, ignore late completion',async () => {
  for (const action of ['start','next']) {
    const lock = Promise.withResolvers();
    const {api,review,calls} = setup({[action]:() => lock.promise});
    const run = api.confirm(await review());
    await tick();
    if (action === 'start') api.cancel(); else api.dispose();
    assert.deepEqual(await run,{status:'cancelled'});
    lock.resolve(action === 'start' ? {stream} : frame);
    await tick();
    assert.deepEqual(calls.at(-1),['stop',{stream}]);
    assert.equal(calls.length,action === 'start' ? 3 : 4);
    if (action === 'next') await assert.rejects(api.load());
  }
});

test('scope closure rejects a pending catalog and invalidates prior tickets',async () => {
  const port = new MessageChannel();
  const panel = createClient(port.port1);
  const api = createInference(panel,actions);
  const pending = api.load();
  panel.close();
  await assert.rejects(pending,/catalogUnavailable/);
  await assert.rejects(api.load());
  port.port2.close();
});

test('expiry prevents opening or stops a stalled stream without a second request',async t => {
  t.mock.timers.enable({apis:['Date','setTimeout']});
  const late = Promise.withResolvers();
  const {api,calls,review} = setup({next:() => late.promise});
  const ticket = await review();
  t.mock.timers.tick(inferenceLimits.reviewMs);
  assert.deepEqual(await api.confirm(ticket),{status:'expired'});
  assert.equal(calls.length,1);
  const run = api.confirm(await review());
  await tick();
  t.mock.timers.tick(inferenceLimits.streamMs);
  assert.deepEqual(await run,{status:'expired'});
  late.resolve(frame);
  await tick();
  assert.deepEqual(calls.map(([a]) => a),['inspect','inspect','start','next','stop']);
});

test('a cancelled catalog cannot replace the next revision or its approved model', async () => {
  const old = Promise.withResolvers();
  const revision = 'b'.repeat(64);
  let loads = 0;
  const {api,calls,review} = setup({inspect:() => ++loads === 1 ? old.promise : {...catalog,revision}});
  const pending = api.load();
  api.cancel();
  const ticket = await review();
  old.resolve(catalog);
  await assert.rejects(pending,/catalogUnavailable/);
  assert.equal((await api.confirm(ticket)).status,'completed');
  assert.equal(calls.find(([a]) => a === 'start')[1].revision,revision);
});

test('late failure and cancellation of an earlier stream do not settle a new one', async () => {
  const old = Promise.withResolvers(), current = Promise.withResolvers();
  const second = '22222222-2222-2222-2222-222222222222';
  let attempts = 0;
  const {api,calls,review} = setup({
    start:() => ({stream:++attempts === 1 ? stream : second}),
    next:args => args.stream === stream ? old.promise : current.promise
  });
  const first = api.confirm(await review());
  await tick();
  api.cancel();
  assert.deepEqual(await first,{status:'cancelled'});
  const last = api.confirm(await review());
  await tick();
  old.reject(new Error('old revocation'));
  await tick();
  current.resolve(frame);
  assert.deepEqual(await last,{status:'completed',text:'鱼',usage});
  assert.deepEqual(calls.filter(([a]) => a === 'stop'),[['stop',{stream}]]);
});

test('revocation after transformed partial text discards it and cancels even if cleanup is denied', async () => {
  const {api,calls,review} = setup({
    next:({offset}) => {
      if (offset) throw new Error('revoked');
      return {...frame,delta:'transformed partial',done:false,usage:null};
    },
    stop:() => { throw new Error('revoked'); }
  });
  assert.deepEqual(await api.confirm(await review()),{status:'failed'});
  assert.deepEqual(calls.slice(-2),[['next',{stream,offset:3}],['stop',{stream}]]);
});
