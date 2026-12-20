const provider = 'example.counter'
let latest = null
let pending = null
work.on('activate', () => {
  try {
    work.events.subscribe(provider, 'changed', event => { latest = event })
  } catch (error) { work.log(error.message) }
})
work.on('message', action => {
  if (action === 'latest') return latest
  try {
    if (action === 'receive') {
      pending = work.events.receive(provider, 'snapshot')
      return pending
    }
    if (action === 'ack') {
      if (!pending) return {acknowledged: false}
      const acknowledged = work.events.ack(provider, 'snapshot', pending.id)
      pending = null
      return {acknowledged}
    }
    if (action !== 'increment' && action !== 'snapshot') return {error: 'Unknown action'}
    return work.services.call(provider, action, '1.0.0', null)
  } catch (error) { return {error: error.message} }
})
