// The build appends this module to the SDK in a single sandboxed entry.
window.addEventListener('work-ready', async ({detail:work}) => {
  const ui = id => document.getElementById(id);
  const root = work.scope();
  let binding, requestId, busy = false;
  function message(value) { ui('state').textContent = value; }
  function update() {
    ui('open').disabled = busy || !!binding;
    ui('read').disabled = busy || !binding;
    ui('release').disabled = busy || !binding;
    ui('query').disabled = busy || !requestId;
  }
  function button(id, action) {
    ui(id).onclick = async () => {
      if (busy) return;
      busy = true;
      update();
      try { await action(); } catch (error) { message(error.message); }
      finally { busy = false; update(); }
    };
  }
  root.onEvent(event => {
    if (event.type === 'theme') {
      for (const [key,value] of Object.entries(event.values)) document.documentElement.style.setProperty(key,value);
    }
  });
  root.slots.declare('preview','chain');
  root.slots.register('preview',{
    select: result => typeof result.text === 'string' ? result.text : null,
    render: (result,{matched}) => result.truncated ? `${matched}\n…` : matched
  });
  root.inject(['session'], child => {
    const {handle} = child.get('session');
    child.on('receipt', receipt => {
      message(({pending:'正在读取',completed:'读取完成',failed:'读取失败',cancelled:'已取消',
        unknown:'执行结果未知，请核对会话',notFound:'没有回执，请核对会话'})[receipt.state]);
      if (receipt.result) ui('content').textContent = child.slots.render('preview',receipt.result,{fallback:''});
    });
    child.subscribe('turns','off',{handle},event => {
      ui('turn').textContent = event.kind === 'reset' ? '订阅已断开，请重新关联' : `回合事件 ${event.kind} · ${event.cursor}`;
    }).catch(error=>{ if (!child.signal.aborted) message(error.message); });
    return () => { ui('turn').textContent = ''; ui('content').textContent = ''; };
  });
  button('open',async()=>{
    const {handle} = await root.call('bind');
    binding = {handle,remove:root.provide('session',{handle})};
    message('已关联');
  });
  button('release',async()=>{
    const {handle,remove} = binding;
    await root.call('release',{handle});
    remove();
    binding = requestId = undefined;
    message('已解除关联');
  });
  async function query() {
    const receipt = await root.call('receipt',{handle:binding.handle,requestId});
    root.emit('receipt',receipt);
  }
  button('query',query);
  button('read',async()=>{
    const {handle} = binding;
    const catalog = await root.call('catalog',{handle});
    const tool = catalog.tools.find(item=>item.name === 'read');
    if (!catalog.supported || !tool) throw new Error('当前运行时或会话不支持 read');
    const id = newRequestId();
    requestId = id;
    ui('content').textContent = '';
    message('等待确认');
    await root.call('read',{handle,requestId:id,generation:catalog.generation,schemaId:tool.schemaId,arguments:{path:'README.md'}});
    await query();
  });
  try {
    const {actions} = await root.call('inspect');
    if (actions.read?.capability !== 'desktop.tools.call') throw new Error('未授权 read');
    message('请选择会话');
    update();
  } catch (error) { message(error.message); }
},{once:true});
