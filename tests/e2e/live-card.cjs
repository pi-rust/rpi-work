// Real protocol 1 bridge, card gestures with a simulated native host.
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {execFileSync}=require('node:child_process');
const path=require('node:path');
const root=path.resolve(__dirname,'../..');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const input=execFileSync('python3',[path.join(root,'examples/work-plugin-live-card/pack.py')]);
const read=name=>execFileSync('tar',['-xOf','-',name],{input,encoding:'utf8'});
const html=read('panels/review.html');assert(Buffer.byteLength(html)<=65536);
async function mount(browser,errors){
  const page=await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:780}});
  page.setDefaultTimeout(4000);page.on('request',r=>errors.push(r.resourceType()));page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
  await page.evaluate(()=>{window.calls=[];window.webkit={messageHandlers:{workInspectorPanel:{postMessage:s=>calls.push(s==='ready'?s:JSON.parse(s))}}};});
  await page.addScriptTag({content:bridge});await page.evaluate(s=>workInspectorPanelMount(s),html);
  const f=page.frameLocator('iframe'),$=id=>f.locator('#'+id),click=id=>$(id).click();
  const wait=text=>$('status').filter({hasText:text}).waitFor();
  const calls=()=>page.evaluate(()=>calls);
  let n=0;
  const request=async(button,action,args)=>{
    await click(button);await page.waitForFunction(i=>calls.length>i,++n);
    const sent=(await calls())[n];assert.equal(sent.action,action);assert.equal(sent.id,String(n));
    if(args)assert.deepEqual(sent.arguments,args);assert(await $('editor').evaluate(e=>e.disabled));assert(await $('add').isDisabled());assert(await f.locator('input').first().isDisabled());return sent.arguments;
  };
  const reply=(value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:String(n),value,error});
  await page.waitForFunction(()=>calls.includes('ready'));await wait('Choose Attach');
  await $('claim').evaluate(b=>b.click());assert.deepEqual(await calls(),['ready']);
  return {page,f,$,click,wait,calls,request,reply};
}
async function run(browser){
  const errors=[];
  for(const role of ['user','assistant','missing']){
    const {page,f,$,click,wait,calls,request,reply}=await mount(browser,errors);
    const reference='aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee';
    await request('claim','claim',{});
    await reply(role==='missing'?null:{action:'pick',slot:'conversation.message.header',context:{kind:'message',role,row:role+'/x'},cardReference:reference});
    if(role==='missing'){await wait('Unavailable');assert(await $('editor').evaluate(e=>e.disabled));assert(await $('add').isDisabled());assert(await f.locator('input').first().isDisabled());await page.close();continue;}
    await wait('Enter public');await click('preview');await wait('printable');assert(await $('publish').isDisabled());
    const tasks=f.locator('input');await tasks.first().fill('<test>');await click('add');await tasks.last().fill('Review');
    await f.locator('select').first().selectOption('1');assert.equal(await $('meter').getAttribute('value'),'1');
    await click('preview');await tasks.last().fill('Verify');assert(await $('publish').isDisabled());await click('preview');
    const component={kind:'table',columns:['Task','State'],rows:[['<test>','Done'],['Verify','Open']]};
    assert.deepEqual(JSON.parse(await $('json').inputValue()),component);
    const id=role==='user'?'input':'output';
    await request('publish','publish',{id,reference,component,expectedRevision:0});await reply({revision:1});await wait('revision 1');
    await tasks.last().fill('change');await click('undo');assert.equal(await tasks.last().inputValue(),'Verify');
    await click('preview');await request('publish','publish',{id,reference,component,expectedRevision:1});
    if(role==='user')await reply(null,'denied');else await reply({revision:1});
    await wait('Unavailable');assert(await $('editor').evaluate(e=>e.disabled));assert(await $('add').isDisabled());assert(await f.locator('input').first().isDisabled());assert.equal(await tasks.first().inputValue(),'');
    assert(await f.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    assert.equal((await calls()).length,4);await page.close();
  }
  assert.deepEqual(errors,[]);
}
(async()=>{const browser=await chromium.launch({headless:true});try{await run(browser);console.log('Live card · claims, edit, preview, revisions, denied and stale results passed');}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
