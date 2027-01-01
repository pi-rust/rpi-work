window.addEventListener('work-ready',({detail:client}) => {
  const scope = client.scope(), {signal} = scope;
  const editor = createEditorWorkspace(scope);
  const $ = id => document.getElementById(id);
  const main = document.querySelector('main'), source = $('source'), draft = $('draft'), map = $('map');
  const words = {
    title:['Scratch editor','草稿编辑器'],language:['中文','English'],
    hint:[`Memory only. Up to ${editorLimits.tabs} tabs, ${editorLimits.units} UTF-16 units each. Closing the panel discards everything.`,
      `仅存内存。最多 ${editorLimits.tabs} 篇，每篇 ${editorLimits.units} 个 UTF-16 单元。关闭面板会丢弃全部内容。`],
    doc:['Draft','草稿'],add:['+ New','＋ 新建'],close:['Close tab','关闭当前页'],undo:['Undo','撤销'],redo:['Redo','重做'],
    map:['Minimap · Click or use arrow keys to select a line','小地图 · 点击或用方向键选行'],
    line:['Line','行'],selection:['Selection','选区'],refs:['Find selection across tabs','跨文档查找选区'],json:['JSON tree','JSON 树'],
    hits:['Literal matches','精确匹配'],partial:['First results only','仅显示部分结果'],
    badJson:['Invalid JSON. Check the source.','JSON 无效，请检查原文。'],
    replacement:['Replacement · Empty deletes the selection. At a caret, type to insert.','替换内容 · 留空删除选区，无选区时在光标处插入。'],
    preview:['Review change','审核修改'],removed:['− Before','− 修改前'],added:['+ After','+ 修改后'],
    apply:['Apply once','应用一次'],cancel:['Cancel','取消'],discard:['Discard tab','丢弃此页'],
    ask:['Discard this draft and its history?','丢弃此草稿及其历史记录？'],
    stale:['Review expired. Check the selection and try again.','审核已失效，请核对选区后重试。'],
    applied:['Change applied','修改已应用'],invalid:['Check length, control characters and Unicode.','请检查长度、控制字符和 Unicode。'],
    unchanged:['No change to review.','修改前后相同。'],composing:['Composing…','正在输入…']
  };
  let zh = false, manual = false, notice = '', composing = null, review, results;
  const tr = key => words[key][Number(zh)];
  const doc = id => `${tr('doc')} ${id}`;
  let view = editor.snapshot(), lines, line, mappedText, lastDraft = '';
  const on = (target,name,handler) => target.addEventListener(name,handler,{signal});
  const click = (target,run) => on(target,'click',event => {
    if (event.isTrusted && target.isConnected && !target.disabled && !composing) run();
  });
  function element(tag,text) {
    const node = document.createElement(tag);
    node.textContent = text;
    return node;
  }
  function invalidate(message='') {
    editor.cancel(view);
    notice = message;
    review = results = undefined;
  }
  function reflect() {
    if (source.value !== view.text) source.value = view.text;
    source.setSelectionRange(view.start,view.end);
  }
  function move(next) {
    if (next.id !== view.id) draft.value = lastDraft = '';
    view = next;
    invalidate();
    reflect();
    render();
    source.focus();
    reveal();
  }
  function reveal() {
    const height = parseFloat(getComputedStyle(source).lineHeight);
    source.scrollTop = line * height - source.clientHeight / 2;
  }
  function draw() {
    if (signal.aborted) return;
    if (mappedText !== view.text) {
      mappedText = view.text;
      lines = [0];
      for (let i=0;i<mappedText.length;i++) if (mappedText[i] === '\n') lines.push(i+1);
    }
    line = lines.findIndex(start => start > view.start) - 1;
    if (line < 0) line = lines.length - 1;
    map.setAttribute('aria-valuemax',lines.length);
    map.setAttribute('aria-valuenow',line+1);
    map.width = map.clientWidth;
    map.height = map.clientHeight;
    if (!map.width || !map.height) return;
    const ctx = map.getContext('2d'), unit = map.height / lines.length;
    const styles = getComputedStyle(map);
    const rowHeight = parseFloat(getComputedStyle(source).lineHeight);
    ctx.fillStyle = getComputedStyle($('status')).color;
    ctx.globalAlpha = .14;
    ctx.fillRect(0,source.scrollTop / rowHeight * unit,map.width,source.clientHeight / rowHeight * unit);
    ctx.fillStyle = styles.color;
    ctx.globalAlpha = .52;
    const columns = 64, maxStroke = 4;
    for (let i=0;i<lines.length;i++) {
      const length = (lines[i+1] ?? view.text.length+1) - lines[i] - 1;
      ctx.fillRect(2,i*unit,Math.min(length/columns,1)*(map.width-4),Math.max(1,Math.min(maxStroke,unit*.7)));
    }
    ctx.fillStyle = getComputedStyle($('status')).color;
    ctx.globalAlpha = .78;
    ctx.fillRect(0,Math.min(map.height-maxStroke,line*unit),map.width,maxStroke);
  }
  function jump(index) {
    const n = Math.max(0,Math.min(lines.length-1,index));
    move(editor.select(view,lines[n],(lines[n+1] ?? view.text.length+1)-1));
  }
  on(map,'click',event => {
    if (event.isTrusted && !composing) jump(Math.floor(event.offsetY / map.clientHeight * lines.length));
  });
  on(map,'keydown',event => {
    if (event.isComposing || composing) return;
    const keys = {ArrowUp:line-1,ArrowDown:line+1,Home:0,End:lines.length-1};
    if (!Object.hasOwn(keys,event.key)) return;
    event.preventDefault();
    jump(keys[event.key]);
    map.focus();
  });
  on(source,'scroll',draw);
  const resize = new ResizeObserver(draw);
  resize.observe(map);

  // A bounded read-only tree. Never create keys on application objects from JSON.
  function tree(value) {
    const maxDepth = 12;
    let count = 0, truncated = false;
    function row(key,item,depth) {
      count++;
      const label = JSON.stringify(key)+' · ';
      if (!item || typeof item !== 'object') return element('div',label+JSON.stringify(item));
      const branch = document.createElement('details'), entries = Object.entries(item);
      branch.open = depth === 0;
      branch.append(element('summary',label+(Array.isArray(item)?`[${entries.length}]`:`{${entries.length}}`)));
      const body = document.createElement('div');
      for (const [name,child] of entries) {
        if (depth >= maxDepth || count >= workspaceLimits.rows) {truncated=true;break;}
        body.append(row(name,child,depth+1));
      }
      branch.append(body);
      return branch;
    }
    const root = row('$',value,0);
    return {root,truncated};
  }
  function showResults() {
    $('results').hidden = !results;
    $('items').replaceChildren();
    if (!results) return;
    const active = results;
    let title;
    if (results.root) {
      title = tr('json');
      $('items').append(results.root);
    } else {
      title = `${tr('hits')} · ${results.matches.length}`;
      for (const hit of results.matches) {
        const button = element('button',`${doc(hit.id)} · ${tr('line')} ${hit.line} · [${hit.start}, ${hit.end})`);
        button.onclick = event => {
          if (!event.isTrusted || composing || active !== results || signal.aborted || !button.isConnected) return;
          move(editor.select(editor.activate(view,hit.id),hit.start,hit.end));
        };
        $('items').append(button);
      }
    }
    $('heading').textContent = title + (results.truncated ? ` · ${tr('partial')}` : '');
  }
  function render() {
    draw();
    const busy = !!composing;
    $('tabs').replaceChildren(...view.tabs.map(id => {
      const button = element('button',doc(id));
      button.setAttribute('aria-current',String(id === view.id));
      button.disabled = busy;
      button.onclick = event => {
        if (event.isTrusted && !composing && !signal.aborted && button.isConnected) move(editor.activate(view,id));
      };
      return button;
    }));
    source.setAttribute('aria-label',doc(view.id));
    $('add').disabled = busy || view.tabs.length >= editorLimits.tabs;
    $('close').disabled = busy || view.tabs.length === 1;
    $('undo').disabled = busy || !view.canUndo;
    $('redo').disabled = busy || !view.canRedo;
    $('refs').disabled = busy || view.start === view.end || view.end-view.start > editorLimits.needle;
    $('json').disabled = busy || !view.text;
    $('preview').disabled = busy || (view.start === view.end && !draft.value);
    const range = `${doc(view.id)} · v${view.version} · ${tr('selection')} [${view.start}, ${view.end})`;
    $('info').textContent = `${range} · ${tr('line')} ${line+1}/${lines.length}`;
    $('status').textContent = busy ? tr('composing') : notice ? tr(notice) : '';
    $('status').classList.toggle('error',['invalid','stale','badJson'].includes(notice));
    $('review').hidden = !review;
    $('apply').disabled = !review;
    $('changes').hidden = !review?.proposal;
    $('summary').textContent = !review ? '' : review.proposal ? range : `${doc(view.id)} · ${tr('ask')}`;
    $('apply').textContent = tr(review?.proposal ? 'apply' : 'discard');
    // Quote complete spans, including tabs, spaces and trailing newlines.
    for (const key of ['before','after']) $(key).textContent = review?.proposal ? JSON.stringify(review.proposal[key]) : '';
    showResults();
  }
  function translate() {
    document.documentElement.lang = zh ? 'zh-CN' : 'en';
    for (const key of ['title','language','hint','add','close','undo','redo','refs','json','replacement','preview','removed','added','cancel']) {
      $(key).textContent = tr(key);
    }
    map.title = tr('map');
    map.setAttribute('aria-label',tr('map'));
    render();
  }
  function syncSelection() {
    if (composing || source.value !== view.text) return false;
    const {selectionStart:start,selectionEnd:end} = source;
    if (start === view.start && end === view.end) return true;
    try {
      view = editor.select(view,start,end);
      invalidate(review ? 'stale' : '');
    } catch {invalidate('invalid');reflect();render();return false;}
    render();
    return true;
  }
  function input(target) {
    invalidate();
    if (target === source) {
      try {view = editor.edit(view,source.value,source.selectionStart,source.selectionEnd);}
      catch {notice='invalid';reflect();}
    } else if (draft.value.length > editorLimits.units) {
      draft.value = lastDraft;
      notice = 'invalid';
    } else lastDraft = draft.value;
    render();
  }
  function history(redo) {
    if (redo ? view.canRedo : view.canUndo) move(redo ? editor.redo(view) : editor.undo(view));
  }
  on(source,'keydown',event => {
    if (event.isComposing || composing || event.altKey || !(event.ctrlKey || event.metaKey)) return;
    const key = event.key.toLowerCase();
    if (key !== 'z' && key !== 'y') return;
    event.preventDefault();
    history(key === 'y' || event.shiftKey);
  });
  const isHistory = event => ['historyUndo','historyRedo'].includes(event.inputType);
  on(source,'beforeinput',event => {
    if (event.isComposing || composing) return;
    if (isHistory(event) && event.cancelable) {
      event.preventDefault();
      history(event.inputType === 'historyRedo');
    } else syncSelection();
  });
  for (const name of ['select','selectionchange','keyup','mouseup']) on(source,name,syncSelection);
  for (const target of [source,draft]) {
    on(target,'compositionstart',() => {
      composing = target;
      invalidate();
      render();
    });
    on(target,'compositionend',() => {
      if (composing !== target) return;
      composing = null;
      input(target);
    });
    on(target,'input',event => {
      if (event.isComposing || composing) return;
      if (target === source && isHistory(event)) {
        reflect();
        history(event.inputType === 'historyRedo');
      } else input(target);
    });
  }
  click($('add'),() => move(editor.open(view)));
  click($('undo'),() => history(false));
  click($('redo'),() => history(true));
  click($('language'),() => {manual=true;zh=!zh;translate();});
  click($('refs'),() => {
    invalidate();
    results = editor.references(view);
    render();
  });
  click($('json'),() => {
    invalidate();
    try {results=tree(JSON.parse(view.text));} catch {notice='badJson';}
    render();
  });
  function preview(discard) {
    if (!syncSelection()) {invalidate('stale');reflect();render();return;}
    invalidate();
    try {review = {view,proposal:discard ? null : editor.review(view,draft.value)};}
    catch (error) {notice = error.message === 'unchanged' ? 'unchanged' : 'invalid';}
    render();
    if (review) $('review').scrollIntoView({block:'nearest'});
  }
  click($('preview'),() => preview(false));
  click($('close'),() => preview(true));
  click($('cancel'),() => {invalidate();render();});
  click($('apply'),() => {
    if (!review || review.view !== view || view.text !== source.value || view.start !== source.selectionStart ||
        view.end !== source.selectionEnd || (review.proposal && draft.value !== review.proposal.after)) {
      invalidate('stale');reflect();render();return;
    }
    if (!review.proposal) return move(editor.close(view));
    const next = editor.confirm(view,review.proposal);
    draft.value = lastDraft = '';
    move(next);
    notice = 'applied';
    render();
  });
  scope.effect(() => () => {
    resize.disconnect();
    view = review = results = mappedText = lines = composing = undefined;
    source.value = draft.value = lastDraft = '';
    main.replaceChildren();
  });
  main.hidden = false;
  scope.effect(() => client.theme.subscribe(theme => {
    if (!manual) zh = theme.locale === 'zh-CN';
    const style = document.documentElement.style;
    style.colorScheme = theme.mode ?? 'normal';
    for (const [key,value] of Object.entries(theme.values)) style.setProperty(key,value);
    translate();
  }));
},{once:true});
