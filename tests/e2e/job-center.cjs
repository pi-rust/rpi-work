// node tests/e2e/job-center.cjs — offline. Real panel and worker JS bridges, synthetic host replies.
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {readFileSync} = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const source = name => readFileSync(path.join(root,name),'utf8');
const pack = () => execFileSync('python3',[path.join(root,'examples/work-plugin-job-center/pack.py')]);
const tar = pack();
assert.deepEqual(tar, pack());
const read = name => execFileSync('tar',['-xOf','-',name],{input:tar,encoding:'utf8'});
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
assert.equal(manifest.id,'example.job-center');
assert.equal(manifest.schemaVersion,2);
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.equal(manifest.id,component.id);
assert.equal(manifest.version,component.version);
assert.deepEqual(manifest.limits,{commands:[]});
assert.deepEqual(manifest.background,{activation:'onDemand',permissions:['background.run']});
assert.deepEqual(component.actions,Object.fromEntries(['list','get','create','pause','cancel','resume']
  .map(action => [action,{capability:`desktop.jobs.${action}`,localOnly:true}])));
assert.equal(component.panels.length,1);
const [panel] = component.panels;
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'inspector.tabs');
assert.equal(manifest.contributions.length,2);
const [tab,notice] = manifest.contributions;
assert.equal(tab.id,panel.id);
assert.equal(tab.slot,panel.slot);
assert.equal(tab.scope,'project');
assert.equal(notice.scope,'project');
assert.equal(notice.slot,'workspace.notification.items');
assert.deepEqual(notice.action,{type:'openPanel',target:panel.id});

// Same module injection as work-plugin-api/src/panels/client.rs.
const {module:entry} = JSON.parse(read('panels/client.json'))[panel.entry];
const moduleCode = read('panels/'+entry);
const payload = JSON.stringify(JSON.stringify([moduleCode,{}])).replaceAll('<','\\u003c');
const html = read('panels/'+panel.entry) + '<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse(' + payload +
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert(Buffer.byteLength(html) <= 65536, `compiled document: ${Buffer.byteLength(html)} bytes`);
const bridge = source('apps/work-desktop/src/plugins/panel_bridge.js');
const worker = read('background/main.js');
const workerBridge = source('crates/host/work-host/src/plugins/background/worker.js');
const id = '11e70a55-0297-4c15-b763-c88593094253';
const requestId = '8806ee0f-bcd9-4faa-8ef9-81cf91e810c4';
const base = {id,requestId,attempt:1,status:'running',steps:0,archived:false};
const task = {kind:'worker',input:4};
const initial = {...base,task,checkpoint:null,result:null};
async function step(input,checkpoint,attempt=1,step=0) {
  // A fresh VM at each step ensures the checkpoint is sufficient for recovery.
  const context = vm.createContext({});
  const dispatch = vm.runInContext(workerBridge,context)(() => assert.fail('worker bridge call'),manifest.id);
  vm.runInContext(worker,context,{timeout:1000});
  const reply = JSON.parse(await dispatch(JSON.stringify({kind:'job',input:{id,input,checkpoint,attempt,step}})));
  assert.equal(reply.wait,null);
  return reply.value;
}
async function checkWorker() {
  for (const input of [1,4,120]) {
    let point = null;
    for (let i=1;i<=input;i++) {
      const value = await step(input,point,i,0);
      const sum = i*(i+1)/2;
      assert.deepEqual(value,i===input ? {result:sum} : {checkpoint:{index:i,sum}});
      point = value.checkpoint;
    }
  }
  for (const input of [0,121,2.5,'4',null,[],{kind:'suite'}]) await assert.rejects(step(input,null),/invalidSumState/);
  for (const point of [undefined,{}, {index:2,sum:4},{index:4,sum:10},{index:1,sum:1,other:true}]) {
    await assert.rejects(step(4,point),/invalidSumState/);
  }
}
async function mount(browser,test,legacy=false) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:300,height:780}});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('pageerror',e => errors.push(e.message));
  page.on('request',r => errors.push(r.resourceType()));
  await page.setContent('<style>body{margin:0}iframe{border:0;width:100%;height:100vh}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage:message => {
      if (message === 'ready') window.mounted = true;
      else calls.push(JSON.parse(message));
    }}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(source => workInspectorPanelMount(source),legacy ? html.replace('protocol:1','protocol:0') : html);
  const frame = page.frameLocator('iframe');
  const $ = key => frame.locator('#'+key);
  const click = key => $(key).click();
  const status = text => $('status').filter({hasText:text}).waitFor();
  const choose = () => $('rows').getByRole('button').first().click();
  const theme = locale => page.evaluate(locale => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale})),locale);
  const hide = () => $('status').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  let count = 0;
  async function next(action,args) {
    await page.waitForFunction(n => calls.length > n,count);
    const call = await page.evaluate(n => calls[n],count++);
    assert.equal(call.action,action);
    if (args) assert.deepEqual(call.arguments,args);
    return call;
  }
  const answer = (call,value,error) => page.evaluate(reply => workInspectorPanelReply(JSON.stringify(reply)),{id:call.id,value,error});
  const reply = async (action,args,value,error) => answer(await next(action,args),value,error);
  async function list(jobs) {
    await click('list');
    await reply('list',{},{jobs});
    await $('list').evaluate(el => new Promise(resolve => {
      function ready() { if (!el.disabled) resolve(); else requestAnimationFrame(ready); }
      ready();
    }));
  }
  await $('status').waitFor();
  assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
  if (!legacy) {
    await page.waitForFunction(() => window.mounted);
    await status('Refresh receipts');
  }
  assert(await $('create').isDisabled());
  assert.deepEqual(await page.evaluate(() => calls),[]);
  await test({page,frame,$,click,status,choose,theme,hide,next,answer,reply,list});
  assert.equal(await page.evaluate(() => calls.length),count);
  assert.deepEqual(errors,[]);
  await page.close();
}
async function lifecycle({frame,$,click,status,choose,theme,reply,next,answer,list}) {
  await theme('zh-CN');
  await status('先刷新回执');
  assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme),'dark');
  await click('language');
  await list([]);
  assert.equal(await $('terms').inputValue(),'100');
  for (const n of ['0','121','1.5','']) {
    await $('terms').fill(n);
    assert(await $('create').isDisabled());
  }
  await $('terms').fill('4');
  await click('create');
  const call = await next('create');
  const key = call.arguments.requestId;
  assert.match(key,/^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/);
  assert.deepEqual(call.arguments,{requestId:key,task});
  assert(await $('create').isDisabled());
  assert(await $('list').isDisabled());
  const row = {...base,requestId:key};
  await answer(call,row);
  await status('Accepted');
  assert(await $('create').isDisabled());
  await choose();
  const running = {...initial,requestId:key,steps:1,...await step(4,null)};
  await reply('get',{id},running);
  await status('Details checked');
  assert(await frame.locator('body').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await click('pause');
  await reply('get',{id},running);
  await reply('pause',{id},{requested:true});
  await status('Request accepted');
  assert.equal(await $('state').textContent(),'Running');
  assert(await $('pause').isDisabled());
  const paused = {...running,status:'paused'};
  await click('get');
  await reply('get',{id},paused);
  await status('Details checked');
  await click('attention');
  assert.equal(await $('rows').getByRole('button').count(),1);
  await click('resume');
  await reply('get',{id},paused);
  const resumed = {...row,steps:1,attempt:2};
  await reply('resume',{id,attempt:1,task},resumed);
  await status('Accepted');
  await choose();
  const active = {...running,...resumed,steps:2,...await step(4,paused.checkpoint,2)};
  await reply('get',{id},active);
  await click('cancel');
  await reply('get',{id},active);
  await reply('cancel',{id},{requested:true});
  await status('Request accepted');
  await click('get');
  await reply('get',{id},{...active,status:'cancelled'});
  await status('Details checked');
  assert.equal(await $('state').textContent(),'Cancelled');
  assert(await $('resume').isEnabled());
}
async function reopen({$,click,list,choose,reply,status,theme}) {
  for (const state of ['paused','interrupted','timeout','failed','cancelled']) {
    const row = {...base,status:state,attempt:2};
    await list([row]);
    await choose();
    await reply('get',{id},{...initial,...row,result:state === 'failed' ? {error:'sensitive-error'} : null});
    await status('Details checked');
    assert(await $('resume').isEnabled());
    assert.doesNotMatch(await $('fields').textContent(),/sensitive/);
  }
  await click('resume');
  await reply('get',{id},{...initial,attempt:3,status:'paused'});
  await status('Job changed');
  assert.match(await $('fields').textContent(),/Attempt3/);
  await click('resume');
  await reply('get',{id},{...initial,attempt:3,status:'paused'});
  await reply('resume',{id,attempt:3,task},{...base,attempt:4});
  await status('Accepted');
  const completed = {...base,status:'completed',attempt:4,steps:3};
  await list([completed]);
  await choose();
  await reply('get',{id},{...completed,task,checkpoint:{index:3,sum:6},result:10});
  await status('Details checked');
  await theme('zh-CN');
  await status('已核对详情');
  assert.match(await $('fields').textContent(),/结果10/);
  assert(await $('resume').isHidden());
  assert(await $('cancel').isHidden());
  await click('language');
  await list([{...base,status:'paused',archived:true}]);
  await choose();
  await reply('get',{id},{...initial,status:'paused',archived:true});
  await status('Details checked');
  assert(await $('resume').isHidden());
  await click('get');
  await reply('get',{id},initial); // a retired record cannot become active
  await status('Read failed');
}
async function invalid({frame,$,click,list,choose,reply,status}) {
  for (const rows of [[base,base], [{...base,status:'unknown'}], [{...base,steps:120}],
    [{...base,id:'not-an-id'}], [{...base,attempt:0}], Array(129).fill(base), null]) {
    await list(rows);
    await status('Read failed');
    assert(await $('create').isDisabled());
  }
  for (const data of [{task:{kind:'suite',suite:'npm'}},{id:requestId},{requestId:id},{task:{...task,extra:true}},
    {checkpoint:{index:1,sum:8},steps:1},{status:'completed',result:10},{task:{kind:'worker',input:121}}]) {
    await list([base]);
    await choose();
    await reply('get',{id},{...initial,...data});
    await status('Read failed');
    assert(await $('detail').isHidden());
    assert(await $('create').isDisabled());
  }
  await list([{...base,status:'paused'}]);
  await choose();
  await reply('get',{id},initial); // same-attempt rollback
  await status('Read failed');
  await list([base]);
  await choose();
  await reply('get',{id},initial);
  await click('pause');
  await reply('get',{id},null,'revoked-sensitive');
  await status('Read failed');
  assert(await $('detail').isHidden());
  await click('list');
  await reply('list',{},null,'denied-sensitive');
  await status('Read failed');
  assert.doesNotMatch(await frame.locator('body').textContent(),/sensitive/);
  assert(await $('create').isDisabled());
}
async function uncertain({page,$,click,status,next,answer,list,choose,reply,hide}) {
  await page.clock.install();
  await list([]);
  await $('terms').fill('4');
  await click('create');
  const original = await next('create');
  const key = original.arguments.requestId;
  const row = {...base,requestId:key};
  await page.clock.fastForward(240001); // SDK default request timeout
  await status('Outcome unknown');
  assert((await $('receipt').textContent()).includes(key));
  assert(await $('create').isDisabled());
  await list([]);
  await status('No conclusive receipt');
  assert(await $('create').isDisabled());
  await click('list');
  const refresh = await next('list',{});
  await answer(original,row);
  await answer(refresh,{jobs:[row]});
  await status('Select the matching request');
  await choose();
  await reply('get',{id},{...initial,...row,status:'paused'});
  await status('Details checked');
  await click('resume');
  await reply('get',{id},{...initial,...row,status:'paused'});
  await reply('resume',{id,attempt:1,task},{...row,attempt:3});
  await status('Outcome unknown');
  assert(await $('create').isDisabled());
  await list([{...row,status:'paused'}]);
  await choose();
  await reply('get',{id},{...initial,...row,status:'paused'});
  await status('No conclusive receipt');
  assert(await $('resume').isDisabled());
  await click('ack');
  await click('get');
  const pending = await next('get',{id});
  await hide();
  await answer(pending,{...initial,...row});
  await status('Panel expired');
  assert(await $('list').isDisabled());
  assert.equal(await $('receipt').textContent(),'');
  assert.equal(await $('fields').textContent(),'');
}
async function stopRace({$,click,list,choose,reply,status,hide,next,answer}) {
  await list([base]);
  await choose();
  await reply('get',{id},initial);
  await click('cancel');
  await reply('get',{id},initial);
  await reply('cancel',{id},{requested:false});
  await status('Request not applied');
  assert.equal(await $('state').textContent(),'Running');
  await click('pause');
  await reply('get',{id},{...initial,attempt:2});
  await status('Job changed');
  await click('pause');
  const check = await next('get',{id});
  await hide();
  await answer(check,{...initial,attempt:2});
  await status('Panel expired');
  assert(await $('pause').isDisabled());
}
async function denied({$,click,next,answer,list,status}) {
  await list([]);
  await $('create').evaluate(button => button.click()); // synthetic event must not write
  await click('create');
  const call = await next('create');
  await answer(call,base); // unrelated creation request
  await status('Outcome unknown');
  await list([]);
  await click('ack');
  await click('create');
  const other = await next('create');
  assert.notEqual(call.arguments.requestId,other.arguments.requestId);
  await answer(other,null,'grant denied');
  await status('Outcome unknown');
  assert(await $('create').isDisabled());
}
(async () => {
  await checkWorker();
  const browser = await chromium.launch();
  try {
    for (const test of [lifecycle,reopen,invalid,uncertain,stopRace,denied]) await mount(browser,test);
    await mount(browser,async ({$,status}) => {
      await status('Waiting for the desktop bridge');
      assert(await $('list').isDisabled());
    },true);
    console.log(`Job Center · ${Buffer.byteLength(html)} bytes · offline Chromium ${browser.version()} · worker, receipts, recovery, grants and expiry passed`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
