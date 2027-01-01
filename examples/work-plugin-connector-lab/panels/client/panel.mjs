// pack.py places the unmodified connectors.mjs module before this entry.
const $ = id => document.getElementById(id);
const copy = {
  title:['Connector Lab','连接器实验室'],
  notice:['Offline · Synthetic counts only. No sign-in, network, execution or sending. Closing clears all samples.',
    '离线 · 仅显示合成计数。无登录、联网、执行或发送。关闭后清空样本状态。'],
  serviceText:['Service','服务'], accountText:['Account','样本账户'],
  development:['Development','开发'], office:['Office','办公'], ai:['AI','AI'],
  scopeText:['Local access','本地范围'], durationText:['Lifetime','有效期'],
  summary:['Total','总数'], breakdown:['Total + subset','总数与子集'],
  grant:['Grant sample access','授权查看样本'], replace:['Replace grant and clear receipts','重新授权并清空回执'],
  revoke:['Revoke','撤权'], disconnect:['Disconnect','断开'], reconnect:['Reconnect','重连'],
  ungranted:['No sample access','未授权'], revoked:['Revoked','已撤权'], expired:['Expired','已过期'],
  disconnected:['Disconnected','已断开'], granted:['Granted','已授权'],
  until:['until','到期时间'], available:['Previews left','剩余预览次数'], next:['Next slot','下次可用'],
  prepare:['Prepare','准备'], historyText:['Local receipts','本地回执'],
  hint:['Prepare a request, then confirm to reveal sample counts. No external action is available.',
    '选择预览范围，再手动确认查看样本计数。此处没有外部操作。'],
  confirm:['Confirm preview','确认预览'], query:['Check receipt','查询回执'], empty:['No receipts','暂无回执'],
  awaitingReview:['Awaiting local review','待本地确认'], previewOnly:['Sample preview only','仅样本预览'],
  auditText:['Recent local events','最近本地事件'],
  rateLimited:['Preview limit reached','预览已限流'], historyFull:['Receipts full. Replace the grant to clear them.','回执已满，重新授权可清空。'],
  scopeDenied:['Outside this grant','超出授权范围'], invalidGrant:['Invalid selection','选择无效'],
  invalidState:['Invalid state','状态无效'], staleGrant:['Grant no longer valid','授权已失效'],
  invalidTicket:['Receipt unavailable','回执不可用'], closed:['Panel closed','面板已关闭'],
  unavailable:['Unavailable. Reopen this panel.','不可用，请重新打开面板。'],
};
const registry = createOfflineConnectors(1);
const sessions = new Map();
let locale = navigator.language.startsWith('zh') ? 'zh-CN' : 'en';
let port, timer, selected, entry, stopped = false, problem = '';
const tr = key => (copy[key] ?? copy.unavailable)[locale === 'en' ? 0 : 1];
const stamp = ms => new Date(ms).toLocaleTimeString(locale,{hour12:false});
function options(id, items) {
  const element = $(id), previous = element.value;
  element.replaceChildren(...items.map(([value,label]) => new Option(label,value)));
  if (items.some(([value]) => String(value) === previous)) element.value = previous;
}
function translate() {
  document.documentElement.lang = locale;
  $('language').textContent = locale === 'en' ? '中文' : 'English';
  for (const key of ['title','notice','serviceText','accountText','scopeText','durationText','revoke',
    'hint','historyText','confirm','query','auditText']) $(key).textContent = tr(key);
  for (const view of connectorPolicy.scopes) $(view).textContent = `${tr('prepare')} · ${tr(view)}`;
  options('service',connectorCatalog.map(d => [d.id,`${tr(d.category)} · ${d.name[locale]}`]));
  options('account',connectorPolicy.accounts.map(a => [a,a]));
  options('scope',connectorPolicy.scopes.map(s => [s,tr(s)]));
  options('duration',connectorPolicy.lifetimesMs.map(ms => [ms,`${ms / 1000} ${locale === 'en' ? 's' : '秒'}`]));
}
function selectPair() {
  selected = connectorCatalog.find(d => d.id === $('service').value);
  const connection = registry.bind(selected.id,$('account').value);
  if (!sessions.has(connection)) sessions.set(connection,{connection, tickets:[], lease:null, index:0});
  entry = sessions.get(connection);
  $('scope').selectedIndex = $('duration').selectedIndex = 0;
}
function forget() {
  entry.lease = null;
  entry.index = 0;
  entry.tickets.length = 0;
}
function render() {
  clearTimeout(timer);
  const state = entry.connection.state();
  const active = state.status === 'granted', offline = state.status === 'disconnected';
  if (!active) forget();
  $('metric').textContent = `${selected.total[locale]} / ${selected.subset[locale]}`;
  $('status').textContent = active ? `${tr('granted')} · ${tr(state.scope)} · ${tr('until')} ${stamp(state.expiresAt)}` : tr(state.status);
  $('rate').textContent = `${tr('available')} ${state.remaining}/${connectorPolicy.limit}` +
    (!state.remaining ? ` · ${tr('next')} ${stamp(state.refillAt)}` : '');
  $('grant').disabled = offline;
  $('grant').textContent = tr(active ? 'replace' : 'grant');
  $('revoke').disabled = !active;
  $('link').textContent = tr(offline ? 'reconnect' : 'disconnect');
  const full = entry.tickets.length >= connectorPolicy.history;
  $('summary').disabled = !active || !state.remaining || full;
  $('breakdown').disabled = $('summary').disabled || state.scope !== 'breakdown';
  $('error').textContent = problem ? tr(problem) : full ? tr('historyFull') : '';
  const ticket = entry.tickets[entry.index];
  options('history',ticket ? entry.tickets.map((t,i) => [i,`#${t.id} · ${tr(t.view)}`]) : [['',tr('empty')]]);
  $('history').selectedIndex = entry.index;
  $('query').disabled = $('history').disabled = !ticket;
  const receipt = ticket && entry.lease.receipt(ticket);
  $('confirm').disabled = receipt?.status !== 'awaitingReview';
  let text = receipt ? tr(receipt.status) : '';
  if (receipt?.status === 'previewOnly') {
    text += `\n${selected.total[locale]} · ${receipt.total}`;
    if ('subset' in receipt) text += `\n${selected.subset[locale]} · ${receipt.subset}`;
  }
  $('receipt').textContent = text;
  $('audit').replaceChildren(...state.audit.map(event => {
    const li = document.createElement('li');
    li.textContent = tr(event);
    return li;
  }));
  // Wake at the next expiry or rate change, even if some quota remains.
  const next = [state.expiresAt, state.refillAt].filter(Boolean);
  if (next.length) timer = setTimeout(() => update(), Math.max(0,Math.min(...next) - Date.now()));
}
function update(action) {
  if (stopped) return;
  problem = '';
  try { action?.(); } catch (e) { problem = Object.hasOwn(copy,e.message) ? e.message : 'unavailable'; }
  try { render(); } catch { leave('unavailable'); }
}
function leave(reason) {
  if (stopped) return;
  stopped = true;
  window.removeEventListener('message',connect);
  clearTimeout(timer);
  port?.close();
  registry.close();
  sessions.clear();
  entry = null;
  $('controls').disabled = $('language').disabled = true;
  for (const key of ['history','receipt','audit','error','rate']) $(key).replaceChildren();
  $('status').textContent = tr(reason === 'unavailable' ? reason : 'closed');
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message',connect);
  port = event.ports[0];
  port.onmessage = ({data}) => {
    if (stopped || data?.type !== 'theme') return;
    if (['dark','light'].includes(data.mode)) document.documentElement.style.colorScheme = data.mode;
    if (['en','zh-CN'].includes(data.locale)) update(() => { locale = data.locale; translate(); });
  };
  port.onmessageerror = leave;
  port.addEventListener('close',leave);
  $('controls').disabled = false;
}
$('language').onclick = () => update(() => { locale = locale === 'en' ? 'zh-CN' : 'en'; translate(); });
$('service').onchange = $('account').onchange = () => update(selectPair);
$('grant').onclick = () => update(() => {
  const lease = entry.connection.grant($('scope').value, Number($('duration').value));
  forget();
  entry.lease = lease;
});
$('revoke').onclick = () => update(entry.connection.revoke);
$('link').onclick = () => update(() => {
  const c = entry.connection;
  if (c.state().status === 'disconnected') c.reconnect();
  else c.disconnect();
});
for (const view of connectorPolicy.scopes) $(view).onclick = () => update(() => {
  entry.tickets.push(entry.lease.prepare(view));
  entry.index = entry.tickets.length - 1;
});
$('history').onchange = () => update(() => { entry.index = $('history').selectedIndex; });
$('confirm').onclick = () => update(() => entry.lease.confirm(entry.tickets[entry.index]));
$('query').onclick = () => update();
window.addEventListener('pagehide',leave);
window.addEventListener('message',connect);
update(() => { translate(); selectPair(); });
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
