// pack.py prefixes work.mjs and the shared sum contract. No project data is cached on disk here.
const copy = {
  title:['Job Center','任务中心'], scope:['Local project · Updates on request','本机项目 · 手动刷新'],
  offline:['Waiting for the desktop bridge.','等待桌面桥接。'], closed:['Panel expired. Reopen it.','面板已过期，请重新打开。'],
  start:['Refresh receipts to check for unfinished jobs before creating one.','先刷新回执，核对未完成的任务后再创建。'],
  list:['Refresh receipts','刷新回执'], get:['Refresh details','刷新详情'],
  newJob:['New sum · 1 + … + N','新建求和 · 1 + … + N'], terms:['Last term N','末项 N'],
  range:[`Whole numbers 1–${MAX_TERMS}. Jobs continue after the panel closes.`, `整数 1–${MAX_TERMS}。关闭面板后任务仍会继续。`],
  invalid:['Enter a whole number in range.','请输入范围内的整数。'],
  create:['Create job','创建任务'], resume:['Resume','恢复'], pause:['Pause','暂停'], cancel:['Cancel','取消任务'],
  history:['Job receipts','任务回执'], attention:['Needs review','待处理'], empty:['No matching receipts.','没有符合条件的回执。'],
  running:['Running','运行中'], paused:['Paused','已暂停'], cancelled:['Cancelled','已取消'], failed:['Failed','失败'],
  interrupted:['Interrupted','已中断'], completed:['Completed','已完成'], timeout:['Timed out','超时'], archived:['Archived','已归档'],
  id:['Job ID','任务 ID'], requestId:['Creation request','创建请求 ID'], attempt:['Attempt','尝试次数'], steps:['Checkpoints','检查点数'],
  checkpoint:['Last saved sum','最近保存的和'], result:['Result','结果'], total:['Total','总数'],
  busy:['Waiting for the host…','等待宿主响应…'], ready:['Snapshot loaded. Select a receipt for details.','已读取快照，选择回执查看详情。'],
  checked:['Details checked.','已核对详情。'], changed:['Job changed. Review the latest details. No action sent.','任务有变化，请核对最新详情。未发送操作。'],
  accepted:['Accepted. Select the receipt to check progress.','已受理，选择回执核对进度。'],
  requested:['Request accepted. Refresh details to check the final state.','请求已受理。请刷新详情核对最终状态。'],
  missed:['Request not applied. Refresh details.','请求未生效，请刷新详情。'],
  error:['Read failed or invalid reply. Check the local project, version and grants. Refresh receipts.','读取失败或回包无效。请检查本机项目、版本和授权，刷新回执。'],
  unknown:['Outcome unknown. Do not resend. Refresh receipts and check the original request.','结果不明，请勿重发。刷新回执并核对原请求。'],
  match:['Select the matching request to verify the job. Do not resend.','请选择原请求的回执核对任务，请勿重发。'],
  unresolved:['No conclusive receipt. Do not repeat this operation.','回执仍无法确认，请勿重复操作。'],
  ack:['I reviewed the receipts · Allow other actions','已核对回执，允许其他操作'],
  review:['Check the input and attempt. Resume keeps the saved sum.','请核对输入与尝试次数。恢复会沿用已保存的和。'],
  stop:['Pause and cancel target this job ID. Changes take effect between steps.','暂停与取消按任务 ID 生效，在步骤之间处理。'],
  readOnly:['Read only','只读']
};
const $ = id => document.getElementById(id);
const label = (tag, text) => Object.assign(document.createElement(tag), {textContent:text});
let zh = navigator.language.startsWith('zh');
const tr = key => copy[key][Number(zh)];

// persistent/jobs.rs emits UUIDs, u32 attempts and at most 128 retained records.
const MAX_RECORDS = 128, MAX_ATTEMPT = 0xffffffff, DEFAULT_TERMS = 100;
const canResume = ['paused','cancelled','failed','timeout','interrupted'];
const states = [...canResume,'running','completed'];
const uuid = value => typeof value === 'string' && /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(value);
function ensure(ok) { if (!ok) throw Error('invalidJobReply'); }
function receipt(row) {
  ensure(uuid(row?.id) && uuid(row.requestId) && states.includes(row.status) &&
    Number.isInteger(row.attempt) && row.attempt >= 1 && row.attempt <= MAX_ATTEMPT &&
    Number.isInteger(row.steps) && row.steps >= 0 && row.steps < MAX_TERMS &&
    typeof row.archived === 'boolean' && !(row.archived && row.status === 'running'));
  const {id,requestId,status,attempt,steps,archived} = row;
  return {id,requestId,status,attempt,steps,archived};
}
function validateList({jobs}) {
  ensure(Array.isArray(jobs) && jobs.length <= MAX_RECORDS);
  const rows = jobs.map(receipt);
  for (const key of ['id','requestId']) ensure(new Set(rows.map(row => row[key])).size === rows.length);
  ensure(rows.filter(row => row.status === 'running').length <= 1);
  return rows;
}
function validateDetail(raw, previous) {
  const row = receipt(raw);
  const {task,checkpoint,result} = raw;
  ensure(row.id === previous.id && row.requestId === previous.requestId && row.attempt >= previous.attempt &&
    row.steps >= previous.steps && (!previous.archived || row.archived));
  if (previous.status !== 'running' && row.attempt === previous.attempt) {
    ensure(row.status === previous.status && row.steps === previous.steps);
  }
  if (previous.status === 'completed' || previous.archived) ensure(row.attempt === previous.attempt);
  ensure(exactFields(task,'kind','input') && task.kind === 'worker' && validTerms(task.input) &&
    (!previous.task || previous.task.input === task.input) && validCheckpoint(task.input, checkpoint) &&
    row.steps === (checkpoint?.index ?? 0));
  if (row.status === 'completed') ensure(result === sumTo(task.input) && row.steps === task.input - 1);
  else ensure(result === null || (row.status === 'failed' && exactFields(result,'error') && typeof result.error === 'string'));
  return {...row,task,checkpoint,result:row.status === 'completed' ? result : null};
}
const needsReview = row => !row.archived && canResume.includes(row.status);
const statusOf = row => tr(row.status) + (row.archived ? ` · ${tr('archived')}` : '');
const workerTask = input => ({kind:'worker',input});
let scope, jobs, detail, pending, note = 'offline', busy = false, closed = false;
let lastRequest = '';
const running = () => jobs?.some(row => row.status === 'running');
const locked = () => !scope || closed || busy || !jobs || !!pending;
function controls() {
  $('list').disabled = !scope || closed || busy;
  $('get').disabled = $('list').disabled || !detail;
  $('terms').disabled = !scope || closed || busy;
  const valid = validTerms($('terms').valueAsNumber);
  $('range').textContent = tr('range') + (valid ? '' : ' ' + tr('invalid'));
  $('range').classList.toggle('warning', !valid);
  const full = jobs?.length === MAX_RECORDS && !jobs.some(j => j.archived || j.status === 'completed');
  $('create').disabled = locked() || running() || !valid || full;
  $('resume').disabled = locked() || running() || !detail || !needsReview(detail) || detail.attempt === MAX_ATTEMPT;
  $('pause').disabled = $('cancel').disabled = locked() || detail?.status !== 'running';
  $('ack').hidden = busy || !pending?.reviewed || !jobs;
}
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  $('language').textContent = zh ? 'English' : '中文';
  for (const element of document.querySelectorAll('[data-t]')) element.textContent = tr(element.dataset.t);
  $('status').textContent = tr(busy ? 'busy' : note);
  $('status').classList.toggle('warning', ['unknown','error','unresolved','match'].includes(note));
  const reference = lastRequest ? `${tr('requestId')} · ${lastRequest}` : '';
  const attempt = pending?.attempt ? ` · ${tr('attempt')} ${pending.attempt}` : '';
  $('receipt').textContent = pending ? `${tr(pending.action)}${attempt} · ${reference}` : reference;
  $('summary').textContent = jobs ? `${tr('total')} ${jobs.length} · ${tr('attention')} ${jobs.filter(needsReview).length}` : '';
  $('rows').replaceChildren();
  for (const row of (jobs ?? []).slice().reverse()) {
    if ($('attention').checked && !needsReview(row)) continue;
    const button = document.createElement('button');
    button.disabled = busy;
    button.setAttribute('aria-current', String(row.id === detail?.id));
    button.append(label('strong', statusOf(row)), label('small',`${tr('attempt')} ${row.attempt} · ${tr('steps')} ${row.steps}`),
      label('small',`${tr('requestId')} · ${row.requestId}`));
    button.onclick = event => { if (event.isTrusted && jobs?.includes(row)) operate('get', row); };
    $('rows').append(button);
  }
  if (jobs && !$('rows').childElementCount) $('rows').append(label('p',tr('empty')));
  $('detail').hidden = !detail;
  $('fields').replaceChildren();
  $('state').textContent = $('count').textContent = $('hint').textContent = '';
  $('progress').value = 0;
  if (detail) {
    const {id,requestId,attempt,steps,checkpoint,result,task,status} = detail;
    $('state').textContent = statusOf(detail);
    const count = status === 'completed' ? task.input : steps;
    $('count').textContent = `1 + … + ${task.input} · ${count} / ${task.input}`;
    $('progress').max = task.input;
    $('progress').value = count;
    for (const [key,value] of Object.entries({id,requestId,attempt,steps,checkpoint:checkpoint?.sum,result})) {
      $('fields').append(label('dt',tr(key)),label('dd',value ?? '—'));
    }
    $('resume').hidden = !needsReview(detail);
    $('pause').hidden = $('cancel').hidden = status !== 'running';
    $('hint').textContent = tr(needsReview(detail) ? 'review' : status === 'running' ? 'stop' : 'readOnly');
  }
  controls();
}

// Only an explicit read may reconcile a missing reply. Never replay a mutation.
function reconcile() {
  if (!pending) return;
  const row = jobs.find(job => job.requestId === pending.requestId);
  if (!row || detail?.id !== row.id) {
    pending.reviewed = !row;
    if (row) $('attention').checked = false;
    note = row ? 'match' : 'unresolved';
    return;
  }
  ensure(detail.task.input === pending.input && (!pending.id ||
    (row.id === pending.id && row.attempt >= pending.attempt)));
  const settled = pending.action === 'create' || row.attempt > pending.attempt ||
    (pending.action !== 'resume' && row.status !== 'running');
  if (settled) pending = null;
  else {
    pending.reviewed = true;
    note = 'unresolved';
  }
}
async function readDetail(row) {
  const raw = await scope.call('get', {id:row.id});
  detail = validateDetail(raw, row);
  jobs = validateList({jobs:jobs.map(item => item.id === row.id ? detail : item)});
  note = 'checked';
}
async function write(action, previous) {
  const creating = action === 'create';
  const input = creating ? $('terms').valueAsNumber : previous.task.input;
  ensure(validTerms(input));
  if (!creating) {
    // Pause/cancel carry only an ID. Recheck the visible attempt before the native prompt.
    await readDetail(previous);
    if (detail.attempt !== previous.attempt || detail.status !== previous.status || detail.archived) {
      note = 'changed';
      return;
    }
  }
  const requestId = creating ? newRequestId() : previous.requestId;
  const task = workerTask(input);
  const args = creating ? {requestId,task} : action === 'resume' ?
    {id:previous.id,attempt:previous.attempt,task} : {id:previous.id};
  pending = {action,requestId,input,id:previous?.id,attempt:previous?.attempt};
  lastRequest = requestId;
  render();
  const reply = await scope.call(action,args);
  if (creating || action === 'resume') {
    const row = receipt(reply);
    ensure(row.requestId === requestId && row.status === 'running' && !row.archived);
    if (creating) {
      ensure(row.attempt === 1 && row.steps === 0 && !jobs.some(j => j.id === row.id || j.requestId === requestId));
      // The host may compact old records during creation. Keep only the confirmed receipt at capacity.
      jobs = jobs.length === MAX_RECORDS ? [row] : [...jobs,row];
    } else {
      ensure(row.id === previous.id && row.attempt === previous.attempt + 1 && row.steps === previous.steps);
      jobs = jobs.map(j => j.id === row.id ? row : j);
    }
    detail = null;
    $('attention').checked = false;
    note = 'accepted';
    pending = null;
  } else {
    ensure(exactFields(reply,'requested') && (reply.requested === true || (action === 'cancel' && reply.requested === false)));
    note = reply.requested ? 'requested' : 'missed';
    if (!reply.requested) pending = null;
  }
}
async function operate(action, row) {
  if (closed || busy || !scope) return;
  const reading = action === 'list' || action === 'get';
  if (!reading && (locked() || $(action).disabled)) return;
  busy = true;
  render();
  try {
    if (action === 'list') {
      jobs = validateList(await scope.call('list',{}));
      detail = null;
      note = 'ready';
    } else if (action === 'get') await readDetail(row);
    else await write(action,action === 'create' ? null : detail);
    if (reading) reconcile();
  } catch {
    jobs = detail = null;
    if (pending) pending.reviewed = false;
    note = pending ? 'unknown' : 'error';
  } finally {
    busy = false;
    if (!closed) {
      render();
      if (action === 'get' && detail) $('state').focus();
    }
  }
}
$('terms').max = MAX_TERMS;
$('terms').value = DEFAULT_TERMS;
$('terms').oninput = controls;
$('attention').onchange = render;
$('language').onclick = () => { zh = !zh; render(); };
$('ack').onclick = event => {
  if (!event.isTrusted || busy || !jobs || !pending?.reviewed) return;
  pending = null;
  note = 'ready';
  render();
};
for (const action of ['list','get','create','pause','resume','cancel']) {
  $(action).onclick = event => { if (event.isTrusted && !$(action).disabled) operate(action,detail); };
}
window.addEventListener('work-ready', ({detail:work}) => {
  if (closed) return;
  scope = work.scope();
  note = 'start';
  let palette = [];
  work.theme.subscribe(({locale,mode,values}) => {
    if (locale) zh = locale === 'zh-CN';
    const root = document.documentElement;
    root.classList.toggle('dark', mode === 'dark');
    root.style.colorScheme = mode ?? 'light dark';
    for (const token of palette) root.style.removeProperty(token);
    palette = Object.keys(values);
    for (const [token,value] of Object.entries(values)) root.style.setProperty(token,value);
    render();
  });
}, {once:true});
window.addEventListener('pagehide', () => {
  closed = true;
  scope?.dispose();
  jobs = detail = pending = null;
  lastRequest = '';
  note = 'closed';
  busy = false;
  render();
}, {once:true});
render();
