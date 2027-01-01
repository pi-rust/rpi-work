// The host binds this document to the local project and archive. No caller-supplied scope.
const limits = {
  source: 160, key: 80, body: 6000, query: 160, entries: 48,
  minBudget: 32, maxBudget: 4096, budget: 800, timeout: 60000,
  request: 15 * 1024, context: 8 * 1024, // desktop.vault.set and desktop.offerContext
};
const encoder = new TextEncoder();
const bytes = text => encoder.encode(text).length;
const size = text => Array.from(text).length;
const fold = text => text.normalize('NFKC').toLowerCase().replace(/\s+/gu, ' ').trim();
const fields = ['source', 'key', 'body'];
const sameFact = (a, b) => fold(a.key) === fold(b.key);
const sameEntry = (a, b) => sameFact(a, b) && fold(a.source) === fold(b.source);
const duplicate = (a, b) => sameFact(a, b) && a.body === b.body;
const conflict = (a, b) => sameFact(a, b) && a.body !== b.body;
const cite = entry => `[P${entry.id}]`;
// Keep embedded lines from posing as additional citation headers.
const quote = (entry, text = entry.body) => `${cite(entry)} ${entry.source} · ${entry.key}\n> ${text.replaceAll('\n', '\n> ')}`;
const plain = value => typeof value === 'string' && !/[\p{Cc}\p{Cs}\p{Bidi_Control}\u2028\u2029]/u.test(value);
const shape = (value, keys) => value && typeof value === 'object' && !Array.isArray(value) &&
  Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
function validEntry(entry) {
  return shape(entry, ['id', ...fields]) && Number.isSafeInteger(entry.id) && entry.id > 0 &&
    fields.every(key => {
      const text = entry[key];
      return typeof text === 'string' && text.length > 0 && text.length <= limits[key] &&
        text.trim() === text && plain(key === 'body' ? text.replace(/[\n\t]/g, '') : text);
    });
}
const empty = () => ({format: 1, next: 1, entries: []});
const fits = (version, value) => bytes(JSON.stringify({expectedVersion: version, value})) <= limits.request;
function validDocument(value, version) {
  if (!shape(value, ['format', 'next', 'entries']) || value.format !== 1 ||
      !Number.isSafeInteger(value.next) || value.next < 1 || !Array.isArray(value.entries) ||
      value.entries.length > limits.entries || !value.entries.every(validEntry) || !fits(version - 1, value)) return false;
  return value.entries.every((entry, i, all) => entry.id < value.next && (!i || entry.id > all[i-1].id) &&
    !all.slice(0, i).some(other => sameEntry(entry, other) || duplicate(entry, other)));
}
function sameDocument(a, b) {
  return a.next === b.next && a.entries.length === b.entries.length && a.entries.every((entry, i) =>
    ['id', ...fields].every(key => entry[key] === b.entries[i][key]));
}

// Use word tokens plus Han characters and adjacent Han pairs without a segmenter.
function terms(text) {
  const tokens = new Set();
  for (const word of fold(text).match(/\p{Script=Han}+|(?:(?!\p{Script=Han})[\p{L}\p{N}])+/gu) ?? []) {
    if (!/\p{Script=Han}/u.test(word)) tokens.add(word);
    else {
      let previous = '';
      for (const character of word) {
        tokens.add(character);
        if (previous) tokens.add(previous + character);
        previous = character;
      }
    }
  }
  return tokens;
}
class LocalIndex {
  postings = new Map();
  document = empty();
  // Keep postings for unchanged entries, including after an explicit verification read.
  sync(next) {
    const changed = (entry, other) => !other.entries.some(item => item.id === entry.id &&
      fields.every(key => entry[key] === item[key]));
    const tokens = entry => terms(fields.map(key => entry[key]).join('\n'));
    for (const entry of this.document.entries) {
      if (!changed(entry, next)) continue;
      for (const term of tokens(entry)) {
        const ids = this.postings.get(term);
        ids.delete(entry.id);
        if (!ids.size) this.postings.delete(term);
      }
    }
    for (const entry of next.entries) {
      if (!changed(entry, this.document)) continue;
      for (const term of tokens(entry)) {
        if (!this.postings.has(term)) this.postings.set(term, new Set());
        this.postings.get(term).add(entry.id);
      }
    }
    this.document = next;
  }
  search(query) {
    const scores = new Map();
    const entries = this.document.entries;
    if (!query) return entries;
    for (const term of terms(query)) {
      const ids = this.postings.get(term);
      if (!ids) continue;
      const weight = 1 + Math.log(entries.length / ids.size);
      for (const id of ids) scores.set(id, (scores.get(id) ?? 0) + weight);
    }
    return entries.filter(entry => scores.has(entry.id)).sort((a, b) => scores.get(b.id) - scores.get(a.id));
  }
}
function extract(text, queryTerms) {
  let best = '', high = -1;
  for (const sentence of text.split(/(?<=[。！？!?])|(?<=\.)\s+|\n+/u)) {
    if (!sentence.trim()) continue;
    const score = [...terms(sentence)].filter(term => queryTerms.has(term)).length;
    if (score > high) { best = sentence.trim(); high = score; }
  }
  return best;
}

const $ = id => document.getElementById(id);
const main = document.querySelector('main');
const labels = JSON.parse(workPluginAssets.labels);
let language = 0, state = ['waiting'];
const tr = (key, ...args) => labels[key][language].replace(/\{(\d+)\}/g, (_, i) => args[i]);
function element(tag, text) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}
function status(...args) {
  state = args;
  $('status').textContent = tr(...args);
}
let index = new LocalIndex(), version = null, present = false, verify = false;
let port, pending, sequence = 0, staged, candidate;
const dirty = () => Boolean(staged || fields.some(key => $(key).value));
function controls() {
  const locked = version === null;
  main.hidden = locked;
  main.inert = !!pending;
  $('load').disabled = !port || !!pending || dirty();
  $('lock').disabled = locked && !pending;
  $('erase').disabled = locked || !!pending || !present || dirty();
  $('preview').disabled = dirty();
  for (const action of $('results').querySelectorAll('button')) action.disabled = dirty();
  $('inventory').textContent = locked ? '' : tr('inventory', version, index.document.entries.length);
}
function invalidatePreview() {
  candidate = null;
  $('candidate').hidden = $('offer').disabled = true;
  $('check').checked = false;
  $('context').textContent = $('summary').textContent = '';
  $('trace').replaceChildren();
}
function cancel(clearFields = true) {
  staged = null;
  $('change').hidden = true;
  $('diff').textContent = $('operation').textContent = $('conflicts').textContent = '';
  if (clearFields) for (const key of fields) $(key).value = '';
  invalidatePreview();
  controls();
}
function reset(message) {
  index = new LocalIndex();
  version = null;
  present = verify = false;
  $('results').replaceChildren();
  $('query').value = '';
  $('budget').value = limits.budget;
  $('extract').checked = true;
  cancel();
  status(message);
}
function theme(data) {
  const next = Number(data.locale === 'zh-CN');
  const root = document.documentElement;
  root.style.colorScheme = data.mode === 'dark' ? 'dark' : 'light';
  for (const key of ['--fg','--bg','--muted','--card','--line','--accent']) {
    const color = data.values?.[key];
    if (typeof color === 'string' && /^#[a-f0-9]{6}([a-f0-9]{2})?$/i.test(color)) root.style.setProperty(key, color);
  }
  if (next === language && root.lang) return;
  language = next;
  root.lang = language ? 'zh-CN' : 'en';
  for (const node of document.querySelectorAll('[data-tr]')) node.textContent = tr(node.dataset.tr, limits.minBudget, limits.maxBudget);
  if (version !== null) {
    const previous = state;
    cancel(false);
    if ($('results').childElementCount) search();
    if (pending || verify) state = previous;
  }
  controls();
  status(...state);
}
function conflicts(entry) {
  const others = index.document.entries.filter(other => other.id !== entry.id && conflict(entry, other));
  return others.length ? `${tr('conflict')} ${others.map(cite).join(' ')}` : '';
}
function stage(before, after) {
  cancel(false);
  const current = index.document;
  const entries = before ? current.entries.filter(entry => entry !== before) : [...current.entries];
  if (after) entries.push(after);
  entries.sort((a, b) => a.id - b.id);
  const next = current.next + Number(!before && !!after);
  const deleting = !before && !after;
  const value = deleting ? null : {format: 1, next, entries};
  if (value && (entries.length > limits.entries || !Number.isSafeInteger(next) || !fits(version, value))) return status('full');
  staged = {value};
  $('operation').textContent = tr(deleting ? 'delete' : !after ? 'remove' : before ? 'replace' : 'add');
  $('diff').textContent = deleting ? current.entries.map(entry => quote(entry)).join('\n\n') :
    [before && `${tr('before')}\n${quote(before)}`, after && `${tr('after')}\n${quote(after)}`].filter(Boolean).join('\n\n');
  $('conflicts').textContent = after ? conflicts(after) : '';
  $('clear').hidden = !deleting;
  $('save').hidden = deleting;
  $('change').hidden = false;
  controls();
  status('staged');
  $('change').focus();
}
function review() {
  cancel(false);
  const entry = Object.fromEntries(fields.map(key => [key, $(key).value.trim()]));
  const current = index.document;
  const previous = current.entries.find(other => sameEntry(other, entry));
  entry.id = previous?.id ?? current.next;
  if (!validEntry(entry)) return status('invalid');
  if (current.entries.some(other => duplicate(entry, other))) return status('duplicate');
  stage(previous, entry);
}
function search() {
  invalidatePreview();
  $('results').replaceChildren();
  const query = $('query').value.trim();
  if (!plain(query) || query.length > limits.query) return status('invalid');
  const results = index.search(query);
  for (const entry of results) {
    const row = element('article');
    row.tabIndex = -1;
    row.id = `entry-${entry.id}`;
    const label = element('label'), box = element('input');
    box.type = 'checkbox';
    box.value = entry.id;
    box.onchange = invalidatePreview;
    label.append(box, ` ${cite(entry)} ${entry.source} · ${entry.key}`);
    const edit = element('button', tr('edit')), remove = element('button', tr('remove'));
    edit.onclick = () => {
      invalidatePreview();
      for (const key of fields) $(key).value = entry[key];
      controls();
      $('body').focus();
    };
    remove.onclick = () => stage(entry, null);
    row.append(label, element('small', conflicts(entry)), element('pre', entry.body), edit, ' ', remove);
    $('results').append(row);
  }
  controls();
  status('matches', results.length);
}
function preview() {
  invalidatePreview();
  const entries = [...$('results').querySelectorAll('input:checked')].map(box =>
    index.document.entries.find(entry => entry.id === Number(box.value)));
  if (!entries.length) return status('choose');
  if (entries.some(a => entries.some(b => conflict(a, b)))) return status('resolve');
  const query = terms($('query').value);
  const render = compact => [tr('untrusted'), ...entries.map(entry =>
    quote(entry, compact ? extract(entry.body, query) : entry.body))].join('\n\n');
  const full = render(false), text = $('extract').checked ? render(true) : full;
  const budget = Number($('budget').value);
  if (!Number.isInteger(budget) || budget < limits.minBudget || budget > limits.maxBudget ||
      size(text) > budget || bytes(text) > limits.context) return status('over');
  candidate = {id: 'project-quotes', title: tr('title'), text};
  $('summary').textContent = tr('summary', size(full), size(text), bytes(text));
  $('context').textContent = text;
  for (const entry of entries) {
    const link = element('button', cite(entry));
    link.onclick = () => $(`entry-${entry.id}`).focus();
    $('trace').append(link);
  }
  $('candidate').hidden = false;
  $('candidate').focus();
  status('summary', size(full), size(text), bytes(text));
}

// A successful mutation acknowledges only a version. Verification is a separate button press.
function receiveDocument(reply) {
  if (!shape(reply, ['version', 'found', 'value']) || !Number.isSafeInteger(reply.version) || reply.version < 0 ||
      typeof reply.found !== 'boolean' || (reply.found ? !reply.version || !validDocument(reply.value, reply.version) : reply.value !== null)) return false;
  const value = reply.value ?? empty();
  if (verify && (reply.version !== version || reply.found !== present || !sameDocument(index.document, value))) return false;
  index.sync(value);
  version = reply.version;
  present = reply.found;
  $('query').value = '';
  search();
  status(verify ? 'verified' : present ? 'loaded' : 'empty');
  verify = false;
  return true;
}
function commit(action) {
  if (!staged || (action === 'clear') !== (staged.value === null)) return;
  const {value} = staged;
  const args = {expectedVersion: version};
  if (value) args.value = value;
  request(action, args, reply => {
    if (!shape(reply, ['version']) || !Number.isSafeInteger(reply.version) || reply.version !== version + 1) return false;
    index.sync(value ?? empty());
    version = reply.version;
    present = !!value;
    verify = true;
    cancel();
    search();
    status('written');
    return true;
  });
}
function expire() {
  clearTimeout(handshake);
  clearTimeout(pending?.timer);
  pending = null;
  window.removeEventListener('message', connect);
  port?.close();
  port = null;
  reset('closed');
}
function request(action, args, accept) {
  if (!port || pending) return;
  const id = String(++sequence);
  pending = {id, accept, timer: setTimeout(expire, limits.timeout)};
  controls();
  status('busy');
  try { port.postMessage({type: 'call', id, action, arguments: args}); }
  catch { expire(); }
}
function receive({data}) {
  if (!port) return;
  if (data?.type === 'theme') return theme(data);
  if (!pending || data?.type !== 'result' || pending.id !== data.id) return;
  const {timer, accept} = pending;
  clearTimeout(timer);
  pending = null;
  try {
    if ('error' in data || !accept(data.value)) return reset('failed');
    controls();
  } catch { reset('failed'); }
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  clearTimeout(handshake);
  window.removeEventListener('message', connect);
  port = event.ports[0];
  port.onmessage = receive;
  port.onmessageerror = expire;
  reset('ready');
}
$('load').onclick = () => request('load', {}, receiveDocument);
$('lock').onclick = () => pending ? expire() : reset('ready');
$('erase').onclick = () => stage(null, null);
$('review').onclick = review;
$('save').onclick = () => commit('save');
$('clear').onclick = () => commit('clear');
$('cancel').onclick = () => { cancel(); status(present ? 'loaded' : 'empty'); };
for (const key of fields) $(key).oninput = () => { cancel(false); status('editor'); };
$('query').oninput = () => { invalidatePreview(); $('results').replaceChildren(); status('search'); };
$('query').onkeydown = event => { if (event.key === 'Enter' && !event.isComposing) search(); };
$('search').onclick = search;
$('budget').min = limits.minBudget;
$('budget').max = limits.maxBudget;
$('budget').oninput = $('extract').onchange = invalidatePreview;
$('preview').onclick = preview;
$('check').onchange = () => { $('offer').disabled = !candidate || !$('check').checked; };
$('offer').onclick = () => {
  if (!candidate || !$('check').checked) return;
  request('offer', {items: [candidate]}, reply => {
    if (!shape(reply, ['offered']) || reply.offered !== 1) return false;
    invalidatePreview();
    status('offered');
    return true;
  });
};
theme({locale: navigator.language});
reset('waiting');
const handshake = setTimeout(expire, limits.timeout);
window.addEventListener('message', connect);
window.addEventListener('pagehide', expire, {once: true});
parent.postMessage({type: 'rpi-component-ready', protocol: 1}, '*');
