// The host owns the row and the expiry. Only local checklist entries cross the bridge.
const el=id=>document.getElementById(id);
const words={title:['Review checklist','复核清单'],claim:['Use selected message','使用所选消息'],add:['Add task','新增任务'],undo:['Restore previous','恢复上一版'],preview:['Preview JSON','预览 JSON'],publish:['Update card','更新卡片'],task:['Task','任务'],state:['State','状态'],open:['Open','待办'],done:['Done','完成'],remove:['Remove','移除'],ready:['Choose Attach review on a saved message, then claim it here.','在已保存的消息上点“关联复核”，再在这里领取。'],edit:['Enter public labels only. Preview before updating the expanded card.','仅填写公开标签。先预览，再更新已展开的卡片。'],invalid:['Use 1–40 printable characters in each task.','每项任务请填写 1–40 个可见字符。'],pending:['Waiting for the host…','等待宿主…'],closed:['Unavailable. Choose Attach review again.','已失效。请重新点击“关联复核”。'],saved:['Temporary card updated · revision ','临时卡片已更新 · 版本 ']};
const MAX_TASKS=6,MAX_LABEL=40,MAX_REVISIONS=16;
let locale=navigator.language.startsWith('zh')?1:0;
const tr=key=>words[key][locale];
let session,reference,id,revision=0,preview,mode='ready',tasks=[['',false]];
const versions=[];
function display(next){
  mode=next;
  el('claim').disabled=mode!=='ready'||!session;
  el('editor').disabled=!reference||mode==='pending'||revision>=MAX_REVISIONS;
  el('publish').disabled=!preview;
  el('undo').disabled=!versions.length;
  el('add').disabled=tasks.length>=MAX_TASKS;
  el('status').textContent=tr(mode)+(mode==='saved'?revision:'');
  el('meter').max=tasks.length;el('meter').value=tasks.filter(task=>task[1]).length;
  el('json').hidden=!preview;el('json').value=preview?JSON.stringify(preview):'';
}
function edit(){preview=undefined;display('edit');}
function paint(){
  document.querySelectorAll('[data-t]').forEach(node=>node.textContent=tr(node.dataset.t));
  el('rows').replaceChildren(...tasks.map((task,index)=>{
    const label=document.createElement('label'),name=document.createElement('input'),state=document.createElement('select'),remove=document.createElement('button');
    name.autocomplete='off';name.maxLength=MAX_LABEL;name.value=task[0];name.placeholder=tr('task');name.setAttribute('aria-label',`${tr('task')} ${index+1}`);
    state.add(new Option(tr('open'),'0'));state.add(new Option(tr('done'),'1'));state.value=task[1]?'1':'0';state.setAttribute('aria-label',`${tr('state')} ${index+1}`);
    name.oninput=()=>{task[0]=name.value;edit();};state.onchange=()=>{task[1]=state.value==='1';edit();};
    remove.textContent=tr('remove');remove.disabled=tasks.length===1;
    remove.onclick=()=>{tasks.splice(index,1);edit();paint();};
    label.append(String(index+1),name,state,remove);return label;
  }));
  display(mode);
}
function closeCard(){session=reference=id=preview=undefined;versions.length=0;tasks=[['',false]];mode='closed';paint();}
el('claim').onclick=async e=>{
  if(!e.isTrusted||mode!=='ready'||!session)return;
  display('pending');
  try{
    const result=await session.call('claim',{});
    const role=result?.context?.role;
    if(!session||result?.action!=='pick'||result.slot!=='conversation.message.header'||result.context?.kind!=='message'||!['user','assistant'].includes(role)||typeof result.cardReference!=='string'||!/^[a-f0-9-]{36}$/.test(result.cardReference))return closeCard();
    reference=result.cardReference;id=role==='user'?'input':'output';edit();
  }catch{closeCard();}
};
el('add').onclick=()=>{if(tasks.length<MAX_TASKS){tasks.push(['',false]);edit();paint();}};
el('undo').onclick=()=>{if(versions.length){tasks=versions.pop();edit();paint();}};
el('preview').onclick=()=>{
  if(tasks.some(([text])=>!text.trim()||text.length>MAX_LABEL||/[\p{Cc}\p{Cf}]/u.test(text)))return display('invalid');
  preview={kind:'table',columns:[tr('task'),tr('state')],rows:tasks.map(([name,done])=>[name.trim(),tr(done?'done':'open')])};display('edit');
};
el('publish').onclick=async e=>{
  if(!e.isTrusted||!preview||!reference||el('editor').disabled)return;
  display('pending');
  try{
    const result=await session.call('publish',{reference,id,expectedRevision:revision,component:preview});
    if(!session||result?.revision!==revision+1)return closeCard();
    versions.push(tasks.map(task=>task.slice()));revision++;preview=undefined;display('saved');
  }catch{closeCard();}
};
window.addEventListener('work-ready',({detail:client})=>{
  session=client.scope();session.effect(()=>closeCard);
  session.effect(()=>client.theme.subscribe(theme=>{
    if(theme.mode)document.documentElement.style.colorScheme=theme.mode;
    for(const [k,v] of Object.entries(theme.values))document.documentElement.style.setProperty(k,v);
    if(theme.locale&&mode==='ready'){locale=theme.locale==='zh-CN'?1:0;paint();}
  }));paint();
},{once:true});paint();
