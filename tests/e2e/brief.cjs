// node tests/e2e/brief.cjs — real desktop bridge with only its native receiver stubbed.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => fs.readFileSync(path.resolve(__dirname,'../../examples/work-plugin-brief',file),'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const [panel] = component.panels;
assert.equal(manifest.schemaVersion,2);
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(component.panels.length,1);
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'workspace.editor.tabs');
assert.deepEqual(component.actions,{});
assert.ok(!component.runtime && !manifest.background && !manifest.resources);
assert.deepEqual(manifest.contributions.map(({type,scope,id,slot}) => ({type,scope,id,slot})),
  [{type:'ui',scope:'project',id:panel.id,slot:panel.slot}]);

// Reproduce the inline bootstrap in work-plugin-api/src/panels/client.rs.
const client = JSON.parse(read('panels/client.json'))[panel.entry];
assert.deepEqual(client.assets,{});
const code = read(`panels/${client.module}`);
assert.doesNotMatch(code,/clipboard|execCommand|fetch\(|XMLHttpRequest|localStorage|sessionStorage|indexedDB|innerHTML/i);
const payload = JSON.stringify(JSON.stringify([code,{}])).replaceAll('<','\\u003c');
const html = read(`panels/${panel.entry}`)+'<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse('+payload+
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert.ok(Buffer.byteLength(html) <= 65536);
const bridge = fs.readFileSync(path.resolve(__dirname,'../../apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');

async function exercise(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:700}});
  const errors = [];
  page.setDefaultTimeout(4000);
  page.on('pageerror',error => errors.push(error.message));
  page.on('request',request => errors.push(request.resourceType()));
  page.on('dialog',async dialog => {errors.push('dialog'); await dialog.dismiss();});
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:98vh;border:0}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(data){window.calls.push(data);}}}};
  });
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator(`#${id}`);
  const click = id => $(id).click();
  const text = id => $(id).textContent();
  const include = key => $(`include-${key}`).check();
  async function revoked() {
    assert.ok(!await $('approve').isChecked());
    assert.ok(await $('generate').isDisabled());
    assert.ok(await $('output').isHidden());
    assert.equal(await $('output').inputValue(),'');
  }
  async function excluded() {
    await revoked();
    assert.equal(await $('fields').locator('input:checked').count(),0);
    assert.equal(await text('preview'),'');
    assert.ok(await $('approve').isDisabled());
  }
  async function mount(valid = true) {
    await page.evaluate(() => document.querySelector('iframe')?.remove());
    await page.addScriptTag({content:bridge});
    await page.evaluate(source => workInspectorPanelMount(source),valid ? html : html.replace("'rpi-component-ready',protocol:1","'rpi-component-ready',protocol:0"));
    await $('status').filter({hasText:valid ? 'Select the title' : 'Waiting for panel'}).waitFor();
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    assert.equal(await $('sample').isDisabled(),!valid);
    assert.equal(await $('topic').inputValue(),'');
    await excluded();
  }
  async function layout() {
    assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
  }
  async function generate() {
    await $('approve').check();
    assert.equal(await $('output').inputValue(),'');
    await click('generate');
    assert.ok(await $('output').isVisible());
    assert.ok(await $('output').evaluate(el => el.readOnly));
    return $('output').inputValue();
  }
  await mount(false);
  await mount();
  assert.ok(await $('topic').evaluate(() => !navigator.onLine && !navigator.clipboard));
  await click('sample');
  await excluded();
  await include('topic');
  assert.ok(await $('approve').isDisabled());
  await include('next');
  await $('approve').evaluate(el => el.click());
  await revoked();
  await $('approve').focus();
  await page.keyboard.press('Space');
  assert.ok(await $('generate').isEnabled());
  await $('generate').evaluate(el => el.click());
  assert.equal(await $('output').inputValue(),'');
  await click('generate');
  assert.equal(await $('output').inputValue(),'【Update】Welcome guide\nNext step · Check the setup steps');
  await $('approve').uncheck();
  await revoked();
  await generate();
  await $('progress').fill('Excluded update');
  await revoked();
  await generate();
  await include('reference');
  await revoked();
  await $('approve').check();
  await $('topic').evaluate(el => {el.value = 'Unreviewed edit';});
  await click('generate');
  await revoked();
  await click('clear');
  await excluded();
  await click('sample');

  const title = 'Welcome guide';
  const next = 'Check the setup steps';
  const step = `Next step · ${next}`;
  const ref = 'Related item · DEMO-42';
  const body = `${step}\n${ref}`;
  const cases = [
    ['message','feishu',`【Update】${title}\n${body}`],
    ['message','wecom',{msgtype:'text',text:{content:`${title}\n${body}`}}],
    ['message','ding',`【Follow-up】${title}\nAction · ${next}\n${ref}`],
    ['message','slack',{text:`*${title}*\n${body}`}],
    ['task','jira',{fields:{summary:title,description:body}}],
    ['task','linear',{title,description:`- [ ] ${next}\n${ref}`}],
    ['task','trello',{name:title,desc:body}],
    ['page','notion',`# ${title}\n\n## Next step\n${next}\n${ref}`],
    ['page','wiki',`Handoff note · ${title}\n${ref}\n\nNext step\n${next}`],
    ['mail','email',`Subject · ${title}\n\nHello,\n\n${body}\n\nThank you.`],
  ];
  for (const [purpose,target,expected] of cases) {
    if (await $('purpose').inputValue() !== purpose) await $('purpose').selectOption(purpose);
    await $('destination').selectOption(target);
    await excluded();
    await include('topic');
    await include('reference');
    assert.ok(await $('approve').isDisabled());
    await include('next');
    const preview = await text('preview');
    assert.ok(preview.includes(next) && preview.includes('DEMO-42') && preview.includes(title));
    assert.ok(!preview.includes('first draft'));
    await revoked();
    const output = await generate();
    assert.deepEqual(typeof expected === 'string' ? output : JSON.parse(output),expected);
    await layout();
  }
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await $('preview').filter({hasText:'主题'}).waitFor();
  await revoked();
  assert.equal(await frame.locator('html').getAttribute('lang'),'zh-CN');
  await click('clear');
  await click('sample');
  await include('topic');
  await include('progress');
  assert.equal(await generate(),'主题 · 入门指南\n\n大家好，\n\n进展 · 初稿已完成\n\n谢谢。');
  await layout();
  await click('lang');
  await revoked();
  await page.setViewportSize({width:980,height:700});
  for (const bad of ['ABC-12','DEMO-0','DEMO-01','DEMO-10000']) {
    await $('reference').fill(bad);
    assert.match(await text('error-reference'),/DEMO-1|Too long/);
    assert.equal(await text('preview'),'');
  }
  await $('reference').fill('DEMO-1');
  assert.ok(await $('approve').isEnabled());
  await $('reference').fill('DEMO-9999');
  await include('reference');
  assert.match(await generate(),/DEMO-9999/);
  for (const bad of ['sample@example.invalid','https://invalid.example','example.invalid','foo/bar','C:\\demo',
    '000 0000 0000','(000) 000-0000','192.0.2.1','Bearer fake','令牌示例','api-key demo','Cookie sample',
    'ghp_fake','sk-test','api key fake','sample 0000000000000000','私钥示例','Session ID demo','password sample','abc\u202edef','abc\u200bdef','first\nsecond','<img src=x>',
    'Ａ＠Ｂ','x'.repeat(201),'文'.repeat(201)]) {
    // Also inspect excluded fields before allowing review.
    await $('next').fill(bad);
    await revoked();
    assert.ok(await $('approve').isDisabled());
    assert.equal(await text('preview'),'');
    assert.match(await text('status'),/Fix the marked fields/);
    assert.ok(!(await text('status')).includes(bad));
  }
  await $('next').fill('文'.repeat(200));
  await include('next');
  await $('topic').fill('书'.repeat(81));
  assert.match(await text('error-topic'),/Too long/);
  await $('topic').fill('书'.repeat(80));
  await $('progress').fill('页'.repeat(200));
  assert.ok((await generate()).includes('文'.repeat(200)));
  await layout();
  await $('include-next').uncheck();
  await revoked();
  assert.ok(!(await text('preview')).includes('文'));
  await include('next');
  await $('next').fill('');
  assert.ok(await $('approve').isDisabled());
  await revoked();
  await $('next').fill('Review');
  await generate();
  await $('topic').evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'light',locale:'zh-CN'})));
  await excluded();
  assert.ok(await $('sample').isDisabled());
  for (const id of ['topic','next','progress','reference']) assert.equal(await $(id).inputValue(),'');
  await mount();
  assert.deepEqual(await page.evaluate(() => window.calls),['ready','ready']);
  await page.close();
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await exercise(browser);
    console.log(`Brief passed · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
