// Real sandbox and component. Only the native side of the bridge is simulated.
const assert = require('node:assert/strict');
const path = require('node:path');
const {readFileSync} = require('node:fs');
const {createRequire} = require('node:module');
const root = path.resolve(__dirname,'../..');
const {chromium} = createRequire(path.join(root,'tools/package.json'))('playwright');
const read = relative => readFileSync(path.join(root,relative),'utf8');
const bridge = read('apps/work-desktop/src/plugins/panel_bridge.js');
const plugin = 'examples/work-plugin-symbol-lab/';
const manifest = JSON.parse(read(plugin+'plugin.json'));
const component = JSON.parse(read(plugin+'panels/component.json'));
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.deepEqual(component.actions,{
  take:{capability:'desktop.takeUiAction',localOnly:true},
  workspace:{capability:'desktop.observeWorkspace',localOnly:true},
  offer:{capability:'desktop.offerEditorServices',localOnly:true}
});
const [panel,action] = manifest.contributions;
assert.equal(panel.id,component.panels[0].id);
assert.equal(panel.slot,'workspace.bottom.panels');
assert.equal(panel.scope,'project');
assert.equal(action.scope,'project');
assert.deepEqual(action.action,{type:'runAction',target:panel.id});
const source = read(plugin+'panels/'+component.panels[0].entry);
const workspace = {connected:true,local:true,nodeId:'test-node',project:{id:'demo',name:'Demo'}};
const selection = (path,text,start=19) => ({action:action.id,slot:action.slot,editorReference:'test-reference',
  context:{kind:'editorSelection',path,start,end:start+Buffer.byteLength(text),text}});
const a = selection('src/甲.py',`# 🦊 注释\r\nclass Base:\r\n    pass\r\ndef 计算():\r\n    return "计算() <script>"\r\n`);
const b = selection('src/b.py',`class Child(Base):\n    pass\ndef run():\n    计算() # 计算()\n    计算()\n`,127);
const c = selection('src/c.py',`def 计算():\n    pass\n`);
function position({context:{text,start}},word,last=false) {
  const index = last ? text.lastIndexOf(word) : text.indexOf(word);
  assert.ok(index>=0);
  start += Buffer.byteLength(text.slice(0,index));
  return {start,end:start+Buffer.byteLength(word)};
}

async function run(browser) {
  const errors = [];
  const context = await browser.newContext({offline:true,viewport:{width:370,height:600}});
  context.on('request',r=>errors.push(r.resourceType()));
  let page, frame;
  const el = selector => frame.locator(selector);
  const status = text => el('#status').filter({hasText:text}).waitFor();
  const calls = () => page.evaluate(()=>window.calls);
  const reply = (id,value,error) => page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id,value,error});
  const event = data => page.evaluate(d=>workInspectorPanelEvent(JSON.stringify(d)),data);
  async function request(n,name) {
    await page.waitForFunction(n=>window.calls.length>=n,n);
    const list = await calls();
    assert.equal(list.length,n);
    const req = list.at(-1);
    assert.equal(req.action,name);
    assert.equal(req.id,String(n));
    return req.arguments;
  }
  // A real runAction always mounts a new document, including on the same file.
  async function mount() {
    await page?.close();
    page = await context.newPage();
    page.setDefaultTimeout(5000);
    await page.clock.install();
    page.on('pageerror',e=>errors.push(e.message));
    await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
    await page.evaluate(()=>{
      window.calls=[];
      window.webkit={messageHandlers:{workInspectorPanel:{postMessage(message){
        if(message!=='ready') window.calls.push(JSON.parse(message));
      }}}};
    });
    await page.addScriptTag({content:bridge});
    await page.evaluate(html=>workInspectorPanelMount(html),source);
    frame = page.frameLocator('iframe');
    await el('#take:enabled').waitFor();
    assert.deepEqual(await calls(),[]);
    assert.equal(await el('#output').inputValue(),'');
    await el('#take').click();
    assert.deepEqual(await request(1,'workspace'),{subscribe:true});
  }
  async function take(value) {
    await mount();
    await reply('1',{field:'workspace',subscribed:true,value:workspace});
    assert.deepEqual(await request(2,'take'),{});
    await reply('2',value);
  }
  async function index(value) {
    await take(value);
    await el('#add').waitFor();
    assert.equal(await el('main').isVisible(),false);
    assert.equal(await el('#output').inputValue(),'');
    await el('#add').click();
    await status('Search this selection');
    assert.equal(await el('#files li').count(),1);
    assert.equal(await el('#matches :checked').count(),0);
    await el('#transfer summary').click();
    await el('#select').click();
    return el('#output').inputValue();
  }
  async function merge(json) {
    const before = await el('#output').inputValue();
    await el('#input').fill(json);
    await el('#preview').click();
    await status('Verify each');
    assert.equal(await el('#output').inputValue(),before);
    await el('#merge').click();
    await status('Search this selection');
    return el('#output').inputValue();
  }
  const prior = await index(a);
  assert.doesNotMatch(prior,/🦊|注释|script|test-reference|return/);
  assert.equal(await el('#matches input[value="计算"]').count(),1);
  const second = await index(b);
  assert.match(await el('#edges').innerText(),/No indexed declaration/);
  const combined = await merge(prior);
  assert.match(await el('#edges').innerText(),/Child\s+Extends\s+→\s+Base\s+src\/甲.py/);
  assert.match(await el('#edges').innerText(),/run\s+Calls\s+→\s+计算\s+src\/甲.py/);
  await el('#query').fill('计算');
  assert.equal(await el('#matches li').count(),3);
  await el('#matches input').last().check();
  await el('#replacement').fill('新名');
  assert.ok(await el('#rename').isDisabled());
  await el('#matches input').first().check();
  for (const invalid of ['计算','1name','class','a\u202eb','<img>','x()']) {
    await el('#replacement').fill(invalid);
    assert.ok(await el('#rename').isDisabled());
  }
  await el('#replacement').fill('新名');
  await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark'})));
  await el('#rename').filter({hasText:'建议重命名 (2)'}).click();
  const offer = await request(3,'offer');
  assert.deepEqual(offer,{reference:'test-reference',items:[{kind:'rename',title:'建议重命名',edits:[a,b].map(file=>({
    path:file.context.path,range:position(file,'计算'),expected:'计算',text:'新名'
  }))}]});
  assert.ok(await el('#rename').isDisabled());
  await reply('3',{offered:1});
  await status('已提交审核');
  assert.ok(await el('#matches button').first().isDisabled());
  assert.equal((await calls()).length,3);

  await index(c);
  await merge(combined);
  assert.match(await el('#edges').innerText(),/Multiple candidates \(2\)/);
  await el('#edges button').filter({hasText:'计算'}).first().click();
  assert.equal(await el('#matches li').count(),4);
  await el('#matches li').filter({hasText:'src/甲.py'}).locator('button').click();
  const navigation = await request(3,'offer');
  assert.equal(navigation.items.length,1);
  const [jump] = navigation.items;
  assert.equal(jump.kind,'definition');
  assert.equal(jump.path,a.context.path);
  assert.deepEqual(jump.range,position(a,'计算'));
  await reply('3',null,'editor_offer_expired');
  await status('Delivery unconfirmed');
  assert.equal(await el('#output').inputValue(),'');
  assert.equal(await el('#matches input').count(),0);

  // Re-indexing one path supersedes its earlier rows, preserving other files.
  const revised = selection(a.context.path,'class Fresh:\n    pass\n');
  await index(revised);
  await merge(combined);
  assert.equal(await el('#files li').count(),2);
  assert.equal(await el('#matches input[value="计算"]').count(),2);
  assert.equal(await el('#matches input[value="Fresh"]').count(),1);
  await el('#files button').click();
  assert.equal(await el('#files li').count(),1);
  assert.equal(await el('#matches input[value="计算"]').count(),0);
  for (const mutate of [data=>data[1]='other',data=>data[2]='other',data=>data[0]=0,
    (_,file)=>file[0]='../escape.py',(_,file)=>file[0]='https://bad.py',(_,file)=>file[0]='ab\u202e.py',
    (_,file)=>file[3]=Date.now()-600001,(_,file)=>file[3]=Date.now()+60000,
    (_,file)=>file[4][0][0]='<img onerror=bad>',(_,file)=>file[4][0][1]='command',
    (_,file)=>file[4][0][2]=-1,(_,file)=>file[4][0][3]=0,(_,file)=>file[4][1][2]=file[4][0][2],
    (data,file)=>data[3].push(file),(_,file)=>file[4]=Array(129).fill(file[4][0])]) {
    const data = JSON.parse(second);
    mutate(data,data[3][0]);
    await el('#input').fill(JSON.stringify(data));
    await el('#preview').click();
    await status('Cannot merge');
    assert.ok(await el('#merge').isHidden());
    assert.equal(await el('#files li').count(),1);
  }
  await el('#input').fill(second);
  await el('#preview').click();
  await el('#input').fill('[]');
  assert.ok(await el('#merge').isHidden());
  assert.equal(await el('img').count(),0);
  assert.equal((await calls()).length,2);

  // Simulate lost workspace binding while a reply is in flight.
  await el('#matches button').first().click();
  await request(3,'offer');
  await event({type:'hostState',field:'workspace',value:{...workspace,project:{id:'other'}}});
  await status('Unavailable');
  await reply('3',{offered:1});
  assert.equal(await el('#output').inputValue(),'');
  assert.ok(await el('main').isHidden());
  await index(a);
  await el('#matches button').first().click();
  await request(3,'offer');
  await reply('3',null,'permission denied');
  await status('Delivery unconfirmed');
  assert.ok(await el('main').isHidden());
  await mount();
  await reply('1',{field:'workspace',subscribed:true,value:{...workspace,local:false}});
  await status('Unavailable');
  assert.equal((await calls()).length,1);
  await mount();
  await reply('1',null,'revoked');
  await status('Unavailable');
  await mount();
  await reply('1',{field:'workspace',subscribed:true,value:workspace});
  await request(2,'take');
  await el('#clear').click();
  await reply('2',a);
  assert.ok(await el('#add').isHidden());
  assert.equal(await el('#selection').innerText(),'');
  for (const invalid of [null,{...a,editorReference:undefined},{...a,action:'other'},
    {...a,context:{...a.context,end:42}},selection('escape/../a.py','call()'),
    selection('test.py','🌏',0xffffffff),selection('test.py','x'.repeat(16385)),selection('a.js','call()')]) {
    await take(invalid);
    await status('Unavailable');
    assert.ok(await el('#add').isHidden());
  }
  for (const text of ['x '.repeat(129),'"""fake()"""','"incomplete']) {
    await take(selection('bad.py',text));
    await el('#add').click();
    await status('Unavailable');
    assert.equal(await el('#output').inputValue(),'');
  }
  // A new frame has no access to the previous frame's index or pending native request.
  await index(b);
  await el('#matches button').first().click();
  await request(3,'offer');
  await mount();
  await reply('3',{offered:1});
  assert.equal(await el('#output').inputValue(),'');
  await reply('1',{field:'workspace',subscribed:true,value:workspace});
  await request(2,'take');
  await reply('2',a);
  await el('#add').click();
  await status('Search this selection');
  await page.clock.fastForward(31000);
  await status('Offer expired');
  assert.ok(await el('#matches button').first().isDisabled());
  assert.equal((await calls()).length,2);
  await page.clock.fastForward(600000);
  assert.ok(await el('main').isHidden());
  assert.equal(await el('#output').inputValue(),'');

  await index(selection('bounded.py','item '.repeat(128)));
  assert.equal(await el('#matches input').count(),128);
  for (let i=0;i<24;i++) await el('#matches input').nth(i).check();
  assert.ok(await el('#matches input').nth(24).isDisabled());
  await el('#replacement').fill('newItem');
  assert.ok(await el('#rename').isEnabled());
  await el('#clear').click();
  assert.equal(await el('#replacement').inputValue(),'');
  assert.equal((await calls()).length,2);
  assert.deepEqual(errors,[]);
  await context.close();
}
(async()=>{
  const browser = await chromium.launch();
  try { await run(browser); console.log('Symbol Lab passed, offline Chromium '+browser.version()); }
  finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;});
