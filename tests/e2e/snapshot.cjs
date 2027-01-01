// Real bridge, separate simulated vault and project versions. No network.
const assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const {readFileSync}=require('node:fs');
const path=require('node:path');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root=path.resolve(__dirname,'../..');
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const pack=()=>execFileSync('python3',[path.join(root,'examples/work-plugin-snapshot/pack.py')]);
const input=pack();assert.deepEqual(input,pack());
// Drain stdin before selecting entries. Some tar versions close the pipe early.
const files=JSON.parse(execFileSync('python3',['-c',`
import io, json, sys, tarfile
with tarfile.open(fileobj=io.BytesIO(sys.stdin.buffer.read())) as archive:
    print(json.dumps({entry.name:archive.extractfile(entry).read().decode() for entry in archive}))
`],{input,encoding:'utf8'}));
const read=name=>files[name];
const html=read('panels/ledger.html');assert(Buffer.byteLength(html)<=65536);
const plugin=JSON.parse(read('plugin.json')),component=JSON.parse(read('panels/component.json'));
assert.equal(plugin.id,component.id);assert.equal(plugin.version,component.version);
assert.equal(plugin.engines.work,'>=0.1.94, <0.2.0');assert.equal(component.panels[0].protocol,1);
assert.deepEqual(component.actions,{readCopy:{capability:'desktop.vault.get',localOnly:true},storeCopy:{capability:'desktop.vault.set',localOnly:true},load:{capability:'desktop.data.get',localOnly:true},save:{capability:'desktop.data.commit',localOnly:true}});
const errors=[],keys=['stock.bins','stock.items','stock.history'];
let version=0;const records=new Map();
async function panel(browser) {
  const page=await browser.newPage({offline:true,viewport:{width:320,height:740}});
  page.setDefaultTimeout(5000);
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
  let cursor=1;
  async function next(action){
    await page.waitForFunction(i=>calls.length>i,cursor);
    const op=(await calls())[cursor];assert.equal(op.id,String(cursor++));assert.equal(op.action,action);return op;
  }
  const reply=(op,value,error)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id:op.id,value,error});
  const get=async key=>{
    const op=await next('load');assert.deepEqual(op.arguments,{key});
    await reply(op,{version,found:records.has(key),value:records.get(key)??null});
  };
  await wait('status','manual');assert.deepEqual(await calls(),['ready']);
  async function load(){await click('refresh');for(const key of keys)await get(key);await wait('status','Current inventory');}
  async function confirmStock(count){
    await wait('diff','after');await click('confirm');const op=await next('save');
    assert.equal(op.arguments.expectedVersion,version);assert.deepEqual(op.arguments.changes.map(c=>c.key),keys);
    for(const {key,value} of op.arguments.changes)records.set(key,value);
    assert.equal(records.get('stock.items')[0].count,count);
    await reply(op,{version:++version});await wait('status','Version confirmed');await load();
  }
  await load();assert(await $('backup').isDisabled());
  await click('edit');await confirmStock(12);
  await click('backup');await reply(await next('readCopy'),{found:false,version:0,value:null});
  await wait('diff','sourceVersion');await $('confirm').evaluate(b=>b.click());assert.equal((await calls()).length,cursor);
  await click('confirm');const write=await next('storeCopy');assert.equal(write.arguments.expectedVersion,0);
  const value=write.arguments.value;assert.deepEqual(value.tables,{bins:records.get(keys[0]),items:records.get(keys[1])});
  await reply(write,{version:1});await wait('status','Version confirmed');await load();
  await $('units').fill('21');await click('edit');await confirmStock(21);
  const copy={version:1,found:true,value};
  async function restore(){await click('restore');await reply(await next('readCopy'),copy);await wait('diff','sourceVersion');}
  await restore();await click('cancel');assert.equal((await calls()).length,cursor);await wait('current','21');
  await restore();await confirmStock(12);assert.equal(records.get('stock.history').length,3);
  await restore();await click('confirm');await reply(await next('save'),null,'conflict');await wait('status','Unavailable');
  assert(await $('restore').isDisabled());assert.equal(await $('diff').textContent(),'');await load();
  await click('restore');await reply(await next('readCopy'),{...copy,value:{...value,name:'other'}});await wait('status','Unavailable');
  await load();await click('backup');await reply(await next('readCopy'),null,'denied');await wait('status','Unavailable');
  assert(await $('confirm').isDisabled());assert.equal((await calls()).length,cursor);
  await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await wait('refresh','读取库存');assert(await frame.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.close();assert.deepEqual(errors,[]);
}
(async()=>{const browser=await chromium.launch({headless:true});try{await panel(browser);console.log('Stock vault · review, CAS, history, cancellation, invalid binding and refusal passed');}finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
