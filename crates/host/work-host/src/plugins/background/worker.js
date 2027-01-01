// Evaluated once inside the isolated worker. Only JSON crosses the process boundary.
(bridge, id) => {
  'use strict'
  const handlers = new Map(), services = new Map(), listeners = new Map(), timers = new Map()
  const tools = new Map()
  const hooks = new Set()
  const topics = new Set(['session.created','session.changed','agent.beforeStart','model.beforeRequest',
    'model.afterResponse','tool.beforeExecute','tool.afterExecute','tool.result','turn.beforeFinish',
    'context.beforeCompact','context.afterCompact','agent.error'])
  let counter = 0
  function send(op, args) {
    const reply = JSON.parse(bridge(JSON.stringify({op, ...args})))
    if ('error' in reply) throw new Error(reply.error)
    return reply.value
  }
  function check(fn) {
    if (typeof fn !== 'function') throw new TypeError('Expected a function')
    return fn
  }
  async function invoke(fn, ...args) { return (await fn?.(...args)) ?? null }
  const work = Object.freeze({
    id,
    on(event, handler) {
      if (!['activate', 'deactivate', 'dispose', 'message', 'job', 'lifecycle', 'signal'].includes(event)) throw new Error('Unknown lifecycle event')
      handlers.set(event, check(handler))
    },
    log(message) { send('log', {message: String(message)}) },
    after(ms, fn) {
      if (!Number.isSafeInteger(ms) || ms < 100 || ms > 86400000 || timers.size >= 64) throw new Error('Invalid worker timer')
      timers.set(++counter, {time: Date.now() + ms, fn: check(fn)})
      return counter
    },
    cancel(timer) { timers.delete(timer) },
    hooks: Object.freeze({
      on(name, handler, {mode = 'observe', priority = 0} = {}) {
        if (!topics.has(name) || !['observe','intercept','transform'].includes(mode) ||
            !Number.isSafeInteger(priority) || Math.abs(priority) > 10000 || hooks.size >= 64)
          throw new Error('Invalid hook or registration limit')
        const item = {name, handler:check(handler), priority, mode}
        hooks.add(item)
        return () => hooks.delete(item)
      }
    }),
    tools: Object.freeze({
      register({name, version, description, signature}, handler) {
        check(handler)
        const registration = send('provide', {name, version, description, signature})
        tools.set(name, {registration, handler})
        return () => {
          if (tools.get(name)?.registration !== registration) return
          send('withdraw', {name, registration})
          tools.delete(name)
        }
      }
    }),
    services: Object.freeze({
      register(name, version, handler, signature = {}) {
        check(handler)
        send('register', {name, version, signature})
        services.set(name, handler)
        return () => {
          if (services.get(name) !== handler) return
          send('unregister', {name})
          services.delete(name)
        }
      },
      discover(provider) { return send('discover', {provider}) },
      resolve(dependencies) {
        const bindings = send('resolve', {dependencies})
        return Object.freeze(bindings.map(binding => binding === null ? null : Object.freeze({
          version: binding.version,
          call(input) { return send('invoke', {binding:binding.id, input}) }
        })))
      },
      call(provider, name, version, input) { return send('call', {provider, name, version, input}) }
    }),
    events: Object.freeze({
      enqueue(peer, name, input) { return send('enqueue', {peer, name, input}) },
      receive(peer, name) { return send('receive', {peer, name}) },
      ack(peer, name, id) { return send('ack', {peer, name, id}) },
      publish(name, input) { return send('publish', {name, input}) },
      subscribe(provider, name, handler) {
        check(handler)
        send('subscribe', {provider, name})
        const key = `${provider}/${name}`
        listeners.set(key, handler)
        return () => {
          if (listeners.get(key) !== handler) return
          send('unsubscribe', {provider, name})
          listeners.delete(key)
        }
      }
    })
  })
  Object.defineProperty(globalThis, 'work', {value: work})
  return async raw => {
    const {kind, caller, name, input, context, transform, intercept, lifecycle} = JSON.parse(raw)
    let value = null
    switch (kind) {
      case 'hook': {
        let current = input
        value = {}
        for (const item of [...hooks].sort((a,b) => a.priority - b.priority)) {
          if (!hooks.has(item) || item.name !== name) continue
          if (item.mode === 'intercept' && !intercept || item.mode === 'transform' && !transform) continue
          const result = await invoke(item.handler, JSON.parse(JSON.stringify(current)), JSON.parse(JSON.stringify(context)))
          if (item.mode === 'intercept' && result === false) { value = {deny:true}; break }
          if (item.mode === 'transform' && result !== null) { current = result; value = {value:result} }
        }
        break
      }
      case 'tool': value = await invoke(tools.get(name)?.handler, input); break
      case 'service': value = await invoke(services.get(name), input, caller); break
      case 'event': await invoke(listeners.get(`${caller}/${name}`), input, caller); break
      case 'tick': {
        const now = Date.now()
        for (const [key, timer] of [...timers]) {
          if (timer.time <= now && timers.delete(key)) await invoke(timer.fn)
        }
        break
      }
      case 'activate':
        value = await invoke(handlers.get('activate'), input)
        if (lifecycle) await invoke(handlers.get('lifecycle'), 'started')
        break
      case 'shutdown':
        try {
          if (lifecycle) {
            if (input) await invoke(handlers.get('lifecycle'), input)
            await invoke(handlers.get('lifecycle'), 'stopping')
          }
        } finally {
          try { await invoke(handlers.get('deactivate')) } finally { await invoke(handlers.get('dispose')) }
        }
        break
      case 'signal': await invoke(handlers.get('signal'))
        break
      case 'lifecycle': await invoke(handlers.get('lifecycle'), input)
        break
      default: value = await invoke(handlers.get(kind), input)
    }
    const wait = timers.size ? Math.min(...[...timers.values()].map(t => t.time)) - Date.now() : null
    return JSON.stringify({value, wait: wait === null ? null : Math.max(0, wait)})
  }
}
