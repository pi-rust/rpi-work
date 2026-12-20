// WorkrPi panel protocol 1. The host grants actions from component.json.
export function createClient(port) {
  const pending = new Map();
  const listeners = new Set();
  const scopes = new Set();
  let sequence = 0;
  let closed = false;
  port.onmessage = ({data}) => {
    if (data?.type === 'hostState' || data?.type === 'theme') {
      for (const listener of listeners) listener(data);
      return;
    }
    if (data?.type !== 'result') return;
    const call = pending.get(data.id);
    if (!call) return;
    pending.delete(data.id);
    clearTimeout(call.timer);
    if (typeof data.error === 'string') call.reject(new Error(data.error));
    else call.resolve(data.value);
  };
  const client = Object.freeze({
    scope() {
      if (closed) throw new Error('Panel closed');
      return panelScope(client, dispose => {
        scopes.add(dispose);
        return () => scopes.delete(dispose);
      });
    },
    call(action, args = {}, timeout = 240000) {
      return new Promise((resolve, reject) => {
        if (closed) throw new Error('Panel closed');
        if (pending.size >= 8) throw new Error('Too many pending requests');
        const id = String(++sequence);
        const timer = setTimeout(() => {
          pending.delete(id);
          reject(new Error('Request timed out. Check the result before retrying.'));
        }, timeout);
        pending.set(id, {resolve, reject, timer});
        try { port.postMessage({type:'call', id, action, arguments:args}); }
        catch (error) { clearTimeout(timer); pending.delete(id); reject(error); }
      });
    },
    onEvent(listener) {
      if (closed) throw new Error('Panel closed');
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    close() {
      if (closed) return;
      closed = true;
      for (const dispose of [...scopes]) {
        try { dispose(); } catch (error) { console.error(error); }
      }
      for (const item of pending.values()) {
        clearTimeout(item.timer);
        item.reject(new Error('Panel closed'));
      }
      pending.clear();
      listeners.clear();
      port.close();
    }
  });
  return client;
}

// A scope owns only in-panel effects. All host operations still use the granted port.
function panelScope(client, attach) {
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
      else if (early.length < 64) early.push(message.value);
      else overflow = true;
    });
    const stop = own(() => {
      off();
      if (id) client.call(unsubscribe, {subscription:id}).catch(() => {});
    });
    try {
      const reply = await client.call(action, args);
      if (!reply?.subscription) throw new Error('Invalid subscription response');
      id = reply.subscription;
      if (signal.aborted) {
        await client.call(unsubscribe, {subscription:id});
        check();
      }
      if (overflow) emit({subscription:id,event:{kind:'reset'}});
      else for (const value of early) emit(value);
      early.length = 0;
      if (ended) stop();
      return Object.freeze({...reply, dispose:stop});
    } catch (error) {
      stop();
      throw error;
    }
  }
  return Object.freeze({
    signal, dispose, onEvent, subscribe,
    effect(setup) {
      check();
      const cleanup = setup(signal);
      if (typeof cleanup !== 'function') throw new TypeError('An effect must return a disposer');
      return own(cleanup);
    },
    child() {
      check();
      return panelScope(client, disposeChild => own(disposeChild));
    },
    async call(action, args, timeout) {
      check();
      const result = await client.call(action, args, timeout);
      check();
      return result;
    }
  });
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
