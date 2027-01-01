// Real sandbox, explicit clicks and a deterministic native handler replacement.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const read=file=>fs.readFileSync(path.resolve(__dirname,'../..',file),'utf8');
const html=read('examples/work-plugin-agent-team/panels/team.html');
const bridge=read('apps/work-desktop/src/plugins/panel_bridge.js');
const revision='a'.repeat(64);
const base={provider:'demo',id:'main',maxTokens:2048,contextWindow:8192,reasoning:true,text:true};
const catalog={models:[base,{...base,id:'other',reasoning:null},{...base,id:'small',maxTokens:256},{...base,id:'image',text:false}],truncated:false,revision};
async function run(browser){
  const page=await browser.newPage({offline:true,viewport:{width:320,height:710}});
  page.setDefaultTimeout(4000);
  const errors=[];
  page.on('request',req=>errors.push(req.resourceType()));
  page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<style>body{margin:0}iframe{border:none;width:100%;height:100vh}</style>');
  await page.evaluate(()=>{
    window.calls=[];
    window.webkit={messageHandlers:{workInspectorPanel:{postMessage(message){if(message!=='ready')calls.push(JSON.parse(message));}}}};
  });
  await page.addScriptTag({content:bridge});
  const mount=async()=>{
    await page.evaluate(source=>workInspectorPanelMount(source),html);
    await frame.locator('#load:enabled').waitFor();
  };
  const frame=page.frameLocator('iframe');
  const $=id=>frame.locator('#'+id);
  let seen=0;
  async function next(action){
    await page.waitForFunction(n=>calls.length>n,seen);
    const message=await page.evaluate(n=>calls[n],seen++);
    assert.equal(message.action,action);return message;
  }
  const reply=(request,value)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),value===undefined?{id:request.id,error:'not approved'}:{id:request.id,value});
  const quiet=async()=>assert.equal(await page.evaluate(()=>calls.length),seen);
  const done=(delta,offset=0)=>({delta,offset:offset+Buffer.byteLength(delta),done:true,error:null,usage:{inputTokens:12,outputTokens:2,costMicros:16}});
  await mount();await quiet();
  await $('load').click();await reply(await next('catalog'));
  await $('notice').filter({hasText:'unavailable'}).waitFor();
  await $('load').click();await reply(await next('catalog'),{...catalog,revision:'stale'});
  await frame.locator('#load:enabled').waitFor();assert.equal(await $('authorModel').locator('option').count(),1);
  async function launch(){
    await $('load').click();await reply(await next('catalog'),catalog);
    await frame.locator('#load:enabled').waitFor();
    assert.equal(await $('authorModel').locator('option').count(),3);
    await $('authorReason').check();assert.equal(await $('authorModel').locator('option').count(),2);
    await $('authorModel').selectOption('0');await $('criticModel').selectOption('1');
    await $('authorPrompt').fill('compose');await $('criticPrompt').fill('critique');
    assert.ok(await $('run').isDisabled());await $('cost').fill('10000');
    await $('authorPrompt').fill('🌱'.repeat(2000));assert.ok(await $('run').isDisabled());
    await $('authorPrompt').fill('compose');await quiet();await $('run').click();
    const a=await next('start'),b=await next('start');
    for(const [job,id,prompt] of [[a,'main','compose'],[b,'other','critique']]){
      assert.deepEqual(job.arguments,{revision,model:{id,provider:'demo'},prompt,maxOutputTokens:1024,maxTotalTokens:8192,maxCostMicros:10000});
    }
    assert.ok(await $('run').isDisabled());return [a,b];
  }
  const [author,critic]=await launch();
  await reply(critic,{stream:'b'});const b=await next('read');await reply(author,{stream:'a'});const a=await next('read');
  assert.deepEqual(a.arguments,{stream:'a',offset:0});assert.deepEqual(b.arguments,{stream:'b',offset:0});
  await reply(a,{...done('树'),done:false});const a2=await next('read');assert.deepEqual(a2.arguments,{stream:'a',offset:3});
  await reply(b,done('unused'));await reply(a2,done('<img src=x>',3));
  await frame.locator('#authorInclude:enabled').waitFor();await quiet();assert.equal(await frame.locator('img').count(),0);
  await $('authorInclude').check();await $('prepare').click();
  const draft=await $('reviewPrompt').inputValue();assert.ok(draft.endsWith('树<img src=x>')&&!draft.includes('unused'));
  await $('reviewModel').selectOption('1');await $('reviewPrompt').fill('review only');await quiet();await $('send').click();
  const review=await next('start');assert.equal(review.arguments.prompt,'review only');
  await reply(review,{stream:'r'});const late=await next('read');await $('reviewStop').click();
  const stop=await next('cancel');assert.deepEqual(stop.arguments,{stream:'r'});await reply(stop,{cancelled:true});
  await $('reviewStatus').filter({hasText:'Cancellation confirmed'}).waitFor();await reply(late,done('stale'));
  await $('reset').click();assert.equal(await $('reviewResult').textContent(),'');
  const [first,second]=await launch();await reply(first);await reply(second,{stream:'next'});
  await reply(await next('read'),{...done('bad'),offset:0});
  await frame.locator('#reset:enabled').waitFor();assert.ok(await $('prepare').isDisabled());assert.ok(await $('run').isDisabled());
  assert.equal(await $('criticResult').textContent(),'');await quiet();
  await $('reset').click();await $('load').click();const previous=await next('catalog');
  // Native panels get a new bridge world per mount. Retain only the old reply hook.
  await page.evaluate(()=>{window.previousReply=workInspectorPanelReply;document.querySelector('iframe').remove();});
  await page.addScriptTag({content:bridge});await mount();
  await page.evaluate(data=>previousReply(JSON.stringify(data)),{id:previous.id,value:catalog});
  await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark',values:{}})));
  await $('load').filter({hasText:'读取已配置模型'}).waitFor();
  assert.equal(await $('authorModel').locator('option').count(),1);
  assert.equal(await frame.locator('body').evaluate(body=>body.scrollWidth<=body.clientWidth),true);
  await quiet();assert.deepEqual(errors,[]);
}
(async()=>{const browser=await chromium.launch();try{await run(browser);console.log('Agent Team passed in offline Chromium '+browser.version());}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
