// Bundled after work.mjs. Manual clicks and approved tool calls share a handler.
window.addEventListener('work-ready', ({detail: client}) => {
  const output = document.querySelector('output');
  const status = document.querySelector('[role=status]');
  const toggle = document.querySelector('#publish');
  const add = document.querySelector('#add');
  let withdraw;
  const increment = () => { output.value = String(Number(output.value) + 1); };
  add.onclick = increment;
  toggle.onclick = async () => {
    toggle.disabled = true;
    try {
      if (withdraw) {
        await withdraw();
        withdraw = undefined;
      } else {
        withdraw = await registerUiButtons(client, 'publish', [
          {id:'increment', label:add.textContent, onClick:increment}
        ]);
      }
      toggle.textContent = withdraw ? '注销按钮' : '登记按钮';
      status.textContent = withdraw ? '已登记。智能体每次点击都需要你确认。' : '已注销。仍可手动计数。';
    } catch (error) {
      status.textContent = error.message;
    } finally {
      toggle.disabled = false;
    }
  };
  toggle.disabled = false;
  toggle.click();
}, {once:true});
