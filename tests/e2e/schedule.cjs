// node tests/e2e/schedule.cjs. The desktop bridge runs unchanged inside offline Chromium.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => fs.readFileSync(path.resolve(__dirname,'../../examples/work-plugin-schedule',file),'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
assert.equal(manifest.schemaVersion,2);
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(component.schemaVersion,1);
assert.deepEqual(component.actions,{});
assert.equal(component.runtime,undefined);
assert.equal(manifest.permissions,undefined);
assert.equal(manifest.resources,undefined);
assert.equal(component.panels.length,1);
const [panel] = component.panels;
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'workspace.editor.tabs');
assert.deepEqual(manifest.contributions.map(({type,id,slot,scope}) => ({type,id,slot,scope})),[
  {type:'ui',id:panel.id,slot:panel.slot,scope:'project'},
]);
// Match work-plugin-api/src/panels/client.rs including double-encoding and the document limit.
const client = JSON.parse(read('panels/client.json'))[panel.entry];
const assets = Object.fromEntries(Object.entries(client.assets).map(([key,file]) => [key,read(`panels/${file}`)]));
const payload = JSON.stringify(JSON.stringify([read(`panels/${client.module}`),assets])).replaceAll('<','\\u003c');
const html = read(`panels/${panel.entry}`)+'<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse('+payload+
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert.ok(Buffer.byteLength(html) <= 65536);
const bridge = fs.readFileSync(path.resolve(__dirname,'../../apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const sample = JSON.parse(assets.sample);
const [a,b,c,d] = sample;

async function exercise(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:640}});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('pageerror',error => errors.push(error.message));
  page.on('request',request => errors.push(request.resourceType()));
  page.on('dialog',async dialog => { errors.push('dialog'); await dialog.dismiss(); });
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator(`#${id}`);
  const click = id => $(id).click();
  const text = id => $(id).textContent();
  const bars = $('gantt').getByRole('button');
  const field = key => $(`field-${key}`);
  const link = id => $('fields').locator(`input[value="${id}"]`);
  async function layout() {
    assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
  }
  async function mount(version=1) {
    await page.setContent('<style>body{margin:0}iframe{width:100%;height:98vh;border:0}</style>');
    await page.evaluate(() => {
      window.calls = [];
      window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(data){window.calls.push(data);}}}};
    });
    await page.addScriptTag({content:bridge});
    const code = version === 1 ? html : html.replace("'rpi-component-ready',protocol:1","'rpi-component-ready',protocol:0");
    await page.evaluate(source => workInspectorPanelMount(source),code);
    await $('status').filter({hasText:version === 1 ? 'Ready' : 'Waiting'}).waitFor();
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    assert.equal(await $('import').isDisabled(),version !== 1);
    assert.equal(await text('preview'),'');
    assert.equal(await bars.count(),0);
    assert.deepEqual(await page.evaluate(() => window.calls),version === 1 ? ['ready'] : []);
  }
  async function checkError(pattern) {
    assert.match(await text('status'),pattern);
    assert.equal(await $('status').getAttribute('role'),'alert');
    assert.ok(await $('confirm').isHidden());
    assert.equal(await text('preview'),'');
  }
  async function fillSample(value) {
    await $('input').fill(typeof value === 'string' ? value : JSON.stringify(value));
    await click('review');
  }
  await mount(0);
  await mount();
  assert.ok(await $('input').evaluate(() => !navigator.onLine && !navigator.clipboard && !window.showOpenFilePicker));
  await click('add');
  assert.match(await text('fields'),/None/);
  await click('lang');
  assert.match(await text('fields'),/无/);
  await click('lang');
  await click('cancel');
  await click('import');
  await click('sample');
  assert.equal(await $('input').inputValue(),assets.sample);
  await $('review').evaluate(el => el.click());
  assert.ok(await $('preview').isHidden());
  await click('review');
  assert.equal(await $('preview').locator('article').count(),4);
  assert.match(await text('count'),/^0\//);
  await $('confirm').evaluate(el => el.click());
  assert.ok(await $('wizard').isVisible());
  await layout();
  await click('back');
  assert.equal(await $('input').inputValue(),assets.sample);
  await click('review');
  await click('confirm');
  assert.equal(await $('day').inputValue(),a.date);
  assert.equal(await bars.count(),3);
  assert.equal(await text('duration'),'3 tasks · 240 min');
  assert.equal(await $('week').getByRole('button').count(),7);
  const positions = await $('gantt').locator('.bar').evaluateAll(nodes => nodes.map(el => {
    const track = el.parentNode.getBoundingClientRect(), bar = el.getBoundingClientRect();
    return [Math.round(6*(bar.left-track.left)/track.width),Math.round(6*bar.width/track.width)];
  }));
  assert.deepEqual(positions,[[0,1],[1,2],[5,1]]);
  await bars.nth(1).focus();
  await page.keyboard.press('Enter');
  assert.match(await text('details'),/B · Prototype/);
  assert.equal(await $('dependsOn').getByRole('button').count(),1);
  await $('dependents').getByRole('button').click();
  assert.equal(await $('dependsOn').getByRole('button').count(),2);
  await $('dependents').getByRole('button').click();
  assert.equal(await $('day').inputValue(),d.date);
  assert.equal(await bars.count(),1);
  await $('dependsOn').getByRole('button').click();
  assert.equal(await $('day').inputValue(),a.date);
  await $('week').getByRole('button',{name:new RegExp(d.date)}).click();
  assert.match(await text('details'),/Handoff/);
  await click('next');
  assert.equal(await bars.count(),0);
  await click('prev');
  await $('day').press('ArrowUp');
  assert.notEqual(await $('day').inputValue(),d.date);
  assert.equal(await bars.count(),0);
  await $('days').pressSequentially(a.date);
  assert.equal(await $('day').inputValue(),a.date);
  await layout();
  await click('edit');
  assert.equal(await field('id').getAttribute('readonly'),'');
  await link('D').check();
  await click('review');
  await checkError(/cycle/);
  await link('D').uncheck();
  await field('end').fill('10:01');
  await click('review');
  await checkError(/too late · A · B/);
  await field('end').fill('09:59');
  await field('title').fill('Revised');
  await click('review');
  await click('cancel');
  assert.match(await text('details'),/Scope/);
  await click('add');
  assert.equal(await field('date').inputValue(),a.date);
  await field('id').fill('E');
  await field('title').fill('QA');
  await field('start').fill('11:59');
  await field('end').fill('13:00');
  await click('review');
  await checkError(/Overlapping tasks · B · E/);
  await field('start').fill('12:00');
  await link('B').check();
  await layout();
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await $('review').filter({hasText:'预览'}).waitFor();
  assert.ok(await link('B').isChecked());
  assert.equal(await field('title').inputValue(),'QA');
  assert.equal(await $('review').evaluate(() => document.documentElement.style.colorScheme),'dark');
  await click('review');
  assert.match(await text('preview'),/前置任务 · B/);
  await click('back');
  assert.ok(await link('B').isChecked());
  await field('date').fill('2026-06-17');
  await click('review');
  await click('confirm');
  assert.equal(await $('day').inputValue(),'2026-06-17');
  assert.match(await text('details'),/E · QA/);
  await click('edit');
  await field('date').fill(a.date);
  await field('title').fill('Final QA');
  await click('review');
  await click('confirm');
  assert.equal(await bars.count(),4);
  await $('dependsOn').getByRole('button').click();
  assert.match(await text('dependents'),/E · Final QA/);
  await click('lang');
  await click('import');
  for (const [value,error] of [
    ['{',/JSON/],[[],/JSON/],[[{...a,url:'local'}],/JSON/],[[a,a],/duplicate/],
    [[{...a,id:'a'.repeat(21)}],/Invalid/],[[{...a,title:'\u202Ecode'}],/title/],
    [[{...a,title:'x'.repeat(81)}],/title/],[[{...a,date:'2026-02-29'}],/date/],
    [[{...a,date:'2100-01-01'}],/date/],[[{...a,date:'1999-12-31'}],/date/],
    [[{...a,start:'9:00'}],/HH:mm/],[[{...a,end:'24:00'}],/HH:mm/],[[{...a,end:a.start}],/HH:mm/],
    [[b],/Unknown/],[[a,{...b,dependsOn:['A','A']}],/repeated/],[[{...a,dependsOn:['A']}],/cycle/],
    [[a,{...b,dependsOn:Array(9).fill('A')}],/limit/],[[{...a,date:d.date},b],/too late/],
    [[a,{...b,start:'09:59',dependsOn:[]}],/Overlapping/],[Array(49).fill(a),/limit/],['测'.repeat(11000),/limit/],
  ]) {
    await fillSample(value);
    await checkError(error);
  }
  await $('input').fill('x'.repeat(32769));
  await checkError(/limit/);
  assert.equal(await $('input').inputValue(),'');
  await click('cancel');
  assert.match(await text('count'),/^5\//);
  const hostile = '<img src="https://invalid.example/" onerror="alert(1)"><script>alert(2)</script>';
  const large = Array.from({length:48},(_,i) => ({...a,id:`T${i}`,title:i ? 'x'.repeat(80) : hostile,
    date:'2028-02-29',start:`00:${String(i).padStart(2,'0')}`,end:`00:${String(i+1).padStart(2,'0')}`,
    dependsOn:Array.from({length:Math.min(i,8)},(_,j) => `T${i-j-1}`)}));
  await click('import');
  await fillSample(large.reverse());
  assert.ok((await text('preview')).includes(hostile));
  await layout();
  await click('confirm');
  assert.ok(await $('add').isDisabled());
  assert.equal(await bars.count(),48);
  assert.ok((await text('details')).includes(hostile));
  assert.equal(await frame.locator('img').count(),0);
  await layout();
  await page.setViewportSize({width:1000,height:780});
  await bars.last().click();
  assert.equal(await $('dependsOn').getByRole('button').count(),8);
  await layout();
  await click('clear');
  await click('cancel');
  assert.equal(await bars.count(),48);
  await click('clear');
  await click('confirm');
  assert.ok(await $('clear').isDisabled());
  for (const date of ['2000-01-01','2099-12-31']) {
    await click('import');
    await fillSample([{...a,date}]);
    await click('confirm');
    assert.equal(await $('day').inputValue(),date);
    assert.ok(await $(date.startsWith('2000') ? 'prev' : 'next').isDisabled());
  }
  for (const [date,action,expected] of [['2000-01-03','prev','2000-01-01'],['2099-12-27','next','2099-12-31']]) {
    await click('import');
    await fillSample([{...a,date}]);
    await click('confirm');
    await click(action);
    assert.equal(await $('day').inputValue(),expected);
  }
  await click('import');
  await fillSample(sample);
  await click('confirm');
  await click('edit');
  await field('title').fill('Discard on close');
  await click('review');
  await $('preview').evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await page.evaluate(() => {
    workInspectorPanelTheme(JSON.stringify({mode:'light',locale:'zh-CN'}));
    const channel = new MessageChannel();
    document.querySelector('iframe').contentWindow.postMessage({type:'rpi-component-init',protocol:1},'*',[channel.port2]);
  });
  assert.ok(await $('confirm').isDisabled());
  assert.ok(await $('home').isHidden());
  assert.match(await text('status'),/Waiting/);
  for (const id of ['preview','fields','gantt','details','week','days']) assert.equal(await text(id),'');
  assert.equal(await $('input').inputValue(),'');
  assert.deepEqual(await page.evaluate(() => window.calls),['ready']);
  await mount();
  assert.match(await text('count'),/^0\//);
  await click('import');
  await fillSample(sample);
  // Observe the real pagehide from removing a sandboxed iframe, after its cleanup listener.
  await page.evaluate(() => {
    window.addEventListener('message',event => {
      if (event.data?.type === 'detached') window.detached = event.data;
    });
  });
  await $('preview').evaluate(preview => {
    window.addEventListener('pagehide',event => {
      parent.postMessage({type:'detached',trusted:event.isTrusted,empty:!preview.childElementCount,
        disabled:document.querySelector('#controls').disabled},'*');
    });
  });
  await page.evaluate(() => document.querySelector('iframe').remove());
  await page.waitForFunction(() => !!window.detached);
  assert.deepEqual(await page.evaluate(() => window.detached),{type:'detached',trusted:true,empty:true,disabled:true});
  assert.deepEqual(await page.evaluate(() => window.calls),['ready']);
  await page.close();
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await exercise(browser);
    console.log(`Schedule passed · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
