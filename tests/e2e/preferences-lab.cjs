// node tests/e2e/preferences-lab.cjs. Load both real TARs and the desktop bridge
// in offline Chromium. Only the native handler, grants and device store are fixtures.
const assert = require('node:assert/strict');
const {execFileSync, spawnSync} = require('node:child_process');
const {readFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname, '../..');
const pack = path.join(root, 'examples/work-plugin-preferences-lab/pack.py');
const bridge = readFileSync(path.join(root, 'apps/work-desktop/src/plugins/panel_bridge.js'), 'utf8');
const actions = {
  read: {capability: 'desktop.storage.get', localOnly: true},
  write: {capability: 'desktop.storage.set', localOnly: true},
  remove: {capability: 'desktop.storage.delete', localOnly: true},
};
const archives = new Map();
function archive(major) {
  const input = execFileSync('python3', [pack, ...(major === 1 ? ['--legacy'] : [])]);
  archives.set(major, input);
  const read = file => execFileSync('tar', ['-xOf', '-', file], {input, encoding: 'utf8'});
  const manifest = JSON.parse(read('plugin.json'));
  const component = JSON.parse(read('panels/component.json'));
  const clients = JSON.parse(read('panels/client.json'));
  assert.equal(manifest.id, 'example.preferences-lab');
  assert.equal(manifest.schemaVersion, 2);
  assert.equal(manifest.version, `${major}.0.0`);
  assert.equal(manifest.engines.work, '>=0.1.94, <0.2.0');
  assert.equal(component.schemaVersion, 1);
  assert.equal(component.id, manifest.id);
  assert.equal(component.version, manifest.version);
  assert.deepEqual(component.actions, actions);
  assert.deepEqual(component.panels.map(p => p.id), ['preferences', 'transfer']);
  assert.equal(manifest.contributions.length, 4);
  assert(manifest.contributions.every(c => c.scope === 'project' && c.type === 'ui'));
  const docs = {};
  for (const panel of component.panels) {
    assert.equal(panel.protocol, 1);
    assert.equal(panel.slot, 'workspace.bottom.panels');
    assert(manifest.contributions.some(c => c.id === panel.id && c.slot === panel.slot));
    assert(manifest.contributions.some(c => c.slot === 'settings.menu.items' &&
      c.action.type === 'openPanel' && c.action.target === panel.id));
    // Mirror work-plugin-api/src/panels/client.rs, including double encoding.
    const spec = clients[panel.entry];
    const assets = Object.fromEntries(Object.entries(spec.assets).sort().map(([k, v]) => [k, read('panels/' + v)]));
    const payload = JSON.stringify(JSON.stringify([read('panels/' + spec.module), assets])).replaceAll('<', '\\u003c');
    const html = read('panels/' + panel.entry) + '<script data-work-plugin-client>' +
      '(() => {const [code, assets] = JSON.parse(' + payload +
      "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
    assert(html.includes(`data-schema="${major}"`));
    assert(Buffer.byteLength(html) <= 65536);
    docs[panel.id] = html;
  }
  return docs;
}
const versions = {1: archive(1), 2: archive(2)};
// Optional existing CLI for the target desktop build, with an isolated registry.
function installation(cli) {
  const cwd = mkdtempSync(path.join(require('node:os').tmpdir(), 'preferences-lab-'));
  const env = {PATH: process.env.PATH, TMPDIR: cwd};
  const run = (...args) => spawnSync(cli, args, {cwd, env, encoding: 'utf8', timeout: 30000});
  const ok = (...args) => {
    const result = run(...args);
    assert.equal(result.status, 0, result.error?.message ?? result.stderr);
    return result.stdout;
  };
  try {
    for (const key of ['HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR']) {
      env[key] = path.join(cwd, key);
      mkdirSync(env[key], {mode: 0o700});
    }
    assert.equal(ok('list'), '');
    const grants = Object.values(actions).map(a => a.capability).sort();
    const args = grants.flatMap(grant => ['--grant-panel', grant]);
    for (const major of [1, 2, 2]) {
      const file = path.join(cwd, `preferences-${major}.tar`);
      writeFileSync(file, archives.get(major));
      const prior = ok('list');
      for (const omitted of grants) {
        const partial = grants.filter(g => g !== omitted).flatMap(g => ['--grant-panel', g]);
        const denied = run('install', file, ...partial);
        assert(denied.status > 0, `missing ${omitted} must block installation`);
        assert.equal(ok('list'), prior);
      }
      ok('install', file, ...args);
      const registry = path.join(env.RPI_WORK_CONFIG_DIR, 'gpui-plugin-archives-v2.json');
      const {records} = JSON.parse(readFileSync(registry, 'utf8'));
      assert.equal(records.length, 1);
      const [entry] = records;
      assert.equal(entry.manifest.id, 'example.preferences-lab');
      assert.equal(entry.manifest.version, `${major}.0.0`);
      assert(entry.enabled);
      assert.deepEqual(entry.inspector_grants.sort(), grants);
      assert.equal(entry.sha256, require('node:crypto').createHash('sha256').update(archives.get(major)).digest('hex'));
      if (major === 2) {
        ok('remove', entry.manifest.id);
        assert.equal(ok('list'), '');
      }
    }
    console.log('Preferences Lab CLI passed · missing grant, install, upgrade, removal and reinstall');
  } finally { rmSync(cwd, {recursive:true, force:true}); }
}
const current = 'appearance.current', backup = 'appearance.backup', handoff = 'appearance.handoff';
const legacy = {schema: 1, values: {mode: 'night', spacing: 'tight'}};
const device = new Map();
const errors = [];
async function mount(browser, name, major = 2, protocol = 1) {
  const page = await browser.newPage({offline: true, viewport: {width: 320, height: 670}});
  page.setDefaultTimeout(4000);
  page.on('request', request => errors.push(request.resourceType()));
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text()); });
  page.on('dialog', async dialog => {errors.push('dialog'); await dialog.dismiss();});
  const state = {calls: [], denied: new Set()};
  await page.exposeFunction('nativeHandler', call => {
    const {action, arguments: args, id} = call;
    state.calls.push([action, args.key]);
    if (!Object.hasOwn(actions, action) || ![current, backup, handoff].includes(args.key) ||
        Object.keys(args).sort().join() !== (action === 'write' ? 'key,value' : 'key')) errors.push('invalid call');
    if (state.denied.has(action)) return {id, error: 'private-denial-detail'};
    if (state.malformed) return {id, value: state.malformed};
    if (action === 'read') return {id, value: {found: device.has(args.key), value: device.get(args.key) ?? null}};
    if (action === 'write') {
      device.set(args.key, state.corrupt ? legacy : args.value);
      if (state.badReadback) state.malformed = {found: true, value: null};
      return {id, value: {stored: true}};
    }
    return {id, value: {deleted: device.delete(args.key)}};
  });
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:98vh;border:0}</style>');
  await page.addScriptTag({content: bridge});
  await page.evaluate(({html, protocol}) => {
    window.webkit = {messageHandlers:{workInspectorPanel:{async postMessage(message) {
      if (message === 'ready') return;
      const call = JSON.parse(message);
      const reply = JSON.stringify(await nativeHandler(call));
      if (window.hold === call.action) window.late = reply;
      else workInspectorPanelReply(reply);
    }}}};
    workInspectorPanelMount(protocol === 1 ? html : html.replace("'rpi-component-ready', protocol: 1", "'rpi-component-ready', protocol: 0"));
  }, {html: versions[major][name], protocol});
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#' + id);
  const click = id => $(id).click();
  const wait = text => $('status').filter({hasText: text}).waitFor();
  const load = async () => { await click('load'); await wait('view loaded'); };
  const inspect = async id => { await click(id); await wait('Preview only'); await $('review').waitFor(); };
  const confirm = async () => { await click('confirm'); await wait('verified by readback'); };
  const value = id => $(id).inputValue();
  const select = (id, value) => $(id).selectOption(value);
  const choose = key => $('changes').locator(`input[value="${key}"]`).check();
  const theme = (mode, locale = 'en') => page.evaluate(data => workInspectorPanelTheme(JSON.stringify(data)), {mode, locale});
  const color = () => frame.locator('html').evaluate(el => el.style.colorScheme);
  const layout = async () => {
    assert(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
    assert(await frame.locator('button:visible, select:visible, textarea:visible').evaluateAll(elements =>
      elements.every(el => el.getBoundingClientRect().right <= innerWidth && el.clientWidth >= 20)));
  };
  await wait(protocol === 1 ? 'Ready' : 'unavailable');
  assert.equal(await page.locator('iframe').getAttribute('sandbox'), 'allow-scripts');
  assert.equal(await $('load').isDisabled(), protocol !== 1);
  assert.deepEqual(state.calls, []);
  return {page, $, state, click, wait, load, inspect, confirm, value, select, choose, theme, color, layout};
}

async function upgrade(browser) {
  const v1 = await mount(browser, 'preferences', 1);
  await v1.load();
  assert.equal(await v1.value('theme'), '');
  assert.equal(await v1.$('corners').count(), 0);
  await v1.select('theme', 'dark');
  await v1.select('density', 'compact');
  await v1.inspect('save');
  assert.equal(device.size, 0);
  await v1.confirm();
  assert.deepEqual(device.get(current), legacy);
  assert.deepEqual(v1.state.calls, [['read',current], ['read',current], ['write',current], ['read',current]]);
  await v1.select('theme', 'light');
  for (const [id, key] of [['makeBackup', backup], ['makeHandoff', handoff]]) {
    await v1.inspect(id);
    assert(!device.has(key));
    await v1.confirm();
    assert.deepEqual(device.get(key), legacy);
    assert.equal(await v1.value('theme'), 'light');
  }
  await v1.page.close();
  const editor = await mount(browser, 'preferences');
  editor.state.denied.add('read');
  await editor.click('load');
  await editor.wait('Cannot verify');
  assert(await editor.$('workspace').isHidden());
  assert(!(await editor.$('status').textContent()).includes('private-denial'));
  editor.state.denied.clear();
  await editor.load();
  assert.deepEqual(JSON.parse(await editor.value('export')), legacy);
  assert.equal(await editor.color(), 'dark');
  assert.equal(await editor.value('corners'), '');
  await editor.inspect('save');
  assert.deepEqual(JSON.parse(await editor.$('after').textContent()), {schema: 2, values: {theme:'dark',density:'compact'}});
  assert.deepEqual(device.get(current), legacy);
  await editor.click('cancel');
  assert.deepEqual(editor.state.calls, [['read',current], ['read',current]]);
  await editor.select('theme', 'light');
  await editor.select('density', 'spacious');
  await editor.select('corners', 'square');
  await editor.inspect('save');
  await editor.layout();
  await editor.confirm();
  const modern = {schema: 2, values: {theme:'light', density:'spacious', corners:'square'}};
  assert.deepEqual(device.get(current), modern);
  const restore = await mount(browser, 'transfer');
  await restore.load();
  await restore.inspect('readHandoff');
  assert(await restore.$('confirm').isDisabled());
  assert.equal(await restore.$('changes').locator('input').count(), 2);
  await restore.choose('theme');
  await restore.layout();
  assert.deepEqual(device.get(current), modern);
  await restore.confirm();
  const partial = {schema:2, values:{theme:'dark', density:'spacious', corners:'square'}};
  assert.deepEqual(device.get(current), partial);
  assert.equal(await editor.color(), 'light');
  await editor.load();
  assert.equal(await editor.color(), 'dark');
  await restore.inspect('readBackup');
  await restore.choose('density');
  await restore.confirm();
  const both = {schema:2, values:{theme:'dark', density:'compact', corners:'square'}};
  assert.deepEqual(device.get(current), both);
  assert.deepEqual(device.get(backup), legacy);
  assert.deepEqual(device.get(handoff), legacy);
  await editor.select('theme', 'light');
  await editor.inspect('save');
  await editor.click('confirm');
  await editor.wait('source or destination changed');
  assert.deepEqual(device.get(current), both);
  await editor.load();
  await editor.inspect('makeBackup');
  device.set(backup, modern);
  await editor.click('confirm');
  await editor.wait('source or destination changed');
  assert.deepEqual(device.get(backup), modern);
  await restore.inspect('readBackup');
  await restore.choose('theme');
  device.set(backup, legacy);
  await restore.click('confirm');
  await restore.wait('source or destination changed');
  assert.deepEqual(device.get(current), both);
  await editor.page.close();
  await restore.page.close();
  const downgrade = await mount(browser, 'preferences', 1);
  await downgrade.click('load');
  await downgrade.wait('Invalid or unsupported');
  assert(await downgrade.$('workspace').isHidden());
  assert.deepEqual(device.get(current), both);
  await downgrade.page.close();
}

async function imports(browser) {
  const t = await mount(browser, 'transfer');
  const paste = text => t.$('input').fill(text);
  await t.load();
  const before = device.get(current);
  const invalid = [
    'null', '[1]', '{', '{"schema":1,"values":null}', '{"schema":3,"values":{}}',
    '{"schema":"2","values":{}}', '{"schema":2,"values":{"mode":"day"}}',
    '{"schema":2,"values":{"theme":"light","theme":"dark"}}',
    '{"schema":1,"\\u0073chema":2,"values":{}}', '{"schema":2,"values":{"__proto__":{}}}',
    '{"schema":2,"values":{"theme":["light"]}}', '{"schema":2,"values":{"theme":"inherit"}}',
    '{"schema":1,"values":{"spacing":"wide","corners":"round"}}',
    '{"schema":2,"values":{"theme":"<img src=x onerror=alert(1)>"}}',
    ...['project','session','grants','secret','run','constructor'].flatMap(name => [
      JSON.stringify({schema:2, values:{[name]:'light'}}), JSON.stringify({schema:2, values:{}, [name]:true}),
    ]),
    JSON.stringify(legacy).padEnd(1025),
  ];
  for (const text of invalid) {
    await paste(text);
    await t.click('compare');
    await t.wait('Invalid or unsupported');
    assert(await t.$('review').isHidden());
    assert.equal(await t.value('input'), '');
  }
  assert.deepEqual(t.state.calls, [['read', current]]);
  await paste(JSON.stringify({schema:1, values:{mode:'day'}}).padEnd(1024));
  await t.inspect('compare');
  await t.choose('theme');
  assert(await t.$('deleteCopy').isHidden());
  await paste(JSON.stringify(legacy));
  assert(await t.$('review').isHidden());
  assert.deepEqual(device.get(current), before);
  await paste(JSON.stringify({schema:2, values:{density:'compact', corners:'round'}}));
  await t.inspect('compare');
  await t.choose('theme');
  await t.choose('corners');
  await t.confirm();
  const defaults = {schema:2, values:{density:'compact', corners:'round'}};
  assert.deepEqual(device.get(current), defaults);
  await t.theme('light', 'zh-CN');
  await t.wait('已读取');
  assert.equal(await t.color(), 'light');
  await t.click('readHandoff');
  await t.wait('仅预览');
  await t.layout();
  await t.theme('dark');
  await t.wait('view loaded');
  assert.equal(await t.color(), 'dark');
  assert(await t.$('review').isHidden());
  await t.inspect('readHandoff');
  await t.inspect('deleteCopy');
  assert.deepEqual(device.get(handoff), legacy);
  t.state.denied.add('remove');
  await t.click('confirm');
  await t.wait('Cannot verify');
  assert.deepEqual(device.get(handoff), legacy);
  t.state.denied.clear();
  await t.load();
  await t.inspect('readHandoff');
  await t.inspect('deleteCopy');
  await t.confirm();
  assert(!device.has(handoff));
  assert.deepEqual(device.get(backup), legacy);
  assert.deepEqual(device.get(current), defaults);
  await t.click('readHandoff');
  await t.wait('No copy');
  await t.page.close();
  const editor = await mount(browser, 'preferences');
  await editor.load();
  assert.deepEqual(JSON.parse(await editor.value('export')), defaults);
  await editor.inspect('clear');
  await editor.confirm();
  assert(!device.has(current));
  assert.deepEqual(device.get(backup), legacy);
  await editor.page.close();
  const reinstalled = await mount(browser, 'transfer');
  await reinstalled.load();
  await reinstalled.inspect('readBackup');
  await reinstalled.choose('density');
  await reinstalled.confirm();
  assert.deepEqual(device.get(current), {schema:2, values:{density:'compact'}});
  await reinstalled.page.close();
}

async function failures(browser) {
  const old = await mount(browser, 'preferences', 2, 0);
  await old.page.close();
  const t = await mount(browser, 'preferences');
  const before = device.get(current);
  for (const malformed of [{found:false, value:legacy}, {found:true, value:null}, {stored:true},
    {found:true, value:{schema:2, values:{permission:'enabled'}}}, {found:true, value:legacy, extra:true}]) {
    t.state.malformed = malformed;
    await t.click('load');
    await t.wait('Invalid or unsupported');
    assert(await t.$('workspace').isHidden());
  }
  t.state.malformed = null;
  await t.load();
  await t.select('theme', 'light');
  await t.inspect('save');
  await t.select('theme', 'dark');
  assert(await t.$('review').isHidden());
  await t.inspect('save');
  t.state.denied.add('write');
  await t.click('confirm');
  await t.wait('Cannot verify');
  assert.deepEqual(device.get(current), before);
  assert.equal(await t.value('export'), '');
  t.state.denied.clear();
  await t.load();
  await t.select('theme', 'light');
  await t.inspect('save');
  t.state.corrupt = true;
  await t.click('confirm');
  await t.wait('Cannot verify');
  assert.deepEqual(device.get(current), legacy);
  assert(await t.$('workspace').isHidden());
  t.state.corrupt = false;
  await t.load();
  await t.inspect('save');
  await t.page.evaluate(() => {window.hold = 'read';});
  const calls = t.state.calls.length;
  await t.click('confirm');
  await t.page.waitForFunction(() => window.late);
  assert(await t.$('load').isDisabled());
  await t.click('lock');
  await t.wait('Connection closed');
  await t.page.evaluate(() => workInspectorPanelReply(window.late));
  await t.page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.deepEqual(t.state.calls.slice(calls), [['read', current]]);
  assert(await t.$('load').isDisabled());
  assert.equal(await t.value('export'), '');
  await t.page.close();
  const fresh = await mount(browser, 'preferences');
  await fresh.load();
  await fresh.inspect('save');
  await fresh.page.evaluate(() => {window.hold = 'write';});
  await fresh.click('confirm');
  await fresh.page.waitForFunction(() => window.late);
  await fresh.click('lock');
  await fresh.wait('Connection closed');
  await fresh.page.evaluate(() => workInspectorPanelReply(window.late));
  assert.deepEqual(fresh.state.calls, [['read',current], ['read',current], ['write',current]]);
  assert(await fresh.$('workspace').isHidden());
  await fresh.page.close();
  const reopened = await mount(browser, 'preferences');
  await reopened.load();
  const migrated = {schema:2, values:{theme:'dark', density:'compact'}};
  assert.deepEqual(JSON.parse(await reopened.value('export')), migrated);
  await reopened.click('lock');
  assert.equal(await reopened.value('export'), '');
  assert.deepEqual(device.get(current), migrated);
  await reopened.load();
  await reopened.select('theme', 'light');
  await reopened.inspect('save');
  reopened.state.badReadback = true;
  await reopened.click('confirm');
  await reopened.wait('Cannot verify');
  assert.equal(await reopened.value('export'), '');
  assert.equal(device.get(current).values.theme, 'light');
  assert.equal(reopened.state.calls.filter(([action]) => action === 'write').length, 1);
  await reopened.page.close();

  const stalled = await mount(browser, 'transfer');
  await stalled.page.clock.install();
  await stalled.page.evaluate(() => {window.hold = 'read';});
  await stalled.click('load');
  await stalled.page.waitForFunction(() => window.late);
  await stalled.page.clock.fastForward(16000);
  await stalled.wait('Connection closed');
  await stalled.page.evaluate(() => workInspectorPanelReply(window.late));
  assert(await stalled.$('load').isDisabled());
  assert(await stalled.$('workspace').isHidden());
  assert.deepEqual(stalled.state.calls, [['read', current]]);
  await stalled.page.close();
}
(async () => {
  if (process.argv[2]) installation(path.resolve(process.argv[2]));
  const browser = await chromium.launch();
  try {
    await upgrade(browser);
    await imports(browser);
    await failures(browser);
    assert.deepEqual(errors, []);
    console.log(`Preferences Lab passed · offline Chromium ${browser.version()} · both archives and panels`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
