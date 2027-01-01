// Two isolated protocol 1 panels share a simulated project partition. No network.
const assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const {readFileSync}=require('node:fs');
const path=require('node:path');
const {chromium}=require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root=path.resolve(__dirname,'../..');
const bridge=readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const pack=()=>execFileSync('python3',[path.join(root,'examples/work-plugin-relations/pack.py')]);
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
assert.deepEqual(component.actions,{load:{capability:'desktop.data.get',localOnly:true},save:{capability:'desktop.data.commit',localOnly:true}});
const errors=[],keys=['ledger.items','ledger.shelves','ledger.history'];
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
  async function load(){await click('load');for(const key of keys)await get(key);await wait('meter',new RegExp(`^(Version|版本) ${version} ·`));}
  async function save(changes){
    await click('save');const op=await next('save');const args=op.arguments;
    assert.equal(args.expectedVersion,version);assert.deepEqual(args.changes.map(c=>c.key),changes);
    assert(await $('load').isDisabled());assert(await $('save').isHidden());
    for(const {key,value} of args.changes)records.set(key,value);
    await reply(op,{version:++version});await wait('meter',new RegExp(`^(Version|版本) ${version} ·`));
  }
  const clean=async()=>assert.equal((await calls()).length,cursor);
  const fit=async()=>assert(await frame.locator('body').evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const edit=async(shelf,item,amount)=>{
    for(const [key,value] of Object.entries({shelf,item,amount}))await $(key).fill(String(value));
    await click('preview');await wait('summary',item);await clean();
  };
  await wait('status','Load');await $('load').evaluate(el=>el.click());assert.deepEqual(await calls(),['ready']);
  return {page,frame,$,click,wait,load,get,next,reply,edit,save,clean,fit};
}
async function run(browser){
  const a=await panel(browser),b=await panel(browser);
  await a.page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await a.wait('title','货架台账');await a.load();await a.fit();await a.click('preview');await a.wait('status','请检查');
  const label='<img src=x onerror=alert(1)> 蓝';
  await a.edit('A',label,4);assert(await a.$('watch').isDisabled());await a.fit();
  await a.$('save').evaluate(el=>el.click());await a.clean();await a.click('cancel');assert.equal(await a.$('item').inputValue(),label);
  await a.click('preview');await a.save(keys);await a.wait('status','已保存');await a.wait('list',label);
  assert.equal(await a.frame.locator('img').count(),0);await a.wait('meter','总数量 4');
  const shelf=records.get(keys[1])[0];assert.equal(shelf.name,'A');assert.equal(records.get(keys[0])[0].shelf,shelf.id);
  await b.load();await b.wait('meter','Total quantity 4');await b.edit('A',label,3);
  await a.edit('A',label,7);await a.wait('summary','4 → 7');await a.save([keys[0],keys[2]]);
  await a.wait('meter','总数量 7');assert.equal(records.get(keys[0]).length,1);
  await b.click('save');const stale=await b.next('save');assert.equal(stale.arguments.expectedVersion,version-1);
  await b.reply(stale,null,'plugin_data_conflict');await b.wait('status','Unconfirmed');assert(await b.$('content').isHidden());
  assert.equal(await b.$('list').textContent(),'');await b.clean();await b.load();await b.wait('meter','Total quantity 7');
  await b.click('watch');await b.wait('watch','Stop');assert(await b.$('editor').isHidden());
  await a.edit('B','Red',2);await a.save(keys);await a.wait('meter','总数量 9');
  for(const key of keys)await b.get(key);
  await b.wait('meter','Total quantity 9');await b.click('watch');await b.wait('status','Loaded');
  await b.$('filter').selectOption(shelf.id);await b.wait('meter','Total quantity 7');
  await b.$('search').fill('red');await b.wait('list','No matches');await b.$('filter').selectOption('');await b.wait('list','Red');
  await b.click('language');await b.wait('meter','总数量 2');await b.click('historyLabel');await b.wait('history','版本 3');await b.fit();
  await b.click('load');await b.get(keys[0]);await b.reply(await b.next('load'),{version:version+1,found:true,value:records.get(keys[1])});
  await b.wait('status','未确认');await b.clean();await b.load();
  await b.click('watch');await b.reply(await b.next('load'),null,'revoked');await b.wait('status','未确认');
  assert.equal(await b.$('list').textContent(),'');assert(await b.$('watch').isDisabled());await b.clean();
  await b.click('load');await b.reply(await b.next('load'),null,'denied');await b.wait('status','未确认');await b.clean();
  await a.edit('B','Red',8);await a.click('save');const late=await a.next('save');
  await a.frame.locator('body').evaluate(()=>window.dispatchEvent(new Event('pagehide')));
  await a.reply(late,{version:version+1});await a.page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
  assert.equal(await a.$('status').textContent(),'');assert.equal(await a.$('list').textContent(),'');assert(await a.$('load').isDisabled());
  await a.clean();assert.deepEqual(errors,[]);
  console.log('Shelf ledger · offline bridge, trusted review, atomic CAS, two windows, denial, revocation and late replies passed');
}
(async()=>{const browser=await chromium.launch({headless:true});try{await run(browser);}finally{await browser.close();}})().catch(e=>{console.error(errors,e);process.exitCode=1;});
