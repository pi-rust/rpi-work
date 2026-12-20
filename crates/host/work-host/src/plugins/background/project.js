// Project scripts run in a separate process. The only external I/O is a checked host queue.
(id, actions) => {
  'use strict'
  const pending = new Map(), timers = new Map(), events = new Set(), aborts = new Set()
  let next = 0, closed = false, ready = false, started = false, failed = false
  let activate, dispose
  const queue = [], logs = []
  const capabilities = Object.freeze([...actions])
  const signal = Object.freeze({
    get aborted() { return closed },
    throwIfAborted() { if (closed) throw new Error('Project worker stopped') },
    addEventListener(name, fn) { if (name === 'abort') aborts.add(fn) },
    removeEventListener(name, fn) { if (name === 'abort') aborts.delete(fn) }
  })
  function log(message) {
    if (logs.length < 16) logs.push(String(message).slice(0, 256))
  }
  function call(action, args = {}, tool) {
    return new Promise((resolve, reject) => {
      signal.throwIfAborted()
      if (!capabilities.includes(action)) throw new Error('Background action not granted')
      if (pending.size >= 8) throw new Error('Too many pending project requests')
      const key = ++next
      queue.push({key, action, args, tool})
      pending.set(key, {resolve, reject})
    })
  }
  function sleep(ms) {
    return new Promise((resolve, reject) => {
      signal.throwIfAborted()
      if (!Number.isSafeInteger(ms) || ms < 50 || ms > 86400000 || timers.size >= 64) throw new Error('Invalid delay or timer limit')
      timers.set(++next,{due:Date.now()+ms, resolve, reject})
    })
  }
  function onEvent(fn) {
    if (typeof fn !== 'function' || events.size >= 32) throw new Error('Invalid event handler or limit')
    events.add(fn)
    return () => events.delete(fn)
  }
  async function* stream(input) {
    const {stream} = await call('desktop.models.stream', input)
    let offset = 0, done = false
    try {
      while (!done) {
        const frame = await call('desktop.models.read', {stream, offset})
        done = frame.done
        if (frame.error) throw new Error(frame.error)
        offset = frame.offset
        if (frame.delta || done) yield frame
        else await sleep(100)
      }
    } finally { if (!done && !closed) await call('desktop.models.cancel', {stream}).catch(()=>{}) }
  }
  const api = {id, capabilities, signal, call, sleep, log, onEvent}
  for (const name of ['sessions','tools','models','state','checkpoints','config','files','git','network','jobs','workspaces','resources','secrets','events','tasks','agent']) {
    const methods = Object.create(null)
    for (const action of capabilities) {
      const [,group,key] = action.split('.')
      if (name === group) methods[key] = action === 'desktop.tools.call' ? (tool,args) => call(action,args,tool) : args => call(action,args)
    }
    if (name === 'models' && methods.stream && methods.read && methods.cancel) methods.streamText = stream
    api[name] = Object.freeze(methods)
  }
  const ctx = Object.freeze(api)
  Object.defineProperty(globalThis,'work',{value:Object.freeze({
    on(name, fn) {
      if (started || typeof fn !== 'function') throw new Error('Register before activation')
      if (name === 'activate' && !activate) activate = fn
      else if (name === 'dispose' && !dispose) dispose = fn
      else throw new Error('Invalid project lifecycle handler')
    }
  })})
  function launch(fn,...args) {
    Promise.resolve().then(()=>fn(...args)).catch(()=>{ if (!closed) failed = true })
  }
  function receive(raw) {
    const frame = JSON.parse(raw)
    if (frame.kind === 'activate') {
      if (!activate || started) throw new Error('Expected one project activation handler')
      started = true
      launch(activate,ctx)
    } else if (frame.kind === 'reply') {
      const entry = pending.get(frame.key)
      if (!pending.delete(frame.key)) throw new Error('Unknown request')
      if (frame.error) entry.reject(new Error(frame.error))
      else entry.resolve(frame.value)
    } else if (frame.kind === 'event') {
      for (const fn of events) launch(fn,frame.event)
    } else if (frame.kind === 'shutdown') {
      closed = true
      for (const fn of aborts) launch(fn)
      for (const job of [...timers.values(),...pending.values()]) job.reject(new Error('Project worker stopped'))
      timers.clear(); pending.clear(); events.clear()
      if (dispose) launch(dispose)
    }
    const now = Date.now()
    for (const [key,timer] of timers) if (timer.due <= now && timers.delete(key)) timer.resolve()
    ready = true
  }
  function flush() {
    if (!ready || failed) throw new Error('Project callback failed')
    ready = false
    const wait = timers.size ? Math.max(0, Math.min(...[...timers.values()].map(t=>t.due))-Date.now()) : null
    return JSON.stringify({calls:queue.splice(0), logs:logs.splice(0), wait})
  }
  return {receive,flush}
}
