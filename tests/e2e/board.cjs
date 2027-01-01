// Packed board, production sandbox bridge and offline host replies.
const assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const {readFileSync}=require('node:fs');
const path=require('node:path');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root=path.resolve(__dirname,'../..');
const pack=()=>execFileSync('python3',[path.join(root,'examples/work-plugin-board/pack.py')]);
const input=pack();assert.deepEqual(input,pack());
const read=name=>execFileSync('tar',['-xOf','-',name],{input,encoding:'utf8'});
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const html=read('panels/board.html');assert(Buffer.byteLength(html)<=65536);
assert.deepEqual(JSON.parse(read('panels/component.json')).actions,{
  load:{capability:'desktop.data.get',localOnly:true},save:{capability:'desktop.data.commit',localOnly:true}});
async function run(browser){
  const page=await browser.newPage({offline:true,viewport:{width:320,height:740}}),errors=[];
  page.setDefaultTimeout(4000);
  page.on('request',r=>errors.push(r.resourceType()));page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:0}</style>');
  await page.evaluate(()=>{
    window.calls=[];
    window.webkit={messageHandlers:{workInspectorPanel:{postMessage:v=>calls.push(v==='ready'?v:JSON.parse(v))}}};
  });
  await page.addScriptTag({content:bridge});await page.evaluate(s=>workInspectorPanelMount(s),html);
  const frame=page.frameLocator('iframe'),$=id=>frame.locator('#'+id),click=id=>$(id).click();
  const wait=(id,text)=>$(id).filter({hasText:text}).waitFor();
  const calls=()=>page.evaluate(()=>calls);
  const next=async n=>{await page.waitForFunction(i=>calls.length>i,n);return (await calls())[n];};
  const reply=(id,value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:String(id),value,error});
  const fit=async()=>assert(await frame.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  try {
    await wait('status','Load');assert.deepEqual(await calls(),['ready']);
    await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
    await wait('title','项目看板');await click('board');await fit();await click('load');
    assert.deepEqual(await next(1),{id:'1',action:'load',arguments:{key:'board'}});
    const row={id:'r1',title:'<img src=x> 示例',stage:'todo'};
    await reply(1,{version:4,found:true,value:[row]});await wait('visit-r1','示例');assert.equal(await frame.locator('img').count(),0);
    await $('filter').fill('示例');await click('layout');await click('open-r1');await wait('tab1','示例');
    await click('tab0');assert.equal(await $('filter').inputValue(),'示例');await wait('layout','分栏');
    await click('tab1');await $('name').fill('审阅');await $('stage').selectOption('doing');await click('language');await click('language');
    assert.equal(await $('name').inputValue(),'审阅');await click('preview');
    await wait('review','审阅');assert(await $('load').isDisabled());assert.equal((await calls()).length,2);await fit();
    await click('cancel');assert.equal(await $('name').inputValue(),'审阅');await click('preview');await click('save');
    const edited={id:'r1',title:'审阅',stage:'doing'};
    assert.deepEqual(await next(2),{id:'2',action:'save',arguments:{expectedVersion:4,changes:[{key:'board',value:[edited]}]}});
    assert(await $('save').count()===0);assert(await $('close').isDisabled());await reply(2,{version:5});await wait('meter','版本 5');
    await click('close');assert.equal(await $('visit-r1').count(),0);await $('filter').fill('');await wait('visit-r1','审阅');
    await frame.locator('[data-stage="doing"] #visit-r1').waitFor();await click('visit-r1');await click('back');await click('forward');
    await click('board');await $('name').fill('新任务');await click('preview');await click('save');
    const add=await next(3);assert.equal(add.arguments.expectedVersion,5);assert.equal(add.arguments.changes[0].value[1].title,'新任务');
    await reply(3,null,'plugin_data_conflict');await wait('status','未确认');assert.equal(await $('name').count(),0);
    await click('load');assert.equal((await next(4)).action,'load');await reply(4,{found:true,value:[{...row,stage:'bad'}],version:7});
    await wait('status','未确认');await click('load');await next(5);await reply(5,null,'revoked');await wait('status','未确认');
    assert.equal((await calls()).length,6);await click('focus');assert(await $('tabs').isHidden());await click('focus');await fit();
    assert.deepEqual(errors,[]);console.log('Project board · offline navigation, sandbox, reactive views, CAS, stale and denied access passed');
  } catch(e){console.error(errors);throw e;}finally{await page.close();}
}
(async()=>{const browser=await chromium.launch({headless:true});try{await run(browser);}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
