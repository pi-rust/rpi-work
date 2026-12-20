// This project-only script has no panel and receives no absolute project path.
work.on('activate', async ctx => {
  const key = 'readme'
  while (!ctx.signal.aborted) {
    const [last, file] = await Promise.all([
      ctx.state.get({key}),
      ctx.files.read({path:'README.md'})
    ])
    if (file.sha256 !== last.value?.sha256) {
      const value = {sha256:file.sha256, changedAt:Date.now()}
      await ctx.state.set({key, revision:last.revision, value})
      ctx.log('README updated')
    }
    await ctx.sleep(10000)
  }
})
