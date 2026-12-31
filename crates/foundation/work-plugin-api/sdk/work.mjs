// WorkrPi panel protocol 1. The host grants actions from component.json.
// Match the native bridge's concurrent request limit, including cleanup calls.
const MAX_PENDING_REQUESTS = 8;
const REQUEST_TIMEOUT_MS = 240000;
const EARLY_EVENT_LIMIT = 64;
const STREAM_POLL_MS = 100;

// Opaque sandbox origins can omit randomUUID even when getRandomValues is available.
export function newRequestId() {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  return Array.from(bytes,(byte,i) => ([4,6,8,10].includes(i) ? '-' : '') + byte.toString(16).padStart(2,'0')).join('');
}

// Only desktop palette tokens may be applied to styles, including on older hosts.
const THEME_COLORS = ['--bg','--card','--fg','--muted','--line','--accent','--red','--green','--gold'];
function themeSnapshot(message) {
  const values = {};
  for (const token of THEME_COLORS) {
    const color = message.values?.[token];
    if (typeof color === 'string' && /^#(?:[\da-f]{6}|[\da-f]{8})$/i.test(color)) values[token] = color;
  }
  return Object.freeze({
    id:typeof message.id === 'string' ? message.id : null,
    mode:['dark','light'].includes(message.mode) ? message.mode : null,
    locale:['en','zh-CN'].includes(message.locale) ? message.locale : null,
    values:Object.freeze(values)
  });
}

function translations(theme, catalog, fallback = 'en') {
  if (!['en','zh-CN'].includes(fallback)) throw new TypeError('invalidLocale');
  function lookup(locale,key) {
    const table = catalog[locale];
    if (table && Object.hasOwn(table,key) && typeof table[key] === 'string') return table[key];
  }
  const locale = () => theme.getSnapshot().locale ?? fallback;
  return Object.freeze({
    get locale() { return locale(); },
    tr(key, args = {}) {
      const text = lookup(locale(),key) ?? lookup(fallback,key) ?? key;
      return text.replace(/\{(\w+)\}/g, (placeholder,name) =>
        Object.hasOwn(args,name) ? String(args[name]) : placeholder);
    }
  });
}

// Only fixed outcomes and numeric timings cross the diagnostics boundary.
const RECENT_CALLS = 64;
function clientTimings(check) {
  const now = () => globalThis.performance?.now() ?? Date.now();
  const recent = [];
  let calls = 0, errors = 0, totalMs = 0, peakMs = 0;
  function start() {
    const began = now();
    let finished = false;
    return outcome => {
      if (finished) return;
      finished = true;
      const elapsedMs = Math.max(0, Math.round(now() - began));
      calls++;
      if (outcome !== 'success') errors++;
      totalMs += elapsedMs;
      peakMs = Math.max(peakMs,elapsedMs);
      recent.push({sequence:calls,outcome,elapsedMs});
      if (recent.length > RECENT_CALLS) recent.shift();
    };
  }
  function metrics() {
    check();
    return {calls,errors,totalMs,peakMs};
  }
  function clear() {
    recent.length = calls = errors = totalMs = peakMs = 0;
  }
  return {start,clear,metrics,exportDiagnostics:() => JSON.stringify({schema:1,...metrics(),recent})};
}

export function createClient(port) {
  const pending = new Map();
  const releases = [];
  const listeners = new Set();
  const scopes = new Set();
  let sequence = 0;
  let closed = false;
  function checkOpen() {
    if (closed) throw new Error('Panel closed');
  }
  const timings = clientTimings(checkOpen);
  let snapshot = themeSnapshot({});
  const theme = Object.freeze({
    getSnapshot() { checkOpen(); return snapshot; },
    subscribe(listener) {
      const stop = client.onEvent(event => {
        if (event.type === 'theme') listener(snapshot);
      });
      try { listener(snapshot); } catch (error) { stop(); throw error; }
      return stop;
    }
  });
  // Only cleanup for already granted subscriptions may wait for a free slot.
  // Ordinary calls still fail immediately at capacity.
  function flushReleases() {
    while (!closed && releases.length && pending.size < MAX_PENDING_REQUESTS) {
      const {action, subscription} = releases.shift();
      client.call(action, {subscription}).catch(() => {});
    }
  }
  function release(action, subscription) {
    if (closed) return;
    releases.push({action, subscription});
    flushReleases();
  }
  port.onmessage = ({data}) => {
    if (closed) return;
    if (data?.type === 'theme') snapshot = themeSnapshot(data);
    if (data?.type === 'hostState' || data?.type === 'theme') {
      // A listener can replace its module while handling this very event.
      for (const entry of [...listeners]) {
        if (!listeners.has(entry)) continue;
        const {listener} = entry;
        try { listener(data); } catch { console.error('panelEventFailed'); }
      }
      return;
    }
    if (data?.type !== 'result') return;
    const call = pending.get(data.id);
    if (!call) return;
    pending.delete(data.id);
    clearTimeout(call.timer);
    call.finish(typeof data.error === 'string' ? 'rejected' : 'success');
    if (typeof data.error === 'string') call.reject(new Error(data.error));
    else call.resolve(data.value);
    flushReleases();
  };
  const client = Object.freeze({
    theme,
    i18n(catalog,fallback) { checkOpen(); return translations(theme,catalog,fallback); },
    metrics:timings.metrics,
    exportDiagnostics:timings.exportDiagnostics,
    clearDiagnostics() { checkOpen(); timings.clear(); },
    scope() {
      checkOpen();
      return panelScope(client, release, dispose => {
        scopes.add(dispose);
        return () => scopes.delete(dispose);
      });
    },
    call(action, args = {}, timeout = REQUEST_TIMEOUT_MS) {
      return new Promise((resolve, reject) => {
        checkOpen();
        const finish = timings.start();
        if (pending.size >= MAX_PENDING_REQUESTS) {
          finish('busy');
          throw new Error('Too many pending requests');
        }
        const id = String(++sequence);
        const timer = setTimeout(() => {
          pending.delete(id);
          finish('timeout');
          reject(new Error('Request timed out. Check the result before retrying.'));
          flushReleases();
        }, timeout);
        pending.set(id, {resolve, reject, timer, finish});
        try { port.postMessage({type:'call', id, action, arguments:args}); }
        catch (error) { clearTimeout(timer); pending.delete(id); finish('transport'); reject(error); }
      });
    },
    onEvent(listener) {
      checkOpen();
      const entry = {listener};
      listeners.add(entry);
      return () => listeners.delete(entry);
    },
    close() {
      if (closed) return;
      closed = true;
      for (const dispose of [...scopes]) {
        try { dispose(); } catch { console.error('panelCleanupFailed'); }
      }
      for (const item of pending.values()) {
        clearTimeout(item.timer);
        item.reject(new Error('Panel closed'));
      }
      pending.clear();
      releases.length = 0;
      listeners.clear();
      timings.clear();
      snapshot = null;
      port.close();
    }
  });
  return client;
}

// A scope owns only in-panel effects. All host operations still use the granted port.
function panelScope(client, release, attach, group = createGroup()) {
  const controller = new AbortController();
  const effects = new Set();
  const {signal} = controller;
  function check() {
    if (signal.aborted) throw new Error('Scope disposed');
  }
  function own(cleanup) {
    const stop = () => {
      if (effects.delete(stop)) cleanup();
    };
    effects.add(stop);
    if (signal.aborted) stop();
    return stop;
  }
  function dispose() {
    if (signal.aborted) return;
    controller.abort();
    const errors = [];
    for (const stop of [...effects].reverse()) {
      try { stop(); } catch (error) { errors.push(error); }
    }
    if (errors.length) throw new AggregateError(errors, 'Panel cleanup failed');
  }
  own(attach(dispose));
  function onEvent(listener) {
    check();
    return own(client.onEvent(listener));
  }
  async function subscribe(action, unsubscribe, args, listener) {
    check();
    const early = [];
    let id, overflow = false, ended = false;
    const handle = args.handle;
    function emit(value) {
      if (ended || signal.aborted || value.subscription !== id) return;
      if (value.event.kind === 'reset') {
        ended = true;
        stop();
      }
      listener(value.event);
    }
    const off = onEvent(message => {
      if (message.type !== 'hostState' || message.field !== 'sessionEvent' ||
          message.value?.handle !== handle) return;
      if (id) emit(message.value);
      else if (early.length < EARLY_EVENT_LIMIT) early.push(message.value);
      else overflow = true;
    });
    const stop = own(() => {
      off();
      if (id) release(unsubscribe, id);
    });
    try {
      const reply = await client.call(action, args);
      if (!reply?.subscription) throw new Error('Invalid subscription response');
      id = reply.subscription;
      if (signal.aborted) {
        release(unsubscribe, id);
        check();
      }
      if (overflow) emit({subscription:id,event:{kind:'reset'}});
      else for (const value of early) emit(value);
      early.length = 0;
      check();
      if (ended) stop();
      return Object.freeze({...reply, dispose:stop});
    } catch (error) {
      stop();
      throw error;
    }
  }
  function child({isolated = false} = {}) {
    check();
    return panelScope(client, release, disposeChild => own(disposeChild), isolated ? createGroup() : group);
  }
  return Object.freeze({
    signal, dispose, onEvent, subscribe, child,
    modules:moduleRegistry(check,own,child),
    ...localContext(group,check,own,child),
    effect(setup) {
      check();
      const cleanup = setup(signal);
      if (typeof cleanup !== 'function') throw new TypeError('An effect must return a disposer');
      return own(cleanup);
    },
    async call(action, args, timeout) {
      check();
      const result = await client.call(action, args, timeout);
      check();
      return result;
    }
  });
}

// Only factories already bundled into this archive can be activated here.
// Configuration is passed to the module, never included in the public directory.
function moduleRegistry(check, own, child) {
  const modules = new Map();
  function stop(entry) {
    const old = entry.active;
    entry.active = undefined;
    old?.scope.dispose();
  }
  function change(entry, operation) {
    if (entry.changing) throw new Error('Module change already in progress');
    entry.changing = true;
    try { return operation(); } finally { entry.changing = false; }
  }
  return Object.freeze({
    define({name, version, requires = [], setup}) {
      check();
      if (typeof name !== 'string' || !name || typeof version !== 'string' || !version ||
          typeof setup !== 'function' || !Array.isArray(requires) || requires.some(s=>typeof s !== 'string' || !s)) {
        throw new TypeError('Invalid module');
      }
      const entry = modules.get(name) ?? {versions:new Map()};
      if (entry.versions.has(version)) throw new Error('Duplicate module version');
      modules.set(name,entry);
      entry.versions.set(version,{setup,requires:[...requires]});
      return own(() => {
        entry.versions.delete(version);
        if (!entry.versions.size) modules.delete(name);
        if (entry.active?.version === version) stop(entry);
      });
    },
    activate(name, version, config) {
      check();
      const entry = modules.get(name);
      const definition = entry?.versions.get(version);
      if (!definition) throw new Error('Unknown module version');
      return change(entry,() => {
        stop(entry);
        check();
        if (!entry.versions.has(version)) throw new Error('Module removed');
        const scope = child();
        const active = {scope,version,running:false};
        entry.active = active;
        try {
          scope.inject(definition.requires, ctx => {
            ctx.effect(() => () => { active.running = false; });
            const cleanup = definition.setup(ctx,config);
            active.running = !ctx.signal.aborted;
            return cleanup;
          });
        } catch (error) {
          stop(entry);
          throw error;
        }
        // A disposer obtained before a reload cannot stop the new instance.
        return () => { if (entry.active === active) change(entry,()=>stop(entry)); };
      });
    },
    list() {
      check();
      return [...modules].map(([name,entry])=>({name,versions:[...entry.versions.keys()],
        active:entry.active?.version ?? null, running:entry.active?.running ?? false}));
    }
  });
}

// Local modules share only the current scope tree, never host grants or ports.
function createGroup() {
  const services = new Map();
  const dependencies = new Map();
  const events = new Map();
  const resources = resourceRegistry();
  function refresh(name) {
    const waiting = dependencies.get(name);
    if (!waiting) return;
    const errors = [];
    for (const update of [...waiting]) {
      try { update(); } catch (error) { errors.push(error); }
    }
    if (errors.length) throw new AggregateError(errors, 'Service update failed');
  }
  function get(name) { return services.get(name)?.value; }
  return {services, dependencies, events, resources, refresh, get, slots:new Map()};
}

function localContext(group, check, own, child) {
  const {services, dependencies, events, refresh} = group;
  function listeners(name) {
    check();
    return [...(events.get(name) ?? [])];
  }
  function handled(value) { return value != null && value !== false; }
  function inject(names, setup) {
    check();
    const required = [...new Set(names)];
    let active, removed = false;
    function update() {
      if (removed) return;
      // A cleanup can synchronously replace the service before the next
      // consumer runs. Compare registrations even when their values match.
      if (active && required.some((name,i) => services.get(name) !== active.bindings[i])) {
        const old = active;
        active = undefined;
        old.scope.dispose();
      }
      if (!removed && !active && required.every(name => services.has(name))) {
        const scope = child();
        active = {scope, bindings:required.map(name => services.get(name))};
        try {
          const dispose = setup(scope);
          if (dispose != null) {
            if (typeof dispose !== 'function') throw new TypeError('Expected synchronous module setup');
            if (scope.signal.aborted) dispose();
            else scope.effect(() => dispose);
          }
        } catch (error) {
          if (active?.scope === scope) active = undefined;
          scope.dispose();
          throw error;
        }
      }
    }
    for (const name of required) {
      if (!dependencies.has(name)) dependencies.set(name, new Set());
      dependencies.get(name).add(update);
    }
    const stop = own(() => {
      removed = true;
      for (const name of required) {
        const waiting = dependencies.get(name);
        waiting.delete(update);
        if (!waiting.size) dependencies.delete(name);
      }
      active?.scope.dispose();
    });
    try { update(); } catch (error) { stop(); throw error; }
    return stop;
  }
  function provide(name, value) {
    check();
    if (value === undefined || services.has(name)) throw new Error('Invalid or duplicate service');
    services.set(name, {value});
    const remove = own(() => { services.delete(name); refresh(name); });
    try { refresh(name); } catch (error) { remove(); throw error; }
    return remove;
  }
  return {
    slots: localSlots(group,check,own,provide,inject),
    provide(name,value) {
      if (typeof name !== 'string' || !name) throw new TypeError('Invalid service name');
      return provide(name,value);
    },
    get(name) { check(); return group.get(name); },
    inject,
    on(name, handler) {
      check();
      const set = events.get(name) ?? new Set();
      const item = {handler, live:true};
      set.add(item);
      events.set(name,set);
      return own(() => {
        item.live = false;
        set.delete(item);
        if (!set.size) events.delete(name);
      });
    },
    emit(name, ...args) {
      for (const item of listeners(name)) if (item.live) item.handler(...args);
    },
    bail(name, ...args) {
      for (const item of listeners(name)) {
        if (!item.live) continue;
        const result = item.handler(...args);
        if (handled(result)) return result;
      }
    },
    async serial(name, ...args) {
      for (const item of listeners(name)) {
        check();
        if (!item.live) continue;
        const result = await item.handler(...args);
        check();
        if (item.live && handled(result)) return result;
      }
    },
    async waterfall(name, input, last) {
      const items = listeners(name);
      async function invoke(index) {
        check();
        while (items[index] && !items[index].live) index++;
        if (index === items.length) return last(input);
        const item = items[index];
        let called = false, finished = false;
        try {
          const value = await item.handler(input, () => {
            if (!item.live || called || finished) throw new Error('Inactive or repeated next()');
            called = true;
            return invoke(index + 1);
          });
          check();
          if (!item.live) throw new Error('Listener disposed');
          return value;
        } finally { finished = true; }
      }
      const result = await invoke(0);
      check();
      return result;
    },
    resources: group.resources.bind(check,own)
  };
}

// Renderer-neutral composition inside a single trusted panel document. Native
// cross-archive placements are always resolved by the desktop slot registry.
function localSlots(group, check, own, provide, inject) {
  const slots = group.slots;
  const key = name => {
    if (typeof name !== 'string' || !name) throw new TypeError('Invalid slot name');
    if (!slots.has(name)) slots.set(name,Symbol(name));
    return slots.get(name);
  };
  const lookup = name => {
    check();
    const slot = group.get(key(name));
    if (!slot) throw new Error(`Undeclared slot ${name}`);
    return slot;
  };
  return Object.freeze({
    declare(name, mode) {
      check();
      if (!['single','list','keyed','chain','hoc'].includes(mode)) throw new TypeError('Invalid slot mode');
      return provide(key(name),{mode,entries:new Set(),sequence:0});
    },
    inject(name, setup) { return inject([key(name)],setup); },
    register(name, definition) {
      const slot = lookup(name);
      const entry = {order:0,priority:0,...definition,sequence:++slot.sequence};
      if (typeof entry.render !== 'function' || !Number.isFinite(entry.order) ||
          !Number.isFinite(entry.priority) ||
          (['list','hoc'].includes(slot.mode) && (!entry.id || typeof entry.id !== 'string')) ||
          (slot.mode === 'keyed' && typeof entry.key !== 'string') ||
          (slot.mode === 'chain' && typeof entry.select !== 'function')) {
        throw new TypeError('Invalid slot entry');
      }
      slot.entries.add(entry);
      return own(() => slot.entries.delete(entry));
    },
    render(name, props, {entryKey,only,fallback} = {}) {
      const {mode,entries} = lookup(name);
      // A selector or renderer may withdraw another contribution, or replace
      // the entire outlet. A ranked snapshot must never revive old callbacks.
      function live(entry) {
        check();
        return entries.has(entry) && group.get(key(name))?.entries === entries;
      }
      const ranked = [...entries].sort((a,b)=>a.priority-b.priority || a.sequence-b.sequence);
      if (mode === 'chain') {
        for (const entry of ranked) {
          if (!live(entry)) continue;
          const matched = entry.select(props);
          if (matched != null && live(entry)) return entry.render(props,{matched});
        }
        return fallback;
      }
      if (mode === 'keyed' || mode === 'single') {
        const entry = ranked.find(item=>mode==='single' || item.key === entryKey);
        return entry ? entry.render(props,{}) : fallback;
      }
      const cells = new Map();
      for (const entry of ranked) {
        if (mode === 'hoc' && entry.key !== undefined && entry.key !== entryKey) continue;
        if (mode === 'list' && only !== undefined && only !== entry.id) continue;
        const current = cells.get(entry.id);
        if (!current || (mode==='hoc' && current.key === undefined && entry.key !== undefined)) {
          cells.set(entry.id,entry);
        }
      }
      if (!cells.size) return fallback;
      const items = [...cells.values()].sort((a,b)=>a.order-b.order ||
        (mode === 'hoc' ? a.priority-b.priority : 0) || a.sequence-b.sequence);
      if (mode === 'list') {
        const results = [];
        for (const entry of items) {
          if (live(entry)) results.push(entry.render(props,{}));
        }
        return results;
      }
      const layer = index => {
        check();
        while (index < items.length && !live(items[index])) index++;
        if (index === items.length) return fallback;
        const entry = items[index];
        let used = false;
        return entry.render(props,{children() {
          if (used || !live(entry)) {
            throw new Error('Inactive or repeated slot children');
          }
          used = true;
          return layer(index+1);
        }});
      };
      return layer(0);
    }
  });
}

// Addresses are opaque keys. No URL is fetched and no filesystem path is opened.
function resourceRegistry() {
  const providers = new Map(), records = new Map();
  const none = Object.freeze({status:'none'});
  const loading = Object.freeze({status:'loading'});
  function protocolOf(address) {
    try {
      const url = new URL(address);
      if (url.protocol === 'workrpi-resource:' && !url.username && !url.password && !url.port) {
        return url.hostname.toLowerCase();
      }
    } catch { /* A non-resource address has no provider. */ }
  }
  function publish(row, snapshot) {
    row.snapshot = Object.freeze(snapshot);
    for (const notify of [...row.holds]) {
      if (row.snapshot !== snapshot) break;
      if (!row.holds.has(notify)) continue;
      try { notify(snapshot); } catch { console.error('resourceListenerFailed'); }
    }
  }
  async function read(row, provider, signal) {
    try {
      for await (const frame of provider.open(row.address,{signal})) {
        if (signal.aborted) return;
        if (frame.ok === true) publish(row,{status:'live',value:frame.value});
        else if (frame.ok === false) publish(row,{status:'failed',value:row.snapshot.value,failure:frame.failure});
        else throw new TypeError('Invalid resource frame');
        if (signal.aborted) return;
      }
    } catch (failure) {
      if (!signal.aborted) publish(row,{status:'failed',value:row.snapshot.value,failure});
    }
  }
  function reset(row) {
    const previous = row.controller;
    const provider = providers.get(row.protocol);
    const controller = provider ? new AbortController() : undefined;
    row.controller = controller;
    previous?.abort();
    if (row.controller !== controller || !row.holds.size) return;
    publish(row,provider ? loading : none);
    if (controller && !controller.signal.aborted) void read(row,provider,controller.signal);
  }
  function changed(protocol) {
    for (const row of [...records.values()]) {
      if (row.protocol === protocol && row.holds.size) reset(row);
    }
  }
  return {bind(check,own) {
    const sources = new Map();
    own(() => sources.clear());
    function subscribe(address, protocol, listener) {
      check();
      let row = records.get(address);
      if (!row) {
        row = {address, protocol, holds:new Set()};
        records.set(address,row);
      }
      const notify = value => listener(value);
      row.holds.add(notify);
      const stop = own(() => {
        row.holds.delete(notify);
        if (!row.holds.size) {
          records.delete(address);
          row.controller?.abort();
        }
      });
      if (row.holds.size === 1) reset(row);
      else {
        try { listener(row.snapshot); } catch (error) { stop(); throw error; }
      }
      return stop;
    }
    function source(address) {
      check();
      if (sources.has(address)) return sources.get(address);
      const protocol = protocolOf(address);
      const view = Object.freeze({
        getSnapshot() {
          check();
          return records.get(address)?.snapshot ?? (providers.has(protocol) ? loading : none);
        },
        subscribe(listener) { return subscribe(address, protocol, listener); }
      });
      sources.set(address,view);
      return view;
    }
    return Object.freeze({
      register(provider) {
        check();
        const {protocol} = provider;
        if (typeof protocol !== 'string' || !/^[a-z][a-z0-9-]*$/.test(protocol) || typeof provider.open !== 'function' || providers.has(protocol)) {
          throw new Error('Invalid or duplicate resource provider');
        }
        providers.set(protocol,provider);
        const remove = own(() => { providers.delete(protocol); changed(protocol); });
        changed(protocol);
        return remove;
      },
      source,
      pin(address, signal) {
        check();
        if (signal.aborted) return;
        const release = subscribe(address, protocolOf(address), () => {});
        const stop = own(() => { signal.removeEventListener('abort',stop); release(); });
        if (signal.aborted) stop();
        else signal.addEventListener('abort',stop,{once:true});
      }
    });
  }};
}

if (typeof window !== 'undefined' && window !== parent) {
  function connect(event) {
    if (event.source !== parent || event.data?.type !== 'rpi-component-init' ||
        event.data.protocol !== 1 || event.ports.length !== 1) return;
    window.removeEventListener('message', connect);
    const work = createClient(event.ports[0]);
    window.addEventListener('pagehide', () => work.close(), {once:true});
    window.dispatchEvent(new CustomEvent('work-ready', {detail:work}));
  }
  window.addEventListener('message', connect);
  parent.postMessage({type:'rpi-component-ready', protocol:1}, '*');
}

// Read on demand and release the host stream when a consumer stops early.
export async function* streamText(panel, actions, input, signal) {
  signal?.throwIfAborted();
  const {stream} = await panel.call(actions.stream, input);
  let offset = 0;
  let complete = false;
  let cancellation;
  function cancel() {
    if (!complete) cancellation ??= panel.call(actions.cancel, {stream}).catch(() => {});
  }
  signal?.addEventListener('abort', cancel, {once:true});
  try {
    for (;;) {
      signal?.throwIfAborted();
      const frame = await panel.call(actions.read, {stream, offset});
      signal?.throwIfAborted();
      complete = frame.done;
      if (frame.error) throw new Error(frame.error);
      if (!Number.isSafeInteger(frame.offset) || frame.offset < offset ||
          (frame.delta && frame.offset === offset)) throw new Error('Invalid model cursor');
      offset = frame.offset;
      if (frame.delta || complete) yield frame;
      if (complete) break;
      if (!frame.delta) await new Promise(resolve => setTimeout(resolve, STREAM_POLL_MS));
    }
  } finally {
    signal?.removeEventListener('abort', cancel);
    cancel();
    await cancellation;
  }
}

// The entire button set belongs to one mounted panel. An older disposer must
// never clear the next registration, even if both sets reused the same IDs.
const uiSets = new WeakMap();
const publishing = new WeakSet();
export async function registerUiButtons(client, action, buttons) {
  const handlers = new Map();
  const items = buttons.map(({id, label, onClick}) => {
    if (typeof onClick !== 'function' || handlers.has(id)) throw new TypeError('Expected unique buttons with click handlers');
    handlers.set(id, onClick);
    return {id, label};
  });
  // One replacement at a time. Late replies cannot replace a newer listener.
  if (publishing.has(client)) throw new Error('UI registration already pending');
  publishing.add(client);
  let registration;
  try {
    ({registration} = await client.call(action, {items}));
    if (!registration || typeof registration !== 'string') throw new Error('Missing UI registration');
  } finally {
    publishing.delete(client);
  }
  uiSets.get(client)?.stop();
  const stop = client.onEvent(event => {
    if (event.type !== 'hostState' || event.field !== 'uiControl' ||
        event.value?.registration !== registration) return;
    handlers.get(event.value.id)?.();
  });
  const entry = {stop};
  uiSets.set(client, entry);
  let pending;
  return async () => {
    if (uiSets.get(client) !== entry) return;
    // Stop local callbacks immediately. A failed withdrawal may be retried with
    // the same identity, and its late completion must leave a successor intact.
    stop();
    pending ??= client.call(action, {items:[], expected:registration}).finally(() => {
      pending = undefined;
    });
    await pending;
    if (uiSets.get(client) === entry) uiSets.delete(client);
  };
}

// Reject lossy JSON conversions before either a write or a service dispatch.
// Sort object keys so host map ordering does not affect migration readback.
const CLIENT_JSON_DEPTH = 64;
function copyJson(value, depth = 0) {
  if (Number.isInteger(value) && !Number.isSafeInteger(value)) throw new TypeError('invalidJson');
  if (value === null || typeof value === 'boolean' || typeof value === 'string' || Number.isFinite(value)) return value;
  if (typeof value !== 'object' || depth >= CLIENT_JSON_DEPTH) throw new TypeError('invalidJson');
  if (Array.isArray(value)) {
    if (Object.keys(value).length !== value.length) throw new TypeError('invalidJson');
    return Array.from(value,item => copyJson(item,depth+1));
  }
  const proto = Object.getPrototypeOf(value);
  if (proto && Object.getPrototypeOf(proto)) throw new TypeError('invalidJson');
  return Object.fromEntries(Object.keys(value).sort().map(key => [key,copyJson(value[key],depth+1)]));
}

// Limits shared with desktop.state.transaction. Reserve one item for the schema.
const STATE_ITEMS = 32, STATE_BYTES = 16 * 1024, STATE_KEY_BYTES = 96;
function utf8Length(value) { return encodeURIComponent(value).replace(/%../g,'x').length; }
function migrationFailure(code) { return Object.assign(new Error(code),{code}); }

// Work exclusively in the current grant's state namespace. An explicit import
// by the host must precede migration when upgrading to a different archive.
export async function migrateState(panel, {get,transaction}, {keys,versionKey,steps,verify}) {
  if (!Array.isArray(keys)) throw migrationFailure('invalidPlan');
  const names = [versionKey,...keys];
  if (typeof get !== 'string' || typeof transaction !== 'string' || !get || !transaction || get === transaction ||
      !keys.length || names.length > STATE_ITEMS ||
      names.some(k => typeof k !== 'string' || !k || /[\u0000-\u001f\u007f-\u009f]/.test(k) || utf8Length(k)>STATE_KEY_BYTES) ||
      new Set(names).size !== names.length || !Array.isArray(steps) || steps.some(fn=>typeof fn !== 'function') ||
      (verify !== undefined && typeof verify !== 'function')) throw migrationFailure('invalidPlan');
  const plan = [...steps];
  async function read(revision) {
    const values = Object.create(null);
    for (const key of names) {
      let row;
      try { row = await panel.call(get,{key}); } catch { throw migrationFailure('readFailed'); }
      if (!Number.isSafeInteger(row?.revision) || row.revision < 0 || typeof row.found !== 'boolean' ||
          (!row.found && row.value !== null)) throw migrationFailure('invalidState');
      revision ??= row.revision;
      if (revision !== row.revision) throw migrationFailure('conflict');
      if (row.found) values[key] = row.value;
    }
    try { return {revision,values:copyJson(values)}; } catch { throw migrationFailure('invalidState'); }
  }
  function request(revision,values) {
    const remove = names.filter(key => !Object.hasOwn(values,key));
    const args = {revision,values,remove};
    if (!Number.isSafeInteger(revision+1) || utf8Length(JSON.stringify(args)) > STATE_BYTES) {
      throw migrationFailure('transactionLimit');
    }
    return args;
  }
  async function commit(args, failure) {
    // Never infer the outcome of a write from free-form host errors or retry it.
    try {
      const reply = await panel.call(transaction,args);
      if (reply?.revision !== args.revision+1) throw migrationFailure(failure);
      const current = await read(reply.revision);
      if (JSON.stringify(current.values) !== JSON.stringify(args.values)) throw migrationFailure(failure);
      return current;
    } catch { throw migrationFailure(failure); }
  }
  const before = await read();
  const draft = copyJson(before.values);
  const from = Object.hasOwn(draft,versionKey) ? draft[versionKey] : 0;
  delete draft[versionKey];
  if (!Number.isSafeInteger(from) || from < 0) throw migrationFailure('invalidState');
  if (!Object.keys(draft).length) throw migrationFailure('missingState');
  if (from > plan.length) throw migrationFailure('downgrade');
  if (from === plan.length) return {changed:false,version:from,revision:before.revision};
  try {
    for (const step of plan.slice(from)) {
      if (await step(draft) !== undefined) throw migrationFailure('stepFailed');
    }
    if (!Object.keys(draft).length || Object.keys(draft).some(k => k === versionKey || !names.includes(k))) {
      throw migrationFailure('stepFailed');
    }
  } catch { throw migrationFailure('stepFailed'); }
  let next;
  try { next = copyJson({...draft,[versionKey]:plan.length}); } catch { throw migrationFailure('stepFailed'); }
  const rollback = request(before.revision+1,before.values);
  const saved = await commit(request(before.revision,next),'commitUnconfirmed');
  if (verify) {
    delete saved.values[versionKey];
    let accepted = false;
    try { accepted = await verify(saved.values) === true; } catch { /* Explicit verification failed. */ }
    if (!accepted) {
      await commit(rollback,'rollbackUnconfirmed');
      throw migrationFailure('rolledBack');
    }
  }
  return {changed:true,version:plan.length,revision:saved.revision};
}

// Device worker only. The host rechecks both peer grants on each operation.
const SERVICE_LIMIT = 32;
function serviceId(value) {
  return typeof value === 'string' && value.length <= 64 &&
    value.split('.').every(part => /^[a-z][a-z0-9-]*$/.test(part) && !part.endsWith('-'));
}
function serviceVersion(value) {
  if (typeof value !== 'string' || value.length > 64) return false;
  const match = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([\w.-]+))?(?:\+([\w.-]+))?$/.exec(value);
  if (!match) return false;
  const valid = id => /^[a-zA-Z0-9-]+$/.test(id);
  return (!match[4] || match[4].split('.').every(id=>valid(id) && !/^0\d+$/.test(id))) &&
    (!match[5] || match[5].split('.').every(valid));
}
export function createServiceClient(worker) {
  const failure = code => ({ok:false,code});
  function discover(provider) {
    if (!serviceId(provider)) return failure('invalidRequest');
    if (typeof worker?.services?.discover !== 'function') return failure('unsupported');
    let catalog;
    try { catalog = worker.services.discover(provider); } catch { return failure('discoveryFailed'); }
    if (!catalog || typeof catalog !== 'object' || Array.isArray(catalog)) return failure('invalidCatalog');
    let entries;
    try { entries = Object.entries(copyJson(catalog)); } catch { return failure('invalidCatalog'); }
    if (entries.length > SERVICE_LIMIT || entries.some(([name,v])=>!serviceId(name) || !serviceVersion(v))) {
      return failure('invalidCatalog');
    }
    return {ok:true,services:Object.freeze(Object.fromEntries(entries))};
  }
  function call(provider,name,version,input) {
    if (!serviceId(name) || !serviceVersion(version)) return failure('invalidRequest');
    if (typeof worker?.services?.call !== 'function') return failure('unsupported');
    let args;
    try { args = copyJson(input); } catch { return failure('invalidRequest'); }
    const result = discover(provider);
    if (!result.ok) return result;
    if (!Object.hasOwn(result.services,name)) return failure('missingService');
    const available = result.services[name];
    if (available !== version) return {ok:false,code:'versionMismatch',available};
    try { return {ok:true,value:copyJson(worker.services.call(provider,name,version,args))}; }
    catch { return failure('callFailed'); }
  }
  return Object.freeze({discover,call});
}
