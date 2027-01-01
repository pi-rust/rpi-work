// A synthetic two-chunk image with no user attachments, network or clipboard.
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {execFileSync}=require('node:child_process');
const path=require('node:path');
const root=path.resolve(__dirname,'../..');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const input=execFileSync('python3',[path.join(root,'examples/work-plugin-image-notes/pack.py')]);
const read=name=>execFileSync('tar',['-xOf','-',name],{input,encoding:'utf8'});
const html=read('panels/notes.html');assert(Buffer.byteLength(html)<=65536);
assert.deepEqual(JSON.parse(read('panels/component.json')).actions,{
  claim:{capability:'desktop.takeUiAction',localOnly:true},pixels:{capability:'desktop.readUiAttachment',localOnly:true}});
async function run(browser,scenario){
  const page=await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:720}}),errors=[];
  page.setDefaultTimeout(4000);
  page.on('request',r=>errors.push(r.resourceType()));page.on('pageerror',e=>errors.push(e.message));
  if(scenario==='timeout')await page.clock.install();
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
  await page.evaluate(()=>{window.calls=[];window.webkit={messageHandlers:{workInspectorPanel:{postMessage:s=>calls.push(s==='ready'?s:JSON.parse(s))}}};});
  await page.addScriptTag({content:bridge});await page.evaluate(s=>workInspectorPanelMount(s),html);
  const f=page.frameLocator('iframe'),$=id=>f.locator('#'+id),click=id=>$(id).click();
  const wait=text=>$('status').filter({hasText:text}).waitFor();
  const calls=()=>page.evaluate(()=>calls);
  const check=async(id,action,args)=>{
    await page.waitForFunction(i=>calls.length>i,id);
    assert.deepEqual((await calls())[id],{id:String(id),action,arguments:args});
  };
  const reply=(id,value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:String(id),value,error});
  const reference='a'.repeat(64),width=128,height=64,size=width*height*4,chunk=24*1024;
  const pixels=Buffer.alloc(size);pixels.set([10,20,220,255]);pixels.set([7,9,11,255],size-4);
  const ctx={kind:'image',name:'fixture',index:0,width,height,reference,size};
  const blank=async()=>{
    assert.equal(await $('image').evaluate(c=>c.width),0);assert.equal(await $('notes').textContent(),'');
    assert(await $('load').isDisabled());assert(await $('claim').isDisabled());
  };
  try {
    await wait('Choose');await page.waitForFunction(()=>calls.includes('ready'));
    await $('claim').evaluate(b=>b.click());assert.deepEqual(await calls(),['ready']);
    await click('claim');await check(1,'claim',{});
    if(scenario==='missing')delete ctx.reference;
    if(scenario==='large')Object.assign(ctx,{width:2048,height:2048,size:2048*2048*4});
    await reply(1,{action:'annotate',slot:'image.viewer.actions',context:ctx});
    if(['missing','large'].includes(scenario)){await wait('Unavailable');await blank();assert.equal((await calls()).length,2);return;}
    await wait('128 × 64');assert.equal((await calls()).length,2);
    if(scenario==='timeout'){await page.clock.fastForward(31000);await wait('Cleared');await blank();return;}
    await click('load');await check(2,'pixels',{reference,offset:0});
    await reply(2,{base64:pixels.subarray(0,chunk).toString('base64'),next:scenario==='cursor'?chunk-1:chunk,done:false});
    if(scenario==='cursor'){await wait('Unavailable');await blank();assert.equal((await calls()).length,3);return;}
    await check(3,'pixels',{reference,offset:chunk});assert.equal(await $('image').evaluate(c=>c.width),0);
    if(scenario==='denied'){await reply(3,null,'revoked');await wait('Unavailable');await blank();return;}
    if(scenario==='late')await click('clear');
    await reply(3,{base64:pixels.subarray(chunk).toString('base64'),next:size,done:true});
    if(scenario==='late'){await wait('Cleared');await blank();return;}
    await wait('Temporary');
    const pixel=(x,y)=>$('image').evaluate((c,[x,y])=>[...c.getContext('2d').getImageData(x,y,1,1).data],[x,y]);
    assert.deepEqual(await pixel(0,0),[220,20,10,255]);assert.deepEqual(await pixel(127,63),[11,9,7,255]);
    await $('image').click({position:{x:20,y:14}});await $('note').fill('<img src=x> 检查');await click('add');
    assert.match(await $('notes').textContent(),/\(20, 14\).*检查/);assert.equal(await f.locator('img').count(),0);
    await click('language');await wait('临时预览');assert.equal(await f.locator('.pin').count(),1);
    await click('undo');assert.equal(await f.locator('.pin').count(),0);
    await click('clear');await blank();assert.equal((await calls()).length,4);
  }catch(e){console.error(errors);throw e;}finally{await page.close();assert.deepEqual(errors,[]);}
}
(async()=>{const browser=await chromium.launch({headless:true});try{
  for(const s of ['ok','missing','large','cursor','late','denied','timeout'])await run(browser,s);
  console.log('Image notes · consent, dimension limits, BGRA, chunks, late replies, revocation and timeout passed');
}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
