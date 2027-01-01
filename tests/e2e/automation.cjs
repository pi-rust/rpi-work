// node tests/e2e/automation.cjs. Real sandbox and MessagePort, offline host fixtures.
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {readFileSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const pack = () => execFileSync('python3',[path.join(root,'examples/work-plugin-automation/pack.py')]);
const input = pack();
assert.deepEqual(input,pack());
const tar = (...args) => execFileSync('tar',args,{input,encoding:'utf8'});
assert.deepEqual(tar('-tf','-').trim().split('\n'),['plugin.json','panels/component.json','panels/automation.html']);
const read = name => tar('-xOf','-',name);
const manifest = JSON.parse(read('plugin.json')), component=JSON.parse(read('panels/component.json'));
assert.equal(manifest.id,component.id); assert.equal(manifest.version,component.version);
assert.deepEqual(manifest.limits,{readRoots:['docs']});
assert.deepEqual(component.actions,{
  docs:{capability:'desktop.events.files',localOnly:true},release:{capability:'desktop.events.unsubscribe',localOnly:true},
  notice:{capability:'desktop.notify',localOnly:true}
});
const html=read('panels/'+component.panels[0].entry);
assert(Buffer.byteLength(html)<=65536);
const subscription='89528319-dd9e-4611-a6cc-44e3aa113724';
const other='89528319-dd9e-4611-a6cc-44e3aa113725';
async function run(browser) {
  const page=await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:760}});
  page.setDefaultTimeout(4000);
  const errors=[];
  page.on('pageerror',error=>errors.push(error.message));
  page.on('request',req=>errors.push(req.resourceType()));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:0}</style>');
  await page.evaluate(()=>{
    window.calls=[];
    window.webkit={messageHandlers:{workInspectorPanel:{postMessage:value=>calls.push(value==='ready'?value:JSON.parse(value))}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(source=>workInspectorPanelMount(source),html);
  const frame=page.frameLocator('iframe'), $=id=>frame.locator('#'+id);
  const click=id=>$(id).click();
  const status=async s=>{await $('status').filter({hasText:s}).waitFor();};
  const calls=()=>page.evaluate(()=>calls);
  const reply=(id,value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id,value,error});
  const send=(id,event={kind:'files',paths:['docs/index.md'],change:'modify'})=>page.evaluate(value=>{
    workInspectorPanelEvent(JSON.stringify({type:'hostState',field:'projectEvent',value}));
  },{subscription:id,event});
  const next=async (id,action,args)=>{
    await page.waitForFunction(i=>calls.length>i,id);
    assert.deepEqual((await calls())[id],{id:String(id),action,arguments:args});
  };
  const settle=()=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
  const fit=async()=>assert(await frame.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const accept=async()=>{
    await $('approval').waitFor(); assert(await $('accept').isDisabled());
    await $('approval').locator('input').check(); await click('accept');
  };
  try {
    await page.waitForFunction(()=>calls.includes('ready'));
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark',values:{}})));
    await status('已停止');await fit();await click('language');await status('Stopped');
    assert(await $('run').isDisabled()); assert.deepEqual(await calls(),['ready']);
    await $('editor').locator('summary').click();
    const draft=JSON.parse(await $('draft').inputValue());
    for(const patch of [
      {tasks:[...draft.tasks,{...draft.tasks[0],id:'cycle',needs:['cycle']}]},
      {executors:{...draft.executors,clean:['script']}},
      {tasks:[{...draft.tasks[0],effect:'saveReport'}]},
      {tasks:[{...draft.tasks[0],effect:'notify',action:'docs'}]}
    ]) {
      await $('draft').fill(JSON.stringify({...draft,...patch})); await click('apply');
      assert.match(await $('warning').textContent(),/Invalid/); assert(await $('start').isDisabled());
    }
    await click('reset'); await $('editor').locator('summary').click();
    const raw='<img src="x" onerror="throw 1">';
    await $('message').fill(raw); await click('start'); await click('run'); await status('Paused');
    assert.equal(await frame.locator('img').count(),0);
    assert((await $('map').textContent()).includes(raw.toUpperCase())); await fit();
    await click('step'); await status('Paused');
    assert.equal(await frame.locator('[data-node=report]').getAttribute('data-state'),'done');
    await click('resume'); await $('approval').waitFor();
    await $('approval').locator('input').check();
    await $('accept').evaluate(button=>button.click()); await settle();assert.deepEqual(await calls(),['ready']);
    await click('reject'); await status('Failed'); assert.match(await $('warning').textContent(),/Rejected/);
    assert.equal(await frame.locator('[data-node=report]').getAttribute('data-state'),'reverted');
    await click('run'); await click('resume'); await accept(); await next(1,'notice',{text:'1 · manual'});
    await reply('1',{shown:false}); await status('Failed');assert.match(await $('warning').textContent(),/throttled/);
    await click('run'); await click('resume'); await accept(); await next(2,'notice',{text:'1 · manual'});
    await click('cancel'); await status('Cancelled'); await reply('2',{shown:true});await settle(); await status('Cancelled');
    await click('stop'); await $('source').selectOption('files'); await click('start');
    await next(3,'docs',{directory:'docs'});await send(other);await send(subscription);await reply('3',{subscription});
    await accept();await next(4,'notice',{text:'1 · files'}); await reply('4',{shown:true});await status('Completed');
    await send(subscription);await $('approval').waitFor();await click('stop');await next(5,'release',{subscription});
    assert(await $('start').isDisabled());await reply('5',{removed:true});await send(subscription);await settle();await status('Stopped');
    await click('start');await next(6,'docs',{directory:'docs'});await click('stop');await reply('6',{subscription:other});
    await next(7,'release',{subscription:other});await reply('7',{removed:true});
    await click('start');await next(8,'docs',{directory:'docs'});await reply('8',{subscription:other});
    await send(subscription);await settle(); await status('Listening');assert(await $('approval').isHidden());
    await send(other,{kind:'reset'});await next(9,'release',{subscription:other});await reply('9',{removed:true});
    await $('warning').filter({hasText:'reset'}).waitFor();await status('Stopped');
    await click('start');await next(10,'docs',{directory:'docs'});await reply('10',null,'grant denied');
    await status('Stopped');assert.match(await $('warning').textContent(),/failed/);
    await $('source').selectOption('manual');await click('start');await click('run');await click('resume');await $('approval').waitFor();
    await $('status').evaluate(()=>window.dispatchEvent(new PageTransitionEvent('pagehide')));
    await send(other);await settle();assert.equal(await $('message').inputValue(),'');assert.equal(await $('draft').inputValue(),'');
    assert(await $('approval').isHidden());assert(await $('start').isDisabled());assert.equal((await calls()).length,11);
    assert.deepEqual(errors,[]);
    console.log('Automation · Chromium offline · 320px · protocol 1 · manual, approval, feed, reset, denial, stale events, teardown passed');
  } catch(error) { console.error(errors);throw error; }
  finally { await page.close(); }
}
(async()=>{
  const browser=await chromium.launch({headless:true});
  try { await run(browser); } finally { await browser.close(); }
})().catch(error=>{ console.error(error);process.exitCode=1; });
