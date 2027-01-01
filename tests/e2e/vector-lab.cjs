// Run with node tests/e2e/vector-lab.cjs. Only the native handler is simulated.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => fs.readFileSync(path.resolve(__dirname,'../../examples/work-plugin-vector-lab',file),'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const [panel] = component.panels;
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.deepEqual(Object.keys(manifest).sort(),['contributions','engines','id','name','schemaVersion','version']);
assert.equal(manifest.schemaVersion,2);
assert.equal(component.schemaVersion,1);
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(component.panels.length,1);
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'workspace.editor.tabs');
assert.deepEqual(component.actions,{});
assert.equal(manifest.contributions.length,1);
assert.equal(manifest.contributions[0].id,panel.id);
assert.equal(manifest.contributions[0].slot,panel.slot);
assert.equal(manifest.contributions[0].scope,'project');
assert.equal(manifest.contributions[0].action,undefined);
// Same double encoding and bootstrap as work-plugin-api/src/panels/client.rs.
const client = JSON.parse(read('panels/client.json'))[panel.entry];
assert.deepEqual(client.assets,{});
const payload = JSON.stringify(JSON.stringify([read(`panels/${client.module}`),{}])).replaceAll('<','\\u003c');
const html = read(`panels/${panel.entry}`)+'<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse('+payload+
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert.ok(Buffer.byteLength(html) <= 65536);
const bridge = fs.readFileSync(path.resolve(__dirname,'../../apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
async function exercise(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:680}});
  const errors = [];
  page.setDefaultTimeout(5000);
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
  const fill = (id,value) => $(id).fill(value);
  const edit = index => $('library').getByRole('button').nth(index).click();
  const citations = () => $('results').locator('summary').allTextContents();
  const scores = () => $('results').locator('.score').allTextContents();
  const layout = async () => assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
  async function mount(version=1) {
    await page.evaluate(() => document.querySelector('iframe')?.remove());
    await page.addScriptTag({content:bridge});
    await page.evaluate(source => workInspectorPanelMount(source),version===1 ? html : html.replace("'rpi-component-ready',protocol:1","'rpi-component-ready',protocol:0"));
    if (version===1) await frame.locator('#save:enabled').waitFor();
    else await $('status').filter({hasText:'Waiting for panel'}).waitFor();
    await $('usage').filter({hasText:'0/32 entries'}).waitFor();
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    assert.equal(await $('save').isDisabled(),version!==1);
    assert.equal(await $('run').isDisabled(),version!==1);
    assert.equal(await $('source').inputValue(),'');
    assert.equal(await $('query').inputValue(),'');
    assert.equal(await text('preview'),'');
  }
  async function add(source,body,vector,error='') {
    await fill('source',source); await fill('body',body); await fill('vector',vector);
    await click('save');
    if (error) assert.match(await text('entryError'),error);
    else assert.equal(await text('entryError'),'');
  }
  await mount(0);
  await mount();
  assert.ok(await $('source').evaluate(() => !navigator.onLine && !navigator.clipboard && !window.showOpenFilePicker));
  await click('run'); assert.match(await text('queryError'),/Add an excerpt/);
  const invalid = ['[','{}','[]','[1]','[0,"1"]','[true,1]','[1,null]','[[1],0]','[0,1e309]','[1,NaN]',
    JSON.stringify(Array(257).fill(1)), '[1,0]'+' '.repeat(8188)];
  for (const bad of invalid) await add('A','text',bad,/finite numbers/);
  await add('A','text','[-0,0]',/zero vector/);
  for (const [source,body] of [[' ','a'],['a',' '],['a\u202eb','a'],['x'.repeat(161),'a'],['a','📌'.repeat(1025)]]) {
    await add(source,body,'[1,0]',/plain text/);
  }
  await fill('source','A'); await fill('body','text'); await fill('vector','[1,0]');
  await $('save').evaluate(el => el.click());
  assert.equal(await text('library'),'');
  const hostile = '<img src=x onerror=alert(1)><script>alert(2)</script>';
  await add('Guide §1','First\nsecond','[3,4]');
  await add('Guide §2','🌱','[1e308,0]');
  await add('Guide §3','Third','[5e-324,0]');
  await add(hostile,hostile,'[-2,0]');
  await add('Other','wrong','[1,0,0]',/Required dimension · 2/);
  assert.match(await text('usage'),/^4\/32 entries/);
  await click('cancel');
  for (const bad of invalid) {
    await fill('query',bad); await click('run');
    assert.match(await text('queryError'),/finite numbers/);
  }
  for (const [value,error] of [['[1,0,0]',/Required dimension/],['[0,0]',/zero vector/]]) {
    await fill('query',value); await click('run'); assert.match(await text('queryError'),error);
  }
  await fill('query','[1,0]'); await click('run');
  const order = ['[V2] Guide §2','[V3] Guide §3','[V1] Guide §1'];
  assert.deepEqual(await citations(),order);
  assert.deepEqual(await scores(),['1.000000','1.000000','0.600000']);
  const first = '[V2] Guide §2\n> 🌱';
  const preview = first+'\n\n[V3] Guide §3\n> Third\n\n[V1] Guide §1\n> First\n> second';
  assert.equal(await text('preview'),preview);
  assert.equal(await text('summary'),`3/3 matches · 3 included · 3 distinct sources · ${Array.from(preview).length}/1200 code points · ${Buffer.byteLength(preview)} UTF-8 bytes`);
  await fill('budget',String(Array.from(first).length));
  assert.equal(await text('preview'),''); assert.ok(await $('report').isHidden());
  await click('run'); assert.equal(await text('preview'),first);
  assert.equal(await $('results').getByText('over budget').count(),2);
  await fill('budget',String(Array.from(first).length-1)); await click('run');
  assert.equal(await text('preview'),''); assert.match(await text('summary'),/0 included/);
  await fill('budget','8192'); await fill('min','-1'); await click('run');
  assert.deepEqual(await scores(),['1.000000','1.000000','0.600000','-1.000000']);
  const last = $('results').locator('article').last();
  await last.locator('summary').click();
  assert.deepEqual(await last.locator('pre').allTextContents(),[hostile,'[-2,0]']);
  assert.equal(await frame.locator('img').count(),0);
  await layout();
  await fill('filter','gUiDe'); await fill('top','2'); await click('run');
  assert.deepEqual(await citations(),order.slice(0,2)); assert.match(await text('summary'),/2\/3 matches/);
  await fill('top','32'); await fill('min','0.61'); await click('run'); assert.match(await text('summary'),/2\/2 matches/);
  await fill('filter','missing'); await click('run'); assert.match(await text('summary'),/0\/0 matches/);
  await fill('filter','');
  for (const [id,values] of [['min',['','1.1','-1.1','0x1','1.000000000000000001','0'.repeat(25)]],['budget',['0','1.5','8193']],['top',['0','1.5','33']]]) {
    const prior = await $(id).inputValue();
    for (const value of values) {
      await fill(id,value); await click('run'); assert.match(await text('queryError'),/integer/);
      assert.equal(await text('preview'),''); assert.deepEqual(await citations(),[]);
    }
    await fill(id,prior);
  }
  await click('run'); await edit(1);
  assert.equal(await $('body').inputValue(),'🌱');
  await fill('vector','[0,0]'); await click('save'); assert.match(await text('entryError'),/zero/);
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await $('summary').filter({hasText:'已纳入'}).waitFor();
  assert.match(await text('entryError'),/零向量/); assert.equal(await $('vector').inputValue(),'[0,0]');
  assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme),'dark');
  await layout(); await click('lang');
  await click('cancel'); await edit(1); assert.equal(await $('vector').inputValue(),'[1e+308,0]');
  await add('Guide §2','amended','[0,1]'); assert.ok(await $('report').isHidden());
  await fill('query','[0,1]'); await click('run'); assert.equal(await text('preview'),'[V2] Guide §2\n> amended\n\n[V1] Guide §1\n> First\n> second');
  await edit(1); await click('remove'); assert.equal(await text('target'),'[V2] Guide §2');
  await click('confirm'); assert.equal(await text('preview'),''); assert.deepEqual(await citations(),[]);
  await add('Guide §5','fresh','[0,1]'); await click('run');
  assert.deepEqual(await citations(),['[V5] Guide §5','[V1] Guide §1']);
  await edit(0); await $('body').evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'light',locale:'zh-CN'})));
  assert.ok(await $('run').isDisabled());
  for (const id of ['source','body','vector','query','filter']) assert.equal(await $(id).inputValue(),'');
  for (const id of ['library','preview','results','target']) assert.equal(await text(id),'');
  await page.setViewportSize({width:920,height:680});
  await mount();
  const wide = JSON.stringify(Array(256).fill(1));
  await add('x'.repeat(160),'📌'.repeat(1024),wide);
  await fill('query',wide); await click('run'); assert.deepEqual(await scores(),['1.000000']);
  await layout();
  await edit(0); await click('remove'); await click('confirm');
  for (let i=0;i<15;i++) await add(`A${i}`,'x'.repeat(4096),'[1,0]');
  await add('overflow','x'.repeat(4096),'[1,0]',/capacity/);
  assert.match(await text('usage'),/^15\/32 entries/);
  for (let i=15;i<32;i++) await add(`A${i}`,'small','[1,0]');
  await add('overflow','small','[1,0]',/capacity/);
  await edit(31); await add('last','edited','[1,0]');
  await fill('query','[1,0]'); await fill('top','32'); await fill('budget','20'); await click('run');
  assert.match(await text('summary'),/^32\/32 matches · 1 included/);
  assert.equal(await text('preview'),'[V17] A15\n> small');
  await layout();
  const other = await browser.newPage({offline:true,locale:'zh-CN'});
  other.on('request',request => errors.push(request.resourceType()));
  other.on('pageerror',error => errors.push(error.message));
  await other.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(data){window.calls.push(data);}}}};
  });
  await other.addScriptTag({content:bridge});
  await other.evaluate(source => workInspectorPanelMount(source),html);
  const second = other.frameLocator('iframe');
  await second.locator('#save:enabled').waitFor({timeout:5000});
  assert.match(await second.locator('#usage').textContent(),/^0\/32 条/);
  assert.equal(await second.locator('#query').inputValue(),'');
  assert.equal(await second.locator('#preview').textContent(),'');
  assert.deepEqual(await other.evaluate(() => window.calls),['ready']);
  await other.close();
  assert.equal(await text('preview'),'[V17] A15\n> small');
  assert.deepEqual(await page.evaluate(() => window.calls),['ready','ready']);
  await page.close();
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await exercise(browser);
    console.log(`Vector Lab passed · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
