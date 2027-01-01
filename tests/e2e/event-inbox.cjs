// Standalone offline checks, or --exchange for the Python loopback test.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => fs.readFileSync(path.resolve(__dirname, '../../', file), 'utf8');
const source = file => read('examples/work-plugin-event-inbox/' + file);
const manifest = JSON.parse(source('plugin.json'));
const component = JSON.parse(source('panels/component.json'));
const [panel] = component.panels;
assert.equal(component.id, manifest.id);
assert.equal(component.version, manifest.version);
assert.deepEqual(component.actions, {});
assert.equal(panel.protocol, 1);
assert.equal(panel.slot, 'workspace.editor.tabs');
assert.equal(manifest.contributions.length, 1);
assert.equal(manifest.contributions[0].id, panel.id);
const html = source('panels/' + panel.entry);
const bridge = read('apps/work-desktop/src/plugins/panel_bridge.js');
const exchange = process.argv.includes('--exchange');
const sample = (type = 'task.done', seconds = 90, id = 'a') =>
  `E1.${Math.floor(Date.now()/1000)+seconds}.${id.repeat(32)}.${type}`;

async function exercise(browser) {
  const page = await browser.newPage({offline:true, locale:'en-US', viewport:{width:300, height:680}});
  const failures = [];
  page.setDefaultTimeout(4000);
  page.on('request', request => failures.push(request.resourceType()));
  page.on('pageerror', error => failures.push(error.message));
  page.on('dialog', async dialog => { failures.push('dialog'); await dialog.dismiss(); });
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:96vh;border:0}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(data){ window.calls.push(data); }}}};
  });
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#' + id);
  const click = id => $(id).click();
  const text = id => $(id).textContent();
  async function mount(old = false) {
    await page.evaluate(() => document.querySelector('iframe')?.remove());
    await page.addScriptTag({content:bridge});
    await page.evaluate(src => workInspectorPanelMount(src), old ? html.replace('protocol:1}', 'protocol:0}') : html);
    await $('status').filter({hasText:old ? 'Waiting for panel' : 'Off'}).waitFor();
    assert.equal(await page.locator('iframe').getAttribute('sandbox'), 'allow-scripts');
    assert.equal(await $('kind').isDisabled(), old);
    assert.ok(await $('start').isDisabled() && await $('event').isDisabled());
    assert.equal(await text('receipt'), '');
    assert.equal(await text('original'), '');
    assert.equal(await $('event').inputValue(), '');
  }
  async function enable(kind) {
    await $('kind').selectOption(kind);
    await $('start').evaluate(el => el.click());
    assert.ok(await $('event').isDisabled());
    await click('start');
  }
  async function preview(value) {
    await $('event').fill(value);
    await click('preview');
    assert.equal(await $('event').inputValue(), '');
    assert.equal(await text('receipt'), '');
  }
  async function reject(value) {
    await preview(value);
    assert.match(await text('status'), /Rejected/);
    assert.ok(await $('read').isDisabled());
    assert.equal(await text('original'), '');
  }
  if (!exchange) await mount(true);
  await mount();
  assert.ok(await $('kind').evaluate(() => !navigator.onLine && !navigator.clipboard && !window.WebSocket));
  await enable('task');
  const line = exchange ? fs.readFileSync(0,'utf8') : sample();
  if (!exchange) {
    for (const input of [sample('check.done'), sample('task.done', -1), sample('task.done', 130),
      sample('task.unknown'), sample('task.done')+'\n', sample('task.done.extra'), sample('task.done',60,'z'),
      'https://invalid.example/', '/example/file', '<img src=x onerror=alert(1)>', 'run test']) await reject(input);
  }
  await $('event').fill(line);
  await $('preview').evaluate(el => el.click());
  assert.ok(await $('read').isDisabled());
  await preview(line);
  assert.equal(await text('original'), line);
  assert.equal(await text('summary'), 'Task · Done');
  await $('read').evaluate(el => el.click());
  assert.equal(await text('receipt'), '');
  await click('read');
  const receipt = await text('receipt');
  assert.equal(receipt, 'R1.' + line.slice(3) + '.read');
  assert.ok(await $('read').isDisabled());
  assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
  if (!exchange) {
    await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
    await $('status').filter({hasText:'仅生成本地回执'}).waitFor();
    assert.equal(await text('summary'), '任务 · 完成');
    assert.equal(await text('receipt'), receipt);
    await click('lang');
    await click('clear');
    assert.equal(await text('receipt'), '');
    await enable('task');
    await reject(line);
    await click('clear');
    await enable('check');
    await preview(sample('check.failed', 2, 'b'));
    assert.equal(await text('summary'), 'Check · Failed');
    await $('status').filter({hasText:'Expired'}).waitFor();
    assert.equal(await text('original'), '');
    assert.ok(await $('read').isDisabled());
    await enable('check');
    await preview(sample('check.running', 90, 'c'));
    await $('read').evaluate(() => window.dispatchEvent(new Event('pagehide')));
    await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({locale:'zh-CN'})));
    assert.ok(await $('kind').isDisabled() && await $('read').isDisabled());
    assert.equal(await text('original'), '');
    await mount();
  }
  assert.deepEqual(await page.evaluate(() => window.calls), exchange ? ['ready'] : ['ready','ready']);
  await page.close();
  assert.deepEqual(failures, []);
  return receipt;
}
(async () => {
  const browser = await chromium.launch();
  try {
    const receipt = await exercise(browser);
    if (exchange) process.stdout.write(receipt);
    else console.log(`Event Inbox passed · offline Chromium ${browser.version()}`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
