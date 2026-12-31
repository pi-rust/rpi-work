// Two host-bound documents use fixed scopes. Never select a storage namespace from user input.
const main = document.querySelector('main');
const scope = main.dataset.scope;
if (!['project', 'session'].includes(scope)) throw new Error('scope');
const storage = {scope: 'panel', key: `notes.v1.${scope}`};
const limits = {
  notes: 32, subject: 80, source: 160, body: 3000, vector: 4096,
  dimensions: 256, magnitude: 1e6, timeout: 15000,
  // Desktop storage value and context item wire limits, in UTF-8 bytes.
  value: 15 * 1024, offer: 8 * 1024, minBudget: 32, maxBudget: 4096, budget: 800,
};
const encoder = new TextEncoder();
const bytes = value => encoder.encode(value).length;
const count = value => Array.from(value).length;
const normalized = value => value.normalize('NFKC').toLowerCase().replace(/\s+/gu, ' ').trim();
const clean = (value, max, multiline = false) => typeof value === 'string' && value.length <= max &&
  value.trim() !== '' && !/[\p{Cc}\p{Cs}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(
    multiline ? value.replace(/[\n\t\r]/g, '') : value);
const mask = value => value
  .replace(/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)/gi, '•••')
  .replace(/(?:authorization|api[_ -]?key|token|pass(?:word|wd)|secret|密码|密钥|令牌)\s*["']?\s*[:=：]\s*[^\r\n]+/gi, '•••')
  .replace(/\b(?:bearer\s+\S+|(?:sk-|ghp_|github_pat_)[a-z0-9_-]{8,})/gi, '•••')
  .replace(/[\w.+-]+@[\w.-]+\.[a-z]{2,}/gi, '•••')
  .replace(/\+?\d(?:[ -]?\d){9,15}/g, '•••');
const fields = ['subject', 'source', 'body'];
const sensitive = note => fields.some(key => mask(note[key]) !== note[key]);
const conflicts = (a, b) => normalized(a.subject) === normalized(b.subject) && a.body !== b.body;
const citation = note => `[${scope === 'project' ? 'P' : 'S'}${note.id}]`;
const cite = (note, text = note.body) => `${citation(note)} ${note.subject} · ${note.source}\n${text}`;
function validVector(v) {
  return Array.isArray(v) && v.length >= 2 && v.length <= limits.dimensions &&
    v.every(x => Number.isFinite(x) && Math.abs(x) <= limits.magnitude) && Math.hypot(...v) > 0;
}
function parseVector(text) {
  try {
    if (text.length > limits.vector) return null;
    const vector = JSON.parse(text);
    return validVector(vector) ? vector : null;
  } catch { return null; }
}
function validNote(note) {
  return fields.every(key => clean(note?.[key], limits[key], key === 'body')) &&
    !sensitive(note) && (note.vector === null || validVector(note.vector));
}
function decode(reply) {
  if (reply?.found === false && reply.value === null) return {scope, next: 1, notes: []};
  const data = reply?.value;
  if (reply?.found !== true || data?.scope !== scope || !Number.isSafeInteger(data.next) ||
      data.next < 1 || !Array.isArray(data.notes) || data.notes.length > limits.notes ||
      Object.keys(data).length !== 3 || bytes(JSON.stringify(data)) > limits.value) return null;
  let last = 0;
  for (const note of data.notes) {
    if (!validNote(note) || Object.keys(note).length !== 5 || !Number.isSafeInteger(note.id) ||
        note.id <= last || note.id >= data.next) return null;
    last = note.id;
  }
  return data;
}

// Latin word tokens and overlapping Han bigrams keep both search paths fully offline.
function terms(text) {
  const result = new Map();
  const add = term => result.set(term, (result.get(term) || 0) + 1);
  const words = normalized(text).replace(/\p{Script=Han}+/gu, ' $& ').match(/[\p{L}\p{N}_]+/gu) || [];
  for (const word of words) {
    if (!/\p{Script=Han}/u.test(word)) { add(word); continue; }
    const chars = Array.from(word);
    chars.forEach((ch, i) => { add(ch); if (i) add(chars[i - 1] + ch); });
  }
  return result;
}
function sparseScores(documents, query) {
  const vectors = documents.map(terms);
  const frequency = new Map();
  for (const v of vectors) for (const term of v.keys()) frequency.set(term, (frequency.get(term) || 0) + 1);
  function unit(v) {
    let sum = 0;
    for (const [term, tf] of v) {
      const weight = (1 + Math.log(tf)) * (1 + Math.log((1 + vectors.length) / (1 + (frequency.get(term) || 0))));
      sum += weight * weight;
      v.set(term, weight);
    }
    for (const [term, weight] of v) v.set(term, weight / Math.sqrt(sum));
    return v;
  }
  const target = unit(terms(query));
  return vectors.map(v => {
    let score = 0;
    for (const [term, weight] of unit(v)) score += weight * (target.get(term) || 0);
    return score;
  });
}
function cosine(a, b) {
  const left = Math.hypot(...a), right = Math.hypot(...b);
  return a.reduce((sum, x, i) => sum + (x / left) * (b[i] / right), 0);
}
function rank(notes, method, query) {
  if (!query && method !== 'dense') return {rows: notes.map(note => ({note})), skipped: 0};
  const vector = method === 'dense' && parseVector(query);
  if (method === 'dense' && !vector) return null;
  const docs = notes.map(note => fields.map(key => note[key]).join(' '));
  const scores = method === 'local' && sparseScores(docs, query);
  const rows = [];
  let skipped = 0;
  notes.forEach((note, i) => {
    if (vector) {
      if (note.vector?.length !== vector.length) { skipped++; return; }
      rows.push({note, score: cosine(note.vector, vector)});
    } else if (scores) {
      if (scores[i] > 0) rows.push({note, score: scores[i]});
    } else if (normalized(docs[i]).includes(normalized(query))) rows.push({note});
  });
  return {rows: rows.sort((a, b) => (b.score ?? 0) - (a.score ?? 0)), skipped};
}
function extract(text, query) {
  const sentences = text.split(/(?<=[。！？!?\n])|(?<=\.)\s+/u).map(s => s.trim()).filter(Boolean);
  if (!sentences?.length) return text;
  if (!query) return sentences[0];
  const scores = sparseScores(sentences, query);
  return sentences[scores.indexOf(Math.max(...scores))];
}

const labels = JSON.parse(workPluginAssets.labels);
let language = 0;
const tr = (key, ...args) => labels[key][language].replace(/\{(\d+)\}/g, (_, index) => args[index]);
const $ = id => document.getElementById(id);
function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}
document.head.append(element('style', workPluginAssets.style));
// This template has no user or bridge data. Dynamic text goes through textContent.
main.innerHTML = `
<header>
  <div class="row"><h1 data-label="${scope}"></h1>
    <button id="open" class="primary" data-label="open" disabled></button>
    <button id="lock" data-label="lock" hidden></button></div>
  <p data-label="privacy"></p>
</header>
<div role="status" id="status"></div>
<div id="workspace" class="columns" hidden>
  <section>
    <button id="edit" data-label="edit"></button>
    <aside id="editor" hidden>
      <button id="example" data-label="example"></button>
      <label><span data-label="subject"></span><input id="subject"></label>
      <label><span data-label="source"></span><input id="source"></label>
      <label><span data-label="body"></span><textarea id="body" rows="4"></textarea></label>
      <label><span data-label="vector"></span><textarea id="vector" rows="2"></textarea></label>
      <div class="row"><button id="review" data-label="review"></button><button id="cancel" data-label="cancel"></button></div>
      <div id="advice" role="alert"></div>
      <button id="redact" data-label="redact" hidden></button>
    </aside>
    <aside id="reviewBox" hidden>
      <h2 id="reviewTitle"></h2><pre id="change"></pre><div class="warn" id="conflicts"></div>
      <button class="primary" id="save"></button><button id="discard" data-label="cancel"></button>
    </aside>
    <label><span data-label="budget"></span><input type="number" id="budget" min="${limits.minBudget}" max="${limits.maxBudget}" value="${limits.budget}"></label>
    <label><input type="checkbox" id="extract"><span data-label="extract"></span></label>
    <button id="preview" data-label="preview"></button>
    <aside id="candidate" hidden>
      <p id="summary"></p><pre id="context"></pre><div class="row" id="trace"></div>
      <p data-label="hint"></p>
      <label><input type="checkbox" id="check"><span data-label="check"></span></label>
      <button id="offer" class="primary" data-label="offer" disabled></button>
    </aside>
  </section>
  <section>
    <h2 data-label="library"></h2>
    <label><span data-label="method"></span><select id="method">
      <option value="literal" data-label="literal"></option><option value="local" data-label="local"></option><option value="dense" data-label="dense"></option>
    </select></label>
    <label><span data-label="query"></span><input id="query"></label>
    <div class="row"><button id="search" data-label="search"></button><button id="all" data-label="all"></button></div>
    <p id="matches" aria-live="polite"></p><p id="skipped"></p><div id="results"></div>
  </section>
</div>`;
for (const input of main.querySelectorAll('input,textarea')) {
  input.autocomplete = 'off';
  input.spellcheck = false;
}
let db, change, candidate, result, port, pending;
let sequence = 0;
const selected = new Set();
let message = ['waiting'];
function status(...args) {
  message = args;
  $('status').textContent = tr(...args);
}
function resetPreview() {
  candidate = null;
  $('candidate').hidden = true;
  $('context').textContent = $('summary').textContent = '';
  $('trace').replaceChildren();
  $('check').checked = false;
  $('offer').disabled = true;
}
function resetChange() {
  change = null;
  $('reviewBox').hidden = $('redact').hidden = true;
  $('change').textContent = $('conflicts').textContent = $('advice').textContent = '';
}
function closeEditor() {
  resetChange();
  $('editor').hidden = true;
  $('example').disabled = false;
  for (const button of $('results').querySelectorAll('button')) button.disabled = false;
  $('edit').hidden = false;
  for (const key of [...fields, 'vector']) $(key).value = '';
}
function clearResults() {
  result = null;
  selected.clear();
  resetPreview();
  $('results').replaceChildren();
  $('matches').textContent = $('skipped').textContent = '';
}
function clearView(reason) {
  db = null;
  closeEditor();
  clearResults();
  $('workspace').hidden = $('lock').hidden = true;
  $('workspace').inert = false;
  $('open').disabled = !port;
  $('query').value = '';
  $('method').value = 'literal';
  $('budget').value = limits.budget;
  $('extract').checked = false;
  status(reason);
}
function applyTheme(theme) {
  const root = document.documentElement;
  const mode = ['light', 'dark'].includes(theme.mode) ? theme.mode :
    (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  root.dataset.mode = root.style.colorScheme = mode;
  for (const key of ['--bg', '--card', '--fg', '--muted', '--line', '--accent', '--red']) {
    const value = theme.values?.[key];
    if (typeof value === 'string' && /^#[\da-f]{6}(?:[\da-f]{2})?$/i.test(value)) root.style.setProperty(key, value);
    else root.style.removeProperty(key);
  }
  const next = theme.locale === 'zh-CN' ? 1 : theme.locale === 'en' ? 0 : language;
  if (language !== next) {
    resetChange();
    resetPreview();
  }
  language = next;
  root.lang = language ? 'zh-CN' : 'en';
  for (const node of main.querySelectorAll('[data-label]')) node.textContent = tr(node.dataset.label);
  status(...message);
  if (result) displayResults();
}
function info() { status('read', db.notes.length, bytes(JSON.stringify(db))); }

function warning(note) {
  const others = db.notes.filter(other => conflicts(note, other)).map(citation);
  return others.length ? tr('conflict', others.join(', ')) : '';
}
function updateMatches() { $('matches').textContent = tr('matches', result.rows.length, selected.size); }
function displayResults() {
  const container = $('results');
  container.replaceChildren();
  updateMatches();
  $('skipped').textContent = result.skipped ? tr('skipped', result.skipped) : '';
  for (const {note, score} of result.rows) {
    const row = element('article');
    row.id = `note-${note.id}`;
    row.tabIndex = -1;
    const label = element('label');
    const checkbox = element('input');
    checkbox.type = 'checkbox';
    checkbox.checked = selected.has(note.id);
    checkbox.onchange = () => {
      if (checkbox.checked) selected.add(note.id);
      else selected.delete(note.id);
      resetPreview();
      updateMatches();
      info();
    };
    label.append(checkbox, element('strong', `${citation(note)} ${note.subject}`));
    if (score !== undefined) label.append(element('small', ` · ${score.toFixed(3)}`));
    row.append(label, element('small', note.source), element('pre', note.body));
    if (note.vector) {
      const details = element('details');
      details.append(element('summary', tr('dense')), element('pre', JSON.stringify(note.vector)));
      row.append(details);
    }
    const risk = warning(note);
    if (risk) row.append(element('p', risk, 'warn'));
    const remove = element('button', tr('remove'));
    remove.disabled = !$('editor').hidden;
    remove.onclick = () => stage(note, true);
    row.append(remove);
    container.append(row);
  }
}
function search() {
  clearResults();
  const query = $('query').value.trim();
  if (query.length > limits.vector) return status('longQuery', limits.vector);
  result = rank(db.notes, $('method').value, query);
  if (!result) return status('badVector');
  displayResults();
  info();
}
function showAll() {
  $('method').value = 'literal';
  $('query').value = '';
  search();
}
function stage(note, remove) {
  resetPreview();
  resetChange();
  const next = remove ? db.next : db.next + 1;
  const notes = remove ? db.notes.filter(other => other.id !== note.id) : [...db.notes, note];
  const value = {scope, next, notes};
  if (!decode({found: true, value})) return status('full');
  change = value;
  $('reviewBox').hidden = false;
  $('reviewTitle').textContent = tr(remove ? 'reviewRemove' : 'reviewAdd');
  $('change').textContent = cite(note) + (note.vector ? `\n${JSON.stringify(note.vector)}` : '');
  $('conflicts').textContent = warning(note);
  $('save').textContent = tr(remove ? 'confirmRemove' : 'save');
  info();
  $('reviewTitle').tabIndex = -1;
  $('reviewTitle').focus();
}
function review() {
  resetChange();
  const note = {id: db.next};
  for (const key of fields) note[key] = $(key).value.trim();
  if (fields.some(key => note[key].length > limits[key])) return status('invalid');
  const vector = $('vector').value.trim();
  if (sensitive(note)) {
    $('advice').replaceChildren(element('p', tr('sensitive'), 'warn'),
      element('pre', fields.map(key => mask(note[key])).join('\n')));
    $('redact').hidden = false;
    return;
  }
  note.vector = vector ? parseVector(vector) : null;
  if (vector && !note.vector) return status('badVector');
  if (!validNote(note)) return status('invalid');
  if (db.notes.some(other => fields.every(key => other[key] === note[key]))) return status('duplicate');
  stage(note, false);
}
function preview() {
  resetPreview();
  if (!selected.size) return status('choose');
  const notes = result.rows.map(row => row.note).filter(note => selected.has(note.id));
  if (notes.some(a => notes.some(b => conflicts(a, b)))) return status('resolve');
  const full = notes.map(note => cite(note)).join('\n\n');
  const query = $('method').value === 'dense' ? '' : $('query').value.trim();
  const text = $('extract').checked ? notes.map(note => cite(note, extract(note.body, query))).join('\n\n') : full;
  const budget = Number($('budget').value);
  if (!Number.isInteger(budget) || budget < limits.minBudget || budget > limits.maxBudget ||
      count(text) > budget || bytes(text) > limits.offer) return status('over');
  if (mask(text) !== text) return status('sensitive');
  candidate = {id: `notes-${scope}`, title: tr(scope), text};
  $('summary').textContent = tr('summary', count(full), count(text), bytes(text));
  $('context').textContent = text;
  for (const note of notes) {
    const link = element('button', tr('trace', citation(note)));
    link.onclick = () => $(`note-${note.id}`).focus();
    $('trace').append(link);
  }
  $('candidate').hidden = false;
  info();
  $('summary').tabIndex = -1;
  $('summary').focus();
}

// Only one outstanding call per document. Any uncertain operation requires an explicit new read.
function expire() {
  clearTimeout(handshake);
  clearTimeout(pending?.timer);
  pending = null;
  port?.close();
  port = null;
  window.removeEventListener('message', connect);
  clearView('expired');
}
function request(action, args, accept) {
  if (!port || pending) return;
  const id = String(++sequence);
  pending = {id, accept, timer: setTimeout(expire, limits.timeout)};
  $('open').disabled = true;
  $('workspace').inert = true;
  status('busy');
  try { port.postMessage({type: 'call', action, id, arguments: args}); }
  catch { expire(); }
}
function reply({data}) {
  if (data?.type === 'theme') return applyTheme(data);
  if (!pending || data?.type !== 'result' || data.id !== pending.id) return;
  const {timer, accept} = pending;
  clearTimeout(timer);
  pending = null;
  try {
    if ('error' in data || !accept(data.value)) return clearView('failed');
    if (!pending) $('workspace').inert = false;
  } catch { clearView('failed'); }
}
function sameSnapshot(actual, expected) {
  if (actual.next !== expected.next || actual.notes.length !== expected.notes.length) return false;
  return actual.notes.every((note, index) => {
    const original = expected.notes[index];
    return ['id', ...fields].every(key => note[key] === original[key]) &&
      JSON.stringify(note.vector) === JSON.stringify(original.vector);
  });
}
function read(expected) {
  request('read', storage, reply => {
    const actual = decode(reply);
    if (!actual || (expected && !sameSnapshot(actual, expected))) return false;
    db = actual;
    $('workspace').hidden = $('lock').hidden = false;
    closeEditor();
    showAll();
    if (expected) status('verified', db.notes.length);
    return true;
  });
}
function connect(event) {
  if (event.source !== parent || parent === window || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message', connect);
  clearTimeout(handshake);
  port = event.ports[0];
  port.onmessage = reply;
  port.onmessageerror = expire;
  clearView('ready');
}
$('open').onclick = () => read();
$('lock').onclick = () => pending ? expire() : clearView('ready');
$('edit').onclick = () => {
  resetChange();
  $('edit').hidden = true;
  $('editor').hidden = false;
  for (const button of $('results').querySelectorAll('button')) button.disabled = true;
  $('subject').focus();
};
$('cancel').onclick = closeEditor;
$('example').onclick = () => {
  if ([...fields, 'vector'].some(key => $(key).value)) return;
  $('subject').value = tr('sampleKey');
  $('source').value = tr('sampleSource');
  $('body').value = tr('sampleText');
  $('vector').value = '[1,0]';
  $('example').disabled = true;
  resetChange();
};
$('editor').oninput = () => {
  resetChange();
  $('example').disabled = [...fields, 'vector'].some(key => $(key).value);
};
$('review').onclick = review;
$('redact').onclick = () => {
  for (const key of fields) $(key).value = mask($(key).value);
  $('vector').value = '';
  resetChange();
};
$('discard').onclick = resetChange;
$('save').onclick = () => {
  if (!change) return;
  const expected = change;
  request('write', {...storage, value: expected}, reply => {
    if (reply?.stored !== true) return false;
    read(expected);
    return true;
  });
};
$('query').oninput = $('method').onchange = clearResults;
$('query').onkeydown = event => { if (!event.isComposing && event.key === 'Enter') search(); };
$('search').onclick = search;
$('all').onclick = showAll;
$('extract').onchange = $('budget').oninput = resetPreview;
$('preview').onclick = preview;
$('check').onchange = () => { $('offer').disabled = !candidate || !$('check').checked; };
$('offer').onclick = () => {
  if (!candidate || !$('check').checked) return;
  request('offer', {items: [candidate]}, reply => {
    if (reply?.offered !== 1) return false;
    resetPreview();
    status('offered');
    return true;
  });
};
applyTheme({});
window.addEventListener('pagehide', expire, {once: true});
window.addEventListener('message', connect);
const handshake = setTimeout(expire, limits.timeout);
parent.postMessage({type: 'rpi-component-ready', protocol: 1}, '*');
