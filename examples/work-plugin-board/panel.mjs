// This example has no background activity. Data calls start only from trusted clicks.
const el=id=>document.getElementById(id);
const words={title:['Project board','项目看板'],language:['中文','English'],focus:['Focus','专注'],restore:['Restore layout','还原布局'],
  home:['Overview','概览'],board:['Tasks','任务'],back:['Back','后退'],forward:['Forward','前进'],close:['Close tab','关闭页签'],
  load:['Load / refresh','读取或刷新'],start:['Load this project to begin.','读取本机项目后开始。'],
  hint:['Local, non-sensitive tasks only. Refresh to see other windows.','仅限本机非敏感任务。其他窗口的更改需刷新。'],
  loading:['Reading…','读取中…'],ready:['Loaded','已读取'],saving:['Saving…','保存中…'],saved:['Saved','已保存'],
  error:['Unavailable or changed. Check access and reload to verify before editing.','操作未确认或版本已变化。请检查授权，刷新核实后再编辑。'],
  todo:['Planned','待办'],doing:['Active','进行中'],done:['Done','已完成'],total:['Total','合计'],add:['New task','新任务'],
  list:['List','列表'],lanes:['Columns','分栏'],filter:['Search tasks','搜索任务'],empty:['No matches','暂无匹配'],
  name:['Task title','任务标题'],stage:['Stage','阶段'],review:['Review change','预览更改'],save:['Confirm save','确认保存'],
  cancel:['Cancel','取消'],limit:['Invalid task or size limit reached.','任务无效或超限。'],missing:['Task no longer exists.','任务已不存在。'],
  open:['Open in new tab','在新页签打开'],version:['Version','版本'],tabLimit:['Close a tab to open another.','请先关闭一个页签。']};
let zh=false,manual=false,app,store,snapshot,busy=false,reviewing=false,status='start',currentPage;
const tr=k=>words[k][Number(zh)];
const stages=['todo','doing','done'];
const node=(tag,text='')=>{const n=document.createElement(tag);n.textContent=text;return n;};
function button(id,text,action,disabled=false) {
  const b=node('button',text);b.id=id;b.disabled=disabled;
  b.onclick=e=>{if(e.isTrusted&&b.isConnected&&!b.disabled)action();};return b;
}
function tell(key){status=key;el('status').textContent=tr(key);el('status').dataset.failed=String(['error','limit','tabLimit'].includes(key));}
function move(action,value){if(!busy&&!reviewing)app.move(action,value);}
function chrome(){
  document.documentElement.lang=zh?'zh-CN':'en';
  for(const id of ['title','language','hint'])el(id).textContent=tr(id);
  el('focus').textContent=tr(document.body.classList.contains('focus')?'restore':'focus');
  tell(status);
  const {tabs,active,back,forward}=currentPage.navigation,locked=busy||reviewing;
  el('nav').replaceChildren(button('back',tr('back'),()=>move('back'),locked||!back),button('forward',tr('forward'),()=>move('forward'),locked||!forward),
    button('home',tr('home'),()=>move('visit','/home'),locked),button('board',tr('board'),()=>move('visit','/tasks'),locked),
    button('load',tr('load'),()=>run('loading',()=>store.reload()),locked));
  el('tabs').replaceChildren(...tabs.map((path,i)=>{
    const title=path==='/home'?tr('home'):path==='/tasks'?tr('board'):snapshot?.rows.find(row=>path==='/tasks/'+row.id)?.title??'…';
    const b=button('tab'+i,`${i+1} · ${title}`,()=>move('select',i),locked);b.setAttribute('aria-current',String(active===i));return b;
  }),button('close',tr('close'),()=>move('close',active),locked||tabs.length===1));
  el('language').disabled=locked;
  el('meter').textContent=snapshot?`${tr('version')} ${snapshot.version} · ${tr('total')} ${snapshot.rows.length} · ${tr('done')} ${snapshot.rows.filter(r=>r.stage==='done').length}`:'';
}
async function run(state,operation) {
  if(busy)return;
  busy=true;reviewing=false;el('review').hidden=true;el('review').replaceChildren();tell(state);render();
  try {await operation();tell(state==='loading'?'ready':'saved');}
  catch {tell('error');}
  finally {busy=false;if(!currentPage.scope.signal.aborted)render();}
}
function review(row) {
  const base=snapshot,old=base.rows.find(r=>r.id===row.id);
  if(!scalar(row.title)||!row.title.trim()||(!old&&base.rows.length>=workspaceLimits.rows)){tell('limit');return;}
  const rows=old?base.rows.map(r=>r===old?row:r):[...base.rows,row];
  if(new TextEncoder().encode(JSON.stringify(rows)).length>workspaceLimits.bytes){tell('limit');return;}
  reviewing=true;render();const pane=el('review');pane.hidden=false;
  const describe=r=>`${r.title} · ${tr(r.stage)}`;
  pane.replaceChildren(node('strong',`${tr('review')} · ${tr('version')} ${base.version}`),node('p',`${old?describe(old):tr('add')} → ${describe(row)}`),
    button('save',tr('save'),()=>run('saving',()=>store.commit(base,rows))),button('cancel',tr('cancel'),()=>{reviewing=false;pane.hidden=true;pane.replaceChildren();render();el('name').value=row.title;el('stage').value=row.stage;el('name').focus();}));
  el('cancel').focus();
}
function localize(){
  const title=el('name')?.value,stage=el('stage')?.value;
  render();
  if(title!==undefined&&el('name')){el('name').value=title;el('stage').value=stage;}
}
function editor(row) {
  const box=node('section'),line=node('div'),name=node('input'),stage=node('select');line.className='row';
  name.id='name';name.maxLength=100;name.value=row?.title??'';name.placeholder=tr('name');name.setAttribute('aria-label',tr('name'));
  stage.id='stage';stage.setAttribute('aria-label',tr('stage'));
  for(const key of stages)stage.add(new Option(tr(key),key));stage.value=row?.stage??'todo';
  line.append(name,stage,button('preview',tr('review'),()=>review({id:row?.id??newRequestId(),title:name.value.trim(),stage:stage.value})));
  box.append(node('strong',row?tr('name'):tr('add')),line);return box;
}
function render(){
  chrome();const body=el('page');body.replaceChildren();
  if(!snapshot||busy||reviewing)return;
  const page=currentPage;
  if(page.path==='/home'){
    for(const key of stages){
      const {total}=store.query({where:{stage:key}});
      const row=node('section');row.append(node('strong',`${tr(key)} · ${total}`));
      const bar=node('progress');bar.max=Math.max(snapshot.rows.length,1);bar.value=total;bar.style.width='100%';row.append(bar);body.append(row);
    }
    return;
  }
  if(page.id){const r=snapshot.rows.find(r=>r.id===page.id);body.append(r?editor(r):node('p',tr('missing')));return;}
  const filter=node('input'),tools=node('div'),lanes=node('div');tools.className='row';filter.id='filter';filter.placeholder=tr('filter');
  filter.setAttribute('aria-label',tr('filter'));filter.maxLength=100;filter.value=page.state.search??'';
  let list=page.state.list??false;
  const layout=button('layout','',()=>{list=!list;draw();});
  function draw(){
    if(page.scope.signal.aborted)return;
    const search=filter.value.replace(/[\x00-\x1f\x7f]/g,'');page.save({search,list});page.state={search,list};
    layout.textContent=tr(list?'lanes':'list');lanes.className=list?'lanes list':'lanes';lanes.replaceChildren();
    for(const key of stages){
      const {total,rows}=store.query({search,where:{stage:key},order:'title'});
      const lane=node('section');lane.dataset.stage=key;lane.append(node('strong',`${tr(key)} · ${total}`));
      if(!total)lane.append(node('p',tr('empty')));
      for(const row of rows){
        const card=node('article'),path='/tasks/'+row.id;
        const open=button('open-'+row.id,'＋',()=>page.navigation.tabs.length<workspaceLimits.tabs?move('open',path):tell('tabLimit'));
        open.setAttribute('aria-label',tr('open'));card.append(button('visit-'+row.id,row.title,()=>move('visit',path)),open);lane.append(card);
      }
      lanes.append(lane);
    }
  }
  filter.oninput=draw;tools.append(filter,layout);body.append(editor(),tools,lanes);draw();
}
window.addEventListener('work-ready',({detail:client})=>{
  const root=client.scope();
  store=createCollection(root,{key:'board',schema:{title:'string',stage:'string'},
    read:async args=>{
      const raw=await root.call('load',args);
      if(raw?.found)ensure(Array.isArray(raw.value)&&raw.value.every(r=>stages.includes(r?.stage)&&typeof r?.title==='string'&&r.title.trim()&&r.title.length<=100));
      return raw;
    },write:args=>root.call('save',args)});
  const mount=page=>{
    currentPage={...page};
    return store.bind(page.scope,value=>{snapshot=value;render();});
  };
  app=createWorkspace(root,{'/home':mount,'/tasks':mount,'/tasks/:id':mount},'/home');
  el('focus').onclick=()=>{document.body.classList.toggle('focus');chrome();};
  el('language').onclick=()=>{manual=true;zh=!zh;localize();};
  root.effect(()=>client.theme.subscribe(theme=>{
    const html=document.documentElement;
    html.style.colorScheme=theme.mode??'normal';for(const [k,v] of Object.entries(theme.values))html.style.setProperty(k,v);
    if(!manual&&!reviewing&&!busy&&zh!==(theme.locale==='zh-CN')){zh=theme.locale==='zh-CN';localize();}
  }));
  root.effect(()=>()=>{snapshot=undefined;el('review').replaceChildren();el('page').replaceChildren();});
},{once:true});
