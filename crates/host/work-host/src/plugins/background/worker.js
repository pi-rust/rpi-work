// Evaluated once inside the isolated worker. Only JSON crosses the process boundary.
(bridge, id) => {
  'use strict'
  const handlers = new Map(), services = new Map(), listeners = new Map(), timers = new Map()
  const tools = new Map()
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
  function invoke(fn, ...args) {
    const value = fn?.(...args)
    if (typeof value?.then === 'function') throw new TypeError('Worker handlers must be synchronous')
    return value ?? null
  }
  const work = Object.freeze({
    id,
    on(event, handler) {
      if (!['activate', 'deactivate', 'dispose', 'message', 'job'].includes(event)) throw new Error('Unknown lifecycle event')
      handlers.set(event, check(handler))
    },
    log(message) { send('log', {message: String(message)}) },
    after(ms, fn) {
      if (!Number.isSafeInteger(ms) || ms < 100 || ms > 86400000 || timers.size >= 64) throw new Error('Invalid worker timer')
      timers.set(++counter, {time: Date.now() + ms, fn: check(fn)})
      return counter
    },
    cancel(timer) { timers.delete(timer) },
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
      call(provider, name, version, input) { return send('call', {provider, name, version, input}) }
    }),
    events: Object.freeze({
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
  return raw => {
    const {kind, caller, name, input} = JSON.parse(raw)
    let value = null
    switch (kind) {
      case 'tool': value = invoke(tools.get(name)?.handler, input); break
      case 'service': value = invoke(services.get(name), input, caller); break
      case 'event': invoke(listeners.get(`${caller}/${name}`), input, caller); break
      case 'tick': {
        const now = Date.now()
        for (const [key, timer] of [...timers]) {
          if (timer.time <= now && timers.delete(key)) invoke(timer.fn)
        }
        break
      }
      case 'shutdown':
        try { invoke(handlers.get('deactivate')) } finally { invoke(handlers.get('dispose')) }
        break
      default: value = invoke(handlers.get(kind), input)
    }
    const wait = timers.size ? Math.min(...[...timers.values()].map(t => t.time)) - Date.now() : null
    return JSON.stringify({value, wait: wait === null ? null : Math.max(0, wait)})
  }
}
