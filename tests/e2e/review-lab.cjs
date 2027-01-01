// Run with node tests/e2e/review-lab.cjs. Only the native message handler is simulated.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => fs.readFileSync(path.resolve(__dirname,'../../examples/work-plugin-review-lab',file),'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const [panel] = component.panels;
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(component.panels.length,1);
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'workspace.editor.tabs');
assert.deepEqual(component.actions,{});
assert.deepEqual(manifest.contributions.map(item => item.slot),[panel.slot,'file.preview.actions','git.branch.actions','review.summary.sections']);
assert.equal(manifest.contributions[0].id,panel.id);
for (const item of manifest.contributions) {
  assert.equal(item.scope,'project');
  if (item.id !== panel.id) assert.deepEqual(item.action,{type:'openPanel',target:panel.id});
}
// Use the same inline bootstrap and double encoding as work-plugin-api/src/panels/client.rs.
const client = JSON.parse(read('panels/client.json'))[panel.entry];
const assets = Object.fromEntries(Object.entries(client.assets).map(([k,f]) => [k,read(`panels/${f}`)]));
const payload = JSON.stringify(JSON.stringify([read(`panels/${client.module}`),assets])).replaceAll('<','\\u003c');
const html = read(`panels/${panel.entry}`)+'<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse('+payload+
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert.ok(Buffer.byteLength(html) <= 65536);
const bridge = fs.readFileSync(path.resolve(__dirname,'../../apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const example = JSON.parse(assets.sample);
const hostile = '<img src="https://invalid.example/" onerror="alert(1)"><script>alert(2)</script>';
async function exercise(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:680}});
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
  const mode = name => $('modes').getByRole('button',{name,exact:true}).click();
  async function mount(version=1) {
    await page.evaluate(() => document.querySelector('iframe')?.remove());
    await page.addScriptTag({content:bridge});
    await page.evaluate(source => workInspectorPanelMount(source),version===1 ? html : html.replace("'rpi-component-ready',protocol:1","'rpi-component-ready',protocol:0"));
    await $('status').filter({hasText:version===1 ? 'Ready for import':'Waiting for panel'}).waitFor();
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    assert.equal(await $('load').isDisabled(),version!==1);
    assert.equal(await $('input').inputValue(),'');
    assert.equal(await text('report'),'');
    assert.ok(await $('work').isHidden());
  }
  async function layout() {
    assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
  }
  async function load(value) {
    if (!await $('input').isVisible()) await click('inputTitle');
    await $('input').fill(typeof value === 'string' ? value : JSON.stringify(value));
    await click('load');
  }
  await mount(0);
  await mount();
  assert.ok(await $('input').evaluate(() => !navigator.onLine && !navigator.clipboard && !window.showOpenFilePicker));
  await load({files:[{path:'a',before:'',after:'demo.txt'},{path:'demo.txt',before:'',after:'test'}]});
  assert.match(await text('links'),/Mentions · demo.txt/);
  await $('tabs').getByText('demo.txt').click();assert.match(await text('links'),/Mentioned by · a/);
  await mode('Batch');await $('list').getByRole('checkbox').first().check();
  await $('find').fill('a');await $('replace').fill('DEMO.txt');await click('plan');
  assert.match(await text('renames'),/conflicting/);await click('clear');
  await click('sample');
  assert.equal(await $('input').inputValue(),assets.sample);
  await $('load').evaluate(el => el.click());
  assert.ok(await $('work').isHidden());
  await click('load');
  assert.equal(await $('tabs').getByRole('button').count(),3);
  assert.equal(await text('preview'),example.files[0].after);
  assert.equal(await $('comparison').locator('.add').count(),2);
  assert.equal(await $('comparison').locator('.del').count(),2);
  await click('combine');assert.equal(await text('merged'),example.files[0].after);
  await $('comparison').locator('.del input').first().check();assert(await $('merged').isHidden());
  await $('comparison').locator('.add input').first().uncheck();await click('combine');
  assert.equal(await text('merged'),'const limit = 5;\nreturn size <= limit;\n');
  assert.equal(await text('preview'),example.files[0].after);
  await $('tabs').getByText('docs/limit.md').click();assert(await $('merged').isHidden());
  assert.equal(await text('preview'),example.files[1].after);
  assert.equal(await $('comparison').locator('.diff').count(),3);
  await $('against').selectOption('0');
  assert.match(await text('comparison'),/const limit = 8/);
  await layout();
  await mode('Batch');
  assert.ok(await $('mark').isDisabled());
  await click('all'); await click('mark');
  assert.match(await text('totals'),/Reviewed 3\/3/);
  await $('find').fill('limit');await $('replace').fill('quota');await click('plan');
  assert.match(await text('renames'),/docs\/limit.md → docs\/quota.md/);
  await $('replace').fill('../bad');assert.equal(await text('renames'),'');await click('plan');
  assert.match(await text('renames'),/conflicting/);await layout();
  await click('none');assert.equal(await text('renames'),'');assert(await $('plan').isDisabled());
  await $('list').getByRole('checkbox').nth(1).check();
  await click('undo');
  assert.match(await text('totals'),/Selected 1 · 24 UTF-8 bytes · Reviewed 2\/3\ndocs\/limit.md/);
  await mode('Branches');
  assert.equal(await $('tree').locator('circle').count(),4);
  assert.equal(await $('tree').locator('path').count(),4);
  assert.match(await text('tree'),/\[topic\/limits\]/);
  assert.deepEqual(await $('tree').locator('path title').allTextContents(),example.commits.flatMap(c => c.parents.map(id => `${c.id} → ${id}`)));
  // Both parents two rows away have overlapping spans and need distinct lanes off the node column.
  const [nodeX,firstX,secondX] = await $('tree').evaluate(el => {
    const edges = el.querySelectorAll('path');
    const middle = edge => edge.getPointAtLength(edge.getTotalLength()/2).x;
    return [el.querySelector('circle').cx.baseVal.value,middle(edges[1]),middle(edges[2])];
  });
  assert.ok(firstX > nodeX && secondX > nodeX && firstX !== secondX);
  assert.notEqual(await $('tree').locator('path').first().getAttribute('d'),await $('tree').locator('path').nth(1).getAttribute('d'));
  await layout();
  await mode('PR review');
  assert.ok(await $('add').isDisabled());
  await $('patch').getByRole('button',{name:'+2',exact:true}).click();
  await $('note').fill(hostile);
  await click('add');
  await $('decision').selectOption('request');
  assert.ok((await text('report')).includes('docs/limit.md +2\n'+hostile));
  assert.match(await text('report'),/Request changes/);
  assert.match(await text('report'),/Pending · docs\/limit.md/);
  await $('changed').getByText('src/limit.js').click();
  await $('patch').getByRole('button',{name:'−1',exact:true}).click();
  await $('note').fill('Review limit'); await click('add');
  await $('notes').getByRole('button').first().click();
  assert.ok(!(await text('report')).includes(hostile));
  assert.match(await text('report'),/src\/limit.js −1\nReview limit/);
  await layout();
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await $('report').filter({hasText:'要求修改'}).waitFor();
  await mode('文件');
  assert.match(await text('props'),/字节/);
  await click('lang');
  await page.setViewportSize({width:950,height:680});
  const file = {path:'notes/α.txt',before:'a\n',after:'a\r\n🌱'};
  await load({files:[file]});
  assert.match(await text('props'),/7 UTF-8 bytes · 2 lines · 4 code points · CRLF · No final newline/);
  assert.equal(await $('modes').getByRole('button').count(),2);
  assert.equal(await text('report'),'');
  await load({files:[{...file,before:hostile,after:hostile}]});
  assert.equal(await text('preview'),hostile);
  assert.equal(await text('comparison'),'Identical');
  assert.equal(await frame.locator('img').count(),0);
  await layout();
  for (const bad of ['{', {files:[]}, {files:[file,file]}, {files:[{...file,path:'../outside'}]},
    {files:[{...file,path:'/absolute'}]}, {files:[{...file,path:'C:\\escape'}]},
    {files:[{...file,after:'\u0000'}]}, {files:[{...file,path:'bad\u202e.txt'}]},
    {files:[file],url:'https://invalid.example'}, {files:[file],pr:example.pr},
    {...example,commits:example.commits.slice().reverse()}, {...example,commits:example.commits.slice(0,3)},
    {...example,pr:{...example.pr,head:example.pr.base}}, {files:[{...file,after:'\n'.repeat(401)}]},
    {files:[{...file,after:'🌱'.repeat(6200)}]}, 'x'.repeat(96*1024+1)]) {
    await load(bad);
    assert.ok(await $('work').isHidden());
    assert.match(await text('status'),/Invalid sample|exceeds/);
    assert.equal(await text('preview'),'');
  }
  await load({files:[{...file,before:'a\n'.repeat(400),after:'b\n'.repeat(400)}]});
  assert.equal(await $('comparison').locator('.diff').count(),800);
  await click('clear');
  assert.equal(await text('comparison'),'');
  await load(example);
  await $('input').evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'light',locale:'zh-CN'})));
  assert.ok(await $('load').isDisabled());
  assert.equal(await text('preview'),'');
  await mount();
  assert.deepEqual(await page.evaluate(() => window.calls),['ready','ready']);
  await page.close();
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await exercise(browser);
    console.log(`Review Lab passed · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
