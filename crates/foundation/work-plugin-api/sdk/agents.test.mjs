import assert from 'node:assert/strict';
import test from 'node:test';
import {setImmediate as tick} from 'node:timers/promises';
import {createAgentQueue} from './agents.mjs';

const binding = {node:'local', project:'sample', session:'session', plugin:'demo',
  instance:'mount', connection:'c1', grant:'g1'};
const settings = {binding, parallel:2, roles:{editor:1, reviewer:1}, budget:100,
  isCurrent:b => Object.keys(binding).every(k => b[k] === binding[k]), allow:() => true};
const text = {text:'string'};
const definition = {protocol:1, id:'clean', version:'1.0.0', role:'editor', description:'Normalize',
  units:2, approval:false, input:text, output:text};
const identity = x => x;
const order = {priority:1, budget:10};
const submit = (plan, value='test', priority=1) => plan.enqueue({text:value}, {...order, priority});
const gate = () => Promise.withResolvers();

test('exact protocol, pinned discovery, closed policy and registration identity', () => {
  const queue = createAgentQueue(settings);
  const original = {...definition, output:{...text}};
  const first = queue.register(original, identity);
  original.output.text = 'integer';
  const next = queue.register({...definition, version:'1.0.1'}, identity);
  assert.deepEqual(queue.discover(), [first,next]);
  assert.equal(queue.lookup('clean','1.0.0',text,text),first);
  assert.throws(() => queue.lookup('clean','latest',text,text), /unavailable/);
  assert.throws(() => queue.lookup('clean','1.0.0',text,{n:'integer'}), /unavailable/);
  assert.throws(() => queue.register(definition, identity), /duplicate/);
  assert.throws(() => queue.register(definition,'script'), /executor/);
  assert.throws(() => queue.plan({...first}), /denied/);
  assert.throws(() => createAgentQueue(settings).plan(first), /denied/);
  assert.throws(() => queue.plan(first).pipe(next), /recursive/);
  for (const invalid of [{protocol:2},{version:'1'},{version:'1.00.0'},{approval:1},{role:'unknown'},
    {input:{}},{output:{k:'script'}},{script:'x'},{tools:['any']},{input:{constructor:'string'}},{units:0}]) {
    assert.throws(() => queue.register({...definition,...invalid}, identity));
  }
  const plan = queue.plan(first);
  assert.equal(queue.unregister(first), true);
  assert.equal(queue.unregister(first), false);
  assert.throws(() => submit(plan), /denied/);
  assert.equal(queue.lookup('clean','1.0.1',text,text), next);
});

test('schema mismatch, accessors, unsupported data and recursion are rejected before dispatch', async () => {
  const queue = createAgentQueue(settings);
  let calls = 0;
  const first = queue.register(definition, x => {calls++; return x;});
  const last = queue.register({...definition,id:'number',input:{n:'integer'}}, identity);
  const middle = queue.register({...definition,id:'middle'},identity);
  const plan = queue.plan(first);
  assert.throws(() => plan.pipe(last), /schema/);
  assert.throws(() => plan.pipe(middle).pipe(first), /recursive/);
  for (const input of [null, {}, [], {text:1},{text:'\u202E'}, {text:'a'.repeat(4097)},
    {text:'ok',extra:false},JSON.parse('{"__proto__":1}'), {get text() {calls++; return 'bad';}}]) {
    assert.throws(() => plan.enqueue(input,order), /input/);
  }
  assert.throws(() => queue.plan(last).enqueue({n:Number.MAX_SAFE_INTEGER+1},order),/input/);
  assert.throws(() => plan.enqueue({text:'ok'},{...order,approved:true}));
  assert.equal(calls,0);
  const bad = queue.register({...definition,id:'bad'}, () => ({get text() {calls++; return 'bad';}}));
  const job = submit(queue.plan(bad).pipe(first));
  const throwing = queue.register({...definition,id:'throws'}, () => {throw new Error('private text');});
  const crash = submit(queue.plan(throwing));
  await tick();
  assert.equal(job.read().error,'output');
  assert.equal(job.read().reserved,0);
  assert.equal(crash.read().error,'executor');
  assert(!JSON.stringify(crash.read()).includes('private text'));
  assert.equal(calls,0);
});

test('per-role FIFO within priority, work-conserving global cap and pause', async () => {
  const queue = createAgentQueue(settings);
  const gates = new Map(), started = [];
  function execute({text}) {
    started.push(text);
    gates.set(text,gate());
    return gates.get(text).promise;
  }
  const edit = queue.plan(queue.register(definition,execute));
  const review = queue.plan(queue.register({...definition,id:'review',role:'reviewer'}, execute));
  queue.pause();
  const low = submit(edit,'low');
  submit(edit,'first',10);
  submit(edit,'second',10);
  submit(review,'review',2);
  await tick();
  assert.deepEqual(started,[]);
  queue.resume();
  await tick();
  assert.deepEqual(started,['first','review']);
  assert.equal(queue.status().running,2);
  queue.pause();
  gates.get('first').resolve({text:'ok'});
  await tick();
  assert.equal(queue.status().running,1);
  assert.equal(low.read().state,'queued');
  queue.resume();
  await tick();
  gates.get('second').resolve({text:'ok'});
  await tick();
  assert.deepEqual(started,['first','review','second','low']);
  gates.get('review').resolve({text:'ok'});
  gates.get('low').resolve({text:'ok'});
  await tick();
  assert.equal(queue.status().running,0);
});

test('full-plan reservation, approval gates, takeover, step checks, audit and single rating', async () => {
  const queue = createAgentQueue({...settings,budget:4});
  let calls = 0;
  const first = queue.register({...definition,approval:true}, () => {calls++;});
  const last = queue.register({...definition,id:'check',approval:true,role:'reviewer',output:{ok:'boolean'}},
    ({text}) => ({ok:text === 'manual'}));
  const plan = queue.plan(first).pipe(last);
  assert.throws(() => plan.enqueue({text:'ok'},{...order,budget:3}), /budget/);
  const job = submit(plan);
  assert.equal(queue.status().reserved,4);
  assert.throws(() => submit(plan), /budget/);
  assert.throws(() => job.takeOver(0), /expired/);
  assert.throws(() => job.supply(0,{text:'skip'}), /expired/);
  assert.equal(job.read().input.text,'test');
  job.approve(0);
  job.takeOver(0);
  assert.throws(() => job.supply(0,{text:1}), /output/);
  job.supply(0,{text:'manual'});
  assert.equal(job.read().input.text,'manual');
  assert.equal(queue.status().reserved,2);
  assert.throws(() => job.approve(0), /expired/);
  job.approve(1);
  await tick();
  assert.equal(calls,0);
  assert.deepEqual(job.read().result,{ok:true});
  assert.deepEqual(job.read().events.map(e => e.state),
    ['approval','queued','manual','passed','approval','queued','running','completed']);
  assert.throws(() => job.rate(101), /score/);
  job.rate(88);
  assert.equal(job.read().score,88);
  assert.throws(() => job.rate(0), /expired/);
  assert(job.release());
  assert.equal(job.read().result,undefined);
  assert.equal(queue.status().retained,0);
  assert.throws(() => submit(plan), /budget/);
});

test('takeover fences late success and scratch writes, cancellation fences rejection and retains real permits', async () => {
  const queue = createAgentQueue({...settings, parallel:1});
  let context, calls = 0;
  const waiting = gate(), late = gate();
  const first = queue.register(definition, (x,ctx) => {
    context = ctx;
    ctx.memory.write('uncommitted');
    return ++calls === 1 ? waiting.promise : late.promise;
  });
  const second = queue.register({...definition,id:'finish'}, (x,ctx) => ({text:ctx.memory.read() ?? x.text}));
  const job = submit(queue.plan(first).pipe(second));
  await tick();
  job.takeOver(0);
  assert(context.signal.aborted);
  assert.throws(() => context.memory.write('late'), /expired/);
  job.supply(0,{text:'manual'});
  await tick();
  assert.equal(job.read().state,'queued');
  assert.equal(queue.status().running,1);
  waiting.resolve({text:'late'});
  await tick();
  assert.equal(job.read().result.text,'manual');
  assert.equal(job.read().spent,4);
  const cancelled = submit(queue.plan(first).pipe(second));
  await tick();
  assert(cancelled.cancel());
  assert(context.signal.aborted);
  assert(!cancelled.cancel());
  assert.equal(queue.status().reserved,0);
  const next = submit(queue.plan(second));
  await tick();
  assert.equal(next.read().state,'queued');
  late.reject(new Error('late'));
  await tick();
  assert.equal(cancelled.read().state,'cancelled');
  assert.equal(next.read().state,'completed');
  assert.equal(queue.status().spent,8);
});

test('per-job role memory, immutable input snapshot and isolated outputs', async () => {
  const queue = createAgentQueue(settings);
  const observed = [];
  const first = queue.register(definition, (input,{memory}) => {
    observed.push(memory.read());
    memory.write(input.text);
    return {text:'hidden'};
  });
  const peer = queue.register({...definition,id:'peer',role:'reviewer'}, (input,{memory}) => {
    observed.push(memory.read());
    return input;
  });
  const last = queue.register({...definition,id:'last'}, (input,{memory}) => ({text:memory.read()}));
  const plan = queue.plan(first).pipe(peer).pipe(last);
  const source = {text:'one'};
  const a = plan.enqueue(source,order);
  source.text = 'two';
  const b = plan.enqueue(source,order);
  await tick();
  assert.deepEqual(observed, Array(4).fill(undefined));
  assert.equal(a.read().result.text,'one');
  assert.equal(b.read().result.text,'two');
  assert.throws(() => { a.read().result.text = 'change'; }, TypeError);
});

test('revoked grants, obsolete connections and old instances reject late success and error', async () => {
  for (const key of Object.keys(binding)) {
    for (const reject of [true,false]) {
      const active = {...binding};
      const queue = createAgentQueue({...settings,isCurrent:b => b[key] === active[key]});
      const delayed = gate();
      const agent = queue.register(definition, () => delayed.promise);
      const job = submit(queue.plan(agent));
      await tick();
      active[key] += '-changed';
      if (reject) delayed.reject(new Error('stale'));
      else delayed.resolve({text:'stale'});
      await tick();
      assert.equal(job.read().state,'revoked');
      assert.equal(job.read().result,undefined);
      assert.equal(job.read().error,'binding');
      active[key] = binding[key];
      assert(queue.status().closed);
      assert.deepEqual(queue.discover(),[]);
      assert.throws(() => queue.register(definition,identity), /binding/);
    }
  }
});

test('same id and version cannot adopt outstanding work across unregister and re-register', async () => {
  const queue = createAgentQueue(settings);
  const delayed = gate();
  const old = queue.register(definition, () => delayed.promise);
  const job = submit(queue.plan(old));
  await tick();
  queue.unregister(old);
  const next = queue.register(definition,identity);
  const current = submit(queue.plan(next));
  delayed.resolve({text:'late'});
  await tick();
  assert.equal(job.read().error,'registration');
  assert.equal(job.read().result,undefined);
  assert.equal(current.read().result.text,'test');
  queue.close();
  assert.equal(current.read().result,undefined);
});

test('authority failure, missing grants and revocation at dispatch and completion fail closed', async () => {
  for (const fail of [() => {throw Error();}, () => Promise.resolve(true), () => undefined]) {
    assert.throws(() => createAgentQueue({...settings,isCurrent:fail}).register(definition,identity), /binding/);
    const denied = createAgentQueue({...settings,allow:fail});
    const d = denied.register(definition,identity);
    assert.deepEqual(denied.discover(),[]);
    assert.throws(() => denied.plan(d), /denied/);
  }
  const grants = new Set(['discover','execute']);
  const queue = createAgentQueue({...settings,allow:(_,d,action) => grants.has(action)});
  const delayed = gate();
  let calls = 0;
  const first = queue.register({...definition,approval:true}, () => {calls++; return delayed.promise;});
  const a = submit(queue.plan(first));
  assert.throws(() => a.approve(0), /denied/);
  grants.add('approve');
  a.approve(0);
  assert.throws(() => a.takeOver(0), /denied/);
  grants.delete('execute');
  await tick();
  assert.equal(a.read().state,'revoked');
  assert.equal(calls,0);
  grants.add('execute');
  const b = submit(queue.plan(first));
  b.approve(0);
  await tick();
  grants.delete('execute');
  delayed.resolve({text:'blocked'});
  await tick();
  assert.equal(b.read().state,'revoked');
  assert.equal(b.read().result,undefined);
  assert.equal(calls,1);
});

test('limits are enforced and retained capacity is reclaimed explicitly', () => {
  for (const invalid of [{parallel:0},{parallel:5},{budget:-1},{roles:{editor:3}},{roles:{}},{binding:{}}]) {
    assert.throws(() => createAgentQueue({...settings,...invalid}));
  }
  const queue = createAgentQueue(settings);
  queue.pause();
  const plan = queue.plan(queue.register(definition,identity));
  for (const priority of [-1,101,1.2]) assert.throws(() => submit(plan,'ok',priority));
  const jobs = Array.from({length:20},() => submit(plan));
  assert.throws(() => submit(plan), /limit/);
  assert.throws(() => jobs[0].release(), /active/);
  assert(jobs[0].cancel());
  assert(jobs[0].release());
  assert.equal(submit(plan).read().state,'queued');
  queue.close();
  assert.equal(queue.status().reserved,0);
});

test('nested team caps constrain siblings, leaving unrelated roles free and rejecting cycles', async () => {
  for (const roles of [{a:{limit:1,parent:'unknown'}},
    {a:{limit:1,parent:'b'},b:{limit:1,parent:'a'}}, {a:{limit:1,parent:'a'}}]) {
    assert.throws(() => createAgentQueue({...settings,roles}), /role|recursive/);
  }
  const roles = {team:1,local:{limit:2,parent:'team'},editor:{limit:1,parent:'local'},
    reviewer:{limit:1,parent:'team'},other:1};
  const queue = createAgentQueue({...settings,roles});
  roles.reviewer.parent = 'other';
  const hold = gate();
  const editor = queue.register(definition, () => hold.promise);
  const sibling = queue.register({...definition,id:'sibling',role:'reviewer'},identity);
  const other = queue.register({...definition,id:'other',role:'other'},identity);
  submit(queue.plan(editor));
  const b = submit(queue.plan(sibling));
  const c = submit(queue.plan(other));
  await tick();
  assert.equal(b.read().state,'queued');
  assert.equal(c.read().state,'completed');
  hold.resolve({text:'ok'});
  await tick();
  assert.equal(b.read().state,'completed');
});

test('no synchronous recursive enqueue, event charges identify the exact role and version', async () => {
  const queue = createAgentQueue(settings);
  const agent = queue.register(definition, x => {
    assert.throws(() => submit(plan), /recursive/);
    return x;
  });
  const reviewer = queue.register({...definition,id:'check',role:'reviewer',version:'2.1.0',units:3},identity);
  const plan = queue.plan(agent).pipe(reviewer);
  const job = submit(plan);
  await tick();
  assert.equal(job.read().state,'completed');
  assert.equal(queue.status().retained,1);
  const charges = job.read().events.filter(e => e.charged);
  assert.deepEqual(charges.map(e => [e.role,e.agentId,e.version,e.charged,e.spent]),[
    ['editor','clean','1.0.0',2,2],['reviewer','check','2.1.0',3,5]
  ]);
  assert.throws(() => { charges[0].spent = 0; }, TypeError);
});
