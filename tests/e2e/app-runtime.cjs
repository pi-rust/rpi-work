// Exercise the actual archive and protocol 1 bridge. No host, network or real user data.
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {readFileSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const pack = () => execFileSync('python3',[path.join(root,'examples/work-plugin-app-runtime/pack.py')]);
const input = pack();assert.deepEqual(input,pack());
const read = name => execFileSync('tar',['-xOf','-',name],{input,encoding:'utf8'});
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const manifest = JSON.parse(read('plugin.json')), component = JSON.parse(read('panels/component.json'));
assert.equal(manifest.id,component.id);assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.equal(component.panels.length,1);assert.equal(component.panels[0].protocol,1);
assert.deepEqual(component.actions,{
  restore:{capability:'desktop.data.get',localOnly:true},save:{capability:'desktop.data.commit',localOnly:true}
});
const html = read('panels/'+component.panels[0].entry);assert(Buffer.byteLength(html)<=65536);

async function mount(browser,width) {
  const page = await browser.newPage({offline:true,viewport:{width,height:740}}), errors = [];
  page.setDefaultTimeout(4000);
  page.on('request',request=>errors.push(request.resourceType()));page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:0}</style>');
  await page.evaluate(()=>{
    window.calls=[];
    window.webkit={messageHandlers:{workInspectorPanel:{postMessage:v=>calls.push(v==='ready'?v:JSON.parse(v))}}};
  });
  await page.addScriptTag({content:bridge});await page.evaluate(source=>workInspectorPanelMount(source),html);
  const frame = page.frameLocator('iframe'), $ = id=>frame.locator('#'+id), click = id=>$(id).click();
  const wait = (id,text)=>$(id).filter({hasText:text}).waitFor();
  const calls = ()=>page.evaluate(()=>calls);
  const next = async n=>{await page.waitForFunction(i=>calls.length>i,n);return (await calls())[n];};
  const reply = (id,value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:String(id),value,error});
  const fit = async()=>assert(await frame.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const close = async()=>{await page.close();assert.deepEqual(errors,[]);};
  try {
    await wait('title','Cloud atlas');assert.deepEqual(await calls(),['ready']);
    await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
    await wait('title','云图鉴');await fit();
  } catch(error) {console.error(errors);throw error;}
  return {page,$,click,wait,calls,next,reply,fit,close};
}
async function first(browser) {
  const {page,$,click,wait,calls,next,reply,fit,close} = await mount(browser,320);
  assert(await $('save').isDisabled());
  await $('restore').evaluate(el=>el.click());await click('topic1');await click('study0');await click('pin');
  await click('split');await click('study1');await wait('tab0-1','✓');await wait('study1','标记');
  await click('orientation');await click('deskB');assert.equal(await $('pane1').count(),0);await wait('tab0-0','首页');
  await click('deskA');await wait('pane1','积云');await wait('pinned0','积云');await fit();
  await $('link').fill('/cloud?kind=cirrus&kind=stratus');await click('go');await wait('status','检查深链');
  await $('link').fill('/cloud?kind=cirrus');await click('go');await wait('pane1','卷云');await wait('recent0','卷云');
  await click('focus');assert(await $('topics').isHidden());await page.keyboard.press('Escape');await $('topics').waitFor();
  await page.keyboard.press('Alt+f');assert(await $('topics').isHidden());await click('focus');
  await click('lang');await wait('title','Cloud atlas');await click('lang');
  assert.deepEqual(await calls(),['ready']);await click('restore');
  assert.deepEqual(await next(1),{id:'1',action:'restore',arguments:{key:'app.A'}});
  assert(await $('restore').isDisabled());await reply(1,{found:false,value:null,version:2});await wait('storage','版本 2');await wait('status','保留当前布局');
  await click('save');await wait('review','卷云');assert(await $('close').isDisabled());await click('cancel');
  await click('save');await $('confirm').evaluate(el=>el.click());assert.equal((await calls()).length,2);await click('confirm');
  const change = await next(2), value = change.arguments.changes[0].value;
  assert.deepEqual(change,{id:'2',action:'save',arguments:{expectedVersion:2,changes:[{key:'app.A',value}]}});
  assert.equal(value.instance,'A');assert.equal(value.layout,'rows');assert.equal(value.active,1);
  assert.deepEqual(value.groups,[
    {active:1,tabs:[{link:'/home',state:{}},{link:'/cloud?kind=cumulus',state:{studied:'yes'}}]},
    {active:1,tabs:[{link:'/cloud?kind=cumulus',state:{}},{link:'/cloud?kind=cirrus',state:{}}]}
  ]);
  assert.deepEqual(value.pinned,['/cloud?kind=cumulus']);assert.equal(value.recent[0],'/cloud?kind=cirrus');
  assert(await $('save').isDisabled());await reply(2,{version:3});await wait('storage','版本 3');await wait('status','已保存');
  assert.equal((await calls()).length,3);
  await click('backupSave');await wait('review','本地备份');await click('confirm');
  assert.deepEqual(await next(3),{id:'3',action:'save',arguments:{expectedVersion:3,changes:[{key:'app-backup.A',value}]}});
  await reply(3,{version:4});await wait('storage','版本 4');await click('close');await click('backupRead');
  assert.deepEqual(await next(4),{id:'4',action:'restore',arguments:{key:'app-backup.A'}});
  await reply(4,{found:true,value,version:4});await wait('pane1','卷云');assert.equal((await calls()).length,5);
  await close();return value;
}
async function cold(browser,value) {
  const {page,$,click,wait,calls,next,reply,fit,close} = await mount(browser,960);
  await click('restore');await next(1);await reply(1,{found:true,value,version:4});
  await wait('pane1','卷云');await wait('tab0-1','✓');await wait('pinned0','积云');await wait('orientation','左右排列');
  await click('orientation');assert((await $('pane1').boundingBox()).x>(await $('pane0').boundingBox()).x);await fit();
  await click('tab0-0');await click('visit0-stratus');await wait('pane0','层云');await click('split');
  assert.equal(await $('pane1').count(),0);await click('close');await click('pinned0');await click('recent1');
  await click('save');await click('confirm');assert.equal((await next(2)).arguments.expectedVersion,4);
  await reply(2,null,'plugin_data_conflict');await wait('status','未确认');assert(await $('save').isDisabled());
  assert.equal(await $('tab0-1').count(),0);assert.equal(await $('pinned0').count(),0);
  await click('restore');await next(3);await click('deskB');await click('topic3');
  await reply(3,{version:4,found:true,value});await click('restore');
  assert.deepEqual(await next(4),{id:'4',action:'restore',arguments:{key:'app.B'}});
  await reply(4,{version:4,found:true,value});await wait('status','未确认');assert.equal(await $('pinned0').count(),0);
  await click('deskA');await wait('storage','图桌 A · 版本 —');assert.equal(await $('pane1').count(),0);
  await click('restore');await next(5);await reply(5,{version:4,found:true,value:{...value,pinned:['<img src=x>']}});
  await wait('status','未确认');assert.equal(await page.frameLocator('iframe').locator('img').count(),0);
  await click('restore');await next(6);await reply(6,null,'revoked');await wait('status','未确认');
  assert(await $('save').isDisabled());assert.equal((await calls()).length,7);await close();
}
async function exchange(browser) {
  const sender=await mount(browser,320);
  for(const id of ['topic2','study0','split','manual','share'])await sender.click(id);
  const code=await sender.$('code').inputValue();assert.equal(JSON.parse(code).groups.length,2);
  assert.deepEqual(await sender.calls(),['ready']);await sender.close();
  const {$,click,wait,fit,calls,close}=await mount(browser,320);
  await click('deskB');await click('manual');await $('code').fill(code.replace('cloud-atlas-v1','wrong'));
  await click('inspect');await wait('status','请检查');assert(await $('review').isHidden());
  await $('code').fill(code);await click('inspect');await wait('review','卷云');assert.equal(await $('pane1').count(),0);
  await click('cancel');assert.equal(await $('pane1').count(),0);
  await click('inspect');await $('apply').evaluate(b=>b.click());assert.equal(await $('pane1').count(),0);
  await click('apply');await wait('status','未写入');await wait('pane1','卷云');await wait('storage','图桌 B');
  assert(await $('save').isDisabled());assert.deepEqual(await calls(),['ready']);await fit();await close();
}
(async()=>{
  const browser = await chromium.launch({headless:true});
  try {await exchange(browser);await cold(browser,await first(browser));console.log('Cloud atlas · offline production bridge, gestures, split restore, isolation and rejection passed');}
  finally {await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
