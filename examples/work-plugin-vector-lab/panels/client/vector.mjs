// Limits apply to this in-memory panel only. Bytes are UTF-8, budgets are code points.
const MAX = {rows:32, bytes:64*1024, source:160, body:4096, vector:8192, dim:256, budget:8192, option:24};
const MIN_DIM = 2;
const defaults = {min:'0', top:'5', budget:'1200'};
const labels = {
  title:['Vector Lab','向量检索'], lang:['中文','English'],
  notice:['Use sanitized samples only. This panel keeps data in memory and only previews citations. It never contacts services or changes a conversation.', '请只输入脱敏样本。数据仅保存在面板内存中，引用仅供预览。不会连接外部服务或修改会话。'],
  waiting:['Waiting for panel protocol 1','等待面板协议 1'],
  library:['Local excerpts','本机摘录'], entries:['entries','条'], dim:['dimensions','维'], bytes:['UTF-8 bytes','UTF-8 字节'],
  format:[`Use nonzero JSON vectors from one space (${MIN_DIM}–${MAX.dim} finite numbers). The first entry sets the dimension.`, `请输入同一空间的非零 JSON 向量（${MIN_DIM}–${MAX.dim} 个有限数值）。首条摘录决定维数。`],
  source:['Source and location','来源及位置'], body:['Excerpt','摘录原文'], vector:['Sample vector','样本向量'],
  add:['Add entry','添加条目'], edit:['Edit','编辑'], save:['Save changes','保存更改'], cancel:['Reset form','重置表单'],
  remove:['Delete this entry…','删除此条目…'], confirm:['Confirm deletion','确认删除'],
  search:['Cosine search','余弦检索'], query:['Query vector','查询向量'], filter:['Source contains (optional)','来源包含（选填）'],
  min:['Min. cosine','最低相似度'], top:['Top K','最多返回条数'], budget:['Character budget','字符预算'], run:['Search','检索'],
  preview:['Citation preview','引用预览'], results:['Ranked matches','匹配结果排名'],
  hint:['Expand a citation to review the original and vector. Entries that do not fit are skipped whole.', '展开引用可回看原文和向量。预算不足时整条跳过。'],
  hits:['matches','条匹配'], included:['included','已纳入'], skipped:['over budget','超出预算'], sources:['distinct sources','个不同来源'], chars:['code points','码点'],
  invalidText:[`Enter plain text without control or direction override characters. Source ≤ ${MAX.source}, excerpt ≤ ${MAX.body} UTF-8 bytes.`, `请输入不含控制字符或双向覆盖符的纯文本。来源最多 ${MAX.source}、摘录最多 ${MAX.body} 个 UTF-8 字节。`],
  invalidVector:[`Expected a JSON array of ${MIN_DIM}–${MAX.dim} finite numbers within ${MAX.vector} UTF-8 bytes.`, `请填写包含 ${MIN_DIM}–${MAX.dim} 个有限数值的 JSON 数组，最多 ${MAX.vector} 个 UTF-8 字节。`],
  zero:['A zero vector has no cosine similarity.', '零向量无法计算余弦相似度。'],
  mismatch:['Required dimension','所需维数'], capacity:['Entry count or byte capacity exceeded.', '条数或字节数超出容量。'],
  empty:['Add an excerpt before searching.', '请先添加摘录。'],
  invalidOptions:[`Use up to ${MAX.option} characters per number. Set a minimum from −1 to 1, integer K from 1 to ${MAX.rows} and integer budget from 1 to ${MAX.budget}.`, `每个数字最多 ${MAX.option} 个字符。最低相似度范围为 −1 到 1，返回条数为 1 到 ${MAX.rows} 的整数，预算为 1 到 ${MAX.budget} 的整数。`],
};
let zh = navigator.language.startsWith('zh');
const t = key => labels[key][Number(zh)];
const encoder = new TextEncoder();
const bytes = value => encoder.encode(value).length;
function check(ok, key) { if (!ok) throw new Error(key); }
function text(raw, limit, multiline = false) {
  check(raw.length <= limit && bytes(raw) <= limit && !/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069\ud800-\udfff]/u.test(raw) &&
    (multiline || !/[\t\n]/.test(raw)), 'invalidText');
  return raw.trim();
}
function vector(raw, dimension) {
  check(raw.length <= MAX.vector && bytes(raw) <= MAX.vector, 'invalidVector');
  let values;
  try { values = JSON.parse(raw); } catch { throw new Error('invalidVector'); }
  check(Array.isArray(values) && values.length >= MIN_DIM && values.length <= MAX.dim && values.every(Number.isFinite), 'invalidVector');
  check(!dimension || dimension === values.length, 'mismatch');
  check(values.some(value => value !== 0), 'zero');
  return values;
}
// Rescale each input before multiplying so even extreme finite magnitudes are safe.
function scaled(values) {
  const scale = Math.max(...values.map(Math.abs));
  return values.map(value => value / scale);
}
const dot = (a,b) => a.reduce((sum,value,i) => sum + value*b[i], 0);
function cosine(a,b) {
  const score = dot(a,b) / Math.sqrt(dot(a,a)*dot(b,b));
  return Math.max(-1, Math.min(1,score));
}
function integer(raw, max) {
  check(raw.length <= MAX.option && /^\d+$/.test(raw) && Number(raw) >= 1 && Number(raw) <= max, 'invalidOptions');
  return Number(raw);
}
function search(rows, {query,filter,min,top,budget}) {
  check(rows.length, 'empty');
  const q = scaled(vector(query,rows[0].values.length));
  const fragment = text(filter,MAX.source).toLowerCase();
  check(min.length <= MAX.option && /^-?(?:1(?:\.0+)?|0(?:\.\d+)?|\.\d+)$/.test(min), 'invalidOptions');
  const k = integer(top, MAX.rows);
  const limit = integer(budget, MAX.budget);
  const ranked = rows.filter(row => row.source.toLowerCase().includes(fragment))
    .map(row => ({row, score:cosine(q,scaled(row.values))}))
    .filter(hit => hit.score >= Number(min))
    .sort((a,b) => b.score - a.score || a.row.id - b.row.id);
  const hits = ranked.slice(0,k);
  const sources = new Set();
  let preview = '', used = 0, included = 0;
  for (const hit of hits) {
    const {id,source,body} = hit.row;
    const block = `${preview ? '\n\n' : ''}[V${id}] ${source}\n> ${body.replaceAll('\n','\n> ')}`;
    const size = Array.from(block).length;
    hit.fits = used + size <= limit;
    if (hit.fits) {
      preview += block;
      used += size;
      included++;
      sources.add(source);
    }
  }
  return {hits, total:ranked.length, preview, used, limit, included, sources:sources.size};
}

const $ = id => document.getElementById(id);
const fields = ['source','body','vector'];
const options = ['query','filter',...Object.keys(defaults)];
const size = rows => bytes(JSON.stringify(rows));
let host, rows = [], nextId = 1, editing, report, entryError, queryError;
function element(tag, content) {
  const el = document.createElement(tag);
  el.textContent = content;
  return el;
}
function errorLabel(key) {
  if (!key) return '';
  return key === 'mismatch' ? `${t(key)} · ${rows[0].values.length}` : t(key);
}
function renderReport() {
  $('queryError').textContent = errorLabel(queryError);
  $('report').hidden = !report;
  $('results').replaceChildren();
  $('summary').textContent = '';
  $('preview').textContent = '';
  if (!report) return;
  const {hits,total,preview,used,limit,included,sources} = report;
  $('summary').textContent = `${hits.length}/${total} ${t('hits')} · ${included} ${t('included')} · ${sources} ${t('sources')} · ${used}/${limit} ${t('chars')} · ${bytes(preview)} ${t('bytes')}`;
  $('preview').textContent = preview;
  for (const {row,score,fits} of hits) {
    const item = document.createElement('article');
    const header = document.createElement('div');
    header.className = 'row';
    const value = element('span',score.toFixed(6));
    value.className = 'score';
    header.append(element('strong',t(fits ? 'included' : 'skipped')),value);
    const details = document.createElement('details');
    details.append(element('summary',`[V${row.id}] ${row.source}`),element('pre',row.body),element('pre',JSON.stringify(row.values)));
    item.append(header,details);
    $('results').append(item);
  }
}
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  for (const el of document.querySelectorAll('[data-t]')) el.textContent = t(el.dataset.t);
  $('controls').disabled = !host;
  $('status').textContent = host ? '' : t('waiting');
  $('format').textContent = t('format');
  $('usage').textContent = `${rows.length}/${MAX.rows} ${t('entries')} · ${size(rows)}/${MAX.bytes} ${t('bytes')} · ${rows[0]?.values.length ?? '—'} ${t('dim')}`;
  $('library').replaceChildren();
  for (const row of rows) {
    const line = document.createElement('div');
    line.className = 'row entry';
    const edit = element('button', t('edit'));
    edit.onclick = event => {
      if (!event.isTrusted || !host || !rows.includes(row)) return;
      setEditor(row);
      render();
      $('source').focus();
    };
    line.append(element('span',`[V${row.id}] ${row.source}`), edit);
    $('library').append(line);
  }
  $('mode').textContent = editing ? `${t('edit')} [V${editing.id}]` : t('add');
  $('save').textContent = editing ? t('save') : t('add');
  $('removal').hidden = !editing;
  $('target').textContent = editing ? `[V${editing.id}] ${editing.source}` : '';
  $('entryError').textContent = errorLabel(entryError);
  renderReport();
}
function setEditor(row) {
  editing = row;
  entryError = null;
  $('source').value = row?.source ?? '';
  $('body').value = row?.body ?? '';
  $('vector').value = row ? JSON.stringify(row.values) : '';
  $('removal').open = false;
}
function commit(updated) {
  rows = updated;
  setEditor();
  report = queryError = null;
  render();
}
$('save').onclick = event => {
  if (!event.isTrusted || !host) return;
  let updated;
  try {
    const source = text($('source').value,MAX.source);
    const body = text($('body').value,MAX.body,true);
    check(source && body, 'invalidText');
    const values = vector($('vector').value,rows[0]?.values.length);
    const row = {id:editing?.id ?? nextId,source,body,values};
    updated = editing ? rows.map(old => old === editing ? row : old) : [...rows,row];
    check(updated.length <= MAX.rows && size(updated) <= MAX.bytes, 'capacity');
  } catch (error) {
    entryError = error.message;
    $('entryError').textContent = errorLabel(entryError);
    return;
  }
  if (!editing) nextId++;
  commit(updated);
};
$('cancel').onclick = () => { setEditor(); render(); };
$('confirm').onclick = event => {
  if (!event.isTrusted || !host || !editing || !$('removal').open) return;
  commit(rows.filter(row => row !== editing));
};
$('run').onclick = event => {
  if (!event.isTrusted || !host) return;
  report = queryError = null;
  try { report = search(rows,Object.fromEntries(options.map(key => [key,$(key).value]))); }
  catch (error) { queryError = error.message; }
  renderReport();
};
for (const key of options) $(key).oninput = () => {
  report = queryError = null;
  renderReport();
};
for (const key of fields) $(key).oninput = () => {
  entryError = null;
  $('entryError').textContent = '';
  $('removal').open = false;
};
$('lang').onclick = () => { zh = !zh; render(); };
function reset() {
  for (const key of options) $(key).value = defaults[key] ?? '';
  nextId = 1;
  commit([]);
}
function leave() {
  window.removeEventListener('message', connect);
  host?.close();
  host = null;
  reset();
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message', connect);
  const port = host = event.ports[0];
  port.onmessage = ({data}) => {
    if (host !== port || data?.type !== 'theme') return;
    if (['dark','light'].includes(data.mode)) document.documentElement.style.colorScheme = data.mode;
    if (['zh-CN','en'].includes(data.locale)) zh = data.locale === 'zh-CN';
    render();
  };
  port.onmessageerror = leave;
  port.addEventListener('close',leave);
  reset();
}
reset();
window.addEventListener('message',connect);
window.addEventListener('pagehide',leave);
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
