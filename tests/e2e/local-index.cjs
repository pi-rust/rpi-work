// Offline Chromium, production sandbox bridge, simulated native decisions and per-binding vaults.
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const root = path.resolve(__dirname, '../../examples/work-plugin-local-index');
const read = name => fs.readFileSync(path.join(root, name), 'utf8');
const plugin = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const bridge = fs.readFileSync(path.resolve(__dirname, '../../apps/work-desktop/src/plugins/panel_bridge.js'), 'utf8');
assert.equal(plugin.engines.work, '>=0.1.94, <0.2.0');
assert.equal(component.id, plugin.id);
assert.equal(component.version, plugin.version);
assert.deepEqual(component.actions, {
  load: {capability:'desktop.vault.get', localOnly:true},
  save: {capability:'desktop.vault.set', localOnly:true},
  clear: {capability:'desktop.vault.clear', localOnly:true},
  offer: {capability:'desktop.offerContext', localOnly:true},
});
const [panel] = component.panels;
assert.deepEqual(plugin.contributions.map(c => [c.slot,c.scope]), [
  ['workspace.bottom.panels','project'], ['composer.context.providers','project'],
  ['context.source.providers','session'], ['context.memory.sections','session'], ['context.compression.actions','session'],
]);
assert.equal(plugin.contributions[0].id, panel.id);
assert.equal(plugin.contributions[0].slot, panel.slot);
for (const c of plugin.contributions.slice(1)) assert.deepEqual(c.action, {type:'openPanel', target:panel.id});
// Same double encoding and sandbox module loader as work-plugin-api/src/panels/client.rs.
const client = JSON.parse(read('panels/client.json'))[panel.entry];
const assets = Object.fromEntries(Object.entries(client.assets).map(([key, file]) => [key, read('panels/'+file)]));
const payload = JSON.stringify(JSON.stringify([read('panels/'+client.module), assets])).replaceAll('<', '\\u003c');
const html = read('panels/'+panel.entry) + '<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse(' + payload +
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert(Buffer.byteLength(html) <= 65536);
const errors = [];
const absent = {version:0,found:false,value:null};
const sample = {id:1,source:'Guide §3',key:'Tea',body:'Green tea.'};
const found = (entries = [sample]) => ({version:1,found:true,value:{format:1,next:entries.length+1,entries}});
async function mount(browser, vault = absent) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:340,height:740}});
  page.setDefaultTimeout(4000);
  page.on('pageerror', error => errors.push(error.message));
  page.on('request', request => errors.push(request.resourceType()));
  await page.setContent('<style>body{margin:0}iframe{border:none;width:100%;height:95vh}</style>');
  await page.addScriptTag({content:bridge});
  await page.evaluate(({html,vault}) => {
    const f = window.fixture = {vault,calls:[],denied:null,hold:null,invalid:[]};
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(message) {
      if (message === 'ready') return;
      const call = JSON.parse(message);
      f.calls.push(call);
      const {action,id,arguments:args} = call;
      const reply = {id};
      const keys = Object.keys(args).sort().join(',');
      if (keys !== {load:'',save:'expectedVersion,value',clear:'expectedVersion',offer:'items'}[action]) f.invalid.push(action);
      if (f.denied === action) reply.error = 'denied-private-detail';
      else if (f.override) reply.value = f.override;
      else if (action === 'load') reply.value = f.vault;
      else if (action === 'offer') reply.value = {offered:args.items.length};
      else if (args.expectedVersion !== f.vault.version || (action === 'clear' && !f.vault.found)) reply.error = 'plugin_data_conflict';
      else {
        const version = f.vault.version + 1;
        f.vault = {version,found:action === 'save',value:args.value ?? null};
        reply.value = {version};
      }
      if (f.hold === action) f.late = reply;
      else workInspectorPanelReply(JSON.stringify(reply));
    }}}};
    workInspectorPanelMount(html);
  }, {html,vault});
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#'+id);
  const click = id => $(id).click();
  const wait = text => $('status').filter({hasText:text}).waitFor();
  const state = () => page.evaluate(() => fixture);
  const patch = values => page.evaluate(values => { Object.assign(fixture,values); }, values);
  const calls = async () => (await state()).calls.map(c => c.action);
  const add = async (source,key,body) => {
    for (const [id,value] of Object.entries({source,key,body})) await $(id).fill(value);
    await click('review');
  };
  const save = async () => { await click('save'); await wait('acknowledged'); };
  const load = async (text = 'Document loaded') => { await click('load'); await wait(text); };
  const search = async text => { await $('query').fill(text); await click('search'); };
  const closed = async () => {
    assert(await frame.locator('main').isHidden());
    assert.equal(await $('body').inputValue(),'');
    assert.equal(await $('results').textContent(),'');
    assert.equal(await $('context').textContent(),'');
    assert.equal(await $('diff').textContent(),'');
    assert.doesNotMatch(await frame.locator('body').textContent(), /denied-private-detail/);
  };
  const close = async () => { assert.deepEqual((await state()).invalid,[]); await page.close(); };
  await wait('Read the project');
  assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
  assert.deepEqual(await calls(),[]);
  await closed();
  return {page,frame,$,click,wait,state,patch,calls,add,save,load,search,closed,close};
}
async function workflow(browser) {
  const {page,frame,$,click,wait,state,calls,add,save,load,search,close} = await mount(browser);
  await load('No saved');
  assert(await $('erase').isDisabled());
  await add('Guide §3','Tea','Green tea.');
  assert(await $('load').isDisabled());
  await $('body').fill('Obsolete phrase.');
  assert(await $('change').isHidden());
  await click('review');
  assert.deepEqual(await calls(),['load']);
  await save();
  assert.deepEqual(await calls(),['load','save']);
  assert.deepEqual((await state()).calls[1].arguments,{expectedVersion:0,value:found([{...sample,body:'Obsolete phrase.'}]).value});
  await load('Verified');
  await add('Notes','Shipping','Green parcels.'); await save();
  await add('Guide §3','Tea','Background. Green tea at 70°C. 绿茶两分钟。');
  assert.match(await $('diff').textContent(),/Obsolete phrase\.[\s\S]*Green tea/);
  await save();
  await search('obsolete'); await wait('0 results');
  await search('parcels'); assert.match(await $('results').textContent(),/\[P2\]/);
  await search('绿茶'); assert.match(await $('results').textContent(),/\[P1\]/);
  await add('Copy','ＴＥＡ','Background. Green tea at 70°C. 绿茶两分钟。');
  await wait('Duplicate'); assert(await $('change').isHidden());
  await add('Alternate',' tea ','Green tea at 90°C.');
  assert.match(await $('conflicts').textContent(),/\[P1\]/); await save();
  await search('green tea');
  const boxes = $('results').locator('input');
  assert.equal(await boxes.count(),3);
  assert.equal(await boxes.last().inputValue(),'2');
  await boxes.first().check(); await boxes.nth(1).check(); await click('preview'); await wait('one version');
  assert(await $('candidate').isHidden());
  await boxes.nth(1).uncheck(); await click('preview');
  const text = await $('context').textContent();
  assert.match(text,/\[P1\] Guide §3 · Tea\n> Green tea at 70°C\.$/);
  assert.doesNotMatch(text,/Background|90°C|绿茶/);
  await $('trace').locator('button').click();
  assert(await $('entry-1').evaluate(el => document.activeElement === el));
  await $('check').check(); await $('budget').fill('32');
  assert(await $('candidate').isHidden()); await click('preview'); await wait('budget');
  await $('budget').fill('800'); await $('extract').uncheck(); await click('preview');
  assert.match(await $('context').textContent(),/Background/);
  await $('extract').check(); await click('preview');
  assert(await $('offer').isDisabled());
  assert.deepEqual(await calls(),['load','save','load','save','save','save']);
  await $('check').check(); await click('offer'); await wait('Candidate offered');
  assert.deepEqual((await state()).calls.at(-1).arguments,{items:[{id:'project-quotes',title:'Local project index',text}]});
  await $('entry-3').locator('button').last().click(); await save();
  assert.deepEqual((await state()).vault.value.entries.map(e => e.id),[1,2]);
  await search('90'); await wait('0 results');
  await click('erase'); assert.match(await $('diff').textContent(),/Green parcels/);
  assert.equal((await state()).calls.at(-1).action,'save');
  await click('clear'); await wait('acknowledged');
  assert.deepEqual((await state()).calls.at(-1).arguments,{expectedVersion:5});
  assert.deepEqual((await state()).vault,{...absent,version:6});
  await load('Verified'); assert(await $('erase').isDisabled());
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark'})));
  await $('load').filter({hasText:'读取或核验'}).waitFor();
  assert(await frame.locator('body').evaluate(el => el.scrollWidth <= document.documentElement.clientWidth));
  await close();
}
async function hostile(browser) {
  const {frame,$,click,load,add,wait,patch,closed,calls,close} = await mount(browser);
  const attack = '</pre><img src=x onerror=alert(1)><script>throw 0</script>';
  for (const reply of [
    {...absent,value:{unexpected:attack}}, {...found(),version:0}, {...found(),found:'yes'},
    found([{...sample,body:'hidden\u202e'}]), found([{...sample,source:'x\ny'}]),
    found([{...sample,id:2}]), found([{...sample,body:attack,extra:1}]),
    found([sample,{...sample,id:2,body:'Changed.'}]), found([{...sample,body:'茶'.repeat(5200)}]),
    {...found(),value:{format:1,next:2,entries:[sample],project:'another'}},
  ]) {
    await patch({vault:reply}); await load('Unavailable'); await closed();
  }
  await patch({vault:found([{...sample,source:attack,body:attack}])}); await load();
  assert.match(await $('results').textContent(), /<script>/);
  assert.equal(await frame.locator('img,article script').count(),0);
  await $('entry-1').locator('input').check(); await click('preview');
  assert.match(await $('context').textContent(), /<img/);
  assert.equal(await frame.locator('img').count(),0);
  await add('Sample','Large','茶'.repeat(5200)); await wait('15 KiB');
  await add('Sample','Large','a'.repeat(6001)); await wait('required fields');
  assert((await calls()).every(action => action === 'load'));
  await click('lock'); await closed();
  await patch({vault:found([{...sample,body:'茶'.repeat(3000)}])}); await load();
  await $('entry-1').locator('input').check(); await $('budget').fill('4096'); await click('preview');
  await wait('8192'); assert(await $('candidate').isHidden());
  await close();
}
async function boundary(browser) {
  const {add,load,save,wait,state,calls,close} = await mount(browser);
  await load('No saved');
  const args = {expectedVersion:0,value:found([{...sample,body:''}]).value};
  const remaining = 15 * 1024 - Buffer.byteLength(JSON.stringify(args));
  const body = '茶'.repeat(Math.floor(remaining / 3)) + 'a'.repeat(remaining % 3);
  await add(sample.source,sample.key,body+'b'); await wait('15 KiB');
  assert.deepEqual(await calls(),['load']);
  await add(sample.source,sample.key,body); await save();
  assert.equal(Buffer.byteLength(JSON.stringify((await state()).calls.at(-1).arguments)),15 * 1024);
  await load('Verified'); await close();
}
async function failures(browser) {
  const {page,$,click,load,add,save,wait,patch,closed,calls,close} = await mount(browser,found());
  // Old or ungranted host. Never fall back to plaintext storage.
  await patch({denied:'load'}); await load('Unavailable'); await closed();
  assert.deepEqual(await calls(),['load']);
  await patch({denied:null}); await load();
  await add('B','Topic','Second entry'); await patch({vault:{...found(),version:2}});
  await click('save'); await wait('Unavailable'); await closed();
  assert.deepEqual(await calls(),['load','load','save']);
  await load(); await add('B','Topic','Second entry'); await patch({override:{version:9}});
  await click('save'); await wait('Unavailable'); await closed();
  await patch({override:null}); await load(); await add('B','Topic','Second entry'); await save();
  await patch({vault:{...found(),version:3}}); await load('Unavailable'); await closed();
  await load(); await click('erase'); await patch({denied:'clear'});
  await click('clear'); await wait('Unavailable'); await closed();
  for (const decision of [{denied:'offer'}, {denied:null,override:{offered:0}}]) {
    await patch({denied:null,override:null}); await load();
    await $('entry-1').locator('input').check(); await click('preview'); await $('check').check();
    await patch(decision); await click('offer'); await wait('Unavailable'); await closed();
  }
  // Revoke while reading. A late success with the old host ID must not satisfy a new read.
  await patch({denied:null,override:null,hold:'load'}); await click('load');
  await page.waitForFunction(() => !!fixture.late);
  const old = await page.evaluate(() => fixture.late);
  await page.evaluate(id => workInspectorPanelReply(JSON.stringify({id,error:'revoked'})),old.id);
  await wait('Unavailable'); await closed();
  await patch({vault:absent,late:null}); await click('load');
  await page.waitForFunction(() => !!fixture.late);
  await page.evaluate(old => {
    workInspectorPanelReply(JSON.stringify(old));
    workInspectorPanelReply(JSON.stringify(fixture.late));
  },old);
  await wait('No saved'); assert.equal(await $('results').textContent(),'');
  await patch({late:null,vault:found()}); await click('load'); await wait('Waiting');
  await page.waitForFunction(() => !!fixture.late);
  await click('lock'); await wait('Reopen');
  await page.evaluate(() => workInspectorPanelReply(JSON.stringify(fixture.late)));
  await closed(); assert(await $('load').isDisabled());
  await close();
}
async function isolation(browser) {
  // Distinct host bindings get distinct native fixtures. Only the original archive can reopen this vault.
  const first = await mount(browser,found());
  await first.load(); await first.add('B','Topic','Second entry');
  await first.patch({hold:'save'}); await first.click('save');
  await first.page.waitForFunction(() => !!fixture.late);
  const saved = (await first.state()).vault;
  await first.page.frameLocator('iframe').locator('body').evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await first.wait('Reopen');
  const other = await mount(browser);
  await other.load('No saved');
  assert.equal(await other.$('results').textContent(),'');
  await other.add('Other','Topic','Isolated'); await other.save();
  const replacement = await mount(browser, saved);
  await first.page.evaluate(() => workInspectorPanelReply(JSON.stringify(fixture.late)));
  await first.closed(); await replacement.closed();
  await replacement.patch({denied:'load'}); await replacement.load('Unavailable'); await replacement.closed();
  await replacement.patch({denied:null}); await replacement.load();
  assert.match(await replacement.$('results').textContent(),/Second entry/);
  assert.doesNotMatch(await replacement.$('results').textContent(),/Isolated/);
  assert.deepEqual(await first.calls(),['load','save']);
  for (const instance of [first,other,replacement]) await instance.close();
}
(async () => {
  const browser = await chromium.launch();
  try {
    for (const test of [workflow,hostile,boundary,failures,isolation]) {
      await test(browser); console.log(test.name,'passed');
    }
    assert.deepEqual(errors,[]);
    console.log(`Local Index passed, offline Chromium ${browser.version()}, ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
