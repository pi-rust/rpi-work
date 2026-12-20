let count = 0
work.on('activate', () => {
  work.services.register('snapshot', '1.0.0', (_, caller) => {
    return work.events.enqueue(caller, 'snapshot', {count})
  }, {input:'null', output:'object'})
  work.services.register('increment', '1.0.0', (_, caller) => {
    count += 1
    work.events.publish('changed', {count, caller})
    return count
  }, {input:'null', output:'number'})
})
