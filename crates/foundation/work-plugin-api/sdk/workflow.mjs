// Standalone protocol-1 panel module. No ambient host, network, storage or code loader.
// Match Agent Graph's offline plan and data bounds. Timer and event bounds are
// admission limits, independent of the desktop's capability checks.
const limits = Object.freeze({tasks:20, roles:10, executors:10, steps:8, vars:16, fields:12,
  needs:6, parallel:4, rounds:8, source:32768, template:2048, text:4096, note:320,
  depth:12, items:512, deadline:60000, minInterval:1000, maxInterval:86400000,
  paths:8, eventBytes:16000, notifyBytes:256, branchBytes:256, early:64});
const own = Object.hasOwn;
const record = v => v !== null && typeof v === 'object' && !Array.isArray(v);
const bytes = s => new TextEncoder().encode(s).length;
class Fault extends Error {
  constructor(code) { super(code); this.code = code; }
}
function requireThat(ok, code='invalid') { if (!ok) throw new Fault(code); }
function text(s, max=limits.text) {
  requireThat(typeof s === 'string' && s.length <= max &&
    !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ud800-\udfff\ufeff]/u.test(s));
  return s;
}
function range(n, min, max) { requireThat(Number.isSafeInteger(n) && n >= min && n <= max, 'limit'); }
function name(s) { requireThat(typeof s === 'string' && /^[A-Za-z][A-Za-z0-9_]{0,31}$/.test(s) && !own(Object.prototype,s) && s !== 'prototype'); }
function shape(v, required, optional=[]) {
  requireThat(record(v) && required.every(k => own(v,k)) && Object.keys(v).every(k => required.includes(k) || optional.includes(k)));
}
function dictionary(v, max, min=1) {
  requireThat(record(v));
  range(Object.keys(v).length,min,max);
  Object.keys(v).forEach(name);
}
// Reject getters, sparse arrays, exotic prototypes and hidden keys before copying.
// Only inert, bounded JSON crosses into a running workflow, even after validation.
function copyData(input) {
  let budget = limits.items;
  function visit(v, depth) {
    requireThat(--budget >= 0 && depth <= limits.depth,'limit');
    if (typeof v === 'string') return text(v);
    if (v === null || typeof v === 'boolean') return v;
    if (typeof v === 'number') {
      requireThat(Number.isFinite(v) && (!Number.isInteger(v) || Number.isSafeInteger(v)));
      return v;
    }
    requireThat(typeof v === 'object');
    const array = Array.isArray(v), proto = Object.getPrototypeOf(v);
    requireThat(array ? proto === Array.prototype : proto === Object.prototype || proto === null);
    const keys = Reflect.ownKeys(v);
    requireThat(keys.length <= limits.items && (!array || keys.length === v.length+1),'limit');
    const out = array ? [] : Object.create(null);
    for (const key of keys) {
      if (array && key === 'length') continue;
      requireThat(!['__proto__','constructor','prototype'].includes(text(key)) && (!array || key === String(out.length)));
      const d = Object.getOwnPropertyDescriptor(v,key);
      requireThat(d?.enumerable && own(d,'value'));
      out[key] = visit(d.value,depth+1);
    }
    return Object.freeze(out);
  }
  return visit(input,0);
}
function parse(s) {
  try { return copyData(JSON.parse(s)); } catch { throw new Fault('json'); }
}
function expand(pattern, lookup) {
  let pos = 0, out = '';
  const literal = s => { requireThat(!s.includes('{{'),'reference'); out = text(out+s); };
  for (const m of pattern.matchAll(/\{\{([A-Za-z0-9_.]+)\}\}/g)) {
    literal(pattern.slice(pos,m.index));
    const value = lookup(m[1]);
    requireThat(typeof value === 'string','reference');
    out = text(out+value);
    pos = m.index+m[0].length;
  }
  literal(pattern.slice(pos));
  return out;
}

// Agent Graph executor vocabulary. Never interpret substitutions a second time.
function checkOperation(op) {
  if (typeof op === 'string') return requireThat(['trim','upper','lower','sort','unique','count','json'].includes(op));
  requireThat(record(op));
  if (op.op === 'add') {
    shape(op,['op','by']); requireThat(Number.isSafeInteger(op.by));
  } else if (op.op === 'wrap' || op.op === 'pick') {
    shape(op,['op','key']); name(op.key);
  } else if (op.op === 'replace') {
    shape(op,['op','find','with']); requireThat(text(op.find,limits.note).length); text(op.with,limits.note);
  } else throw new Fault('operation');
}
function operate(value, op) {
  const lines = () => value.split('\n').map(s => s.trim()).filter(Boolean);
  switch (typeof op === 'string' ? op : op.op) {
    case 'trim': return value.trim();
    case 'upper': return value.toUpperCase();
    case 'lower': return value.toLowerCase();
    case 'sort': return lines().sort().join('\n');
    case 'unique': return [...new Set(lines())].join('\n');
    case 'count': return String(lines().length);
    case 'json': return JSON.stringify(parse(value),null,2);
    case 'wrap': return JSON.stringify({[op.key]:value});
    case 'pick': {
      const data = parse(value);
      requireThat(record(data) && own(data,op.key),'schema');
      return typeof data[op.key] === 'string' ? data[op.key] : JSON.stringify(data[op.key]);
    }
    case 'add': {
      const n = parse(value);
      requireThat(Number.isSafeInteger(n) && Number.isSafeInteger(n+op.by),'number');
      return String(n+op.by);
    }
    case 'replace': {
      const parts = value.split(op.find);
      requireThat(value.length+(parts.length-1)*(op.with.length-op.find.length) <= limits.text,'limit');
      return parts.join(op.with);
    }
    default: throw new Fault('operation');
  }
}
function verify(t, value) {
  requireThat(text(value).trim(),'blank');
  if (t.contains) requireThat(value.includes(t.contains),'contains');
  if (!t.schema) return;
  const data = parse(value);
  requireThat(record(data) && Object.keys(data).length === Object.keys(t.schema).length,'schema');
  for (const [key,type] of Object.entries(t.schema)) {
    const v = data[key];
    const actual = v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v;
    requireThat(own(data,key) && (type === 'integer' ? Number.isSafeInteger(v) : actual === type),'schema');
  }
}

// Fixed projections only. No payload carries an action, principal or approval.
const fields = {
  manual:['text'], timer:['tick'], files:['change','paths'], git:['head','branch','dirty','revision'],
  'pr.status':['status'], 'test.finished':['status'], 'build.finished':['status'],
  'session.opened':[], 'session.closed':[], 'agent.settled':['failed'], 'tool.completed':['name','failed'],
  'budget.exceeded':['spent','budget'], 'data.changed':['key','value'], 'workspace.idle':[],
  'network.restored':[], 'service.failed':['name']
};
// Protocol-1 project and session subscription IDs are host-issued UUIDs.
function checkSubscription(id) {
  requireThat(/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(text(id)),'subscription');
}
function pathPart(path) {
  requireThat(text(path).length && !/[\\:\r\n\t]/.test(path) && path.split('/').every(p => p && p !== '..' && p !== '.'));
}
function checkEvent(raw, kind) {
  const e = copyData(raw);
  shape(e,['kind',...fields[kind]]);
  requireThat(e.kind === kind && bytes(JSON.stringify(e)) <= limits.eventBytes,'event');
  switch (kind) {
    case 'manual': text(e.text); break;
    case 'timer': range(e.tick,1,Number.MAX_SAFE_INTEGER); break;
    case 'files':
      requireThat(['create','modify','remove','change'].includes(e.change) && Array.isArray(e.paths));
      range(e.paths.length,1,limits.paths); e.paths.forEach(pathPart); break;
    case 'git':
      requireThat(e.head === null || /^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(text(e.head)));
      requireThat(e.branch === null || (bytes(text(e.branch)) <= limits.branchBytes && !/\s/.test(e.branch) && e.branch.length));
      requireThat(typeof e.dirty === 'boolean' && /^[a-f0-9]{64}$/.test(text(e.revision))); break;
    case 'pr.status': requireThat(['open','closed','merged','draft'].includes(e.status)); break;
    case 'test.finished': case 'build.finished': requireThat(['passed','failed','cancelled','timeout'].includes(e.status)); break;
    case 'tool.completed': requireThat(e.failed === null || typeof e.failed === 'boolean'); break;
    case 'agent.settled': requireThat(typeof e.failed === 'boolean'); break;
    case 'budget.exceeded': range(e.budget,0,Number.MAX_SAFE_INTEGER); range(e.spent,e.budget+1,Number.MAX_SAFE_INTEGER); break;
    case 'data.changed': name(e.key); text(e.value); break;
  }
  if (own(e,'name')) requireThat(text(e.name,limits.note).trim() && !/\s/.test(e.name));
  return e;
}
const effects = ['notify','saveReport','checkTool','reviewAgent','publishRecord'];

/** Validate the entire graph and return a detached, immutable plan and visual layers. */
export function inspectWorkflow(source) {
  if (typeof source === 'string') text(source,limits.source);
  const p = typeof source === 'string' ? parse(source) : copyData(source);
  requireThat(JSON.stringify(p).length <= limits.source,'limit');
  shape(p,['trigger','parallel','vars','executors','roles','tasks'],['intervalMs','rollback']);
  requireThat(typeof p.trigger === 'string' && own(fields,p.trigger));
  if (p.trigger === 'timer') range(p.intervalMs,limits.minInterval,limits.maxInterval);
  else requireThat(!own(p,'intervalMs'));
  if (own(p,'rollback')) requireThat(typeof p.rollback === 'boolean');
  range(p.parallel,1,limits.parallel);
  dictionary(p.vars,limits.vars,0);
  for (const v of Object.values(p.vars)) text(v,limits.template);
  dictionary(p.executors,limits.executors);
  for (const ops of Object.values(p.executors)) {
    requireThat(Array.isArray(ops)); range(ops.length,1,limits.steps); ops.forEach(checkOperation);
  }
  dictionary(p.roles,limits.roles);
  for (const r of Object.values(p.roles)) {
    shape(r,['executor','template']); name(r.executor); requireThat(own(p.executors,r.executor),'reference');
    expand(text(r.template,limits.template), k => ['task','input','message','upstream'].includes(k) ? '' : undefined);
  }
  requireThat(Array.isArray(p.tasks)); range(p.tasks.length,1,limits.tasks);
  const ids = new Set();
  for (const t of p.tasks) {
    shape(t,['id','role','needs','input'],['repeat','until','when','review','schema','contains','delayMs','timeoutMs','breakpoint','effect']);
    name(t.id); name(t.role);
    requireThat(!ids.has(t.id) && own(p.roles,t.role),'reference'); ids.add(t.id);
    requireThat(Array.isArray(t.needs) && t.needs.length <= limits.needs && new Set(t.needs).size === t.needs.length,'reference');
    t.needs.forEach(name);
    expand(text(t.input,limits.template), k => {
      if (k === 'message' || k === 'event.kind' || (k.startsWith('event.') && fields[p.trigger].includes(k.slice(6))) ||
          (k.startsWith('var.') && own(p.vars,k.slice(4))) || (k.startsWith('out.') && t.needs.includes(k.slice(4)))) return '';
    });
    if (own(t,'when')) {
      shape(t.when,['from','equals']); requireThat(t.needs.includes(t.when.from),'reference'); text(t.when.equals,limits.template);
    }
    if (own(t,'repeat')) range(t.repeat,1,limits.rounds);
    if (own(t,'until')) { requireThat(own(t,'repeat')); text(t.until,limits.template); }
    for (const key of ['review','breakpoint']) if (own(t,key)) requireThat(typeof t[key] === 'boolean');
    for (const key of ['delayMs','timeoutMs']) if (own(t,key)) range(t[key],1,limits.deadline);
    if (own(t,'effect')) requireThat(effects.includes(t.effect),'operation');
    if (own(t,'contains')) requireThat(text(t.contains,limits.template).length);
    if (own(t,'schema')) {
      dictionary(t.schema,limits.fields);
      for (const type of Object.values(t.schema)) requireThat(['string','number','boolean','integer','array','object','null'].includes(type),'schema');
    }
  }
  // Include unreachable, conditional and disconnected components in cycle detection.
  const layers = [], seen = new Set();
  while (seen.size < ids.size) {
    const layer = p.tasks.filter(t => !seen.has(t.id) && t.needs.every(id => seen.has(id))).map(t => t.id);
    requireThat(layer.length,'dependency');
    layers.push(Object.freeze(layer)); layer.forEach(id => seen.add(id));
  }
  return Object.freeze({plan:p,layers:Object.freeze(layers)});
}

function compute(plan, t, event, rows) {
  const role = plan.roles[t.role];
  const result = id => rows.get(id).output;
  const input = expand(t.input,k => {
    if (k === 'message') return '';
    if (k.startsWith('var.')) return plan.vars[k.slice(4)];
    if (k.startsWith('out.')) return result(k.slice(4));
    const value = event[k.slice(6)];
    return typeof value === 'string' ? value : JSON.stringify(value);
  });
  const context = {task:t.id,input,message:'',upstream:t.needs.map(result).join('\n')};
  let output = expand(role.template,k => context[k]);
  let rounds = 0;
  while (rounds < (t.repeat ?? 1)) {
    rounds++;
    for (const op of plan.executors[role.executor]) output = text(operate(output,op));
    if (output === t.until) break;
  }
  requireThat(!own(t,'until') || output === t.until,'loop');
  verify(t,output);
  return {output,rounds};
}

// A single deadline covers delay, review and delivery. Aborting also settles
// the local wait if a delegate never resolves or does not implement cancellation.
async function execute(t, run, check, update, approve, binding) {
  const controller = new AbortController(), signal = controller.signal;
  const deadline = t.timeoutMs ?? limits.deadline;
  const until = performance.now()+deadline;
  const timeout = () => controller.abort(new Fault('timeout'));
  const abort = () => controller.abort(new Fault('cancelled'));
  const timer = setTimeout(timeout,deadline);
  run.signal.addEventListener('abort',abort,{once:true});
  let delay;
  const interrupted = new Promise((_,reject) => signal.addEventListener('abort',() => reject(signal.reason),{once:true}));
  interrupted.catch(() => {}); // A synchronous abort can precede the first wait.
  const guard = () => {
    check();
    if (performance.now() >= until) timeout();
    if (signal.aborted) throw signal.reason;
  };
  const wait = async fn => {
    guard();
    const result = await Promise.race([fn(),interrupted]);
    guard();
    return result;
  };
  try {
    guard();
    if (t.delayMs) await wait(() => new Promise(resolve => { delay = setTimeout(resolve,t.delayMs); }));
    const result = compute(run.plan,t,run.event,run.rows);
    guard();
    if (t.review || t.effect) {
      if (t.effect === 'notify') requireThat(!/[\r\n\t\u2028\u2029]/.test(result.output) && bytes(result.output) <= limits.notifyBytes,'limit');
      const request = Object.freeze({run:run.id,task:t.id,effect:t.effect ?? 'review',target:binding?.target ?? '',text:result.output});
      update('review');
      requireThat(await wait(() => approve(request,signal)) === true,'denied');
      if (t.effect) {
        update('delivering');
        // A prebound local operation accepts just the reviewed text and signal.
        // No action name, path, arguments, grant or retry comes from the plan.
        requireThat(await wait(() => binding.invoke(request.text,signal)) === true,'delivery');
      }
    }
    return result;
  } finally {
    clearTimeout(timer); clearTimeout(delay);
    run.signal.removeEventListener('abort',abort);
    controller.abort(); // Revoke the temporary callback lifetime on every exit.
  }
}

/** Create an inert runner bound to one mount and authorization generation. */
export function createWorkflow(source, {signal,isCurrent,approve,onChange,notify,saveReport,checkTool,reviewAgent,publishRecord}) {
  const graph = inspectWorkflow(source), {plan} = graph;
  requireThat(signal instanceof AbortSignal && !signal.aborted && typeof isCurrent === 'function','stale');
  const bindings = {notify,saveReport,checkTool,reviewAgent,publishRecord};
  for (const t of plan.tasks) {
    if (t.review || t.effect) requireThat(typeof approve === 'function','unsupported');
    if (t.effect) {
      const b = bindings[t.effect];
      requireThat(b && typeof b.invoke === 'function','unsupported');
      const target = text(b.target,limits.note);
      requireThat(target.trim() && !/[\r\n\t\u2028\u2029]/.test(target));
      bindings[t.effect] = Object.freeze({target,invoke:b.invoke});
    }
  }
  let active, running, serial = 0, disposed = false;
  function snapshot(status,run) {
    const nodes = plan.tasks.map(t => Object.freeze({id:t.id,...(run?.rows.get(t.id) ?? {status:'pending'})}));
    return Object.freeze({status,run:run?.id ?? 0,nodes:Object.freeze(nodes),pause:run?.pause ?? null,error:run?.error ?? null});
  }
  let state = snapshot('stopped');
  function publish(next) {
    state = next;
    try { onChange?.(next); } catch { /* Views cannot authorize or break cleanup. */ }
    return next;
  }
  function finish(run,status,error) {
    if (running !== run) return;
    run.error = error ?? null;
    run.pause = null;
    for (const row of run.rows.values()) {
      if (!['done','failed','skipped'].includes(row.status)) row.status = 'cancelled';
    }
    if (status !== 'completed' && plan.rollback) {
      for (const id of run.committed.reverse()) run.rows.set(id,{status:'reverted'});
    }
    running = null;
    const result = active === run.owner ? snapshot(status,run) : snapshot('cancelled');
    run.resolve(result);
    run.wake?.();
    run.controller.abort();
    if (active === run.owner && !running) publish(result);
  }
  function stop() {
    const old = active;
    if (!old) return;
    active = null;
    clearInterval(old.timer);
    if (running) finish(running,'cancelled','cancelled');
    old.controller.abort();
    if (!active) publish(snapshot('stopped'));
  }
  function dispose() {
    disposed = true;
    signal.removeEventListener('abort',dispose);
    stop();
  }
  signal.addEventListener('abort',dispose,{once:true});
  function live(owner) {
    requireThat(active === owner && !disposed,'stale');
    let current = false;
    try { current = isCurrent() === true; } catch { /* fail closed */ }
    if (!current || signal.aborted) dispose();
    requireThat(!disposed && active === owner,'stale');
  }
  async function schedule(run) {
    const {rows,owner} = run;
    const check = () => { live(owner); requireThat(running === run,'cancelled'); };
    const refresh = () => { check(); publish(snapshot('running',run)); check(); };
    let stepping = false;
    while (true) {
      check();
      const ready = [];
      for (const layer of graph.layers) {
        for (const id of layer) {
          const row = rows.get(id);
          if (row.status !== 'pending') continue;
          const t = plan.tasks.find(item => item.id === id);
          if (!t.needs.every(k => ['done','skipped'].includes(rows.get(k).status))) continue;
          if (t.needs.some(k => rows.get(k).status === 'skipped') || (t.when && rows.get(t.when.from).output !== t.when.equals)) {
            row.status = 'skipped';
          } else ready.push(t);
        }
      }
      if (!ready.length) return finish(run,'completed');
      // Breakpoints stop BEFORE dispatch. One human decision or external effect
      // at a time, never in a batch with a sibling that might fail.
      const restricted = t => t.review || t.effect || t.breakpoint;
      if (stepping || ready[0].breakpoint) {
        run.pause = Object.freeze({task:ready[0].id});
        const next = new Promise(resolve => { run.wake = resolve; });
        publish(snapshot('paused',run));
        stepping = await next;
        check();
      }
      const batch = [ready[0]];
      if (!stepping && !restricted(ready[0])) {
        for (const t of ready.slice(1,plan.parallel)) {
          if (restricted(t)) break;
          batch.push(t);
        }
      }
      for (const t of batch) rows.get(t.id).status = 'running';
      refresh();
      const results = await Promise.all(batch.map(async t => {
        try {
          return await execute(t,run,check,status => { rows.get(t.id).status = status; refresh(); },approve,bindings[t.effect]);
        } catch (error) {
          check(); rows.get(t.id).status = 'failed'; throw error;
        }
      }));
      check();
      batch.forEach((t,i) => { rows.set(t.id,{status:'done',...results[i]}); run.committed.push(t.id); });
    }
  }
  function start() {
    requireThat(!active && !disposed,'inactive');
    const owner = {controller:new AbortController(),seq:0};
    active = owner;
    live(owner);
    async function emit(seq,raw) {
      live(owner);
      range(seq,1,Number.MAX_SAFE_INTEGER);
      requireThat(seq > owner.seq,'stale');
      const event = checkEvent(raw,plan.trigger);
      live(owner);
      owner.seq = seq;
      requireThat(!running,'busy');
      const controller = new AbortController();
      const run = {owner,id:++serial,plan,event,controller,signal:controller.signal,committed:[],
        rows:new Map(plan.tasks.map(t => [t.id,{status:'pending'}]))};
      const done = new Promise(resolve => { run.resolve = resolve; });
      running = run;
      schedule(run).catch(error => finish(run,'failed',error instanceof Fault ? error.code : 'callback'));
      return done;
    }
    if (plan.trigger === 'timer') {
      owner.timer = setInterval(() => {
        const tick = owner.seq+1;
        emit(tick,{kind:'timer',tick}).catch(error => { if (error?.code !== 'busy' && active === owner) stop(); });
      },plan.intervalMs);
    }
    const activation = Object.freeze({signal:owner.controller.signal,trigger:plan.trigger,
      emit:plan.trigger === 'timer' ? undefined : emit,
      stop() { if (owner === active) stop(); },
      cancel() { if (owner === active && running) finish(running,'cancelled','cancelled'); },
      resume(ticket,mode='continue') {
        live(owner);
        requireThat(ticket && running?.pause === ticket && (mode === 'continue' || mode === 'step'),'stale');
        running.pause = null;
        running.wake(mode === 'step');
      }});
    publish(snapshot('ready'));
    return activation;
  }
  return Object.freeze({graph,start,stop,dispose,getSnapshot:() => state});
}

/** Bind a protocol-1 desktop project feed. The adapter fixes directory and
 * action IDs. Subscribe only after explicit start. Await closed for release. */
export function watchProject(activation, {onEvent,files,directory,git,unsubscribe,onDrop}) {
  const {trigger,signal} = activation;
  const subscribe = trigger === 'files' ? files : trigger === 'git' ? git : null;
  requireThat(!signal.aborted && typeof subscribe === 'function' && typeof unsubscribe === 'function','unsupported');
  if (trigger === 'files' && directory !== '') pathPart(directory);
  const early = [];
  let subscription, seq = 0, off, lost = false, released;
  const closed = new Promise(resolve => { released = resolve; });
  function close() {
    early.length = 0;
    try { off?.(); } catch { lost = true; }
    off = null;
    if (subscription) {
      const id = subscription;
      subscription = null;
      Promise.resolve().then(() => unsubscribe(id)).then(reply => {
        shape(reply,['removed']); released(reply.removed === true && !lost);
      }).catch(() => released(false));
    }
  }
  function receive(frame) {
    if (signal.aborted || frame?.type !== 'hostState' || frame.field !== 'projectEvent') return;
    try {
      const value = copyData(frame.value);
      shape(value,['subscription','event']);
      requireThat(bytes(JSON.stringify(value.event)) <= limits.eventBytes,'limit');
      if (!subscription) {
        requireThat(early.length < limits.early,'overflow'); early.push(value); return;
      }
      if (value.subscription !== subscription) return;
      requireThat(value.event?.kind !== 'reset','reset');
      if (directory && trigger === 'files') requireThat(value.event.paths.every(p => typeof p === 'string' && (p === directory || p.startsWith(directory+'/'))),'scope');
      activation.emit(++seq,value.event).catch(error => {
        if (signal.aborted) return;
        if (error.code === 'busy') { try { onDrop?.(); } catch {} }
        else activation.stop();
      });
    } catch { activation.stop(); }
  }
  signal.addEventListener('abort',close,{once:true});
  const ready = (async () => {
    try {
      off = onEvent(receive);
      requireThat(typeof off === 'function' && !signal.aborted,'stale');
      const result = copyData(await (trigger === 'files' ? subscribe(directory) : subscribe()));
      shape(result,['subscription']);
      checkSubscription(result.subscription);
      subscription = result.subscription;
      if (signal.aborted) close();
      else for (const value of early.splice(0)) receive({type:'hostState',field:'projectEvent',value});
      return !signal.aborted;
    } catch {
      activation.stop(); close(); released(false); return false;
    }
  })();
  return Object.freeze({ready,closed});
}

/** Subscribe through a disposable PanelScope child. Declare the local aliases
 * runs/tools and release as documented. Never accept handles from plan data. */
export async function watchSession(activation, scope, handle) {
  const {trigger,signal} = activation;
  const agent = trigger === 'agent.settled';
  requireThat((agent || trigger === 'tool.completed') && !signal.aborted,'unsupported');
  checkSubscription(handle);
  const child = scope.child();
  const early = [];
  let cursor;
  const close = () => { early.length = 0; child.dispose(); };
  signal.addEventListener('abort',close,{once:true});
  child.signal.addEventListener('abort',activation.stop,{once:true});
  function receive(raw) {
    if (signal.aborted) return;
    try {
      const e = copyData(raw);
      requireThat(record(e) && e.kind !== 'reset' && bytes(JSON.stringify(e)) <= limits.eventBytes,'reset');
      if (cursor === undefined) {
        requireThat(early.length < limits.early,'overflow'); early.push(e); return;
      }
      range(e.cursor,1,Number.MAX_SAFE_INTEGER);
      if (e.cursor <= cursor) return;
      cursor = e.cursor;
      requireThat(e.runId === null || typeof e.runId === 'string');
      const required = ['kind','cursor','runId'];
      let event;
      if (agent) {
        if (e.kind === 'agent_start' || e.kind === 'agent_end') return;
        shape(e,required,['failed']);
        requireThat(e.kind === 'agent_settled' && (!own(e,'failed') || e.failed === true));
        event = {kind:trigger,failed:e.failed === true};
      } else {
        if (e.kind === 'tool_execution_start') return;
        shape(e,[...required,'name','toolCallId','isError']);
        requireThat(e.kind === 'tool_execution_end' && (e.toolCallId === null || typeof e.toolCallId === 'string'));
        event = {kind:trigger,name:e.name,failed:e.isError};
      }
      activation.emit(cursor,event).catch(error => { if (error.code !== 'busy') activation.stop(); });
    } catch { activation.stop(); }
  }
  try {
    const receipt = await child.subscribe(agent ? 'runs' : 'tools','release',{handle},receive);
    checkSubscription(receipt.subscription);
    range(receipt.cursor,0,Number.MAX_SAFE_INTEGER);
    cursor = receipt.cursor;
    for (const item of early.splice(0)) receive(item);
    return !signal.aborted;
  } catch { activation.stop(); return false; }
}

// Protocol 1 exposes one unnumbered lifecycle stream per mount. Never replace it
// on the same adapter: old frames have no subscription ID to disambiguate them.
const lifecycleOwners = new WeakSet();
const lifecycleTriggers = ['session.opened','session.closed','workspace.idle'];
/** Subscribe once per dedicated mount. Only matching event kinds enter the workflow. */
export function watchLifecycle(activation, adapter) {
  const {trigger,signal} = activation;
  requireThat(lifecycleTriggers.includes(trigger) && !signal.aborted &&
    typeof adapter?.onEvent==='function' && typeof adapter.observe==='function' &&
    !lifecycleOwners.has(adapter),'unsupported');
  lifecycleOwners.add(adapter);
  let seq=0, installed=false, draining=false, lost=false, off, settle;
  const queued=[];
  const closed=new Promise(resolve=>{settle=resolve;});
  function release() {
    queued.length=0;
    try {off?.();} catch {lost=true;}
    off=undefined;
    if (!installed) return;
    installed=false;
    Promise.resolve().then(()=>adapter.observe(false)).then(reply=>{
      shape(reply,['subscribed']);settle(reply.subscribed===false&&!lost);
    }).catch(()=>settle(false));
  }
  function fail() { lost=true;activation.stop(); }
  async function drain() {
    if (draining || !installed || signal.aborted) return;
    draining=true;
    try {
      while (queued.length && !signal.aborted) await activation.emit(queued.shift(),{kind:trigger});
    } catch {fail();} finally {draining=false;}
  }
  function receive(frame) {
    if (signal.aborted || frame?.type!=='hostState'||frame.field!=='lifecycle')return;
    try {
      const batch=copyData(frame.value);
      shape(batch,['events','dropped']);
      requireThat(batch.dropped===0&&Array.isArray(batch.events),'gap');
      range(batch.events.length,1,limits.early);
      for (const row of batch.events) {
        shape(row,['seq','kind']);
        requireThat(Number.isSafeInteger(row.seq)&&row.seq===seq+1&&typeof row.kind==='string'&&
          /^[a-z]+\.[a-zA-Z]+$/.test(row.kind),'gap');
        seq=row.seq;
        if (row.kind===trigger) {
          requireThat(queued.length<limits.early,'overflow');queued.push(seq);
        }
      }
      void drain();
    } catch {fail();}
  }
  signal.addEventListener('abort',release,{once:true});
  const ready=(async()=>{
    try {
      off=adapter.onEvent(receive);
      requireThat(typeof off==='function'&&!signal.aborted);
      const receipt=await adapter.observe(true);
      shape(receipt,['subscribed']);requireThat(receipt.subscribed===true);
      installed=true;
      if(signal.aborted){release();return false;}
      void drain();return !signal.aborted;
    } catch {
      fail();if(off)release();settle(false);return false;
    }
  })();
  return Object.freeze({ready,closed});
}
