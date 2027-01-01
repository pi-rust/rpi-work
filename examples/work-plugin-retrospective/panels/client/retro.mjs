// Keep parsing and projections independent of the DOM and panel transport.
const MAX = {bytes:64*1024, sessions:24, cards:32, turns:40, todos:6, id:32,
  project:64, title:120, message:1000, task:180, cents:100000, excerpt:90, query:120};
const failures = ['none','timeout','rate_limit','context','access'];
const encoder = new TextEncoder();
function check(ok, reason = 'invalid') {
  if (!ok) throw new Error(reason);
}
function line(value, max) {
  check(typeof value === 'string' && value.trim() === value && value &&
    !/[\p{Cc}\p{Cs}\p{Zl}\p{Zp}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(value));
  check(encoder.encode(value).length <= max, 'limit');
}
function list(items, max) {
  check(Array.isArray(items));
  check(items.length <= max, 'limit');
  return items;
}
function parse(raw) {
  check(raw.length <= MAX.bytes && encoder.encode(raw).length <= MAX.bytes, 'limit');
  const data = JSON.parse(raw);
  let fieldCount = 0;
  function record(value, required, optional = []) {
    check(value && typeof value === 'object' && !Array.isArray(value));
    const keys = Object.keys(value);
    check(required.every(k => Object.hasOwn(value,k)) && keys.every(k => required.includes(k) || optional.includes(k)));
    fieldCount += keys.length;
  }
  record(data,['sessions']);
  check(list(data.sessions,MAX.sessions).length);
  const history = new Set();
  const ids = new Set();
  for (const session of data.sessions) {
    record(session,['id','project','title','turns']);
    line(session.id,MAX.id);
    check(/^[a-zA-Z0-9_-]+$/.test(session.id) && !ids.has(session.id));
    ids.add(session.id);
    line(session.project,MAX.project);
    line(session.title,MAX.title);
    check(list(session.turns,MAX.turns).length);
    for (const turn of session.turns) {
      record(turn,['request','reply','todos','cents','error'],['ref']);
      line(turn.request,MAX.message);
      line(turn.reply,MAX.message);
      for (const todo of list(turn.todos,MAX.todos)) line(todo,MAX.task);
      check(Number.isSafeInteger(turn.cents) && turn.cents >= 0 && turn.cents <= MAX.cents);
      check(failures.includes(turn.error));
      if (Object.hasOwn(turn,'ref')) check(history.has(turn.ref),'reference');
    }
    session.turns.forEach((_,i) => history.add(`${session.id}#${i+1}`));
  }
  // JSON.parse merges duplicate fields. Each colon outside a JSON string must still have one key.
  let quoted = false;
  for (let i = 0; i < raw.length; i++) {
    if (quoted && raw[i] === '\\') i++;
    else if (raw[i] === '"') quoted = !quoted;
    else if (!quoted && raw[i] === ':') fieldCount--;
  }
  check(fieldCount === 0);
  return data.sessions;
}
function card(session, parent = null, done = new Set()) {
  return {...session, parent, done, index:session.turns.length-1, archived:false, starred:false, snapshot:null};
}
function tasks(item, index) {
  return item.turns.slice(0,index+1).flatMap((turn,i) => turn.todos.map((text,j) => ({key:`${i}.${j}`,turn:i+1,text})));
}
function recap(item) {
  const turns = item.turns.slice(0,item.index+1);
  const todos = tasks(item,item.index);
  const done = new Set(todos.filter(task => item.done.has(task.key)).map(task => task.key));
  return {turns, todos, done, errors:turns.filter(turn => turn.error !== 'none').length,
    cents:turns.reduce((sum,turn) => sum+turn.cents,0)};
}
function state(item) {
  if (item.turns.some(turn => turn.error !== 'none')) return 'failed';
  return tasks(item,item.turns.length-1).length > item.done.size ? 'open' : 'complete';
}
function matches(item, filter, query) {
  const flags = {all:true, active:!item.archived, archived:item.archived, starred:item.starred,
    failed:state(item) === 'failed', open:tasks(item,item.turns.length-1).length > item.done.size};
  return flags[filter] && [item.id,item.project,item.title,...item.turns.flatMap(t => [t.request,t.reply,...t.todos])]
    .some(text => text.toLowerCase().includes(query));
}

const messages = {
  title:['Session retrospective','会话复盘'], lang:['中文','English'],
  notice:['Manual synthetic samples only. Use sanitized text. No session access, sending or model calls. Everything expires when this panel unloads.',
    '仅供手动导入脱敏合成样本。不会读取或修改会话、发送消息或调用模型。面板卸载后全部失效。'],
  entry:[`Sample JSON · up to ${MAX.bytes/1024} KiB. Clear before importing another batch.`,`样本 JSON · 上限 ${MAX.bytes/1024} KiB，导入下一批前请先清空。`],
  demo:['Fill example','填入示例'], load:['Import samples','导入样本'], clear:['Clear all','清空全部'],
  warning:['Discard all input, cards, tasks and branches in this panel? This cannot be undone.','确定清空本面板中的输入、卡片、待办和分支？此操作无法撤销。'],
  cancel:['Cancel','取消'], erase:['Confirm clear','确认清空'], waiting:['Waiting for panel protocol 1','等待面板协议 1'],
  ready:['Ready for import','等待导入'], loaded:['Samples in memory','样本仅在内存中'],
  invalid:['Invalid sample. Check fields, IDs, text, costs and error codes.','样本无效，请检查字段、编号、文本、费用和错误码。'],
  limit:['Sample exceeds a size or count limit.','样本超过大小或数量限制。'],reference:['Use an earlier sample ID and turn number, e.g. palette#3.','请引用前面样本的编号与轮次，例如 palette#3。'],
  search:['Search','搜索'], filter:['Show','筛选'], active:['Active','未归档'], archived:['Archived','已归档'], starred:['Favorites','收藏'],
  failed:['Has failures','有失败记录'], open:['Open tasks','有待办'], complete:['No issues','无失败或待办'], all:['All','全部'],
  group:['Group by','分组'], project:['Project','项目'], state:['Outcome','结果'], selected:['Selected','已选'],
  archive:['Archive selected','批量归档'], restore:['Restore selected','批量恢复'], empty:['No matches','没有匹配的样本'],
  star:['☆ Favorite','☆ 收藏'], unstar:['★ Unfavorite','★ 取消收藏'], origin:['Branched from','分支来源'],
  cost:['Cumulative sample cost · USD','样本累计费用 · 美元'], total:['Total','合计'], peak:['Highest turn','单轮最高'],
  choose:['Select a turn below for the recap.','选择下方轮次查看复盘。'], inherited:['Includes inherited turns','含继承轮次'],
  summary:['Recap through','复盘截至'], goal:['Initial request','初始请求'], result:['Latest reply','最近回复'], errors:['Failures','失败次数'],
  tasks:['Open tasks through this turn','截至本轮的未完成待办'],save:['Save checkpoint','保留快照'], saved:['Saved through','已保留至'],
  snapshot:['Frozen recap and open tasks','已保留的摘要和待办'], fork:['Branch from checkpoint','从快照创建分支'], discard:['Undo checkpoint','撤销快照'],
  capacity:[`Card limit reached (${MAX.cards}).`,`卡片已达上限（${MAX.cards}）。`],
  links:['Linked turns','关联轮次'], outgoing:['References','引用'], incoming:['Referenced by','被引用'], none:['None','无'],
  turn:['Full selected turn','所选轮次全文'],request:['Request','请求'],reply:['Reply','回复'],
  timeout:['Timeout. Check the original receipt before retrying. Avoid duplicate writes.','超时。重试前先核对原操作回执，避免重复写入。'],
  rate_limit:['Rate limited. Check the retry window and reduce concurrency.','触发限流。检查重试等待时间并降低并发。'],
  context:['Context too long. Preserve the recap and open tasks before shortening the input.','上下文过长。先保留摘要和待办，再缩短输入。'],
  access:['Access denied. Verify the target and request the minimum permission from its owner.','访问被拒。核对目标并向所有者申请最小必要权限。']
};
let zh = navigator.language.startsWith('zh');
const t = key => messages[key][Number(zh)];
const money = cents => `$${(cents/100).toFixed(2)}`;
function excerpt(text) {
  const chars = Array.from(text);
  return chars.length <= MAX.excerpt ? text : chars.slice(0,MAX.excerpt).join('')+'…';
}
function summary(snapshot) {
  return `#${snapshot.turns.length} · ${t('goal')} — ${excerpt(snapshot.turns[0].request)} · `+
    `${t('result')} — ${excerpt(snapshot.turns.at(-1).reply)} · ${t('errors')} ${snapshot.errors} · ${money(snapshot.cents)}`;
}

const $ = id => document.getElementById(id);
let host = null, status = 'waiting', current = null;
const items = new Map(), selected = new Set();
function element(tag,text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}
function listen(node,event,handler) {
  node.addEventListener(event,e => {
    if (host && e.isTrusted && node.isConnected) handler();
  });
}
function button(text,handler) {
  const node = element('button',text);
  listen(node,'click',handler);
  return node;
}
function row(...nodes) {
  const div = element('div','');
  div.className = 'row';
  div.append(...nodes);
  return div;
}
function visible() {
  const query = $('query').value.trim().toLowerCase();
  return [...items.values()].filter(item => matches(item,$('filter').value,query));
}
function selection(cards) {
  $('counts').textContent = `${t('selected')} ${selected.size}/${cards.length}`;
  $('select').disabled = !cards.length;
  $('select').checked = cards.length > 0 && selected.size === cards.length;
  $('select').indeterminate = selected.size > 0 && selected.size < cards.length;
  $('archive').disabled = !cards.some(item => selected.has(item.id) && !item.archived);
  $('restore').disabled = !cards.some(item => selected.has(item.id) && item.archived);
}
function renderCards(cards) {
  const groups = new Map();
  for (const item of cards) {
    const group = $('group').value === 'project' ? item.project : t(state(item));
    if (!groups.has(group)) groups.set(group,[]);
    groups.get(group).push(item);
  }
  $('cards').textContent = items.size && !cards.length ? t('empty') : '';
  for (const [name,group] of groups) {
    $('cards').append(element('h3',`${name} · ${group.length}`));
    for (const item of group) {
      const select = element('input','');
      select.type = 'checkbox';
      select.setAttribute('aria-label',item.id);
      select.checked = selected.has(item.id);
      listen(select,'change',() => {
        if (select.checked) selected.add(item.id); else selected.delete(item.id);
        selection(cards);
      });
      const cardButton = button('',() => open(item,item.index));
      cardButton.className = 'card';
      cardButton.setAttribute('aria-pressed',item === current);
      const cost = item.turns.reduce((sum,turn) => sum+turn.cents,0);
      cardButton.append(element('span',`${item.starred ? '★ ' : ''}${item.title}`),
        element('small',[item.id,item.project,money(cost),t(state(item)),item.archived ? t('archived') : ''].filter(Boolean).join(' · ')));
      $('cards').append(row(select,cardButton));
    }
  }
  selection(cards);
}
function open(item,index) {
  if (!visible().includes(item)) {
    $('filter').value = 'all';
    $('query').value = '';
    selected.clear();
  }
  current = item;
  current.index = index;
  render();
  $('detail').focus();
}
function renderLinks(item) {
  const ref = item.turns[item.index].ref;
  const key = `${item.id}#${item.index+1}`;
  $('links').replaceChildren();
  if (ref) {
    const [id,n] = ref.split('#');
    $('links').append(button(`${t('outgoing')} ${ref}`,() => open(items.get(id),Number(n)-1)));
  }
  for (const other of items.values()) {
    other.turns.forEach((turn,i) => {
      if (turn.ref === key) $('links').append(button(`${t('incoming')} ${other.id}#${i+1}`,() => open(other,i)));
    });
  }
  if (!$('links').childElementCount) $('links').textContent = t('none');
}
function renderCurve(item) {
  const costs = item.turns.map(turn => turn.cents);
  const total = costs.reduce((sum,cost) => sum+cost,0);
  const peak = Math.max(...costs);
  $('total').textContent = `${t('total')} ${money(total)} · ${t('peak')} #${costs.indexOf(peak)+1} ${money(peak)}. `+
    (item.parent ? `${t('inherited')}. ` : '') + t('choose');
  const svg = $('curve');
  svg.replaceChildren();
  $('points').replaceChildren();
  const shape = (tag,attrs) => {
    const node = document.createElementNS(svg.namespaceURI,tag);
    for (const [key,value] of Object.entries(attrs)) node.setAttribute(key,value);
    svg.append(node);
    return node;
  };
  // Match the viewBox with a small inset for the point markers. Zero spend stays on the baseline.
  const {width,height} = svg.viewBox.baseVal;
  const inset = 6;
  const baseline = height-inset;
  const points = [`${inset},${baseline}`];
  const line = shape('polyline',{fill:'none',stroke:'currentColor','stroke-width':2});
  let sum = 0;
  costs.forEach((cost,i) => {
    sum += cost;
    const cx = inset+(width-2*inset)*(i+1)/costs.length;
    const cy = baseline-(height-2*inset)*sum/Math.max(total,1);
    points.push(`${cx},${cy}`);
    const warning = item.turns[i].error === 'none' ? '' : ' ⚠';
    const label = `#${i+1} +${money(cost)} · ${money(sum)}${warning}`;
    const active = i === item.index;
    const dot = shape('circle',{cx,cy,r:active ? 5 : 3,fill:active ? 'currentColor' : 'Canvas',stroke:'currentColor'});
    const title = document.createElementNS(svg.namespaceURI,'title');
    title.textContent = label;
    dot.append(title);
    const point = button(label,() => {
      item.index = i;
      renderDetail(item);
      $('points').children[i].focus();
    });
    point.setAttribute('aria-pressed',active);
    $('points').append(point);
  });
  line.setAttribute('points',points.join(' '));
}
const fields = ['name','star','source','total','curve','points','summaryTitle','summary','advice','todoTitle',
  'todos','saved','memo','pending','capacity','links','request','reply'];
function renderDetail(item) {
  for (const id of fields) $(id).replaceChildren();
  $('detail').hidden = !item;
  if (!item) return;
  $('name').textContent = `${item.project} · ${item.title} (${item.id})`;
  $('star').textContent = t(item.starred ? 'unstar' : 'star');
  $('star').setAttribute('aria-pressed',item.starred);
  if (item.parent) {
    const origin = `${t('origin')} ${item.parent.id}#${item.turns.length}`;
    $('source').append(button(origin,() => open(item.parent,item.turns.length-1)));
  }
  renderCurve(item);
  const snap = recap(item);
  const turn = item.turns[item.index];
  $('summaryTitle').textContent = `${t('summary')} #${item.index+1}`;
  $('summary').textContent = summary(snap);
  $('request').textContent = turn.request;
  $('reply').textContent = turn.reply;
  if (turn.error !== 'none') $('advice').textContent = t(turn.error);
  $('todoTitle').textContent = `${t('tasks')} · ${snap.todos.length-snap.done.size}/${snap.todos.length}`;
  snap.todos.forEach(({key,turn,text},i) => {
    const task = element('input','');
    task.type = 'checkbox';
    task.checked = item.done.has(key);
    listen(task,'change',() => {
      if (task.checked) item.done.add(key); else item.done.delete(key);
      render();
      if (current === item) $('todos').children[i].firstElementChild.focus();
      else $('filter').focus();
    });
    const label = element('label','');
    label.append(task,element('span',`#${turn} · ${text}`));
    $('todos').append(label);
  });
  const saved = item.snapshot;
  $('snapshot').hidden = !saved;
  $('save').disabled = !!saved;
  if (saved) {
    $('saved').textContent = `${t('saved')} #${saved.turns.length}`;
    $('memo').textContent = summary(saved);
    for (const task of saved.todos) {
      if (!saved.done.has(task.key)) $('pending').append(element('li',`#${task.turn} · ${task.text}`));
    }
    $('fork').disabled = items.size >= MAX.cards;
    if ($('fork').disabled) $('capacity').textContent = t('capacity');
  }
  renderLinks(item);
}
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  for (const node of document.querySelectorAll('[data-t]')) node.textContent = t(node.dataset.t);
  $('controls').disabled = !host;
  $('entry').hidden = !!items.size;
  $('work').hidden = !items.size;
  $('demo').disabled = !!$('input').value;
  $('status').textContent = t(status);
  $('status').setAttribute('role',['invalid','limit','reference'].includes(status) ? 'alert' : 'status');
  const cards = visible();
  if (!cards.includes(current)) current = cards[0] || null;
  for (const id of selected) if (!cards.includes(items.get(id))) selected.delete(id);
  renderCards(cards);
  renderDetail(current);
}
function clear() {
  items.clear();
  selected.clear();
  current = null;
  confirmClear(false);
  $('input').value = $('query').value = '';
  $('filter').value = 'active';
  $('group').value = 'project';
  status = host ? 'ready' : 'waiting';
  render();
}
$('query').maxLength = MAX.query;
listen($('lang'),'click',() => { zh = !zh; render(); });
listen($('input'),'input',() => { $('demo').disabled = !!$('input').value; });
listen($('demo'),'click',() => {
  if (!$('input').value) $('input').value = workPluginAssets.sample;
  $('demo').disabled = true;
});
listen($('load'),'click',() => {
  if (items.size) return;
  let sessions;
  try { sessions = parse($('input').value); }
  catch (error) {
    status = ['limit','reference'].includes(error.message) ? error.message : 'invalid';
    render();
    return;
  }
  for (const session of sessions) items.set(session.id,card(session));
  $('input').value = '';
  status = 'loaded';
  render();
  $('query').focus();
});
function confirmClear(show) {
  $('confirm').hidden = !show;
  $('work').inert = $('entry').inert = show;
  $('clear').disabled = show;
}
listen($('clear'),'click',() => { confirmClear(true); $('cancel').focus(); });
listen($('cancel'),'click',() => { confirmClear(false); $('clear').focus(); });
listen($('erase'),'click',() => { clear(); $('input').focus(); });
for (const id of ['query','filter','group']) {
  listen($(id),id === 'query' ? 'input' : 'change',() => { selected.clear(); render(); });
}
listen($('select'),'change',() => {
  selected.clear();
  if ($('select').checked) for (const item of visible()) selected.add(item.id);
  render();
});
for (const action of ['archive','restore']) {
  listen($(action),'click',() => {
    for (const item of visible()) if (selected.has(item.id)) item.archived = action === 'archive';
    selected.clear();
    render();
  });
}
listen($('star'),'click',() => { current.starred = !current.starred; render(); });
listen($('save'),'click',() => { current.snapshot = recap(current); render(); $('fork').focus(); });
listen($('discard'),'click',() => { current.snapshot = null; render(); $('save').focus(); });
listen($('fork'),'click',() => {
  const saved = current.snapshot;
  if (!saved || items.size >= MAX.cards) return;
  // '~' is outside the imported ID alphabet. Turn data is immutable, completion sets are independent.
  const branch = card({id:`~${items.size+1}`,project:current.project,title:current.title,turns:saved.turns},
    current,new Set(saved.done));
  items.set(branch.id,branch);
  selected.clear();
  open(branch,branch.index);
});
function leave() {
  window.removeEventListener('message',connect);
  const port = host;
  host = null;
  port?.close();
  clear();
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message',connect);
  const port = host = event.ports[0];
  port.onmessage = ({data}) => {
    if (port !== host || data?.type !== 'theme') return;
    if (['light','dark'].includes(data.mode)) document.documentElement.style.colorScheme = data.mode;
    if (['en','zh-CN'].includes(data.locale)) zh = data.locale === 'zh-CN';
    render();
  };
  port.onmessageerror = leave;
  port.addEventListener('close',leave);
  clear();
}
clear();
window.addEventListener('message',connect);
window.addEventListener('pagehide',leave);
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
