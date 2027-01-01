// Run with node tests/e2e/retrospective.cjs. Only the native message sink is simulated.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => fs.readFileSync(path.resolve(__dirname,'../../examples/work-plugin-retrospective',file),'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const [panel] = component.panels;
assert.equal(manifest.schemaVersion,2);
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.deepEqual(Object.keys(manifest).sort(),['contributions','engines','id','name','schemaVersion','version']);
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(component.panels.length,1);
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'workspace.editor.tabs');
assert.deepEqual(component.actions,{});
assert.deepEqual(manifest.contributions,[{type:'ui',scope:'project',id:panel.id,title:panel.title,slot:panel.slot,text:manifest.contributions[0].text}]);
// Mirror the client.rs bootstrap inside the desktop bridge's sandbox and CSP.
const client = JSON.parse(read('panels/client.json'))[panel.entry];
const assets = Object.fromEntries(Object.entries(client.assets).map(([k,f]) => [k,read(`panels/${f}`)]));
const payload = JSON.stringify(JSON.stringify([read(`panels/${client.module}`),assets])).replaceAll('<','\\u003c');
const html = read(`panels/${panel.entry}`)+'<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse('+payload+
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert.ok(Buffer.byteLength(html) <= 65536);
const bridge = fs.readFileSync(path.resolve(__dirname,'../../apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const sample = JSON.parse(assets.sample);
const [first,second] = sample.sessions;
const [turn] = first.turns;
const batch = (...sessions) => ({sessions});
const withTurn = updates => batch({...first,turns:[{...turn,...updates}]});
async function exercise(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:720}});
  page.setDefaultTimeout(3500);
  const errors = [];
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
  const text = id => $(id).textContent();
  const click = id => $(id).click();
  // selectOption dispatches synthetic change events. Exercise the same trusted input as a keyboard user.
  async function choose(id,value) {
    const label = await $(id).locator(`option[value="${value}"]`).textContent();
    await $(id).pressSequentially(label.slice(0,2));
    await $(id).press('Tab');
    assert.equal(await $(id).inputValue(),value);
  }
  const filter = name => choose('filter',name);
  const cards = $('cards').locator('button');
  const tasks = $('todos').getByRole('checkbox');
  const points = $('points').locator('button');
  const layout = async () => assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
  const clear = async () => { await click('clear'); await click('erase'); };
  async function load(value) {
    await $('input').fill(typeof value === 'string' ? value : JSON.stringify(value));
    await click('load');
  }
  async function mount(valid) {
    await page.evaluate(() => document.querySelector('iframe')?.remove());
    await page.addScriptTag({content:bridge});
    const source = valid ? html : html.replace("'rpi-component-ready',protocol:1","'rpi-component-ready',protocol:0");
    await page.evaluate(source => workInspectorPanelMount(source),source);
    await $('status').filter({hasText:valid ? 'Ready for import' : 'Waiting for panel'}).waitFor();
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    assert.equal(await $('load').isDisabled(),!valid);
    assert.ok(await $('work').isHidden());
    assert.equal(await $('input').inputValue(),'');
  }
  await mount(false);
  await mount(true);
  assert.ok(await $('input').evaluate(() => !navigator.onLine && !navigator.clipboard && !window.showOpenFilePicker));
  await click('demo');
  assert.equal(await $('input').inputValue(),assets.sample);
  assert.ok(await $('demo').isDisabled());
  await $('load').evaluate(el => el.click());
  assert.ok(await $('work').isHidden());
  await click('load');
  assert.equal(await $('input').inputValue(),'');
  assert.equal(await cards.count(),3);
  assert.deepEqual(await $('cards').locator('h3').allTextContents(),['Atlas · 2','Orion · 1']);
  assert.match(await text('total'),/Total \$0.12 · Highest turn #3 \$0.07/);
  assert.deepEqual(await points.allTextContents(),['#1 +$0.04 · $0.04','#2 +$0.01 · $0.05 ⚠','#3 +$0.07 · $0.12']);
  const ys = await $('curve').locator('circle').evaluateAll(dots => dots.map(dot => dot.cy.baseVal.value));
  assert.equal(ys.length,3);
  assert.ok(ys[0] > ys[1] && ys[1] > ys[2]);
  assert.equal(await tasks.count(),3);
  assert.ok((await text('summary')).includes(first.turns[2].reply));
  assert.equal(await text('advice'),'');
  await layout();
  await click('star');
  await $('links').getByText('Referenced by release#1').click();
  assert.equal(await text('reply'),second.turns[0].reply);
  await click('star');
  await points.last().click();
  assert.match(await text('advice'),/Rate limited/);
  await points.first().click();
  await $('links').getByText('References palette#3').click();
  assert.match(await text('summaryTitle'),/#3/);
  await filter('starred');
  assert.equal(await cards.count(),2);
  await $('select').check();
  await $('query').fill('amber updated');
  assert.equal(await cards.count(),1);
  assert.ok(await $('archive').isDisabled());
  await $('query').fill('');
  await $('select').check();
  await click('archive');
  assert.equal(await cards.count(),2);
  await filter('active');
  assert.equal(await cards.count(),1);
  await filter('archived');
  assert.equal(await cards.count(),2);
  await $('select').check();
  await click('restore');
  assert.equal(await cards.count(),0);
  assert.equal(await text('summary'),'');
  await filter('active');
  await choose('group','state');
  assert.deepEqual(await $('cards').locator('h3').allTextContents(),['Has failures · 2','No issues · 1']);
  await filter('failed');
  assert.equal(await cards.count(),2);
  await points.nth(1).click();
  assert.match(await text('advice'),/original receipt/);
  assert.equal(await tasks.count(),2);
  await tasks.first().check();
  await click('save');
  assert.ok(await $('save').isDisabled());
  assert.match(await text('memo'),/#2 .*Failures 1 · \$0.05/);
  assert.equal(await $('pending').locator('li').count(),1);
  await tasks.first().uncheck();
  await points.last().click();
  assert.equal(await $('pending').locator('li').count(),1);
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await $('memo').filter({hasText:'失败次数 1'}).waitFor();
  assert.match(await frame.locator('[data-t=notice]').textContent(),/仅供手动/);
  await layout();
  await click('lang');
  await click('fork');
  assert.match(await text('source'),/palette#2/);
  assert.equal(await points.count(),2);
  assert.ok(await tasks.first().isChecked());
  assert.ok(await $('snapshot').isHidden());
  assert.match(await text('total'),/Total \$0.05 .*Includes inherited/);
  await tasks.last().check();
  await $('source').getByRole('button').click();
  assert.equal(await text('reply'),first.turns[1].reply);
  assert.ok(!(await tasks.first().isChecked()) && !(await tasks.last().isChecked()));
  await click('discard');
  assert.equal(await text('memo'),'');
  await filter('open');
  assert.equal(await cards.count(),2);
  await click('clear');
  assert.ok(await $('work').evaluate(el => el.inert));
  await click('cancel');
  assert.equal(await cards.count(),2);
  await clear();
  assert.equal(await text('cards'),'');
  assert.equal(await text('reply'),'');
  const hostile = '<img src="https://invalid.example/"><script>alert(1)</script>';
  await load(withTurn({reply:hostile,todos:[hostile],error:'access',cents:0}));
  assert.equal(await text('reply'),hostile);
  assert.equal(await frame.locator('img').count(),0);
  assert.match(await text('advice'),/Access denied/);
  assert.equal(await $('curve').locator('circle').getAttribute('cy'),'104');
  await layout();
  await clear();
  const duplicate = JSON.stringify(withTurn({})).replace('"cents":4','"cents":9,"cents":4');
  for (const bad of ['{', null, batch(), batch(first,first), batch(second,first), duplicate,
    batch({...first,id:'~4'}), batch({...first,project:'A\u202e'}),batch({...first,turns:[]}),
    {...sample,other:1},withTurn({__extra:true}),withTurn({request:' ' }),withTurn({reply:'\ud800'}),
    withTurn({ref:'palette#1'}),withTurn({error:'other'}),withTurn({cents:0.1}),withTurn({cents:'1'}),
    withTurn({cents:-1}),withTurn({cents:100001}),withTurn({todos:[false]}),withTurn({todos:Array(7).fill('x')}),
    withTurn({reply:'🌱'.repeat(251)}),batch({...first,turns:Array(41).fill(turn)}),
    batch(...Array.from({length:25},(_,i) => ({...first,id:`s${i}`}))), '中'.repeat(22000)]) {
    await load(bad);
    assert.ok(await $('work').isHidden());
    assert.match(await text('status'),/Invalid sample|exceeds|earlier sample/);
    assert.equal(await text('summary'),'');
  }
  await page.setViewportSize({width:980,height:720});
  // Imported and derived cards share one bound. Crossing it must leave the saved data available.
  const full = batch(...Array.from({length:24},(_,i) => ({...first,id:`s${i}`,turns:[turn]})));
  await load(full);
  for (let i=24; i<32; i++) {
    await click('save');
    await click('fork');
  }
  await click('save');
  assert.equal(await cards.count(),32);
  assert.ok(await $('fork').isDisabled());
  assert.match(await text('capacity'),/32/);
  assert.ok((await text('memo')).includes(turn.reply));
  await clear();
  const max = batch({...first,turns:Array(40).fill({...turn,cents:100000,error:'context',reply:'🌱'.repeat(250)})});
  const raw = JSON.stringify(max);
  const boundary = raw+' '.repeat(65536-Buffer.byteLength(raw));
  await load(boundary+' ');
  assert.match(await text('status'),/exceeds/);
  await load(boundary);
  assert.equal(await points.count(),40);
  assert.match(await text('total'),/\$40000.00/);
  assert.match(await text('advice'),/Context too long/);
  await layout();
  await $('query').fill('palette');
  await click('save');
  await $('query').evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'light',locale:'zh-CN'})));
  assert.ok(await $('load').isDisabled());
  assert.equal(await $('query').inputValue(),'');
  for (const id of ['cards','memo','summary','request','reply','curve','todos']) assert.equal(await text(id),'');
  await mount(true);
  assert.deepEqual(await page.evaluate(() => window.calls),['ready','ready']);
  await page.close();
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await exercise(browser);
    console.log(`Retrospective passed · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
