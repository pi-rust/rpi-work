// The same module runs in two independent, sandboxed documents.
const main = document.querySelector('main');
const schema = Number(main.dataset.schema);
const editing = main.dataset.panel === 'preferences';
const keys = {current: 'appearance.current', backup: 'appearance.backup', handoff: 'appearance.handoff'};
const timeoutMs = 15000;
const maxImportBytes = 1024;
const formats = {
  1: {mode: ['day', 'night'], spacing: ['tight', 'wide']},
  2: {theme: ['light', 'dark'], density: ['compact', 'spacious'], corners: ['square', 'round']},
};
const fields = schema === 1 ? ['theme', 'density'] : ['theme', 'density', 'corners'];
const invalid = Symbol('invalid');
const conflict = Symbol('conflict');
const json = JSON.stringify;
const equal = (a, b) => json(a) === json(b);
const record = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const exact = (value, names) => record(value) && Object.keys(value).length === names.length &&
  names.every(name => Object.hasOwn(value, name));

// Keep only canonical, explicitly supplied enum overrides, in a stable order.
function validate(input) {
  if (!exact(input, ['schema', 'values']) || ![1, 2].includes(input.schema) || input.schema > schema ||
      !record(input.values)) throw invalid;
  const format = formats[input.schema];
  const values = {};
  for (const [name, choices] of Object.entries(format)) {
    if (!Object.hasOwn(input.values, name)) continue;
    if (!choices.includes(input.values[name])) throw invalid;
    values[name] = input.values[name];
  }
  if (Object.keys(input.values).length !== Object.keys(values).length) throw invalid;
  return {schema: input.schema, values};
}
function parseImport(text) {
  if (text.length > maxImportBytes || new TextEncoder().encode(text).length > maxImportBytes) throw invalid;
  const clean = validate(JSON.parse(text));
  // No accepted key or enum contains a colon. Extra separators mean duplicate members
  // (including escaped aliases) which JSON.parse would otherwise discard.
  if (text.split(':').length !== json(clean).split(':').length) throw invalid;
  return clean;
}
function overrides(snapshot) {
  if (!snapshot) return {};
  if (snapshot.schema === 2) return {...snapshot.values};
  const {mode, spacing} = snapshot.values;
  return {theme: {day: 'light', night: 'dark'}[mode], density: {tight: 'compact', wide: 'spacious'}[spacing]};
}
function encode({theme, density, corners}) {
  const draft = schema === 1 ? {mode: {light: 'day', dark: 'night'}[theme],
    spacing: {compact: 'tight', spacious: 'wide'}[density]} : {theme, density, corners};
  return validate({schema, values: Object.fromEntries(Object.entries(draft).filter(([, v]) => v !== undefined))});
}

const labels = JSON.parse(workPluginAssets.labels);
const style = document.createElement('style');
style.textContent = workPluginAssets.style;
document.head.append(style);
let language = 0;
let mode = 'light dark';
let message = 'offline';
let current; // undefined until explicitly loaded, null for a missing key
let review;
let port, pending, sequence = 0, busy = false;
const $ = id => document.getElementById(id);
const tr = key => labels[key][language];
const describe = value => value ? json(value) : tr('none');
const status = key => { message = key; $('status').textContent = tr(key); };
main.innerHTML = `
  <h1 data-tr="${editing ? 'preferences' : 'transfer'}"></h1><p data-tr="scope"></p>
  <div class="row"><button id="load" class="primary" data-tr="load" disabled></button>
  <button id="lock" data-tr="lock" disabled></button></div><p role="status" id="status"></p>
  <fieldset id="workspace" hidden>
    <section><h2 data-tr="current"></h2><p data-tr="defaults"></p><p id="effective"></p>
      <label for="export" data-tr="export"></label><textarea readonly rows="3" id="export"></textarea></section>
    ${editing ? `<section><h2 data-tr="edit"></h2><div id="fields"></div>
      <div class="row"><button data-tr="save" id="save"></button><button data-tr="clear" id="clear"></button></div></section>
      <section id="copies"><h2 data-tr="copy"></h2><p data-tr="prepare"></p>
      <div class="row"><button id="makeBackup" data-tr="makeBackup"></button>
      <button id="makeHandoff" data-tr="makeHandoff"></button></div></section>` :
      `<section><div class="row"><button id="readBackup" data-tr="readBackup"></button>
      <button id="readHandoff" data-tr="readHandoff"></button></div>
      <label for="input" data-tr="import"></label><textarea id="input" rows="3" spellcheck="false" autocomplete="off"></textarea>
      <button id="compare" data-tr="compare"></button></section>`}
    <section id="review" hidden tabindex="-1"><h2 data-tr="review"></h2><p id="route"></p>
      <pre id="source"></pre><p id="legacy" data-tr="legacy"></p><p id="instructions"></p>
      <div id="changes"></div><p data-tr="before"></p><pre id="before"></pre>
      <p data-tr="after"></p><pre id="after"></pre>
      <div class="row"><button class="primary" id="confirm" data-tr="confirm"></button>
      <button id="cancel" data-tr="cancel"></button><button id="deleteCopy" data-tr="deleteCopy"></button></div>
    </section>
  </fieldset>`;
function appearance(values) {
  const root = document.documentElement;
  root.style.colorScheme = values.theme ?? mode;
  root.dataset.density = values.density ?? 'inherit';
  root.dataset.corners = values.corners ?? 'inherit';
}
function draft() {
  return Object.fromEntries(fields.map(name => [name, $(name).value || undefined]));
}
function discard() {
  review = undefined;
  $('review').hidden = true;
  $('changes').replaceChildren();
  for (const id of ['route', 'source', 'before', 'after', 'instructions']) $(id).textContent = '';
  $('confirm').disabled = true;
  if (!busy && current !== undefined) status('loaded');
}
function render(previewValues) {
  const loaded = current !== undefined;
  const values = overrides(current);
  const display = previewValues ?? values;
  $('workspace').hidden = !loaded;
  $('export').value = loaded ? describe(current) : '';
  $('effective').textContent = loaded ? fields.map(name => `${tr(name)} · ${tr(values[name] ?? 'inherit')}`).join(' / ') : '';
  if (editing) {
    $('fields').replaceChildren();
    $('copies').hidden = !current;
    $('clear').disabled = !current;
    if (loaded) for (const name of fields) {
      const label = document.createElement('label');
      const select = document.createElement('select');
      select.id = name;
      select.add(new Option(tr('inherit'), ''));
      for (const value of formats[2][name]) select.add(new Option(tr(value), value));
      select.value = display[name] ?? '';
      select.onchange = () => { discard(); appearance(draft()); };
      label.append(tr(name), select);
      $('fields').append(label);
    }
  } else $('input').value = '';
  appearance(display);
}
function reset(reason) {
  current = undefined;
  discard();
  render();
  status(reason);
}
function translate() {
  document.documentElement.lang = language ? 'zh-CN' : 'en';
  for (const el of main.querySelectorAll('[data-tr]')) el.textContent = tr(el.dataset.tr);
  status(message);
}
function theme(data) {
  mode = ['light', 'dark'].includes(data.mode) ? data.mode : mode;
  const next = data.locale === 'zh-CN' ? 1 : data.locale === 'en' ? 0 : language;
  if (next !== language) {
    language = next;
    translate();
    if (!busy && current !== undefined) {
      const edits = editing ? draft() : undefined;
      discard();
      render(edits);
    }
  }
  appearance(editing && current !== undefined ? draft() : overrides(current));
}

function result() {
  if (!review.selective) return review.next;
  const values = overrides(current);
  const source = overrides(review.source);
  const selected = $('changes').querySelectorAll(':checked');
  if (!selected.length) return current;
  for (const item of selected) values[item.value] = source[item.value];
  return encode(values);
}
function preview() {
  const next = result();
  $('after').textContent = describe(next);
  $('confirm').disabled = equal(review.before, next);
}
function inspect(change) {
  discard();
  review = change;
  const {from, source, target, before, next, selective} = change;
  const candidate = selective ? source : next;
  $('route').textContent = from ? `${tr(from)} → ${tr(target)}` : tr(target);
  $('source').textContent = from ? describe(source) : '';
  $('legacy').hidden = schema !== 2 || (before?.schema !== 1 && candidate?.schema !== 1);
  $('deleteCopy').hidden = !selective || from === 'paste';
  $('before').textContent = describe(before);
  $('instructions').textContent = tr(selective ? 'restore' : next ? 'review' : 'erase');
  const previous = overrides(before);
  const incoming = overrides(candidate);
  for (const name of fields) {
    if (selective && source.schema === 1 && name === 'corners') continue;
    if (previous[name] === incoming[name]) continue;
    const row = document.createElement('label');
    if (selective) {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.value = name;
      box.onchange = preview;
      row.append(box);
    }
    row.append(`${tr(name)} · ${tr(previous[name] ?? 'inherit')} → ${tr(incoming[name] ?? 'inherit')}`);
    $('changes').append(row);
  }
  if (!$('changes').childElementCount && (selective || equal(before, next))) $('instructions').textContent = tr('same');
  preview();
  $('review').hidden = false;
  status('preview');
}

function controls() {
  $('load').disabled = !port || busy;
  $('workspace').disabled = !port || busy;
  $('lock').disabled = !port;
}
function expire() {
  window.removeEventListener('message', connect);
  clearTimeout(handshake);
  clearTimeout(pending?.timer);
  port?.close();
  port = null;
  pending?.reject();
  pending = null;
  reset('expired');
  controls();
}
function receive({data}) {
  if (!port) return;
  if (data?.type === 'theme') return theme(data);
  if (!pending || data?.type !== 'result' || data.id !== pending.id) return;
  const call = pending;
  clearTimeout(call.timer);
  pending = null;
  if ('error' in data) call.reject();
  else call.resolve(data.value);
}
function request(action, args) {
  return new Promise((resolve, reject) => {
    if (!port || pending) return reject();
    const id = String(++sequence);
    pending = {id, resolve, reject, timer: setTimeout(expire, timeoutMs)};
    try { port.postMessage({type: 'call', action, id, arguments: args}); }
    catch { expire(); }
  });
}
async function read(name) {
  const reply = await request('read', {key: keys[name]});
  if (!exact(reply, ['found', 'value'])) throw invalid;
  if (reply.found === false && reply.value === null) return null;
  if (reply.found !== true) throw invalid;
  return validate(reply.value);
}
async function operate(action) {
  if (!port || busy) return;
  busy = true;
  controls();
  status('busy');
  try { await action(); }
  catch (error) {
    if (port) reset(error === conflict ? 'conflict' : error === invalid ? 'invalid' : 'failure');
  } finally {
    busy = false;
    controls();
    if (review) $('review').focus();
  }
}
async function commit() {
  const {from, source, target, before} = review;
  const next = result();
  if (equal(before, next)) return discard();
  // Storage has no compare-and-swap. Recheck both ends, then verify the single key.
  if (from && from !== 'paste' && !equal(await read(from), source)) throw conflict;
  if (!equal(await read(target), before)) throw conflict;
  const key = keys[target];
  const ack = next ? await request('write', {key, value: validate(next)}) : await request('remove', {key});
  // After dispatch even malformed readback means an uncertain write, not a safe retry.
  if (!equal(ack, next ? {stored: true} : {deleted: true})) throw new Error();
  const actual = await read(target).catch(() => { throw new Error(); });
  if (!equal(actual, next)) throw new Error();
  if (target === 'current') current = next;
  discard();
  render(editing && target !== 'current' ? draft() : undefined);
  status('verified');
  $('status').scrollIntoView({block: 'nearest'});
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message', connect);
  clearTimeout(handshake);
  port = event.ports[0];
  port.onmessage = receive;
  port.onmessageerror = expire;
  reset('ready');
  controls();
}
$('load').onclick = () => operate(async () => {
  reset('busy');
  current = await read('current');
  render();
  status('loaded');
});
$('lock').onclick = () => busy ? expire() : reset('ready');
$('cancel').onclick = discard;
$('confirm').onclick = () => { if (review && !$('confirm').disabled) operate(commit); };
if (editing) {
  $('save').onclick = () => {
    inspect({target: 'current', before: current, next: encode(draft())});
    $('review').focus();
  };
  $('clear').onclick = () => {
    inspect({target: 'current', before: current, next: null});
    $('review').focus();
  };
  function copy(target) {
    operate(async () => {
      discard();
      const before = await read(target);
      inspect({from: 'current', source: current, target, before, next: current});
    });
  }
  $('makeBackup').onclick = () => copy('backup');
  $('makeHandoff').onclick = () => copy('handoff');
} else {
  function restore(from, source) {
    inspect({from, source, target: 'current', before: current, selective: true});
  }
  function open(from) {
    operate(async () => {
      discard();
      $('input').value = '';
      const source = await read(from);
      if (source) restore(from, source);
      else status('missing');
    });
  }
  $('readBackup').onclick = () => open('backup');
  $('readHandoff').onclick = () => open('handoff');
  $('input').oninput = discard;
  $('compare').onclick = () => {
    discard();
    let source;
    try { source = parseImport($('input').value); }
    catch { $('input').value = ''; status('invalid'); return; }
    restore('paste', source);
    $('review').focus();
  };
  $('deleteCopy').onclick = () => {
    if (!review?.selective || review.from === 'paste') return;
    inspect({target: review.from, before: review.source, next: null});
    $('review').focus();
  };
}
translate();
controls();
window.addEventListener('pagehide', expire, {once: true});
window.addEventListener('message', connect);
const handshake = setTimeout(expire, timeoutMs);
parent.postMessage({type: 'rpi-component-ready', protocol: 1}, '*');
