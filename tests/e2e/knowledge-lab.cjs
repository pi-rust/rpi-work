// Run from the repository root with node tests/e2e/knowledge-lab.cjs.
// Use the desktop's actual sandbox and bridge. Only the native message handler is a fixture.
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const root = path.resolve(__dirname, '../../examples/work-plugin-knowledge-lab');
const read = name => fs.readFileSync(path.join(root, name), 'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const clients = JSON.parse(read('panels/client.json'));
const bridge = fs.readFileSync(path.resolve(__dirname, '../../apps/work-desktop/src/plugins/panel_bridge.js'), 'utf8');
assert.equal(component.id, manifest.id);
assert.equal(component.version, manifest.version);
assert.deepEqual(component.actions, {
  read: {capability: 'desktop.storage.get', localOnly: true},
  write: {capability: 'desktop.storage.set', localOnly: true},
  offer: {capability: 'desktop.offerContext', localOnly: true},
});
// Mirror panels/client.rs's inline module loader, including the double JSON encoding.
function compile(scope) {
  const provider = manifest.contributions.find(item => item.scope === scope && item.action);
  assert.equal(provider.slot, scope === 'session' ? 'context.source.providers' : 'composer.context.providers');
  assert.equal(provider.action.type, 'openPanel');
  const panel = component.panels.find(item => item.id === provider.action.target);
  assert(manifest.contributions.some(item => item.id === panel.id && item.scope === scope && item.slot === panel.slot));
  const spec = clients[panel.entry];
  const assets = Object.fromEntries(Object.entries(spec.assets).map(([key, file]) => [key, read(`panels/${file}`)]));
  const payload = JSON.stringify(JSON.stringify([read(`panels/${spec.module}`), assets])).replaceAll('<', '\\u003c');
  const html = read(`panels/${panel.entry}`) + '<script data-work-plugin-client>' +
    '(() => {const [code, assets] = JSON.parse(' + payload +
    "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
  assert(Buffer.byteLength(html) <= 65536);
  console.log(`${scope} document ${Buffer.byteLength(html)} bytes`);
  return html;
}
const documents = {project: compile('project'), session: compile('session')};
const errors = [];
async function mount(browser, scope, initial = null) {
  const page = await browser.newPage({viewport: {width: 360, height: 800}, offline: true});
  page.setDefaultTimeout(3500);
  page.on('pageerror', error => errors.push(error.message));
  page.on('request', request => errors.push(new URL(request.url()).protocol));
  await page.setContent('<!doctype html><style>body{margin:0}iframe{width:100%;height:95vh;border:none}</style>');
  await page.addScriptTag({content: bridge});
  await page.evaluate(({html, initial, scope}) => {
    const state = window.fixture = {calls: [], denied: [], initial, hold: null, scope, invalid: []};
    window.webkit = {messageHandlers: {workInspectorPanel: {postMessage(value) {
      if (value === 'ready') return;
      const call = JSON.parse(value);
      state.calls.push(call);
      const {id, action, arguments: args} = call;
      if (['read', 'write'].includes(action) && (args.scope !== 'panel' || args.key !== `notes.v1.${scope}`)) state.invalid.push(action);
      const reply = {id};
      if (state.denied.includes(action)) reply.error = 'fixture-denied-private-detail';
      else if (action === 'read') reply.value = {found: state.initial !== null, value: state.initial};
      else if (action === 'write') {
        state.initial = state.corrupt ? null : args.value;
        reply.value = {stored: true};
      } else if (action === 'offer') reply.value = {offered: state.wrongCount ? 0 : args.items.length};
      else state.invalid.push(action);
      if (action === state.hold) state.late = reply;
      else workInspectorPanelReply(JSON.stringify(reply));
    }}}};
    workInspectorPanelMount(html);
  }, {html: documents[scope], initial, scope});
  const frame = page.frameLocator('iframe');
  const get = id => frame.locator(`#${id}`);
  const press = id => get(id).click();
  const state = () => page.evaluate(() => fixture);
  const update = options => page.evaluate(options => Object.assign(fixture, options), options);
  const wait = text => get('status').filter({hasText: text}).waitFor();
  const open = async () => { await press('open'); await wait('Read only'); };
  const add = async (subject, source, body, vector = '') => {
    await press('edit');
    for (const [id, value] of Object.entries({subject, source, body, vector})) await get(id).fill(value);
    await press('review');
  };
  const save = async () => { await press('save'); await wait('Verified'); };
  const close = async () => {
    assert.deepEqual((await state()).invalid, []);
    await page.close();
  };
  await wait('Select Read');
  assert.equal(await frame.locator('main').getAttribute('data-scope'), scope);
  assert.equal(await page.locator('iframe').getAttribute('sandbox'), 'allow-scripts');
  assert.deepEqual((await state()).calls, []);
  return {page, frame, get, state, update, press, wait, open, add, save, close};
}
async function workflow(browser) {
  const {page, frame, get, state, press, open, wait, add, save, close} = await mount(browser, 'session');
  await open();
  assert.deepEqual((await state()).calls.map(item => item.action), ['read']);
  await press('edit');
  await press('example');
  await press('review');
  assert.match(await get('change').textContent(), /green tea/);
  await get('subject').fill('Tea brewing');
  assert(await get('reviewBox').isHidden());
  await press('review');
  assert.equal((await state()).calls.length, 1);
  await save();
  assert.deepEqual((await state()).calls.map(item => item.action), ['read', 'write', 'read']);
  await add('Tea brewing', 'Demo guide §3', 'Use boiling water.', '[0,1]');
  assert.match(await get('conflicts').textContent(), /\[S1\]/);
  await save();
  await add('测试', 'Appendix', '<img src=x onerror=alert(1)> 绿茶只需浸泡两分钟。');
  await save();
  assert.equal(await frame.locator('img').count(), 0);
  const boxes = get('results').locator('input');
  await boxes.nth(0).check(); await boxes.nth(1).check();
  await press('preview'); await wait('one version');
  assert(await get('candidate').isHidden());
  await get('method').selectOption('dense');
  await get('query').fill('[0,0]'); await press('search'); await wait('nonzero');
  await get('query').fill('[0,1]'); await get('query').press('Enter');
  assert.equal(await boxes.count(), 2);
  assert.match(await get('results').locator('article').first().textContent(), /\[S2\].*1\.000/);
  assert.match(await get('skipped').textContent(), /Skipped 1/);
  await get('method').selectOption('local');
  await get('query').fill('浸泡'); await press('search');
  assert.equal(await boxes.count(), 1);
  assert.match(await get('results').textContent(), /\[S3\]/);
  await get('query').fill('green tea'); await press('search');
  assert.match(await get('results').locator('article').first().textContent(), /\[S1\]/);
  await get('method').selectOption('literal'); await press('search');
  assert.equal(await boxes.count(), 1);
  await boxes.first().check(); await get('budget').fill('32'); await press('preview'); await wait('limit');
  await get('budget').fill('100'); await get('extract').check(); await press('preview');
  const text = await get('context').textContent();
  assert.equal(text, '[S1] Tea brewing · Demo guide §2\nBrew green tea at 80°C.');
  await get('trace').locator('button').click();
  assert.equal(await frame.locator('article:focus').getAttribute('id'), 'note-1');
  assert(await get('offer').isDisabled());
  await get('check').check(); await get('budget').fill('120');
  assert(await get('candidate').isHidden());
  await press('preview');
  assert(await get('offer').isDisabled());
  assert.equal((await state()).calls.filter(item => item.action === 'offer').length, 0);
  await get('check').check(); await press('offer'); await wait('Offered');
  const offers = (await state()).calls.filter(item => item.action === 'offer');
  assert.equal(offers.length, 1);
  assert.deepEqual(offers[0].arguments, {items: [{id: 'notes-session', title: 'Session notes', text}]});
  await press('all');
  await get('results').locator('article button').nth(1).click();
  await press('discard'); assert.equal(await boxes.count(), 3);
  await get('results').locator('article button').nth(1).click(); await save();
  assert.deepEqual((await state()).initial.notes.map(item => item.id), [1, 3]);
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode: 'dark', locale: 'zh-CN', values: {'--bg': '#151515'}})));
  await frame.getByRole('heading', {name: '会话记忆'}).waitFor();
  assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme), 'dark');
  assert.equal(await frame.locator('html').evaluate(el => el.scrollWidth > el.clientWidth), false);
  await page.setViewportSize({width: 1000, height: 750});
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode: 'light', locale: 'en'})));
  await frame.getByRole('heading', {name: 'Session notes'}).waitFor();
  assert.equal(await frame.locator('html').evaluate(el => el.scrollWidth > el.clientWidth), false);
  await press('lock');
  assert.equal(await get('results').textContent(), '');
  await open(); assert.equal(await boxes.count(), 2);
  const snapshot = (await state()).initial;
  await close();
  return snapshot;
}
async function boundaries(browser, snapshot) {
  const project = await mount(browser, 'project', snapshot);
  await project.press('open'); await project.wait('invalid reply');
  assert(await project.get('workspace').isHidden());
  assert.equal(await project.get('results').textContent(), '');
  await project.update({initial: null}); await project.open();
  await project.add('Demo', 'example@example.invalid', 'token = SAMPLE_ONLY', '[1,0]');
  assert.match(await project.get('advice').textContent(), /masked/);
  assert(await project.get('reviewBox').isHidden());
  await project.press('redact');
  assert.equal(await project.get('vector').inputValue(), '');
  await project.press('review'); await project.save();
  assert.doesNotMatch(JSON.stringify((await project.state()).calls), /example@|SAMPLE_ONLY/);
  assert.match(await project.get('results').textContent(), /\[P1\]/);
  await project.get('results').locator('input').check();
  await project.press('preview'); await project.get('check').check(); await project.press('offer');
  await project.wait('Offered');
  const offerItem = (await project.state()).calls.at(-1).arguments.items[0];
  assert.equal(offerItem.text, '[P1] Demo · •••\n•••');
  assert.equal(offerItem.id, 'notes-project');
  await project.add('Test', 'Fixture', 'unsafe\u202E text'); await project.wait('control characters');
  await project.get('body').fill('Valid text');
  for (const invalid of ['[1,1e300]', '[1,null]', '[1]', '[true,1]', '[1,1e999]', JSON.stringify(Array(257).fill(1))]) {
    await project.get('vector').fill(invalid); await project.press('review');
    assert(await project.get('reviewBox').isHidden());
  }
  await project.get('vector').fill('[1,0]'); await project.press('review');
  await project.update({denied: ['write']}); await project.press('save'); await project.wait('invalid reply');
  assert(await project.get('workspace').isHidden());
  assert.equal((await project.state()).initial.notes.length, 1);
  assert.doesNotMatch(await project.frame.locator('main').textContent(), /fixture-denied-private-detail|Valid text/);
  await project.update({denied: [], corrupt: true}); await project.open();
  await project.add('Test', 'Fixture', 'Verify writes'); await project.press('save'); await project.wait('invalid reply');
  await project.close();

  const session = await mount(browser, 'session', snapshot);
  await session.update({denied: ['read']}); await session.press('open'); await session.wait('invalid reply');
  await session.update({denied: [], initial: {...snapshot, notes: [{...snapshot.notes[0], body: 'x\u0000'}]}});
  await session.press('open'); await session.wait('invalid reply');
  assert.equal(await session.get('results').textContent(), '');
  await session.update({initial: snapshot, denied: ['offer']});
  const offer = async () => {
    await session.open(); await session.get('results').locator('input').first().check();
    await session.press('preview'); await session.get('check').check(); await session.press('offer');
  };
  await offer(); await session.wait('invalid reply');
  assert(await session.get('workspace').isHidden());
  await session.update({denied: [], wrongCount: true}); await offer(); await session.wait('invalid reply');
  await session.update({wrongCount: false, hold: 'offer'}); await offer(); await session.wait('Waiting');
  await session.page.waitForFunction(() => fixture.late);
  await session.frame.locator('html').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  await session.page.evaluate(() => workInspectorPanelReply(JSON.stringify(fixture.late)));
  await session.wait('expired');
  assert(await session.get('open').isDisabled());
  assert.equal(await session.get('context').textContent(), '');
  await session.close();

  // A new document after a session switch/reinstall starts empty. An unresponsive host expires.
  const fresh = await mount(browser, 'session');
  await fresh.open(); assert.equal(await fresh.get('results').textContent(), '');
  await fresh.press('lock'); await fresh.update({hold: 'read', initial: snapshot});
  await fresh.page.clock.install();
  await fresh.press('open'); await fresh.page.waitForFunction(() => fixture.late);
  await fresh.page.clock.fastForward(20000);
  await fresh.wait('expired');
  await fresh.page.evaluate(() => workInspectorPanelReply(JSON.stringify(fixture.late)));
  assert.equal(await fresh.get('results').textContent(), '');
  assert(await fresh.get('open').isDisabled());
  await fresh.close();
}
async function limitsAndLegacy(browser) {
  const note = {id: 1, subject: 'Demo', source: 'Example', body: '茶'.repeat(2800), vector: null};
  const initial = {scope: 'project', next: 2, notes: [note]};
  const {page, frame, press, get, wait, open, add, state, close} = await mount(browser, 'project', initial);
  // Protocol 1 without locale metadata keeps the English fallback. There is no global-storage retry.
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode: 'dark', values: {}})));
  await frame.locator('html[data-mode=dark][lang=en]').waitFor();
  await open();
  await get('results').locator('input').check(); await get('budget').fill('4096'); await press('preview');
  await wait('8192'); assert(await get('candidate').isHidden());
  await add('More', 'Fixture', '水'.repeat(2800)); await wait('15 KiB');
  assert(await get('reviewBox').isHidden());
  await get('body').fill('a'.repeat(3001)); await press('review'); await wait('lengths');
  await get('query').fill('a'.repeat(4097)); await press('search'); await wait('4096');
  assert.deepEqual((await state()).calls.map(item => item.action), ['read']);
  await close();
  const legacy = await mount(browser, 'project');
  await legacy.update({denied: ['read']}); await legacy.press('open'); await legacy.wait('invalid reply');
  assert.deepEqual((await legacy.state()).calls.map(item => item.arguments), [{scope: 'panel', key: 'notes.v1.project'}]);
  await legacy.close();
}
(async () => {
  const browser = await chromium.launch({headless: true});
  try {
    const snapshot = await workflow(browser);
    await boundaries(browser, snapshot);
    await limitsAndLegacy(browser);
    assert.deepEqual(errors, []);
    console.log('PASS Knowledge Lab · read-only, verified writes, retrieval, citations, masking, review, grants, expiry, isolation');
  } finally {
    if (errors.length) console.error(errors);
    await browser.close();
  }
})().catch(error => {console.error(error); process.exitCode = 1;});
