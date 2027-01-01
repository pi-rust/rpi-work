// Only bundled field notes and declared identifiers appear in the guide.
window.addEventListener('work-ready',({detail:client}) => {
  const words = {
    handoff:['Transfer tabs and study marks by hand. Only use public layouts.','手动交接标签与学习标记，仅使用公开布局。'],
    share:['Show layout code','显示布局码'],inspect:['Review layout code','检查布局码'],apply:['Replace in memory','替换内存布局'],
    incoming:['Replace the tabs and study marks on this desk? Local pins and history stay here.','确认替换当前图桌的标签与学习标记？保留本机固定项和历史。'],
    received:['Layout applied in memory. No record saved.','已应用内存布局，未写入记录。'],
    title:['Cloud atlas','云图鉴'],focus:['Focus · Alt+F','专注 · Alt+F'],exit:['Exit focus · Esc','退出专注 · Esc'],
    lang:['中文','English'],desk:['Desk','图桌'],home:['Index','首页'],new:['Open tab','新建标签'],
    cumulus:['Cumulus','积云'],cirrus:['Cirrus','卷云'],stratus:['Stratus','层云'],
    cumulusText:['Look for a flat base and a sunlit, cauliflower-shaped top. Rising pockets of warm air form these heaps.','底部较平，受光的顶部像花椰菜。暖空气上升，逐渐形成一团团云。'],
    cirrusText:['Fine, high streaks curl like feathers. Ice crystals falling through winds at different speeds leave these trails.','高空的细丝像羽毛一样卷曲。冰晶下落时，风速的差异让云丝拉长。'],
    stratusText:['A low grey sheet with few distinct edges. Look for a dim sun or a hilltop disappearing into mist.','低空铺展的灰色云层，边缘模糊。可以观察暗淡的太阳轮廓或被雾遮住的山顶。'],
    intro:['Choose a cloud to study. Split the page and open a second cloud to compare their shapes.','选择云种开始观察。拆分页面，再打开另一种云，对照它们的形态。'],
    group:['Group','分组'],split:['Split','拆分'],merge:['Merge','合并'],rows:['Stack','上下排列'],columns:['Side by side','左右排列'],
    close:['Close tab','关闭标签'],pin:['Pin','固定'],unpin:['Unpin','取消固定'],pinned:['Pinned','已固定'],recent:['Recent','最近访问'],
    link:['Internal link','内部深链'],mark:['Mark as studied','标记已学'],undo:['Studied ✓ · Undo','已学 ✓ · 撤销'],
    restore:['Restore','恢复'],save:['Review save','检查保存内容'],version:['Version','版本'],cancel:['Cancel','取消'],confirm:['Confirm save','确认保存'],
    main:['Main layout','主布局'],backup:['Local backup','本地备份'],backupRead:['Restore backup','恢复备份'],backupSave:['Review backup','检查备份内容'],
    hint:['Local project only. Restore first. If present, the selected record replaces this desk in memory. Each save replaces only the reviewed slot.','仅限本机项目。请先恢复，已有记录将替换当前图桌的内存布局。每次保存只覆盖确认的记录。'],
    ready:['Offline · No automatic reads or saves','离线浏览 · 不自动读取或保存'],busy:['Waiting for the local project…','等待本机项目响应…'],
    failed:['Unconfirmed. View cleared. Restore to check before saving again.','操作未确认，已清除视图。请恢复并核对后再保存。'],
    invalid:['Check the link, tab limit or selected layout.','请检查深链、标签数量或布局。'],
    missing:['No saved record here. Current layout kept.','这里尚无保存记录，已保留当前布局。'],
    loaded:['Restore finished. Check the tabs and version.','恢复完成，请检查标签和版本。'],saved:['Layout saved','布局已保存'],
    review:['Replace this desk’s saved layout, tabs, study marks, pins and recent links?','确认覆盖该图桌已保存的布局、标签、学习标记、固定和最近访问记录？']
  };
  const topics = ['cumulus','cirrus','stratus'], home = '/home', cloud = k => '/cloud?kind='+k;
  const el = id => document.getElementById(id);
  let zh = false, manual = false, focus = false, notice = 'ready', review, generation = 0;
  const t = k => words[k][Number(zh)];
  const title = link => t(link === home ? 'home' : link.split('=')[1]);
  const pages = new Map(), root = client.scope();
  function mount(page) {
    pages.set(page.group,page);
    return () => pages.delete(page.group);
  }
  const app = createAppRuntime(root,{portable:'cloud-atlas-v1',start:home,routes:{
    '/home':{mount},'/cloud':{mount,params:{kind:topics},fields:{studied:['yes']}}
  },read:args=>root.call('restore',args),write:args=>root.call('save',args)});
  app.activate('A');
  function node(tag,text) {
    const item = document.createElement(tag);
    if (text !== undefined) item.textContent = text;
    return item;
  }
  function button(id,text,run,disabled=false,selected=false) {
    const item = node('button',text);
    item.id = id;item.disabled = disabled;
    if (selected) item.setAttribute('aria-current','true');
    item.onclick = event => {
      if (!event.isTrusted || !item.isConnected || item.disabled) return;
      try {run();} catch {notice='invalid';}
      render();
      el(id)?.focus({preventScroll:true});
    };
    return item;
  }
  function move(...args) {app.move(...args);notice='ready';}
  function activate(id) {
    generation++;review=undefined;el('code').value='';notice='ready';el('link').value='';app.activate(id);
  }
  async function transfer(save,slot) {
    const ticket = ++generation, expected = review?.snapshot;
    review=undefined;notice='busy';el('link').value='';
    try {
      const result = await (save ? app.save(expected,slot) : app.restore(slot));
      if (generation === ticket) notice=save?'saved':result.found?'loaded':'missing';
    } catch {
      if (generation === ticket) notice='failed';
    }
    if (!root.signal.aborted && generation === ticket) render();
  }
  function render() {
    const {value:v,version,busy,canSave} = app.snapshot();
    const locked = busy || !!review, group = v.groups[v.active], selected = group.tabs[group.active].link;
    const count = v.groups.reduce((sum,g)=>sum+g.tabs.length,0), full = count >= workspaceLimits.tabs;
    const label = `${t('desk')} ${v.instance} · ${t('version')} ${version ?? '—'}`;
    document.documentElement.lang=zh?'zh-CN':'en';document.body.classList.toggle('focus',focus);
    el('title').textContent=t('title');el('lang').textContent=t('lang');el('focus').textContent=t(focus?'exit':'focus');
    el('instances').replaceChildren(...['A','B'].map(id=>button('desk'+id,t('desk')+' '+id,()=>activate(id),!!review||v.instance===id,v.instance===id)));
    el('topics').replaceChildren(...[home,...topics.map(cloud)].map((link,i)=>button('topic'+i,title(link),()=>move('open',link),locked||full)));
    el('link').placeholder=cloud(topics[0]);el('link').setAttribute('aria-label',t('link'));el('link').disabled=locked;
    el('go').textContent=t('new');el('go').disabled=locked||full;
    for (const key of ['pinned','recent']) {
      el(key).replaceChildren(node('small',t(key)),...v[key].map((link,i)=>button(key+i,title(link),()=>move('open',link),locked||full)));
    }
    const split = v.groups.length===2, layout = v.layout==='rows'?'columns':'rows';
    el('layout').replaceChildren(
      button('split',t(split?'merge':'split'),()=>move(split?'merge':'split'),locked||(!split&&full)),
      button('orientation',t(layout),()=>move('layout',layout),locked),
      button('pin',t(v.pinned.includes(selected)?'unpin':'pin'),()=>move('pin'),locked),
      button('close',t('close'),()=>move('close'),locked||count===1));
    el('hint').textContent=t('hint');
    const preview = slot => {review={slot,snapshot:app.snapshot()};};
    el('storage').replaceChildren(button('restore',t('restore'),()=>transfer(false,'main'),locked),
      button('save',t('save'),()=>preview('main'),locked||!canSave),
      button('backupRead',t('backupRead'),()=>transfer(false,'backup'),locked),
      button('backupSave',t('backupSave'),()=>preview('backup'),locked||!canSave),node('small',label));
    el('status').textContent=t(notice);el('status').className=['failed','invalid'].includes(notice)?'error':'';
    el('manual').textContent=t('handoff');el('code').disabled=locked;
    el('handoff').replaceChildren(
      button('share',t('share'),()=>{el('code').value=app.exportLayout();notice='ready';},locked),
      button('inspect',t('inspect'),()=>{review={incoming:app.reviewLayout(el('code').value)};notice='ready';},locked));
    const box = el('review');box.hidden=!review;box.replaceChildren();
    if (review) {
      const candidate=review.incoming?.value??v;
      box.append(node('strong',review.incoming?t('incoming'):t(review.slot)+' · '+t('review')),node('p',label+' · '+t(candidate.layout)));
      candidate.groups.forEach((g,i)=>box.append(node('p',`${i===candidate.active?'→ ':''}${t('group')} ${i+1} · `+g.tabs.map((tab,j)=>
        `${j===g.active?'• ':''}${title(tab.link)}${tab.state.studied?' ✓':''}`).join(' / '))));
      box.append(review.incoming?button('apply',t('apply'),()=>{
        const incoming=review.incoming;review=undefined;app.applyLayout(incoming);el('code').value='';notice='received';
      }):button('confirm',t('confirm'),()=>transfer(true,review.slot)),button('cancel',t('cancel'),()=>{review=undefined;}));
    }
    const panes = el('panes');panes.replaceChildren();panes.className=v.layout;
    if (busy) return;
    v.groups.forEach((g,i)=>{
      const page = pages.get(i), box = node('section'), tabs = node('nav');box.id='pane'+i;
      if (i===v.active) box.className='active';
      tabs.append(node('small',`${t('group')} ${i+1}`),...g.tabs.map((tab,j)=>button(`tab${i}-${j}`,
        title(tab.link)+(tab.state.studied?' ✓':''),()=>move('select',i,j),locked,j===g.active)));
      box.append(tabs);
      if (page.path===home) {
        box.append(node('h2',t('home')),node('p',t('intro')));
        for (const kind of topics) {
          const row=node('div');row.className='line';
          row.append(button(`visit${i}-${kind}`,t(kind),()=>{app.move('select',i,g.active);move('visit',cloud(kind));},locked),node('code',cloud(kind)));
          box.append(row);
        }
      } else {
        const kind = page.params.kind, done = g.tabs[g.active].state.studied;
        const sky = node('div');sky.className='sky '+kind;
        box.append(sky,node('h2',t(kind)),node('code',cloud(kind)),node('p',t(kind+'Text')),
          button('study'+i,t(done?'undo':'mark'),()=>{page.update(done?{}:{studied:'yes'});notice='ready';},locked));
      }
      panes.append(box);
    });
  }
  el('code').maxLength=workspaceLimits.bytes;
  el('link').maxLength=workspaceLimits.path;
  el('go').onclick=()=>{
    try {move('open',el('link').value);el('link').value='';} catch {notice='invalid';}
    render();
  };
  el('lang').onclick=()=>{manual=true;zh=!zh;render();};
  el('focus').onclick=()=>{focus=!focus;render();};
  function shortcut(e) {
    if (!e.isTrusted || e.repeat || e.isComposing || e.ctrlKey || e.metaKey || e.target===el('link') || e.target===el('code')) return;
    if ((e.altKey && e.code==='KeyF') || (focus && e.key==='Escape')) {
      e.preventDefault();focus=!focus;render();
    }
  }
  root.effect(()=>{
    window.addEventListener('keydown',shortcut);
    return ()=>{window.removeEventListener('keydown',shortcut);generation++;review=undefined;document.body.replaceChildren();};
  });
  root.effect(()=>client.theme.subscribe(theme=>{
    if (!manual) zh=theme.locale==='zh-CN';
    const html=document.documentElement;html.style.colorScheme=theme.mode??'normal';
    for(const [k,v] of Object.entries(theme.values)) html.style.setProperty(k,v);
    render();
  }));
},{once:true});
