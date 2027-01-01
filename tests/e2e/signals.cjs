// Manual projections and the lifecycle bridge run in the production sandbox.
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {execFileSync}=require('node:child_process');
const path=require('node:path');
const root=path.resolve(__dirname,'../..');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const archive=execFileSync('python3',[path.join(root,'examples/work-plugin-signals/pack.py')]);
const read=name=>execFileSync('tar',['-xOf','-',name],{input:archive,encoding:'utf8'});
const html=read('panels/signals.html');assert(Buffer.byteLength(html)<=65536);
assert.deepEqual(JSON.parse(read('panels/component.json')).actions,{observe:{capability:'desktop.observeLifecycle',localOnly:true}});
async function run(browser,scenario){
  const page=await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:720}}),errors=[];
  page.setDefaultTimeout(3500);
  page.on('request',r=>errors.push(r.resourceType()));page.on('pageerror',err=>errors.push(err.message));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
  await page.evaluate(()=>{window.calls=[];window.webkit={messageHandlers:{workInspectorPanel:{postMessage:s=>calls.push(s==='ready'?s:JSON.parse(s))}}};});
  await page.addScriptTag({content:bridge});await page.evaluate(s=>workInspectorPanelMount(s),html);
  const f=page.frameLocator('iframe'),$=id=>f.locator('#'+id),click=id=>$(id).click();
  const wait=text=>$('status').filter({hasText:text}).waitFor();
  const calls=()=>page.evaluate(()=>calls);
  const check=async(id,subscribe)=>{
    await page.waitForFunction(i=>calls.length>i,id);
    assert.deepEqual((await calls())[id],{id:String(id),action:'observe',arguments:{subscribe}});
  };
  const reply=(id,subscribed)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:String(id),value:{subscribed}});
  const event=(seq,kind)=>page.evaluate(event=>workInspectorPanelEvent(JSON.stringify({type:'hostState',field:'lifecycle',value:{events:[event],dropped:0}})),{seq,kind});
  const list=$('history').locator('li');
  try {
    await wait('Ready');await page.waitForFunction(()=>calls.includes('ready'));
    if(scenario==='normal'){
      for(const [source,value] of Object.entries({GitHub:'draft',GitLab:'open',Gitea:'merged','GitHub Actions':'failed',Jenkins:'passed',
        tests:'test.finished',budget:'budget.exceeded',service:'service.failed',network:'network.restored',change:'board',release:'1.2.3'})){
        await $('source').selectOption(source);await click('example');await click('start');await wait('Recorded');
        assert((await list.first().textContent()).includes(value));
      }
      assert.equal(await list.count(),11);assert.equal(await $('history').locator('[data-review=true]').count(),4);
      for(const [source,value] of Object.entries({Docker:'2/3',Kubernetes:'2/3',HTTP:'503 · 104 ms',Quality:'78.00% / 80%',Errors:'Δ 4',Langfuse:'p95 990 ms',Gateway:'520/512'})){
        await $('source').selectOption(source);await click('example');await click('start');await wait('Recorded');
        assert((await list.first().textContent()).includes(value));assert.equal(await list.first().getAttribute('data-review'),'true');
      }
      await $('source').selectOption('HTTP');await $('input').fill('{"status":204,"elapsedMs":2}');await click('start');
      await wait('Recorded');assert.equal(await list.first().getAttribute('data-review'),'false');
      for(const [source,raw] of [['budget','{"spent":2,"budget":2}'],['GitHub','{"state":"open","merged":false,"draft":false,"extra":1}'],
        ['service','{"name":"<script>test"}'],['Jenkins','{"result":"constructor"}'],['network','{}'],['change','null'],
        ['Docker','{"running":0,"exited":0}'],['Kubernetes','{"readyReplicas":3,"replicas":2}'],
        ['HTTP','{"status":600,"elapsedMs":0}'],['Quality','{"covered":1,"total":0,"minimumPercent":90}'],
        ['Langfuse','{"durationsMs":[],"errors":0}'],['Langfuse','{"durationsMs":[2],"errors":0,"prompt":"private"}'],
        ['Gateway','{"inputTokens":9007199254740991,"outputTokens":1,"limit":2}']]){
        await $('source').selectOption(source);await $('input').fill(raw);await click('start');await wait('Invalid');
      }
      assert.equal(await list.count(),19);assert.deepEqual(await calls(),['ready']);
      await click('language');assert.match(await $('history').textContent(),/手动样本/);await click('language');
      assert(await f.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      await click('clear');assert.equal(await list.count(),0);
    }
    await $('source').selectOption('inactive');await $('start').evaluate(b=>b.click());assert.deepEqual(await calls(),['ready']);
    await click('start');await check(1,true);await event(1,'session.opened');await event(2,'workspace.idle');
    assert.equal(await list.count(),0);
    if(scenario==='denied'){
      await page.evaluate(()=>workInspectorPanelReply(JSON.stringify({id:'1',error:'denied'})));
      await wait('Interrupted');assert.equal(await list.count(),0);assert(await $('start').isDisabled());
    }else{
      if(scenario==='late')await click('stop');
      await reply(1,true);
      if(scenario!=='late'){
        await wait('Listening');await list.first().filter({hasText:'workspace.idle'}).waitFor();
        if(scenario==='gap')await event(4,'workspace.idle');else await click('stop');
      }
      await check(2,false);await reply(2,false);await wait(scenario==='gap'?'Interrupted':'Stopped');
      await event(3,'workspace.idle');assert(await $('start').isDisabled());
      assert.equal(await list.count(),scenario==='late'?0:1);assert.equal((await calls()).length,3);
    }
    assert.deepEqual(errors,[]);
  }catch(e){console.error(errors);throw e;}finally{await page.close();}
}
(async()=>{const browser=await chromium.launch({headless:true});try{
  for(const scenario of ['normal','late','denied','gap'])await run(browser,scenario);
  console.log('Signals · offline projections, trusted click, ordered lifecycle, denial and late receipts passed');
}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
