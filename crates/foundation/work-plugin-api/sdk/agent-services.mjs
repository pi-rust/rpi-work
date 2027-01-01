// Device QuickJS and ESM. The host owns semver, reciprocal grants and binding identity.
const freeze = Object.freeze;
// Match the host dependency batch and agent protocol text bounds. One task = one call.
const MAX_TASKS = 16, MAX_TEXT = 4096;
const kinds = ['string', 'number', 'boolean'];
function check(ok, code = 'invalidAgentContract') {
  if (!ok) throw new Error(code);
}
function identifier(value) {
  check(typeof value === 'string' && value.length <= 64 &&
    value.split('.').every(part => /^[a-z][a-z0-9-]*$/.test(part) && !part.endsWith('-')));
  return value;
}
function scalar(type, value) {
  check(typeof value === type && (type !== 'number' || Number.isFinite(value)) &&
    (type !== 'string' || (value.length <= MAX_TEXT && !/[\ud800-\udfff]/u.test(value))), 'invalidAgentValue');
  return value;
}
function signature({input, output}) {
  check(kinds.includes(input) && kinds.includes(output));
  return freeze({input, output});
}
function key(provider, name) { return provider + '/' + name; }
function bounded(items) {
  check(Array.isArray(items) && items.length > 0 && items.length <= MAX_TASKS);
  return [...items];
}

/** Register a synchronous scalar capability. The host supplies the caller ID. */
export function registerAgent(worker, spec, handler) {
  const {name, version} = spec;
  const shape = signature(spec);
  check(typeof handler === 'function' && typeof version === 'string');
  return worker.services.register(identifier(name), version, (input, caller) =>
    scalar(shape.output, handler(scalar(shape.input, input), identifier(caller))), shape);
}

/** Resolve an explicit list in one authorized batch. No calls during discovery. */
export function resolveAgents(worker, candidates) {
  const seen = new Set();
  const requests = bounded(candidates).map(spec => {
    const {provider, name, versions, optional = false} = spec;
    const id = key(identifier(provider), identifier(name));
    check(!seen.has(id) && typeof optional === 'boolean' && typeof versions === 'string' &&
      /^[\x20-\x7e]{1,128}$/.test(versions));
    seen.add(id);
    return {provider, name, versions, optional, signature:signature(spec)};
  });
  const handles = worker.services.resolve(requests);
  check(Array.isArray(handles) && handles.length === requests.length);
  const entries = new Map();
  const pending = new Set();
  let active = true;
  requests.forEach(({provider, name, optional, signature}, i) => {
    const handle = handles[i];
    if (optional && handle === null) return;
    check(typeof handle?.call === 'function' && typeof handle.version === 'string' &&
      /^[0-9][0-9a-zA-Z.+-]{0,63}$/.test(handle.version));
    const agent = freeze({provider, name, version:handle.version, ...signature});
    entries.set(key(provider, name), {agent, handle});
  });
  function ready() { check(active, 'agentDirectoryClosed'); }
  function search(query = '') {
    ready();
    check(typeof query === 'string' && query.length <= MAX_TEXT);
    return freeze([...entries.values()].map(item => item.agent).filter(agent =>
      key(agent.provider, agent.name).includes(query.trim().toLowerCase())));
  }
  function lookup(provider, name) {
    ready();
    return entries.get(key(identifier(provider), identifier(name)))?.agent ?? null;
  }
  function plan(template, input, budget) {
    ready();
    const tasks = bounded(template);
    check(Number.isSafeInteger(budget) && budget >= tasks.length && budget <= MAX_TASKS, 'agentBudget');
    const assigned = new Map(), loads = new Map();
    for (const {id, name, provider, from} of tasks) {
      identifier(id);
      identifier(name);
      if (provider !== undefined) identifier(provider);
      const parent = from === undefined ? null : assigned.get(identifier(from));
      check(!assigned.has(id) && parent !== undefined, 'invalidAgentDependency');
      // Stable least-assigned choice among compatible, explicitly listed providers.
      let chosen;
      for (const entry of entries.values()) {
        const a = entry.agent;
        if (a.name !== name || (provider !== undefined && provider !== a.provider) ||
            a.input !== (parent ? parent.agent.output : typeof input)) continue;
        if (!chosen || (loads.get(a.provider) ?? 0) < loads.get(chosen.agent.provider)) chosen = entry;
      }
      check(chosen, 'agentUnavailable');
      if (!parent) scalar(chosen.agent.input, input);
      const peer = chosen.agent.provider;
      loads.set(peer, (loads.get(peer) ?? 0) + 1);
      assigned.set(id, {id, from, ...chosen});
    }
    const run = schedule([...assigned.values()], input, cancel => pending.delete(cancel));
    pending.add(run.cancel);
    return run;
  }
  // Bind the workflow's existing reviewAgent slot to one resolved registration.
  // The trusted workflow owner supplies its own approval and lifecycle checks.
  function review(provider, name) {
    const agent = lookup(provider, name);
    check(agent?.input === 'string' && agent.output === 'boolean', 'agentReviewUnavailable');
    return freeze({
      target:key(provider, name) + '@' + agent.version,
      invoke(text, signal) {
        if (!active || signal?.aborted !== false || typeof text !== 'string') return false;
        const run = plan([{id:'review', provider, name}], text, 1);
        return run.step().value === true && signal.aborted === false;
      }
    });
  }
  function close() {
    active = false;
    for (const cancel of pending) cancel();
    entries.clear();
  }
  return freeze({search, lookup, plan, review, close});
}

function schedule(queue, input, release) {
  const outputs = new Map(), receipts = [];
  let status = 'ready';
  function finish(state) {
    status = state;
    queue.length = 0;
    input = undefined;
    outputs.clear();
    release(cancel);
  }
  function cancel() {
    if (status === 'ready' || status === 'running') finish('cancelled');
  }
  function step() {
    check(status === 'ready', 'agentRunInactive');
    const {id, from, agent, handle} = queue.shift();
    status = 'running';
    const result = outcome => {
      const receipt = freeze({id, ...agent, outcome});
      receipts.push(receipt);
      return receipt;
    };
    let value;
    try {
      value = scalar(agent.output, handle.call(from === undefined ? input : outputs.get(from)));
    } catch {
      if (status === 'running') finish('failed');
    }
    // A cancelled or expired binding never feeds a dependent task. Never rebind here.
    if (status !== 'running') return freeze({receipt:result(status)});
    outputs.set(id, value);
    if (queue.length) status = 'ready';
    else finish('completed');
    return freeze({receipt:result('completed'), value});
  }
  return freeze({step, cancel, get status() { return status; },
    get receipts() { return freeze([...receipts]); }});
}
