// Dedicated vault. Never accept keys, binding names or commands from the form.
const words={title:['Inventory backup','库存备份'],count:['Units','数量'],refresh:['Read inventory','读取库存'],edit:['Review replacement','预览替换'],backup:['Review encrypted copy','预览加密备份'],restore:['Review restore','预览恢复'],confirm:['Confirm replacement','确认替换'],cancel:['Cancel','取消'],
 note:['Public demo rows only. Current inventory is plaintext. Backups use the host vault. Read first and review both versions.','仅限公开示例。当前库存为明文，备份使用宿主保险库。先读取，再核对两份内容和版本。'],
 start:['Waiting for a manual read','等待手动读取'],idle:['Current inventory','当前库存'],wait:['Waiting for the host…','等待宿主…'],check:['Check the target, previous data and replacement below.','请核对下方目标、原数据与替换内容。'],
 invalid:['Enter an integer from 0 to 9999.','请输入 0 到 9999 的整数。'],missing:['No backup here.','暂无备份。'],failed:['Unavailable or unconfirmed. Read again before continuing.','不可用或回执未确认，请重新读取核对。'],saved:['Version confirmed. Read again to verify.','版本已确认，请重新读取核对。']};
const $=id=>document.getElementById(id);
let zh=navigator.language.startsWith('zh'),scope,db,current,ticket,busy=false,status='start';
const text=id=>words[id][Number(zh)];
const show=v=>v?JSON.stringify(v,null,2):'';
function render(){
  document.querySelectorAll('[data-label]').forEach(item=>item.textContent=text(item.dataset.label));
  for(const id of ['refresh','edit','backup','restore','confirm','cancel'])$(id).textContent=text(id);
  $('refresh').disabled=!scope||busy||!!ticket;
  $('units').disabled=$('edit').disabled=$('restore').disabled=!current||busy||!!ticket;
  $('backup').disabled=$('edit').disabled||!current.history.length;
  $('confirm').disabled=$('cancel').disabled=!ticket||busy;
  $('review').hidden=!ticket;
  $('current').textContent=current?show({version:current.version,tables:current.tables}):'';
  $('status').textContent=text(status);
  $('diff').textContent=ticket?text(ticket.action)+'\n'+show(ticket.review):'';
}
function verify(ok){if(!ok)throw Error('invalid');}
async function prepare(action){
  if(action==='refresh'){current=await db.reload();return 'idle';}
  if(action==='cancel'){ticket=undefined;return 'idle';}
  if(action==='confirm'){
    const pending=ticket;ticket=undefined;
    verify(current===pending.target);
    if(pending.action==='backup'){
      const {version}=await scope.call('storeCopy',pending.args);
      verify(version===pending.args.expectedVersion+1);
    }else await db.commit(current,pending.review.after);
    current=undefined;return 'saved';
  }
  if(action==='edit'){
    const count=$('units').valueAsNumber;
    if(!Number.isInteger(count)||!$('units').validity.valid)return 'invalid';
    const after={bins:[{id:'east',label:'East'}],items:[{id:'sample',bin:'east',count}]};
    ticket={action,target:current,review:{version:current.version,before:current.tables,after}};
  }else{
    const copy=await scope.call('readCopy',{});
    verify(Number.isSafeInteger(copy.version)&&copy.version>=0&&copy.version<Number.MAX_SAFE_INTEGER&&
      ((copy.found===false&&copy.value===null)||(copy.found===true&&copy.version>0)));
    const previous=copy.found?db.previewBackup(copy.value):null;
    if(action==='backup'){
      const args={expectedVersion:copy.version,value:db.backup(current)};
      ticket={action,target:current,args,review:{vaultVersion:copy.version,before:copy.value,after:args.value}};
    }else{
      if(!previous)return 'missing';
      ticket={action,target:previous.target,review:{version:current.version,sourceVersion:previous.sourceVersion,
        vaultVersion:copy.version,before:current.tables,after:previous.tables}};
    }
  }
  return 'check';
}
for(const action of ['refresh','edit','backup','restore','confirm','cancel'])$(action).onclick=async event=>{
  if(!event.isTrusted||busy||$(action).disabled||!scope)return;
  busy=true;status='wait';render();
  try{status=await prepare(action);}catch{current=ticket=undefined;status='failed';}
  finally{busy=false;if(scope)render();else current=ticket=undefined;}
};
window.addEventListener('work-ready',({detail:client})=>{
  scope=client.scope();db=createDatabase(scope,{name:'stock',schema:{bins:{fields:{label:'string'}},
    items:{fields:{bin:'string',count:'integer'},references:{bin:'bins'}}},
    read:args=>scope.call('load',args),write:args=>scope.call('save',args)});
  scope.effect(()=>client.theme.subscribe(theme=>{
    if(theme.locale)zh=theme.locale==='zh-CN';
    if(theme.mode)document.documentElement.style.colorScheme=theme.mode;
    for(const [k,v] of Object.entries(theme.values))document.documentElement.style.setProperty(k,v);
    render();
  }));
  scope.effect(()=>()=>{scope=current=ticket=undefined;document.body.replaceChildren();});render();
},{once:true});render();
