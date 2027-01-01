// Bundled with work.mjs and collections.mjs. No data access during setup.
const words={
  title:['Shelf ledger','货架台账'],language:['中文','English'],
  hint:['Local project · non-sensitive labels only. Exact names identify a shelf and its item. Enter the new total quantity.',
    '本机项目 · 仅输入非敏感名称。按完整货架名和物品名匹配，填写更新后的总数量。'],
  load:['Load / refresh','读取或刷新'],watch:['Watch 5 times · every 2 s','每 2 秒刷新，共 5 次'],stop:['Stop watching','停止刷新'],
  watching:['Watching this project. Editing is paused.','正在观察本项目，编辑已暂停。'],idle:['Load to begin.','请先读取。'],
  loading:['Reading…','读取中…'],ready:['Loaded','已读取'],saving:['Saving…','保存中…'],saved:['Saved','已保存'],
  error:['Unconfirmed or unavailable. Check grants and reload before editing.','操作未确认或不可用。请检查授权并重新读取后再编辑。'],
  invalid:['Check both names, quantity and storage limits.','请检查名称、数量和存储上限。'],
  editTitle:['Set inventory','登记库存'],shelfLabel:['Shelf','货架'],itemLabel:['Item','物品'],amountLabel:['Quantity','数量'],
  preview:['Review','预览'],reviewTitle:['Review change','核对更改'],save:['Confirm save','确认保存'],cancel:['Cancel','取消'],
  add:['New item','新增物品'],addShelf:['New shelf','新增货架'],update:['Replace quantity','更改数量'],
  filterLabel:['Filter by shelf','按货架筛选'],searchLabel:['Search items','搜索物品'],all:['All shelves','全部货架'],
  empty:['No matches','暂无匹配'],version:['Version','版本'],items:['Items','物品种类'],total:['Total quantity','总数量'],
  historyLabel:['Recent commits','最近提交'],shelves:['Shelves','货架']
};
const ledgerSchema={
  shelves:{fields:{name:'string'},indexes:[{fields:['name'],unique:true}]},
  items:{fields:{shelf:'string',name:'string',amount:'integer'},references:{shelf:'shelves'},
    indexes:[{fields:['shelf']},{fields:['shelf','name'],unique:true}]}
};
const ledgerWatch={intervalMs:2000,rounds:5},nameLimit=72,amountLimit=999999;
const el=id=>document.getElementById(id);
const node=(tag,text)=>{const n=document.createElement(tag);n.textContent=text;return n;};
const validName=v=>typeof v==='string'&&v.length>0&&v.length<=nameLimit&&v===v.trim()&&!/[\p{Cc}\p{Cs}]/u.test(v);
const validAmount=v=>Number.isSafeInteger(v)&&v>=0&&v<=amountLimit;
window.addEventListener('work-ready',({detail:client})=>{
  const root=client.scope();
  let zh=false,manual=false,snapshot,review,controller,busy=false,status='idle';
  const tr=k=>words[k][Number(zh)];
  const db=createDatabase(root,{name:'ledger',schema:ledgerSchema,
    read:async args=>{
      const result=await root.call('load',args);
      if(result?.found&&args.key!=='ledger.history') {
        if(!Array.isArray(result.value)||!result.value.every(row=>validName(row?.name)&&
          (args.key!=='ledger.items'||validAmount(row.amount))))throw Error('invalid');
      }
      return result;
    },write:args=>root.call('save',args)});
  function clearEditor(){for(const id of ['shelf','item','amount'])el(id).value='';}
  function clearData(){
    snapshot=review=undefined;clearEditor();el('search').value='';
    for(const id of ['list','history','filter','meter','summary'])el(id).replaceChildren();
    el('content').hidden=true;
  }
  function list(){
    if(!snapshot||root.signal.aborted)return;
    const shelf=el('filter').value,search=el('search').value.replace(/[\p{Cc}\p{Cs}]/gu,'');
    const page=db.query('items',{where:shelf?{shelf}:{},join:'shelf',order:['name','shelf'],sum:'amount',search});
    el('meter').textContent=`${tr('version')} ${snapshot.version} · ${tr('items')} ${page.total} · ${tr('total')} ${page.sum}`;
    el('list').replaceChildren(...page.rows.map((r,i)=>{
      const line=node('article','');line.append(node('span',page.related[i].name),node('strong',r.name),node('b',r.amount));return line;
    }));
    if(!page.total)el('list').append(node('p',tr('empty')));
  }
  function render(){
    if(root.signal.aborted)return;
    document.documentElement.lang=zh?'zh-CN':'en';
    for(const id of Object.keys(words))if(el(id))el(id).textContent=tr(id);
    el('status').textContent=tr(status);el('status').dataset.error=String(['invalid','error'].includes(status));
    el('load').disabled=busy||!!review;
    el('watch').textContent=tr(controller?'stop':'watch');
    el('watch').disabled=controller?controller.signal.aborted:busy||!snapshot||!!review;
    el('editor').hidden=busy||!!review;el('review').hidden=!review;el('save').disabled=!review||busy;
    el('content').hidden=!snapshot;
    if(!snapshot)return;
    el('summary').textContent=review?`${tr('version')} ${review.base.version} · ${review.newShelf?tr('addShelf'):tr('shelfLabel')} ${review.shelf.name} · ${tr(review.old?'update':'add')} ${review.item.name} · ${review.old?review.old.amount+' → ':''}${review.item.amount}`:'';
    const filter=el('filter'),selected=filter.value;
    filter.replaceChildren(new Option(tr('all'),''),...db.query('shelves',{order:['name']}).rows.map(r=>new Option(r.name,r.id)));
    if(snapshot.tables.shelves.some(r=>r.id===selected))filter.value=selected;
    el('history').replaceChildren(...snapshot.history.slice().reverse().map(entry=>node('p',
      `${tr('version')} ${entry.version} · ${entry.collections.map(tr).join(' + ')}`)));
    list();
  }
  async function run(state,operation){
    if(busy)return;
    busy=true;review=undefined;status=state;render();
    try {
      await operation();if(root.signal.aborted)return;
      status=state==='saving'?'saved':'ready';if(state==='saving')clearEditor();
    }catch {
      if(root.signal.aborted)return;
      status=snapshot?'invalid':'error';
    }finally{controller=undefined;busy=false;render();}
  }
  function click(id,action){
    const b=el(id);
    b.onclick=event=>{if(event.isTrusted&&!root.signal.aborted&&b.isConnected&&!b.disabled&&!b.closest('[hidden]'))action();};
  }
  for(const id of ['shelf','item','search'])el(id).maxLength=nameLimit;
  el('amount').max=String(amountLimit);
  click('load',()=>run('loading',()=>db.reload()));
  click('watch',()=>{
    if(controller){controller.abort();render();return;}
    controller=new AbortController();run('watching',()=>db.watch({...ledgerWatch,signal:controller.signal}));
  });
  click('preview',()=>{
    const group=el('shelf').value.trim(),name=el('item').value.trim(),amount=el('amount').valueAsNumber;
    if(!validName(group)||!validName(name)||!validAmount(amount)){status='invalid';render();return;}
    const found=db.query('shelves',{where:{name:group}}).rows[0];
    const shelf=found??{id:newRequestId(),name:group};
    const old=db.query('items',{where:{shelf:shelf.id,name}}).rows[0];
    const item={id:old?.id??newRequestId(),shelf:shelf.id,name,amount};
    const {items,shelves}=snapshot.tables;
    const changes={items:old?items.map(r=>r===old?item:r):[...items,item]};
    if(!found)changes.shelves=[...shelves,shelf];
    review={base:snapshot,shelf,item,old,newShelf:!found,changes};status='reviewTitle';render();el('cancel').focus();
  });
  click('cancel',()=>{review=undefined;status='ready';render();el('shelf').focus();});
  click('save',()=>{const {base,changes}=review;run('saving',()=>db.commit(base,changes));});
  click('language',()=>{manual=true;zh=!zh;render();});
  el('filter').onchange=list;el('search').oninput=list;
  root.effect(()=>()=>{controller?.abort();clearData();el('load').disabled=el('watch').disabled=true;el('status').textContent='';});
  db.bind(root,value=>{if(value)snapshot=value;else clearData();render();});
  root.effect(()=>client.theme.subscribe(theme=>{
    const html=document.documentElement;html.style.colorScheme=theme.mode??'normal';
    for(const [key,value] of Object.entries(theme.values))html.style.setProperty(key,value);
    if(!manual){zh=theme.locale==='zh-CN';render();}
  }));
},{once:true});
