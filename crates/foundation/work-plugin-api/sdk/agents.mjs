// In-process protocol 1. Keep the graph's record, task and parallelism bounds
// and Team's integer ceiling. Units here are local accounting, never money.
/** Fixed safety ceilings for protocol 1. */
export const agentLimits = Object.freeze({ tasks:20, roles:10, agents:10, steps:8, fields:12,
  parallel:4, text:4096, note:320, units:1_000_000_000, priority:100, score:100 });
const identifier = /^[A-Za-z][A-Za-z0-9_-]{0,31}$/;
const freeze = Object.freeze;
function check(ok, code = 'invalid') {
  if (!ok) throw new Error(code);
}
function integer(value, min, max) {
  return Number.isSafeInteger(value) && value >= min && value <= max;
}
function name(value) {
  return typeof value === 'string' && identifier.test(value) && !Object.hasOwn(Object.prototype, value);
}
function text(value, max) {
  return typeof value === 'string' && value.length <= max &&
    !/[\x00-\x08\x0b-\x1f\x7f\u202a-\u202e\u2066-\u2069]/u.test(value);
}
// Never spread unvalidated objects or read accessors from executor results.
function record(value, fields, code = 'invalid') {
  check(value && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype, code);
  const keys = Reflect.ownKeys(value);
  check(fields ? keys.length === fields.length : integer(keys.length, 1, agentLimits.fields), code);
  const copy = {};
  for (const key of keys) {
    const d = Object.getOwnPropertyDescriptor(value, key);
    check(name(key) && (!fields || fields.includes(key)) && d?.enumerable && Object.hasOwn(d, 'value'), code);
    copy[key] = d.value;
  }
  return freeze(copy);
}
function schema(value) {
  const shape = record(value);
  check(Object.values(shape).every(type => ['string','integer','boolean'].includes(type)), 'schema');
  return shape;
}
function matches(a, b) {
  return Object.keys(a).length === Object.keys(b).length && Object.keys(a).every(k => a[k] === b[k]);
}
function data(value, shape, code) {
  const copy = record(value, Object.keys(shape), code);
  for (const [key, type] of Object.entries(shape)) {
    const v = copy[key];
    check(type === 'string' ? text(v, agentLimits.text) : type === 'integer' ? Number.isSafeInteger(v) :
      typeof v === 'boolean', code);
  }
  return copy;
}
// A child consumes one slot at every ancestor. Only limits are inherited.
function roleTree(roles, parallel) {
  const limits = record(roles);
  check(Object.keys(limits).length <= agentLimits.roles);
  const tree = new Map();
  for (const [role, rule] of Object.entries(limits)) {
    const {limit, parent} = typeof rule === 'number' ? {limit:rule} : record(rule, ['limit','parent']);
    check(integer(limit, 1, parallel) && (typeof rule === 'number' ||
      (name(parent) && Object.hasOwn(limits, parent))), 'role');
    tree.set(role, {limit, parent, lineage:new Set()});
  }
  for (const [role, {lineage}] of tree) {
    for (let key = role; key; key = tree.get(key).parent) {
      check(!lineage.has(key), 'recursive');
      lineage.add(key);
    }
  }
  return tree;
}
function describe(value, limits) {
  const d = record(value, ['protocol','id','version','role','description','units','approval','input','output']);
  check(d.protocol === 1 && name(d.id) && typeof d.version === 'string' &&
    /^(?:0|[1-9]\d{0,5})(?:\.(?:0|[1-9]\d{0,5})){2}$/.test(d.version), 'version');
  check(name(d.role) && limits.has(d.role) && typeof d.approval === 'boolean' &&
    integer(d.units, 1, agentLimits.units) && text(d.description, agentLimits.note) && d.description.trim());
  return freeze({...d, input:schema(d.input), output:schema(d.output)});
}

/** Create a bounded, single-binding queue for trusted local executors. See AGENTS-SDK.md. */
export function createAgentQueue(options) {
  const {parallel, roles, budget, isCurrent, allow, changed} = options;
  const binding = record(options.binding,
    ['node','project','session','plugin','instance','connection','grant']);
  check(Object.values(binding).every(v => text(v, agentLimits.note) && v.trim()));
  check(integer(parallel, 1, agentLimits.parallel) && integer(budget, 0, agentLimits.units));
  const limits = roleTree(roles, parallel);
  check(typeof isCurrent === 'function' && typeof allow === 'function' &&
    (changed === undefined || typeof changed === 'function'));
  const registry = new Map(), jobs = new Set(), running = new Set();
  let closed = false, paused = false, scheduled = false, spent = 0, reserved = 0, sequence = 0;
  let invoking = false;
  const current = j => j.steps[j.index];
  const terminal = j => ['completed','cancelled','failed','revoked'].includes(j.state);
  function schedule() {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      if (live() && !paused) pump();
      changed?.();
    });
  }
  function transition(j, state) {
    j.state = state;
    const {id, version, role} = current(j);
    const charged = j.spent - (j.events.at(-1)?.spent ?? 0);
    j.events.push(freeze({step:j.index, agentId:id, version, role, state, charged, spent:j.spent}));
    schedule();
  }
  function stop(j, state, error) {
    const run = j.run;
    j.run = null;
    reserved -= j.remaining;
    j.remaining = 0;
    j.value = undefined;
    j.score = undefined;
    j.memory.clear();
    j.error = error;
    transition(j, state);
    run?.controller.abort();
  }
  function close() {
    if (closed) return;
    closed = true;
    registry.clear();
    for (const j of jobs) stop(j, 'revoked', 'binding');
    jobs.clear();
    schedule();
  }
  function live() {
    if (!closed) {
      try { if (isCurrent(binding) === true) return !closed; } catch { /* fail closed */ }
      close();
    }
    return false;
  }
  function permitted(d, action) {
    if (!live() || !registry.has(d)) return false;
    try { return allow(binding, d, action) === true && registry.has(d) && live(); }
    catch { return false; }
  }
  function allowed(steps) {
    return steps.every(d => permitted(d, 'discover') && permitted(d, 'execute'));
  }
  function valid(j) {
    if (!jobs.has(j) || j.state === 'revoked') return false;
    if (allowed(j.steps)) return true;
    if (jobs.has(j)) stop(j, 'revoked', 'denied');
    return false;
  }
  function unregister(d) {
    if (!live() || !registry.delete(d)) return false;
    for (const j of jobs) {
      if (j.state !== 'revoked' && j.steps.includes(d)) stop(j, 'revoked', 'registration');
    }
    return true;
  }
  function register(definition, execute) {
    check(live(), 'binding');
    const d = describe(definition, limits);
    check(typeof execute === 'function', 'executor');
    check(registry.size < agentLimits.agents, 'limit');
    check(![...registry.keys()].some(a => a.id === d.id && a.version === d.version), 'duplicate');
    registry.set(d, execute);
    return d;
  }
  function discover() {
    return freeze([...registry.keys()].filter(d => permitted(d, 'discover')));
  }
  function lookup(id, version, input, output) {
    const d = discover().find(a => a.id === id && a.version === version);
    check(d && matches(d.input, schema(input)) && matches(d.output, schema(output)), 'unavailable');
    return d;
  }
  function plan(steps) {
    check(steps.length <= agentLimits.steps, 'limit');
    check(allowed(steps), 'denied');
    const last = steps.at(-1);
    check(!steps.slice(0,-1).some(d => d.id === last.id), 'recursive');
    check(steps.length === 1 || matches(steps.at(-2).output, last.input), 'schema');
    return freeze({
      pipe:next => plan([...steps, next]),
      enqueue:(input, options) => enqueue(steps, input, options)
    });
  }
  function enqueue(steps, input, options) {
    check(!invoking, 'recursive');
    const {priority, budget:cap} = record(options, ['priority','budget']);
    check(integer(priority, 0, agentLimits.priority) && integer(cap, 0, agentLimits.units));
    const value = data(input, steps[0].input, 'input');
    check(allowed(steps), 'denied');
    check(jobs.size < agentLimits.tasks, 'limit');
    const total = steps.reduce((n, d) => n + d.units, 0);
    check(total <= cap && spent + reserved + total <= budget, 'budget');
    const j = {id:++sequence, steps, priority, index:0, value, events:[], spent:0,
      remaining:total, memory:new Map(), run:null};
    reserved += total;
    jobs.add(j);
    ready(j);
    return handle(j);
  }
  function ready(j) {
    transition(j, current(j).approval ? 'approval' : 'queued');
  }
  function charge(j) {
    const amount = current(j).units;
    reserved -= amount;
    j.remaining -= amount;
    spent += amount;
    j.spent += amount;
  }
  function commit(j, output) {
    j.run = null;
    j.value = output;
    if (j.index === j.steps.length - 1) {
      j.memory.clear();
      transition(j, 'completed');
    } else {
      transition(j, 'passed');
      j.index++;
      ready(j);
    }
  }
  // Aborting is advisory. The permit belongs to the actual invocation until
  // settlement, even if a human has already replaced its result.
  async function execute(j) {
    const agent = current(j);
    const run = {role:agent.role, controller:new AbortController()};
    running.add(run);
    j.run = run;
    charge(j);
    transition(j, 'running');
    const owns = () => j.run === run && valid(j) && j.run === run;
    let scratch = j.memory.get(run.role);
    const memory = freeze({
      read() {
        check(owns(), 'expired');
        return scratch;
      },
      write(value) {
        check(text(value, agentLimits.text), 'memory');
        check(owns(), 'expired');
        scratch = value;
      }
    });
    try {
      // Reject direct recursive submission without blocking unrelated async work.
      let response;
      invoking = true;
      try {
        response = registry.get(agent)(j.value, freeze({agent, memory, signal:run.controller.signal}));
      } finally {
        invoking = false;
      }
      const result = await response;
      if (!owns()) return;
      let output;
      try { output = data(result, agent.output, 'output'); }
      catch { if (owns()) stop(j, 'failed', 'output'); return; }
      if (owns()) {
        j.memory.set(run.role, scratch);
        commit(j, output);
      }
    } catch {
      if (owns()) stop(j, 'failed', 'executor');
    } finally {
      running.delete(run);
      schedule();
    }
  }
  function pump() {
    const ordered = [...jobs].sort((a,b) => b.priority - a.priority || a.id - b.id);
    for (const j of ordered) {
      if (closed || paused || running.size >= parallel) return;
      if (j.state !== 'queued' || !valid(j)) continue;
      const {lineage} = limits.get(current(j).role);
      const available = [...lineage].every(group => {
        const used = [...running].filter(r => limits.get(r.role).lineage.has(group)).length;
        return used < limits.get(group).limit;
      });
      if (available) void execute(j);
    }
  }
  function handle(j) {
    function requireStep(index, states, action) {
      check(valid(j) && index === j.index && states.includes(j.state), 'expired');
      check(permitted(current(j), action), 'denied');
    }
    return freeze({
      read() {
        valid(j);
        return freeze({id:j.id, priority:j.priority, step:j.index, agent:current(j), state:j.state,
          error:j.error, spent:j.spent, reserved:j.remaining, score:j.score, events:freeze([...j.events]),
          input:['approval','manual'].includes(j.state) ? j.value : undefined,
          result:j.state === 'completed' ? j.value : undefined});
      },
      approve(index) {
        requireStep(index, ['approval'], 'approve');
        transition(j, 'queued');
      },
      takeOver(index) {
        requireStep(index, ['queued','running'], 'takeOver');
        const run = j.run;
        if (!run) charge(j);
        j.run = null;
        transition(j, 'manual');
        run?.controller.abort();
      },
      supply(index, value) {
        requireStep(index, ['manual'], 'takeOver');
        const output = data(value, current(j).output, 'output');
        requireStep(index, ['manual'], 'takeOver');
        commit(j, output);
      },
      rate(score) {
        requireStep(j.index, ['completed'], 'rate');
        check(integer(score, 0, agentLimits.score), 'score');
        check(j.score === undefined, 'expired');
        j.score = score;
        schedule();
      },
      cancel() {
        if (!valid(j) || terminal(j)) return false;
        stop(j, 'cancelled');
        return true;
      },
      release() {
        check(terminal(j), 'active');
        if (!jobs.delete(j)) return false;
        stop(j, 'revoked', 'released');
        return true;
      }
    });
  }
  return freeze({register, unregister, discover, lookup,
    plan:agent => plan([agent]),
    pause() { check(live(), 'binding'); paused = true; schedule(); },
    resume() { check(live(), 'binding'); paused = false; schedule(); },
    status() {
      if (live()) for (const j of jobs) valid(j);
      return freeze({closed, paused, spent, reserved, running:running.size, retained:jobs.size});
    },
    close
  });
}
