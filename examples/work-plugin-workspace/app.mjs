window.addEventListener('work-ready', async ({detail:panel}) => {
  const scope = panel.scope()
  const status = document.querySelector('#status')
  const notes = document.querySelector('#notes')
  try {
    if (!notes) {
      scope.onEvent(event => {
        if (event.field !== 'projectEvent') return
        const data = event.value.event
        status.textContent = data.kind === 'git' ? [data.branch || 'HEAD', data.head || '暂无提交', data.dirty ? '有修改' : '干净'].join(' · ') : '请重新打开面板'
      })
      await scope.call('git', {})
      return
    }
    const key = 'notes'
    const {values} = await scope.call('config', {})
    document.querySelector('#label').textContent = values.label
    let {revision, value} = await scope.call('get', {key})
    notes.value = value || ''
    status.textContent = '仅保存在当前项目的本机插件配置中'
    const save = document.querySelector('#save')
    notes.disabled = save.disabled = false
    save.onclick = async () => {
      save.disabled = true
      const text = notes.value
      try {
        const next = await scope.call('set', {key, value:text, revision})
        revision = next.revision
        status.textContent = text === notes.value ? '已保存' : '还有未保存的更改'
      } catch (error) { status.textContent = error.message }
      finally { save.disabled = false }
    }
  } catch (error) { status.textContent = error.message }
})
