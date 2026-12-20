window.addEventListener('work-ready', ({detail: work}) => {
  const scope = work.scope()
  const output = document.getElementById('output')
  output.textContent = '就绪'
  for (const button of document.querySelectorAll('button')) {
    button.disabled = false
    button.onclick = async () => {
      button.disabled = true
      try {
        const result = button.id === 'status' ? await scope.call('status') : await scope.call('send', {input: button.id})
        output.textContent = JSON.stringify(result, null, 2)
      } catch (error) { output.textContent = error.message }
      finally { button.disabled = false }
    }
  }
})
