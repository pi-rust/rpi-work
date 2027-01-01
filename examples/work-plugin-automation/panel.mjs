// pack.py embeds this trusted client after workflow.mjs in a single module.
const $ = id => document.getElementById(id);
const labels = {
  title:['Automation','离线工作流'],preset:['Example','示例'],manual:['Manual','手动'],files:['Files · docs/','文件 · docs/'],timer:['Timer','定时'],
  input:['Input lines','输入多行文本'],start:['Start','启动'],stop:['Stop','停止'],run:['Send event','发送事件'],cancel:['Cancel run','取消本次'],
  step:['Single step','单步'],resume:['Continue','继续'],edit:['Edit plan · JSON','编辑计划 · JSON'],apply:['Validate & apply','校验并应用'],reset:['Restore example','恢复示例'],
  instructions:['Apply before starting. Use the graph to toggle breakpoints. Changing example replaces the draft.','启动前请应用草稿。可在图中切换断点。切换示例将替换草稿。'],
  stopped:['Stopped','已停止'],ready:['Listening','监听中'],running:['Running','运行中'],paused:['Paused','已暂停'],completed:['Completed','已完成'],cancelled:['Cancelled','已取消'],failed:['Failed','失败'],
  review:['Awaiting decision','待审批'],delivering:['Sending','发送中'],pending:['Waiting','等待'],done:['Done','完成'],skipped:['Skipped','跳过'],reverted:['Withdrawn','已撤回'],
  invalid:['Invalid plan or event. Check fields and dependencies.','流程或事件无效，请检查字段和依赖。'],unavailable:['Host unavailable. Reopen this panel.','宿主不可用，请重新打开面板。'],
  lost:['Subscription failed or reset. Check access and reopen.','订阅失败或已重置，请检查授权并重新打开。'],busy:['Busy. Event dropped.','运行中，已丢弃新事件。'],
  denied:['Rejected','已驳回'],timeout:['Timed out. Verify any submitted notice.','已超时，请核对已提交通知。'],delivery:['Notice refused or throttled.','通知被拒绝或限流。'],
  callback:['Host call failed. Check the outcome before retrying.','宿主调用失败，重试前请核对结果。'],limit:['Data exceeds the limit.','数据超限。'],
  verify:['Review output','审批结果'],notify:['Send a desktop notice','发送桌面通知'],accept:['Approve once','仅批准本次'],reject:['Reject','驳回'],
  add:['Set breakpoint','设置断点'],remove:['Clear breakpoint','移除断点'],check:['I checked this exact content','我已核对本次内容'],
  manualHint:['Start, send an event and step through the graph.','启动后发送事件，按断点单步执行。'],filesHint:['Start watches docs/ in this local project. Only metadata is used.','启动后监听本机项目 docs/，只处理变更元数据。'],
  timerHint:['Runs only while this panel is active.','仅在此面板激活期间运行。'],settling:['Waiting for subscription receipt…','等待订阅回执…'],
  branch:['Condition','条件'],pause:['Breakpoint','断点'],output:['Output','输出'],entry:['Event','事件']
};
let zh = false, manualLocale = false;
const tr = key => (labels[key] ?? labels.invalid)[zh ? 1 : 0];
const target = 'WorkrPi · example.automation';
const exampleInterval = 10000, bridgeDeadline = 60000, maxPending = 8;
function preset(trigger) {
  const input = {manual:'{{event.text}}',files:'{{event.change}} {{event.paths}}',timer:'{{event.tick}}'}[trigger];
  return {trigger,...(trigger==='timer'?{intervalMs:exampleInterval}:{}),parallel:2,rollback:true,vars:{},
    executors:{clean:['unique','sort','upper'],count:['count'],copy:['trim']},
    roles:Object.fromEntries(['clean','count','copy'].map(k=>[k,{executor:k,template:'{{input}}'}])),
    tasks:[{id:'clean',role:'clean',needs:[],input},{id:'count',role:'count',needs:[],input},
      {id:'report',role:'copy',needs:['clean','count'],input:'{{out.count}} · {{out.clean}}',breakpoint:trigger==='manual'},
      {id:'single',role:'copy',needs:['count'],input:'{{out.count}}',when:{from:'count',equals:'1'}},
      ...(trigger==='timer'?[]:[{id:'desktop',role:'copy',needs:['report','count'],input:'{{out.count}} · '+trigger,effect:'notify'}])]};
}
let graph, engine, activation, snapshot, warning, prompt, feed, expired=false, port, serial=0, sequence=0;
const pending = new Map(), listeners = new Set(), mount = new AbortController();
function element(tag,value) {
  const node = document.createElement(tag); node.textContent = value; return node;
}
function button(key,action) {
  const b = element('button',tr(key));
  b.onclick = event => { if (event.isTrusted) action(); };
  return b;
}
function draw() {
  const locked = !!engine || !!feed || expired;
  const changed = $('draft').value !== JSON.stringify(graph.plan,null,2);
  for (const id of ['source','draft','apply','reset']) $(id).disabled = locked;
  $('start').disabled = locked || changed || !port;
  $('stop').disabled = !engine;
  const activeRun = ['running','paused'].includes(snapshot?.status);
  $('run').disabled = !activation || activeRun;
  $('cancel').disabled = !activeRun;
  $('resume').disabled = $('step').disabled = !snapshot?.pause;
  $('run').hidden = $('inputBox').hidden = graph.plan.trigger !== 'manual';
  $('hint').textContent = tr(graph.plan.trigger+'Hint') + (graph.plan.trigger==='timer' ? ' · '+graph.plan.intervalMs+' ms' : '');
  $('status').textContent = tr(snapshot?.status ?? 'stopped') + (snapshot?.run ? ' · #'+snapshot.run : '');
  const problem = expired ? 'unavailable' : warning || snapshot?.error;
  $('warning').textContent = problem ? tr(problem) : '';
  const map = $('map'); map.replaceChildren();
  for (const layer of graph.layers) {
    const group = element('div',''); group.className = 'layer';
    for (const id of layer) {
      const t = graph.plan.tasks.find(n=>n.id===id), row = snapshot?.nodes.find(n=>n.id===id);
      const cell = element('article',''); cell.className='node'; cell.dataset.node=id;
      cell.dataset.state=row?.status ?? 'pending'; cell.dataset.active=String(snapshot?.pause?.task===id || ['running','review','delivering'].includes(row?.status));
      cell.append(element('small','↓ '+(t.needs.join(' + ') || tr('entry'))),element('strong',id+' · '+tr(cell.dataset.state)),element('small',t.role+' · '+JSON.stringify(graph.plan.executors[graph.plan.roles[t.role].executor])));
      if (t.when) cell.append(element('small',tr('branch')+' · '+t.when.from+' = '+t.when.equals));
      if (t.effect || t.review) cell.append(element('small',tr(t.effect ?? 'verify')));
      if (row?.output) cell.append(element('pre',row.output));
      if (!locked && !changed) cell.append(button(t.breakpoint?'remove':'add',()=>{
        const plan = JSON.parse($('draft').value);
        plan.tasks.find(n=>n.id===id).breakpoint = !t.breakpoint;
        apply(plan);
      }));
      else if(t.breakpoint) cell.append(element('small','● '+tr('pause')));
      group.append(cell);
    }
    map.append(group);
  }
}
function decision() {
  const box = $('approval'); box.replaceChildren(); box.hidden = !prompt;
  if (!prompt) return;
  const current = prompt, r = current.request;
  const label = element('label',tr('check')), tick = document.createElement('input'); tick.type='checkbox'; label.prepend(tick);
  const allow = button('accept',()=>{if (tick.checked && prompt===current) current.finish(true);});
  allow.id='accept'; allow.disabled=true; tick.onchange=()=>{allow.disabled=!tick.checked;};
  const reject = button('reject',()=>current.finish(false)); reject.id='reject';
  box.append(element('strong',tr(r.effect==='notify'?'notify':'verify')+' · #'+r.run+' / '+r.task),element('p',r.target),element('pre',r.text),label,element('br',''),allow,reject);
}
function approve(request,signal) {
  return new Promise(resolve=>{
    const cancel = ()=>finish(false);
    function finish(value) {
      if (prompt?.request!==request) return;
      signal.removeEventListener('abort',cancel); prompt=null; decision(); resolve(value);
    }
    prompt={request,finish}; signal.addEventListener('abort',cancel,{once:true}); decision();
  });
}
function translate() {
  document.documentElement.lang=zh?'zh-CN':'en'; $('language').textContent=zh?'English':'中文';
  for(const el of document.querySelectorAll('[data-t]')) el.textContent=tr(el.dataset.t);
  draw(); decision();
}
function apply(source) {
  try {
    const candidate=inspectWorkflow(source);
    requireThat(['manual','timer','files'].includes(candidate.plan.trigger) && candidate.plan.tasks.every(t=>!t.effect || t.effect==='notify'));
    graph=candidate; $('draft').value=JSON.stringify(graph.plan,null,2); $('source').value=graph.plan.trigger; warning=null;
  } catch { warning='invalid'; }
  draw();
}
// Only these three fixed protocol-1 messages can leave the sandbox.
function request(message) {
  return new Promise((resolve,reject)=>{
    if (!port || expired || pending.size>=maxPending) return reject(new Error('closed'));
    const id=String(++serial), timer=setTimeout(expire,bridgeDeadline);
    pending.set(id,{resolve,reject,timer});
    try { port.postMessage({type:'call',id,...message}); } catch { expire(); }
  });
}
function receive(event) {
  if (expired || event.target!==port) return;
  const m=event.data;
  if(m?.type==='theme') {
    if(!manualLocale) zh=m.locale==='zh-CN';
    const style=document.documentElement.style; style.colorScheme=m.mode==='dark'?'dark':'light';
    for(const key of ['--bg','--fg','--card','--line','--accent','--red']) {
      const color=m.values?.[key];
      if(typeof color==='string' && /^#[a-f\d]{6}([a-f\d]{2})?$/i.test(color)) style.setProperty(key,color);
    }
    translate(); return;
  }
  if(m?.type==='hostState') { for(const listener of [...listeners]) listener(m); return; }
  if(m?.type!=='result') return;
  const item=pending.get(m.id); if(!item) return;
  pending.delete(m.id); clearTimeout(item.timer);
  if(own(m,'error') || !own(m,'value')) item.reject(new Error('refused')); else item.resolve(m.value);
}
function connect(event) {
  if (window===parent || event.source!==parent || event.data?.type!=='rpi-component-init' || event.data.protocol!==1 || event.ports.length!==1) return;
  window.removeEventListener('message',connect); port=event.ports[0]; port.onmessage=receive; port.onmessageerror=expire; draw();
}
function halt() {
  const old=engine; engine=null; activation=null; snapshot=null; old?.dispose(); warning=feed?'settling':null; draw();
}
function expire() {
  if (expired) return;
  expired=true; window.removeEventListener('message',connect); mount.abort(); halt();
  for(const item of pending.values()) { clearTimeout(item.timer); item.reject(new Error('closed')); }
  pending.clear(); listeners.clear(); port?.close(); port=null;
  $('message').value=''; graph=inspectWorkflow(preset('manual')); $('draft').value=''; draw();
}
function start() {
  if (engine || expired || feed || !port) return;
  warning=null;
  const current=createWorkflow(graph.plan,{
    signal:mount.signal,isCurrent:()=>!expired && engine===current && !!port,
    approve,onChange(s){ if(engine===current){snapshot=s;draw();} },
    notify:{target,async invoke(text,signal){
      if (signal.aborted || engine!==current) return false;
      const reply=await request({action:'notice',arguments:{text}});
      return !signal.aborted && engine===current && reply?.shown===true && Object.keys(reply).length===1;
    }}
  });
  engine=current; activation=engine.start();
  if (activation.trigger==='files') {
    warning='settling';
    const handle=watchProject(activation,{
      onEvent(fn){listeners.add(fn);return ()=>listeners.delete(fn);},
      directory:'docs',files:directory=>request({action:'docs',arguments:{directory}}),
      unsubscribe:subscription=>request({action:'release',arguments:{subscription}}),
      onDrop(){if(engine===current){warning='busy';draw();}}
    });
    feed=handle;
    handle.ready.then(ok=>{if(ok && engine===current){warning=null;draw();}});
    handle.closed.then(ok=>{
      if(feed!==handle || expired) return;
      feed=null;
      const reset=engine===current;
      if(reset) halt();
      warning=reset || !ok ? 'lost' : null; draw();
    });
  }
  draw();
}
$('language').onclick=()=>{manualLocale=true;zh=!zh;translate();};
$('source').onchange=$('reset').onclick=()=>apply(preset($('source').value));
$('apply').onclick=()=>apply($('draft').value); $('draft').oninput=draw;
$('start').onclick=e=>{if(e.isTrusted) start();}; $('stop').onclick=halt;
$('cancel').onclick=()=>activation?.cancel();
for(const id of ['step','resume']) $(id).onclick=()=>{if(snapshot?.pause) activation.resume(snapshot.pause,id==='step'?'step':'continue');};
$('run').onclick=e=>{
  if(!e.isTrusted || activation?.trigger!=='manual') return;
  const owner=activation; warning=null;
  owner.emit(++sequence,{kind:'manual',text:$('message').value}).catch(()=>{if(activation===owner){warning='invalid';draw();}});
};
$('message').value='Jade\nAmber\nJade'; apply(preset('manual')); translate();
window.addEventListener('message',connect); window.addEventListener('pagehide',expire,{once:true});
if(parent!==window) parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
