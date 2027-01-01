import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createWorkflow} from './workflow.mjs';
import {registerAgent, resolveAgents} from './agent-services.mjs';

const clean = {provider:'demo.a', name:'clean', input:'string', output:'string', versions:'^1'};
const count = {provider:'demo.b', name:'count', input:'string', output:'number', versions:'>=1.1, <2'};
const template = [{id:'a', name:'clean'}, {id:'b', name:'count', from:'a'}];
function fixture() {
  const calls = [], batches = [], items = new Map();
  function add(spec, fn) {
    return registerAgent({services:{register(name, version, handler, signature) {
      const id = spec.provider + '/' + name;
      const item = {version, signature, handler};
      items.set(id, item);
      return () => { if (items.get(id) === item) items.delete(id); };
    }}}, {...spec, version:'1.2.0'}, fn);
  }
  const worker = {services:{resolve(deps) {
    batches.push(deps);
    return deps.map(({provider,name,signature,optional}) => {
      const id = provider + '/' + name;
      const item = items.get(id);
      if (!item && optional) return null;
      assert.deepEqual(signature, item.signature);
      return {version:item.version, call(value) {
        assert.equal(item, items.get(id));
        calls.push(id);
        return item.handler(value, 'demo.client');
      }};
    });
  }}};
  add(clean, (s, caller) => { assert.equal(caller, 'demo.client'); return s.trim(); });
  add(count, s => s.length);
  return {worker, add, calls, batches};
}

test('only explicit compatible pairs appear and no payload crosses during discovery', () => {
  const {worker, calls, batches} = fixture();
  const dir = resolveAgents(worker, [clean, {...count, name:'absent', optional:true}]);
  assert.deepEqual(batches[0][0], {provider:'demo.a', name:'clean', versions:'^1', optional:false,
    signature:{input:'string',output:'string'}});
  assert.deepEqual(calls, []);
  assert.equal(dir.search().length, 1);
  assert.equal(dir.lookup('demo.b', 'count'), null);
  assert.equal(dir.lookup('demo.a', 'clean'), dir.search('CLE')[0]);
  assert.equal(dir.search('DEMO.A')[0].version, '1.2.0');
  assert.throws(() => { dir.search()[0].name = 'other'; });
  assert.throws(() => dir.plan(template, 'input', 2), /Unavailable/);
  assert.deepEqual(calls, []);
});

test('invalid declarations and unavailable or denied resolution never use legacy calls', () => {
  const {worker, batches} = fixture();
  for (const list of [[], Array(17).fill(clean), [clean,clean], ...[
    {input:'json'}, {output:'object'}, {provider:'../bad'}, {name:'test-'}, {versions:'x'.repeat(129)}, {optional:1}
  ].map(p => [{...clean,...p}])]) assert.throws(() => resolveAgents(worker,list));
  assert.equal(batches.length,0);
  for (const resolve of [() => null, () => [], () => [null], () => [{version:'x',call(){}}], () => {throw new Error('denied');}]) {
    assert.throws(() => resolveAgents({services:{resolve}}, [clean]));
  }
  assert.throws(() => resolveAgents({services:{resolve(){ throw new Error('denied'); }}}, [{...clean,optional:true}]), /denied/);
});

test('plan validates inputs, dependencies, provider pins and budget before any execution', () => {
  const {worker, calls} = fixture();
  const dir = resolveAgents(worker, [clean,count]);
  for (const tasks of [[], [...template].reverse(), [template[0],template[0]], [{...template[0],provider:'demo.b'}],
    [{id:'a',name:'count'},template[1]], Array(17).fill(template[0])]) {
    assert.throws(() => dir.plan(tasks,'x',16));
  }
  for (const budget of [1,2.5,17,Infinity]) assert.throws(() => dir.plan(template,'x',budget));
  for (const input of [null,42,{},'x'.repeat(4097),'\ud800']) assert.throws(() => dir.plan(template,input,2));
  const source = structuredClone(template);
  const run = dir.plan(source,'  sample  ',2);
  source[1].name = 'other';
  assert.deepEqual(calls,[]);
  assert.equal(run.step().value,'sample');
  assert.deepEqual(calls,['demo.a/clean']);
  assert.equal(run.status,'ready');
  assert.equal(run.step().value,6);
  assert.equal(run.status,'completed');
  assert.equal(run.receipts.length,2);
  assert.equal(JSON.stringify(run.receipts).includes('sample'),false);
  assert.throws(() => run.receipts.pop());
  assert.throws(() => run.step());
});

test('stable assignment balances independent work and respects an explicit provider', () => {
  const {worker, add, calls} = fixture();
  const second = {...clean, provider:'demo.b'};
  add(second, s => s);
  const dir = resolveAgents(worker, [clean,second]);
  const run = dir.plan([{id:'x',name:'clean'},{id:'y',name:'clean'},{id:'z',name:'clean',provider:'demo.b'}], 'x',3);
  run.step(); run.step(); run.step();
  assert.deepEqual(calls,['demo.a/clean','demo.b/clean','demo.b/clean']);
});

test('withdrawal, replacement, invalid output or transport failure stops the run without retry', () => {
  for (const failure of ['withdraw','replace','wrong','late','transport']) {
    const {worker, add, batches} = fixture();
    const off = add(clean, () => {
      if (failure === 'transport') throw new Error('private details');
      return failure === 'late' ? Promise.resolve('late') : false;
    });
    const run = resolveAgents(worker, [clean,count]).plan(template,'x',2);
    if (failure === 'withdraw') off();
    if (failure === 'replace') add(clean, () => 'new');
    const result = run.step();
    assert.equal(result.receipt.outcome,'failed');
    assert(!('value' in result));
    assert(!JSON.stringify(result).includes('private'));
    assert.throws(() => run.step());
    assert.equal(batches.length,1);
  }
});

test('cancellation and directory disposal drop results including reentrant completion', () => {
  const {worker,add,calls} = fixture();
  let dir;
  add(clean, () => { dir.close(); return 'late'; });
  dir = resolveAgents(worker,[clean,count]);
  const cancelled = dir.plan(template,'x',2);
  cancelled.cancel(); cancelled.cancel();
  assert.throws(() => cancelled.step());
  const waiting = dir.plan(template,'x',2);
  const step = dir.plan(template,'x',2).step();
  assert.equal(step.receipt.outcome,'cancelled');
  assert(!('value' in step));
  assert.equal(waiting.status,'cancelled');
  assert.throws(() => dir.search());
  assert.throws(() => dir.plan(template,'x',2));
  assert.equal(calls.length,1);
});

test('reviewAgent binds one target and only delivers after workflow approval', async () => {
  const {worker,add,calls} = fixture();
  const spec = {...clean, name:'review', output:'boolean'};
  const off = add(spec, text => text === 'approved');
  const dir = resolveAgents(worker, [spec,clean]);
  assert.throws(() => dir.review('demo.a','clean'));
  const reviewAgent = dir.review('demo.a','review');
  assert.equal(reviewAgent.target,'demo.a/review@1.2.0');
  assert.equal(reviewAgent.invoke('approved',AbortSignal.abort()),false);
  let allow = false;
  const controller = new AbortController();
  const workflow = createWorkflow({trigger:'manual',parallel:1,vars:{},executors:{copy:['trim']},
    roles:{copy:{executor:'copy',template:'{{input}}'}},
    tasks:[{id:'check',role:'copy',needs:[],input:'{{event.text}}',effect:'reviewAgent'}]
  }, {signal:controller.signal,isCurrent:()=>true,reviewAgent,approve:req=>allow && req.target === reviewAgent.target});
  const activation = workflow.start();
  const emit = async (seq,text) => (await activation.emit(seq,{kind:'manual',text})).status;
  assert.notEqual(await emit(1,'approved'),'completed');
  assert.equal(calls.length,0);
  allow = true;
  assert.equal(await emit(2,'approved'),'completed');
  assert.equal(await emit(3,'denied'),'failed');
  off();
  assert.equal(await emit(4,'approved'),'failed');
  assert.equal(calls.length,2);
  workflow.dispose();
  dir.close();
  assert.equal(reviewAgent.invoke('approved',controller.signal),false);
});
