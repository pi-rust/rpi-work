// Real protocol 1 bridge, fixed numeric program and simulated host confirmations.
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {execFileSync}=require('node:child_process');
const path=require('node:path');
const root=path.resolve(__dirname,'../..');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const input=execFileSync('python3',[path.join(root,'examples/work-plugin-checkpoints/pack.py')]);
const read=name=>execFileSync('tar',['-xOf','-',name],{input,encoding:'utf8'});
const html=read('panels/flow.html');assert(Buffer.byteLength(html)<=65536);
const actions=['list','create','advance','confirm','cancel','remove'];
assert.deepEqual(JSON.parse(read('panels/component.json')).actions,Object.fromEntries(actions.map(n=>[n,{capability:`desktop.workflow.${n}`,localOnly:true}])));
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
    if(args)assert.deepEqual(sent.arguments,args);assert(await $('list').isDisabled());return sent.arguments;
  };
  const reply=(value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:String(n),value,error});
  await page.waitForFunction(()=>calls.includes('ready'));await wait('Read this project');
  await $('list').evaluate(b=>b.click());assert.deepEqual(await calls(),['ready']);
  return {page,f,$,click,wait,calls,request,reply};
}
async function run(browser){
  const errors=[],first=await mount(browser,errors);
  await first.request('list','list',{});await first.reply({runs:[]});await first.wait('No runs');
  for(const raw of ['[]','[{"op":"review","source":0}]','[{"op":"exec"}]','[{"op":"value","value":2147483648}]']){
    await first.$('plan').fill(raw);await first.click('create');await first.wait('Check the recipe');
  }
  assert.equal((await first.calls()).length,2);await first.click('sample');
  const plan=await first.request('create','create');assert.match(plan.run,/^[0-9a-f]{32}$/);assert.equal(plan.steps.length,5);
  const instance='b'.repeat(32),expected=revision=>({instance,run:plan.run,revision});
  const row=(status,results)=>({plan,instance,revision:results.length+1+Number(status==='cancelled'),status,results});
  await first.reply(row('paused',[]));await first.wait('Paused');
  await first.request('single','advance',{...expected(1),single:true});await first.reply(row('paused',[12]));await first.wait('Paused');
  await first.request('advance','advance',{...expected(2),single:false});
  const pending=row('review',[12,5,60]);await first.reply(pending);await first.wait('Review required');
  assert(await first.$('advance').isHidden());await first.page.close();
  const second=await mount(browser,errors);
  const {page,f,$,click,wait,calls,request,reply}=second;
  await request('list','list',{});await reply({runs:[pending]});await wait('Review required');
  assert.match(await $('confirm').textContent(),/60/);await request('confirm','confirm',{expected:expected(4),value:60});
  await reply(null,'denied');await wait('Unconfirmed');assert(await $('confirm').isHidden());assert.equal((await calls()).length,3);
  await request('list','list',{});await reply({runs:[pending]});await wait('Review required');
  await request('confirm','confirm',{expected:expected(4),value:60});await reply(row('paused',[12,5,60,60]));await wait('Paused');
  await request('advance','advance',{...expected(5),single:false});await reply(row('completed',[12,5,60,60,65]));await wait('Complete');
  await click('language');assert.match(await $('steps').textContent(),/65/);assert.equal(await $('remove').textContent(),'删除记录');
  assert(await f.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));await click('language');
  await request('remove','remove',expected(6));await reply({removed:true});await wait('No runs');
  await request('list','list',{});await reply({runs:[pending]});await wait('Review required');
  await request('cancel','cancel',expected(4));await reply(row('cancelled',[12,5,60]));await wait('Cancelled');
  assert(await $('advance').isHidden());
  await request('list','list',{});await reply({runs:[row('review',[12,5,61])]});await wait('Unconfirmed');assert(await $('details').isHidden());
  await page.close();assert.deepEqual(errors,[]);
}
(async()=>{const browser=await chromium.launch({headless:true});try{await run(browser);console.log('Checkpoints · load, validation, single step, remount, decision, cancellation and stale results passed');}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
