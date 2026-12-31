// Run with node tests/e2e/model-lab.cjs after installing the tools browser dependencies.
// Real desktop sandbox and bridge. Only the native handler and its data are simulated.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {createRequire} = require('node:module');
const path = require('node:path');
const root = path.resolve(__dirname, '../..');
const {chromium} = createRequire(path.join(root, 'tools/package.json'))('playwright');
const dir = path.join(root, 'examples/work-plugin-model-lab');
const manifest = JSON.parse(readFileSync(path.join(dir, 'plugin.json')));
const component = JSON.parse(readFileSync(path.join(dir, 'panels/component.json')));
const panel = component.panels[0];
const html = readFileSync(path.join(dir, 'panels', panel.entry), 'utf8');
const bridge = readFileSync(path.join(root, 'apps/work-desktop/src/plugins/panel_bridge.js'), 'utf8');
assert.equal(component.id, manifest.id);
assert.deepEqual(component.actions, {take:{capability:'desktop.takeUiAction', localOnly:true}});
assert.ok(Buffer.byteLength(html) <= 65536);
assert.equal(panel.slot, 'inspector.tabs');
const entries = manifest.contributions.filter(c => c.id !== panel.id);
assert.ok(entries.length >= 6);
for (const c of entries) {
  assert.equal(c.scope, 'device');
  assert.deepEqual(c.action, {type:'runAction', target:panel.id});
}
const invocation = (entry = entries[0], instance = 'gpt-4o') =>
  ({action:entry.id,slot:entry.slot,context:{kind:'outlet',instance}});

async function run(browser) {
  const page = await browser.newPage({viewport:{width:340,height:720},locale:'en-US',offline:true});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('request', req => errors.push(req.resourceType()));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#'+id);
  const click = id => $(id).click();
  const fill = (id,value) => $(id).fill(String(value));
  const text = id => $(id).textContent();
  const value = id => $(id).inputValue();
  const select = (id,option) => $(id).selectOption({value:option});
  const reply = (id, result) => page.evaluate(response => workInspectorPanelReply(JSON.stringify(response)), {id,...result});
  const theme = (locale,mode) => page.evaluate(data => workInspectorPanelTheme(JSON.stringify(data)),{mode,locale,values:{}});
  async function mount(protocol = 1) {
    await page.evaluate(() => {
      document.querySelector('iframe')?.remove();
      window.calls = [];
      window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(message) {
        if (message !== 'ready') calls.push(JSON.parse(message));
      }}}};
    });
    await page.addScriptTag({content:bridge});
    await page.evaluate(source => workInspectorPanelMount(source),
      protocol === 1 ? html : html.replace('protocol:1','protocol:0'));
    await $('example').waitFor();
    if (protocol === 1) await frame.locator('#take:enabled').waitFor();
    assert.equal(await page.evaluate(() => calls.length),0,'no automatic read');
  }
  async function read() {
    const n = await page.evaluate(() => calls.length);
    await click('take');
    await page.waitForFunction(n => calls.length > n,n);
    const request = await page.evaluate(() => calls.at(-1));
    assert.deepEqual(request,{id:String(n+1),action:'take',arguments:{}});
    assert.equal(await $('take').isDisabled(),true);
    return request.id;
  }
  async function deliver(result, expected) {
    await reply(await read(),result);
    await $('receipt').filter({hasText:expected}).waitFor();
  }
  async function reset() {
    await click('resetTitle');
    await click('reset');
  }
  await mount(0);
  assert.equal(await $('take').isDisabled(),true,'no protocol 1');
  await click('example');
  await click('calculate');
  assert.match(await text('advice'),/Demo Swift/);
  await mount();
  await click('guide');
  assert.match(await text('demo'),/Swift costs \$0\.002/);
  await click('lang');
  assert.match(await text('setup'),/公开标识/);
  await click('lang');
  await click('guide');
  await click('goRoute');
  assert.equal(await $('routeTitle').evaluate(el => el === document.activeElement),true);
  await deliver({error:'untrusted server error'},'Read refused');
  assert.doesNotMatch(await text('receipt'),/untrusted/);
  await deliver({value:null},'expired');
  await deliver({value:invocation(entries[0],null)},'No public ID');
  for (const invalid of [invocation(entries[0],'<img src=x>'),invocation(entries[0],'a'.repeat(81)),
    {...invocation(),slot:'model.row.actions'}, {...invocation(),context:{kind:'form',instance:'gpt-4o'}},{}]) {
    await deliver({value:invalid},'discarded');
    assert.equal(await $('use').isVisible(),false);
  }
  const old = await read();
  await reset();
  const current = await read();
  await reply(old,{value:invocation()});
  await reply(current,{error:'revoked'});
  await $('receipt').filter({hasText:'Read refused'}).waitFor();
  assert.equal(await value('model'),'');
  // Move this iframe's monotonic clock forward without waiting for a real timeout.
  const expired = await read();
  await $('take').evaluate(() => { const now = performance.now(); performance.now = () => now + 31000; });
  await reply(expired,{value:invocation()});
  await $('receipt').filter({hasText:'expired'}).waitFor();
  await $('take').evaluate(() => { delete performance.now; });
  for (const entry of entries) {
    await deliver({value:invocation(entry)},'gpt-4o');
    assert.equal(await value('model'),'','ID requires confirmation');
    await click('use');
    assert.equal(await value('model'),'gpt-4o');
    await click('newModel');
  }
  await deliver({value:invocation()},'gpt-4o');
  await click('use');
  await fill('context',1500);
  await fill('inputRate','0.000001');
  await fill('outputRate','0');
  await click('vision');
  await click('review');
  assert.match(await text('preview'),/Images/);
  await fill('outputRate','-1');
  assert.equal(await $('commit').isVisible(),false,'review invalidated');
  await click('review');
  assert.match(await text('preview'),/Output rate/);
  await fill('outputRate','0');
  await click('review');
  await click('commit');
  await click('calculate');
  assert.match(await text('advice'),/gpt-4o · \$0\.000000001\n/);
  await click('newModel');
  await fill('model','gpt-4o');
  await click('review');
  assert.match(await text('preview'),/Already listed/);
  await fill('model','<script>');
  await click('review');
  assert.match(await text('preview'),/Model label/);
  await $('catalog').getByRole('button',{name:'Edit'}).click();
  await fill('outputRate',2);
  await click('review');
  await click('commit');
  assert.equal(await text('advice'),'');
  await click('calculate');
  assert.match(await text('advice'),/\$0\.001000001/);
  await reset();
  await click('calculate');
  assert.match(await text('advice'),/add a model/);
  await $('example').focus();
  await page.keyboard.press('Enter');
  await click('calculate');
  assert.match(await text('advice'),/Demo Swift · \$0\.002/);
  assert.match(await text('estimates'),/Demo Vista · \$0\.006/);
  await click('needvision');
  await click('calculate');
  assert.match(await text('advice'),/Demo Vista/);
  assert.match(await text('estimates'),/Missing Images/);
  await select('candidate','Demo Swift');
  await click('calculate');
  assert.match(await text('advice'),/No eligible/);
  await click('needvision');
  await fill('inputTokens',7693);
  await click('calculate');
  assert.match(await text('estimates'),/Context too small/);
  await fill('inputTokens',1000);
  await fill('calls',2);
  await fill('budget','0.01');
  await fill('spent','0.004');
  await fill('quota',5000);
  await fill('used',1000);
  await click('calculate');
  assert.match(await text('estimates'),/\$0\.008 \/ \$0\.01 · 4000 \/ 5000 token/);
  assert.match(await text('estimates'),/Budget warning · Token warning/);
  await fill('spent','0.006');
  await fill('used',2000);
  await click('calculate');
  assert.match(await text('advice'),/Swift/,'exact limits permitted');
  await fill('spent','0.006001');
  await fill('used',2001);
  await click('calculate');
  assert.match(await text('advice'),/No eligible/);
  assert.match(await text('estimates'),/Over budget · Over token quota/);
  for (const [id,invalid] of [['temperature',2.1],['topP',-1],['budget',0],['quota','1e4'],['calls','2.5'],['warning',101],['spent','0.0000001']]) {
    const before = await value(id);
    await fill(id,invalid);
    await click('calculate');
    assert.equal(await $(id).getAttribute('aria-invalid'),'true',id);
    assert.equal(await text('estimates'),'');
    await fill(id,before);
  }
  await reset();
  await click('example');
  await select('priority','score');
  await click('calculate');
  assert.match(await text('estimates'),/No rating/);
  await select('leftId','Demo Swift');
  await select('rightId','Demo Swift');
  await click('compare');
  assert.match(await text('verdict'),/Answer required/);
  const hostile = '<img src=x onerror="window.failed=true">';
  await fill('leftText',hostile);
  await fill('rightText','demo answer');
  await fill('leftAccuracy',3);
  await fill('leftFit',4);
  await fill('rightAccuracy',6);
  await fill('rightFit',5);
  await click('compare');
  assert.match(await text('verdict'),/Accuracy/);
  await fill('rightAccuracy',4);
  await click('compare');
  assert.match(await text('verdict'),/different model/);
  await select('rightId','Demo Vista');
  await click('compare');
  assert.match(await text('verdict'),/Demo Vista/);
  assert.match(await text('comparison'),/3\.5\/5/);
  assert.ok((await text('comparison')).includes(hostile));
  assert.equal(await frame.locator('img').count(),0);
  await click('calculate');
  assert.match(await text('advice'),/Demo Vista/);
  await theme('zh-CN','dark');
  await $('advice').filter({hasText:'建议'}).waitFor();
  assert.match(await text('verdict'),/分数更高/);
  assert.equal(await value('leftText'),hostile);
  assert.equal(await $('lang').evaluate(() => document.documentElement.style.colorScheme),'dark');
  assert.ok(await $('lang').evaluate(() => document.documentElement.scrollWidth <= innerWidth),'narrow panel fits');
  await theme('en','light');
  await $('advice').filter({hasText:'Suggested'}).waitFor();
  await fill('rightFit',3);
  await click('compare');
  assert.match(await text('verdict'),/Equal scores/);
  await click('calculate');
  assert.match(await text('advice'),/Demo Swift/,'tie broken by cost');
  await fill('rightFit',2);
  assert.equal(await text('advice'),'');
  assert.equal(await text('verdict'),'');
  await click('calculate');
  assert.match(await text('advice'),/No eligible/);
  assert.equal(await page.evaluate(() => calls.every(call => call.action === 'take' && JSON.stringify(call.arguments) === '{}')),true);
  const stale = await read();
  await page.evaluate(() => { window.previousReply = workInspectorPanelReply; });
  await mount();
  const fresh = await read();
  await page.evaluate(data => previousReply(JSON.stringify(data)),{id:stale,value:invocation()});
  await reply(fresh,{error:'missing grant'});
  await $('receipt').filter({hasText:'Read refused'}).waitFor();
  assert.equal(await value('leftText'),'');
  assert.equal(await text('catalog'),'');
  assert.equal(await $('use').isVisible(),false);
  await click('example');
  const leaving = await read();
  await $('take').evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide')));
  await reply(leaving,{value:invocation()});
  assert.equal(await text('catalog'),'');
  assert.equal(await $('take').isDisabled(),true);
  assert.equal(await $('use').isVisible(),false);
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await run(browser);
    console.log(`Model Lab passed · Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
