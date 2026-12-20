const provider = 'example.counter'
let latest = null
work.on('activate', () => {
  try {
    work.events.subscribe(provider, 'changed', event => { latest = event })
  } catch (error) { work.log(error.message) }
})
work.on('message', action => {
  if (action === 'latest') return latest
  if (action !== 'increment') return {error: 'Unknown action'}
  try {
    return work.services.call(provider, 'increment', '1.0.0', null)
  } catch (error) { return {error: error.message} }
})
