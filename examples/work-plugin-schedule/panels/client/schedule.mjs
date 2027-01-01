// Project-local simulation. Only the protocol handshake and incoming theme use the bridge.
const labels = {
  schedule:['Task schedule','任务日程'],lang:['中文','English'],
  notice:['Memory only. Use sanitized samples. Closing the panel discards the plan. No calendar sync or task execution.','仅在内存中预览，请使用脱敏样本。关闭面板即丢弃计划，不同步日历或执行任务。'],
  waiting:['Waiting for panel protocol 1','等待面板协议 1'],ready:['Ready · offline','已就绪 · 离线'],
  add:['New task','新建任务'],edit:['Edit task','编辑任务'],import:['Import sample','导入样本'],clear:['Clear plan','清空计划'],
  calendar:['Calendar','日历'],date:['Date','日期'],prev:['Previous week','上一周'],next:['Next week','下一周'],days:['Scheduled dates','有任务的日期'],
  gantt:['Daily Gantt','当日甘特图'],minutes:['min','分钟'],tasks:['tasks','项任务'],
  empty:['No tasks on this date. Add a task or import a sample.','当天没有任务。可新建任务或导入样本。'],
  choose:['Select a bar to inspect dependencies.','点击甘特条查看依赖关系。'],none:['None','无'],
  id:['Task ID','任务 ID'],title:['Title','标题'],start:['Start','开始时间'],end:['End','结束时间'],
  dependsOn:['Depends on','前置任务'],dependents:['Required by','后续任务'],
  json:['Sanitized task array (JSON)','脱敏任务数组（JSON）'],sample:['Fill example','填入示例'],
  replace:['Confirming replaces the entire in-memory plan.','确认后会替换整个内存计划。'],
  rules:['Use a letter followed by letters, digits, _ or - for the ID. One calendar, same-day times, no overlap.','ID 用英文字母开头，后接英文字母、数字、_ 或 -。所有任务共用一个日历，限当日完成且不得重叠。'],
  review:['Preview','预览'],back:['Back','上一步'],cancel:['Cancel','取消'],confirm:['Confirm locally','本地确认'],
  saved:['Plan updated in memory','内存计划已更新'],cleared:['Plan cleared','计划已清空'],
  invalid:['Check the JSON array and required task fields.','请检查 JSON 数组和任务必填字段。'],
  limit:['Input exceeds the size, task or dependency limit.','输入大小、任务或依赖数量超限。'],
  badId:['Invalid or duplicate task ID.','任务 ID 无效或重复。'],badTitle:['Enter a nonblank single-line title without surrounding spaces or control characters.','请填写非空单行标题，去除首尾空格和控制字符。'],
  badDate:['Choose a valid date in range.','请选择范围内的有效日期。'],badTime:['Use HH:mm and end after start on the same day.','请按 HH:mm 填写时间，结束必须晚于当日开始时间。'],
  missing:['Unknown or repeated dependency','依赖不存在或重复'],cycle:['Dependency cycle','循环依赖'],
  order:['A prerequisite finishes too late','前置任务完成过晚'],overlap:['Overlapping tasks','任务时间重叠'],
};
let zh = navigator.language.startsWith('zh');
const t = key => labels[key][Number(zh)];
const locale = () => zh ? 'zh-CN' : 'en';
const MAX = {tasks:48, links:8, input:32*1024, title:80, id:20};
const FIRST = '2000-01-01', LAST = '2099-12-31';
const WEEK = 7, HOUR = 60;
const mondayOf = day => shift(day,-((new Date(day).getUTCDay()+WEEK-1)%WEEK));
const timePattern = /^(?:[01]\d|2[0-3]):[0-5]\d$/;
function validDay(value) {
  if (!/^\d{4}-\d\d-\d\d$/.test(value) || value < FIRST || value > LAST) return false;
  const date = new Date(value+'T00:00:00Z');
  return Number.isFinite(date.getTime()) && iso(date) === value;
}
// The same fields drive the form, extraction and strict sample validation.
const schema = [
  {key:'id',type:'text',maxLength:MAX.id,error:'badId',valid:s => /^[A-Za-z][A-Za-z0-9_-]*$/.test(s)},
  {key:'title',type:'text',maxLength:MAX.title,error:'badTitle',valid:s => s && s.trim() === s && !/[\p{Cc}\p{Cs}\p{Bidi_Control}\u2028\u2029]/u.test(s)},
  {key:'date',type:'date',min:FIRST,max:LAST,error:'badDate',valid:validDay},
  {key:'start',type:'time',error:'badTime',valid:s => timePattern.test(s)},
  {key:'end',type:'time',error:'badTime',valid:s => timePattern.test(s)},
  {key:'dependsOn',type:'checkbox',error:'missing',valid:Array.isArray},
];
class Invalid extends Error {
  constructor(key,...ids) { super(key); this.ids = ids; }
}
function validate(tasks) {
  if (!Array.isArray(tasks) || !tasks.length) throw new Invalid('invalid');
  if (tasks.length > MAX.tasks) throw new Invalid('limit');
  const index = new Map();
  for (const task of tasks) {
    if (!task || typeof task !== 'object' || Array.isArray(task) || Object.keys(task).length !== schema.length) throw new Invalid('invalid');
    for (const field of schema) {
      const value = task[field.key];
      if (!Object.hasOwn(task,field.key) || (field.type !== 'checkbox' && typeof value !== 'string') ||
          (field.maxLength && value.length > field.maxLength) || !field.valid(value)) throw new Invalid(field.error);
    }
    if (index.has(task.id)) throw new Invalid('badId',task.id);
    if (task.start >= task.end) throw new Invalid('badTime',task.id);
    if (task.dependsOn.length > MAX.links) throw new Invalid('limit',task.id);
    index.set(task.id,task);
  }
  // Resolve the entire graph before testing order, so a cycle is reported as such.
  const visiting = new Set(), done = new Set();
  function visit(task) {
    if (visiting.has(task.id)) throw new Invalid('cycle',task.id);
    if (done.has(task.id)) return;
    visiting.add(task.id);
    const links = task.dependsOn;
    if (new Set(links).size !== links.length || links.some(id => !index.has(id))) throw new Invalid('missing',task.id);
    for (const id of links) visit(index.get(id));
    visiting.delete(task.id);
    done.add(task.id);
  }
  tasks.forEach(visit);
  for (const task of tasks) for (const id of task.dependsOn) {
    const parent = index.get(id);
    if (parent.date + parent.end > task.date + task.start) throw new Invalid('order',id,task.id);
  }
  const sorted = [...tasks].sort((a,b) => (a.date+a.start).localeCompare(b.date+b.start));
  for (let i=1;i<sorted.length;i++) {
    const a = sorted[i-1], b = sorted[i];
    if (a.date === b.date && a.end > b.start) throw new Invalid('overlap',a.id,b.id);
  }
  return sorted;
}
function parse(text) {
  if (text.length > MAX.input || new TextEncoder().encode(text).length > MAX.input) throw new Invalid('limit');
  return validate(JSON.parse(text));
}
// Dates and clock times are floating values. UTC arithmetic only moves calendar days.
const iso = date => date.toISOString().slice(0,10);
function today() {
  const now = new Date();
  const day = iso(new Date(Date.UTC(now.getFullYear(),now.getMonth(),now.getDate())));
  return validDay(day) ? day : FIRST;
}
function shift(day,n) {
  const date = new Date(day+'T00:00:00Z');
  date.setUTCDate(date.getUTCDate()+n);
  return iso(date);
}
const minutes = s => Number(s.slice(0,2))*HOUR + Number(s.slice(3));
const range = task => `${task.start}–${task.end}`;
const name = task => `${task.id} · ${task.title}`;
const $ = id => document.getElementById(id);
function el(tag,text='') {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}
function on(node,type,run) {
  node.addEventListener(type,event => {
    if (host && event.isTrusted && node.isConnected && !node.closest('[hidden]')) run();
  });
}
function button(text,run,pressed) {
  const node = el('button',text);
  if (pressed !== undefined) node.setAttribute('aria-pressed',String(pressed));
  on(node,'click',run);
  return node;
}
let host, tasks = [], day = today(), selected, mode, pending, notice = 'waiting', problem;
function status() {
  $('status').setAttribute('role',problem ? 'alert' : 'status');
  $('status').textContent = problem ? [t(problem.message),...problem.ids].join(' · ') : t(notice);
}
function fail(error) {
  problem = error instanceof Invalid ? error : new Invalid('invalid');
  status();
  $('status').focus();
}
function select(task) {
  day = task.date;
  selected = task;
  renderBoard();
  $('details').querySelector('h2').focus();
}
function go(value) {
  if (!validDay(value)) {
    $('day').value = day;
    fail(new Invalid('badDate'));
    return;
  }
  day = value;
  selected = tasks.find(task => task.date === day);
  problem = null;
  notice = 'ready';
  render();
}
function calendar() {
  $('day').value = day;
  const dates = [...new Set(tasks.map(task => task.date))];
  const prompt = new Option(t('days'),'');
  prompt.disabled = true;
  $('days').replaceChildren(prompt,...dates.map(date => new Option(date,date)));
  $('days').value = dates.includes(day) ? day : '';
  $('days').disabled = !dates.length;
  const monday = mondayOf(day);
  $('prev').disabled = monday <= FIRST;
  $('next').disabled = shift(monday,WEEK) > LAST;
  const weekday = new Intl.DateTimeFormat(locale(),{weekday:'short',timeZone:'UTC'});
  $('week').replaceChildren();
  for (let i=0;i<WEEK;i++) {
    const date = shift(monday,i);
    const count = tasks.filter(task => task.date === date).length;
    const cell = button('',() => go(date),day === date);
    cell.disabled = !validDay(date);
    cell.title = `${date} · ${count} ${t('tasks')}`;
    cell.setAttribute('aria-label',cell.title);
    cell.append(el('span',weekday.format(new Date(date))),el('div',date.slice(-2)),el('b',count || ''));
    $('week').append(cell);
  }
}
function gantt() {
  const rows = tasks.filter(task => task.date === day);
  $('axis').replaceChildren();
  $('gantt').replaceChildren();
  $('duration').textContent = '';
  if (!rows.length) { $('gantt').append(el('p',t('empty'))); return; }
  const start = rows[0].start, end = rows.at(-1).end;
  const width = minutes(end)-minutes(start);
  $('axis').append(el('small',start),el('small',end));
  let total = 0;
  for (const task of rows) {
    const length = minutes(task.end)-minutes(task.start);
    total += length;
    const row = button('',() => select(task),task === selected);
    const label = el('div');
    label.className = 'row between';
    label.append(el('strong',name(task)),el('small',range(task)));
    const track = el('span'), bar = el('span');
    track.className = 'track';
    bar.className = 'bar';
    bar.style.marginLeft = `${100*(minutes(task.start)-minutes(start))/width}%`;
    bar.style.width = `${100*length/width}%`;
    track.append(bar);
    row.append(label,track);
    $('gantt').append(row);
  }
  $('duration').textContent = `${rows.length} ${t('tasks')} · ${total} ${t('minutes')}`;
}
function details() {
  const box = $('details');
  box.replaceChildren();
  if (!selected) { box.append(el('p',t('choose'))); return; }
  const title = el('h2',name(selected));
  title.tabIndex = -1;
  const edit = button(t('edit'),() => begin('edit'));
  edit.id = 'edit';
  box.append(title,el('p',`${day} · ${range(selected)}`),edit);
  for (const [key,links] of [
    ['dependsOn',tasks.filter(task => selected.dependsOn.includes(task.id))],
    ['dependents',tasks.filter(task => task.dependsOn.includes(selected.id))],
  ]) {
    const group = el('div');
    group.className = 'stack';
    group.id = key;
    group.append(el('h3',t(key)));
    if (!links.length) group.append(el('small',t('none')));
    for (const task of links) {
      const link = button(name(task),() => select(task));
      link.className = 'link';
      link.append(el('small',`${task.date} · ${range(task)}`));
      group.append(link);
    }
    box.append(group);
  }
}
function renderBoard() {
  $('count').textContent = `${tasks.length}/${MAX.tasks} ${t('tasks')}`;
  $('add').disabled = tasks.length >= MAX.tasks;
  $('clear').disabled = !tasks.length;
  calendar();
  gantt();
  details();
}

// Keep editing controls intact through preview and locale changes. Only pending
// contains a validated candidate, and only the visible confirm step adopts it.
function buildForm(task) {
  for (const field of schema) {
    if (field.type === 'checkbox') {
      const group = el('fieldset');
      group.className = 'full';
      const legend = el('legend');
      legend.dataset.t = field.key;
      group.append(legend);
      const choices = el('div');
      choices.className = 'choices';
      for (const item of tasks) {
        if (item === task) continue;
        const input = el('input');
        input.type = field.type;
        input.value = item.id;
        input.checked = task.dependsOn.includes(item.id);
        const label = el('label');
        label.className = 'row';
        label.append(input,el('span',`${name(item)} · ${item.date} ${range(item)}`));
        choices.append(label);
      }
      if (!choices.childElementCount) {
        const empty = el('small');
        empty.dataset.t = 'none';
        choices.append(empty);
      }
      group.append(choices);
      $('fields').append(group);
      continue;
    }
    const label = el('label'), caption = el('span'), input = el('input');
    caption.dataset.t = field.key;
    input.id = `field-${field.key}`;
    input.type = field.type;
    input.required = true;
    input.autocomplete = 'off';
    input.spellcheck = false;
    if (field.key === 'id') input.readOnly = mode === 'edit';
    if (field.type === 'date') label.className = 'full';
    for (const key of ['min','max','maxLength']) if (field[key]) input[key] = field[key];
    input.value = task[field.key] || '';
    label.append(caption,input);
    $('fields').append(label);
  }
}
function readForm() {
  return Object.fromEntries(schema.map(({key,type}) => [key,type === 'checkbox'
    ? Array.from($('fields').querySelectorAll('input:checked'),input => input.value)
    : $(`field-${key}`).value]));
}
function resetWizard() {
  mode = pending = problem = null;
  $('input').value = '';
  $('fields').replaceChildren();
  $('preview').replaceChildren();
}
function begin(action) {
  resetWizard();
  mode = action;
  notice = 'ready';
  if (mode === 'add' || mode === 'edit') buildForm(mode === 'edit' ? selected : {date:day,dependsOn:[]});
  if (mode === 'clear') pending = {plan:[]};
  render();
  $('step').focus();
}
function preview() {
  if (!mode || pending) return;
  try {
    if (mode === 'import') {
      const plan = parse($('input').value);
      pending = {plan,focus:plan[0]};
    } else {
      const focus = readForm();
      const candidate = mode === 'edit' ? tasks.map(item => item === selected ? focus : item) : [...tasks,focus];
      pending = {plan:validate(candidate),focus};
    }
  } catch (error) { fail(error); return; }
  problem = null;
  render();
  $('step').focus();
}
function finish(confirm) {
  if (confirm && !pending) return;
  notice = 'ready';
  if (confirm) {
    tasks = pending.plan;
    selected = pending.focus;
    day = selected?.date || today();
    notice = tasks.length ? 'saved' : 'cleared';
  }
  resetWizard();
  render();
  $('status').focus();
}
function renderWizard() {
  const reviewing = !!pending;
  $('step').textContent = mode === 'clear' ? t('clear')
    : `${reviewing ? '2/2' : '1/2'} · ${t(mode)}${reviewing ? ' · '+t('review') : ''}`;
  $('source').hidden = reviewing || mode !== 'import';
  $('fields').hidden = reviewing || mode === 'import';
  $('preview').hidden = !reviewing;
  $('back').hidden = !reviewing || mode === 'clear';
  $('review').hidden = reviewing;
  $('confirm').hidden = !reviewing;
  $('hint').textContent = mode === 'clear' ? `${tasks.length} → 0 ${t('tasks')}`
    : mode === 'import' ? `${t('replace')} ${MAX.input/1024} KiB · ${MAX.tasks} ${t('tasks')}`
    : `${t('rules')} ${t('dependsOn')} ≤ ${MAX.links}`;
  $('preview').replaceChildren();
  if (!reviewing) return;
  const rows = mode === 'edit' || mode === 'add' ? [pending.focus] : pending.plan;
  for (const item of rows) {
    const row = el('article');
    row.append(el('strong',name(item)),el('div',`${item.date} · ${range(item)}`),
      el('small',`${t('dependsOn')} · ${item.dependsOn.join(', ') || t('none')}`));
    $('preview').append(row);
  }
}
function render() {
  document.documentElement.lang = locale();
  for (const node of document.querySelectorAll('[data-t]')) node.textContent = t(node.dataset.t);
  for (const key of ['day','prev','days','next']) {
    $(key).title = t(key === 'day' ? 'date' : key);
    $(key).setAttribute('aria-label',$(key).title);
  }
  $('controls').disabled = !host;
  $('home').hidden = !host || !!mode;
  $('wizard').hidden = !mode;
  status();
  if (!host) return;
  if (mode) renderWizard();
  else renderBoard();
}
$('day').min = FIRST;
$('day').max = LAST;
on($('day'),'change',() => go($('day').value));
on($('days'),'change',() => go($('days').value));
on($('prev'),'click',() => go(shift(day,-WEEK) < FIRST ? FIRST : shift(day,-WEEK)));
on($('next'),'click',() => go(shift(day,WEEK) > LAST ? LAST : shift(day,WEEK)));
on($('lang'),'click',() => { zh = !zh; render(); });
for (const key of ['add','import','clear']) on($(key),'click',() => begin(key));
on($('sample'),'click',() => { $('input').value = workPluginAssets.sample; problem = null; status(); });
on($('input'),'input',() => {
  // Never silently turn a truncated paste into a different valid plan.
  if ($('input').value.length > MAX.input) { $('input').value = ''; fail(new Invalid('limit')); }
});
on($('review'),'click',preview);
on($('back'),'click',() => { pending = null; render(); $('step').focus(); });
on($('cancel'),'click',() => finish(false));
on($('confirm'),'click',() => finish(true));

function leave() {
  window.removeEventListener('message',connect);
  host?.close();
  host = null;
  resetWizard();
  tasks = [];
  selected = null;
  day = today();
  $('day').value = '';
  for (const id of ['week','days','details','axis','gantt','duration','count','hint','step']) $(id).replaceChildren();
  notice = 'waiting';
  render();
}
function connect(event) {
  if (!event.isTrusted || parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message',connect);
  const port = host = event.ports[0];
  port.onmessage = ({data}) => {
    if (host !== port || data?.type !== 'theme') return;
    if (['dark','light'].includes(data.mode)) document.documentElement.style.colorScheme = data.mode;
    if (['zh-CN','en'].includes(data.locale)) zh = data.locale === 'zh-CN';
    render();
  };
  port.onmessageerror = leave;
  port.addEventListener('close',leave);
  notice = 'ready';
  render();
}
render();
window.addEventListener('message',connect);
window.addEventListener('pagehide',leave);
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
