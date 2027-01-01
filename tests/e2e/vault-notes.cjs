// The actual panel and sandbox bridge. Only native replies are emulated.
const assert = require('node:assert/strict');
const path = require('node:path');
const {readFileSync} = require('node:fs');
const root = path.resolve(__dirname, '../..');
const {chromium} = require('node:module').createRequire(path.join(root, 'tools/package.json'))('playwright');
const html = readFileSync(path.join(root, 'examples/work-plugin-vault-notes/panels/notes.html'), 'utf8');
const bridge = readFileSync(path.join(root, 'apps/work-desktop/src/plugins/panel_bridge.js'), 'utf8');

async function run(browser) {
  const page = await browser.newPage({viewport:{width:320,height:600},locale:'en-US',offline:true});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('request', req => errors.push(req.resourceType()));
  page.on('pageerror', err => errors.push(err.message));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(message) {
      if (message !== 'ready') calls.push(JSON.parse(message));
    }}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(source => workInspectorPanelMount(source),html);
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#'+id);
  let sequence = 0;
  const send = async (action,args) => {
    await $(action).click();
    await page.waitForFunction(n => calls.length > n,sequence);
    const id = String(++sequence);
    assert.deepEqual(await page.evaluate(() => calls.at(-1)),{action,arguments:args,id});
    assert.ok(await $('load').isDisabled());
    return id;
  };
  const reply = async (value,id = String(sequence)) => {
    await page.evaluate(r => workInspectorPanelReply(JSON.stringify(r)), value === undefined ? {id,error:'refused'} : {id,value});
  };
  const ready = () => frame.locator('#load:enabled').waitFor();
  await ready();
  assert.equal(await page.evaluate(() => calls.length),0);
  assert.ok(await $('save').isDisabled());
  await send('load',{});
  await reply({version:0,found:false,value:null});
  await $('note').fill('fixture');
  assert.ok(await $('load').isDisabled());
  await send('save',{expectedVersion:0,value:{note:'fixture'}});
  await reply({version:1});await ready();
  await $('lock').click();
  assert.equal(await $('note').inputValue(),'');
  await send('load',{});await reply({version:1,found:true,value:{note:'<img src=x>'}});await ready();
  assert.equal(await $('note').inputValue(),'<img src=x>');assert.equal(await frame.locator('img').count(),0);
  await send('clear',{expectedVersion:1});await reply(undefined);await ready();
  assert.equal(await $('note').inputValue(),'');assert.ok(await $('save').isDisabled());
  await send('load',{});await reply({version:1,found:true,value:{note:'fixture'}});await ready();
  await send('clear',{expectedVersion:1});await reply({version:2});await ready();
  assert.equal(await $('note').inputValue(),'');assert.ok(await $('clear').isDisabled());
  await $('note').fill('stale');await send('save',{expectedVersion:2,value:{note:'stale'}});
  await reply({version:9});await ready();assert.equal(await $('note').inputValue(),'');
  await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark',values:{}})));
  await $('load').filter({hasText:'读取'}).waitFor();
  const old = await send('load',{});await $('lock').click();
  await reply({version:4,found:true,value:{note:'late'}},old);
  await $('status').filter({hasText:'重新打开'}).waitFor();
  assert.equal(await $('note').inputValue(),'');assert.ok(await $('load').isDisabled());
  assert.equal(await page.evaluate(()=>calls.length),sequence);assert.deepEqual(errors,[]);
}
(async()=>{const browser=await chromium.launch();try{await run(browser);console.log('Vault Notes passed, offline Chromium '+browser.version());}finally{await browser.close();}})().catch(err=>{console.error(err);process.exitCode=1;});
