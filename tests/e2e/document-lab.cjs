// node tests/e2e/document-lab.cjs. Real offline Chromium, desktop sandbox and bridge.
// Only the native handler and its selection data are simulated.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const path = require('node:path');
const {createRequire} = require('node:module');
const root = path.resolve(__dirname, '../..');
const {chromium} = createRequire(path.join(root, 'tools/package.json'))('playwright');
const read = file => readFileSync(path.join(root, 'examples/work-plugin-document-lab', file), 'utf8');
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const [panel] = component.panels;
const html = read(`panels/${panel.entry}`);
const bridge = readFileSync(path.join(root, 'apps/work-desktop/src/plugins/panel_bridge.js'), 'utf8');
assert.equal(manifest.schemaVersion, 2);
assert.equal(manifest.engines.work, '>=0.1.94, <0.2.0');
assert.equal(component.id, manifest.id);
assert.equal(component.version, manifest.version);
assert.equal(component.schemaVersion, 1);
assert.equal(component.panels.length, 1);
assert.equal(panel.protocol, 1);
assert.equal(panel.slot, 'workspace.bottom.panels');
assert.deepEqual(component.actions, {take:{capability:'desktop.takeUiAction',localOnly:true}});
assert.ok(Buffer.byteLength(html) <= 65536);
const entries = manifest.contributions;
assert.equal(entries.length, 3);
assert.ok(entries.every(c => c.scope === 'project' && c.type === 'ui'));
assert.equal(entries.find(c => c.id === panel.id).slot, panel.slot);
const selection = entries.find(c => c.slot === 'editor.selection.actions');
assert.deepEqual(selection.action, {type:'runAction', target:panel.id});
assert.deepEqual(entries.find(c => c.slot === 'editor.preview.providers').action, {type:'openPanel',target:panel.id});
const invocation = (text = '# 标题 🚲', patch = {}) => ({
  action:selection.id,slot:selection.slot,
  context:{kind:'editorSelection',path:'docs/guide.MD',text,start:7,end:7+Buffer.byteLength(text),...patch}
});

async function run(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:680}});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('request', request => errors.push(request.resourceType()));
  page.on('pageerror', error => errors.push(error.message));
  page.on('dialog', async dialog => {errors.push('dialog'); await dialog.dismiss();});
  page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text()); });
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:98vh;border:0}</style>');
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#'+id);
  const click = id => $(id).click();
  const fill = (id,text) => $(id).fill(text);
  const text = id => $(id).textContent();
  const value = id => $(id).inputValue();
  const wait = message => $('status').filter({hasText:message}).waitFor();
  const calls = () => page.evaluate(() => window.calls);
  const theme = (locale,mode) => page.evaluate(data => workInspectorPanelTheme(JSON.stringify(data)),{locale,mode});
  async function mount(protocol = 1) {
    await page.evaluate(() => {
      document.querySelector('iframe')?.remove();
      window.calls = [];
      window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(message) {
        if (message !== 'ready') window.calls.push(JSON.parse(message));
      }}}};
    });
    await page.addScriptTag({content:bridge});
    await page.evaluate(source => workInspectorPanelMount(source),
      protocol === 1 ? html : html.replace("'rpi-component-ready',protocol:1", "'rpi-component-ready',protocol:0"));
    await wait(protocol === 1 ? 'Ready for manual' : 'unavailable');
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    assert.equal(await $('take').isDisabled(),protocol !== 1);
    assert.deepEqual(await calls(),[]);
    assert.equal(await value('source'),'');
  }
  async function layout() {
    assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
    assert.ok(await frame.locator('button:visible, select:visible, textarea:visible').evaluateAll(elements =>
      elements.every(el => el.getBoundingClientRect().right <= innerWidth && el.clientWidth >= 20)));
  }
  async function preview(source, name, format = 'auto') {
    await $('format').selectOption(format);
    await fill('name',name);
    await fill('source',source);
    await click('preview');
  }
  async function invalid(source,name,message) {
    await preview(source,name);
    assert.match(await text('status'),message);
    assert.equal(await $('view').locator('*').count(),0);
    assert.ok(await $('book').isHidden());
  }
  const hostile = '<img src="https://invalid.example/a" onerror="alert(1)"><script>alert(2)</script><iframe src="//invalid.example"></iframe>';
  await mount();
  assert.ok(await $('source').evaluate(() => !navigator.onLine && !navigator.clipboard && !window.showOpenFilePicker));
  await $('take').evaluate(el => el.click()); // Untrusted synthetic click.
  await invalid('','',/Enter source/);
  await preview(hostile,'test.html');
  assert.equal(await text('view'),hostile);
  await preview('# Title\n- **bold** and `code`\n- second\n1. ordered\n> quote\n```html\n'+hostile+
    '\n```\n'+hostile+'\n![image](https://invalid.example) [link](javascript:alert(3))\n```mermaid\nflowchart TD\nA --> B\n```','test.md');
  for (const selector of ['h1','li strong','li code','ol','blockquote','pre','svg']) {
    assert.equal(await $('view').locator(selector).count(),1);
  }
  assert.equal(await $('view').locator('a,img,script,iframe,object,style,[href],[src]').count(),0);
  assert.equal(await $('view').locator('pre').textContent(),hostile);
  await layout();
  await fill('source','changed');
  assert.equal(await text('view'),'');
  assert.equal(await $('live').getAttribute('aria-pressed'),'false');
  await click('live');await fill('source','# Live');await $('view').locator('h1').waitFor();
  assert.equal(await text('view'),'Live');
  await $('source').dispatchEvent('compositionstart');await fill('source','# 编辑');
  await page.waitForTimeout(300);assert.equal(await text('view'),'');
  await $('source').dispatchEvent('compositionend');await $('view').locator('h1').waitFor();
  assert.equal(await text('view'),'编辑');await click('live');
  const raw=String.raw`{"n":9007199254740993,"n":1.23e+10,"t":"a\"b\u0020", "data":[{},[]]}`;
  await preview(raw,'draft.json');const pretty=await text('view');
  assert.equal(await value('source'),raw);assert.deepEqual(JSON.parse(pretty),JSON.parse(raw));
  assert.match(pretty,/9007199254740993,\n  "n": 1\.23e\+10/);assert.ok(pretty.includes('\\u0020'));
  await invalid('{"broken":}', 'draft.json',/Invalid JSON/);
  await invalid('['.repeat(33)+'0'+']'.repeat(33),'deep.json',/Invalid JSON/);
  await invalid('['.repeat(32)+'0,'.repeat(2300)+'0'+']'.repeat(32),'large.json',/Invalid JSON/);
  await preview(JSON.stringify({html:hostile}),'draft.json');await layout();
  assert.equal(await $('view').locator('img,script,iframe').count(),0);
  await click('live');await fill('source','[1]');await click('clear');await page.waitForTimeout(300);
  assert.equal(await text('view'),'');assert(await $('live').isHidden());assert.deepEqual(await calls(),[]);
  await invalid('x\n'.repeat(1024),'text.md',/Markdown exceeds/);
  await invalid('`x` '.repeat(1025),'text.md',/Markdown exceeds/);
  await invalid('```mermaid\ngraph TD\nA --> B\n```\n'.repeat(5),'text.md',/Markdown exceeds/);
  await preview('x'.repeat(65536),'unknown');
  assert.equal((await text('view')).length,65536);
  await invalid('测'.repeat(21846),'file.md',/size/);
  await invalid('a','f'.repeat(256),/size/);
  await preview('graph LR\nA[开始] --> B[Review]\nA --> C\nC --> A','test.mmd');
  assert.equal(await $('view').locator('rect').count(),3);
  assert.equal(await $('view').locator('polyline').count(),3);
  assert.equal(await $('view').locator('polygon').count(),3);
  assert.equal(await $('view').locator('text').first().textContent(),'开始');
  assert.ok(await $('view').locator('svg').evaluate(el => el.getBBox().width > 350 && el.getBBox().height > 50));
  await layout();
  const chain = Array.from({length:23},(_,i) => `N${i} --> N${i+1}`).join('\n');
  await preview(`flowchart TB\n${chain}`,'flow.mermaid');
  assert.equal(await $('view').locator('rect').count(),24);
  for (const body of ['A --> B\nclick B "https://invalid.example"','A[https://invalid.example] --> B','A --> B[example.com]',
    'A --> B[script]','A --> B['+hostile+']','A --> B\nstyle A fill:red','A --> A','A --> B\nA --> B',
    'A --> B\nB[one] --> C\nB[two] --> A','A --> B['+'x'.repeat(21)+']',chain+'\nN23 --> N24',
    Array.from({length:33},(_,i) => `L${i%6} --> R${Math.floor(i/6)}`).join('\n')]) {
    await invalid('graph TD\n'+body,'test.mmd',/Unsupported/);
  }
  await invalid('## first\n```mermaid\ngraph LR\nA --> B\nclick A\n```','x.md',/Unsupported/);
  await preview('00 41 ff 7F 20 3C 3E','file.bin');
  assert.match(await text('view'),/7 bytes00000000  00 41 FF 7F 20 3C 3E +\|\.A\.\. <>\|/);
  await preview('AEH/\n','data.b64');
  assert.match(await text('view'),/3 bytes00000000  00 41 FF/);
  await preview(Buffer.alloc(16384,65).toString('base64'),'x.md','base64');
  assert.match(await text('view'),/00003FF0  41/);
  await layout();
  await theme('zh-CN','dark');
  await wait('预览');
  assert.equal(await text('count'),'字节');
  assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme),'dark');
  await layout();
  await theme('en','light');
  await wait('Preview');
  for (const input of ['FF0','0x01','GG','aa'.repeat(16385)]) await invalid(input,'x.hex',/Invalid encoding/);
  for (const input of ['Zg','Zg===','Zh==','====','aa?=','a'.repeat(21848)]) await invalid(input,'x.base64',/Invalid encoding/);
  await invalid('{','test.ipynb',/v4 notebook/);
  const cell = {cell_type:'markdown',source:['# heading\n','text']};
  for (const doc of [{nbformat:3,cells:[]},{cells:[]},{nbformat:4,cells:Array(65).fill(cell)},
    {nbformat:4,cells:[{...cell,source:[12]}]},{nbformat:4,cells:[{...cell,cell_type:'html'}]},
    {nbformat:4,cells:[{...cell,source:'\ud800'}]}]) await invalid(JSON.stringify(doc),'x.ipynb',/v4 notebook/);
  const original = JSON.stringify({nbformat:4,cells:[cell,{cell_type:'code',source:'alert(4)',
    execution_count:7,outputs:[{'text/html':hostile}],metadata:{test:'unused'}}]});
  await preview(original,'analysis.ipynb');
  const rows = $('cells').locator('article');
  assert.equal(await rows.count(),2);
  assert.ok(await $('source').isDisabled());
  assert.equal(await rows.first().locator('textarea').inputValue(),'# heading\ntext');
  assert.equal(await $('cells').locator('script,img,iframe').count(),0);
  const cellText=rows.first().locator('textarea');
  const selectText=(start,end)=>cellText.evaluate((el,[a,b])=>{el.focus();el.setSelectionRange(a,b);},[start,end]);
  const style=k=>rows.first().locator(`[data-style=${k}]`);
  assert(await rows.last().locator('[data-style=bold]').isHidden());
  await selectText(2,9);await style('bold').click();
  assert.equal(await rows.first().locator('.style-preview strong').textContent(),'heading');
  assert.equal(await cellText.inputValue(),'# heading\ntext');
  await selectText(2,4);await style('apply').click();assert.equal(await cellText.inputValue(),'# heading\ntext');
  await selectText(2,9);await style('bold').click();await style('apply').click();
  assert.equal(await cellText.inputValue(),'# **heading**\ntext');await style('undo').click();
  assert.equal(await cellText.inputValue(),'# heading\ntext');await style('redo').click();
  assert.equal(await cellText.inputValue(),'# **heading**\ntext');await style('undo').click();
  for(const [kind,tag] of [['quote','blockquote'],['heading','h1'],['inlineCode','code']]){
    await selectText(10,14);await style(kind).click();
    assert.equal(await rows.first().locator(`.style-preview ${tag}`).last().textContent(),'text');
    await style('apply').click();await style('undo').click();assert.equal(await cellText.inputValue(),'# heading\ntext');
  }
  await selectText(0,12);await style('quote').click();assert(await style('apply').isHidden());
  await selectText(10,14);await style('inlineCode').click();await cellText.dispatchEvent('compositionstart');
  assert(await style('apply').isHidden());await cellText.dispatchEvent('compositionend');
  await layout();
  assert.ok(await rows.first().locator('[data-action=up]').isDisabled());
  assert.ok(await rows.last().locator('[data-action=down]').isDisabled());
  await rows.first().locator('[data-action=down]').click();
  await click('add');
  await rows.last().locator('select').selectOption('raw');
  await rows.last().locator('textarea').fill('新单元');
  await rows.last().locator('[data-action=up]').click();
  await rows.last().locator('[data-action=remove]').click();
  await click('json');
  assert.deepEqual(JSON.parse(await value('output')),{nbformat:4,nbformat_minor:4,metadata:{},cells:[
    {cell_type:'code',source:'alert(4)',execution_count:null,outputs:[],metadata:{}},
    {cell_type:'raw',source:'新单元',metadata:{}}
  ]});
  await rows.last().locator('textarea').fill(hostile);
  assert.ok(await $('exportBox').isHidden());
  assert.equal(await value('output'),'');
  await click('plain');
  assert.equal(await value('output'),'alert(4)\n\n'+hostile);
  await click('lang');
  assert.equal(await text('json'),'导出 JSON');
  await layout();
  await page.setViewportSize({width:1050,height:650});
  await layout();
  await click('lang');
  await rows.last().locator('textarea').fill('x'.repeat(65536));
  await wait('Edit rejected');
  assert.equal(await rows.last().locator('textarea').inputValue(),hostile);
  await click('discard');
  assert.equal(await value('source'),original);
  await preview('','empty.ipynb');
  await click('add');
  assert.equal(await rows.count(),1);
  await click('discard');
  await preview(JSON.stringify({nbformat:4,cells:Array(64).fill(cell)}),'full.ipynb');
  await click('add');
  await wait('Edit rejected');
  assert.equal(await rows.count(),64);
  assert.deepEqual(await calls(),[]);

  async function take() {
    await click('take');
    await page.waitForFunction(() => calls.length === 1);
    assert.deepEqual(await calls(),[{id:'1',action:'take',arguments:{}}]);
    assert.ok(await $('take').isDisabled());
  }
  const reply = result => page.evaluate(data => workInspectorPanelReply(JSON.stringify(data)),{id:'1',...result});
  await mount(0);
  await preview('offline','test.txt');
  assert.equal(await text('view'),'offline');
  assert.deepEqual(await calls(),[]);
  await mount();
  await page.evaluate(value => workInspectorPanelEvent(JSON.stringify({type:'hostState',field:'selection',value})), invocation());
  await theme('zh-CN','dark');
  await wait('可手动输入');
  assert.equal(await value('source'),'');
  await take();
  await reply({id:'wrong',value:invocation('unrelated')});
  await theme('en','light');
  await wait('Waiting for the selection');
  assert.equal(await value('source'),'');
  await reply({value:invocation()});
  await wait('Selection imported');
  assert.equal(await value('source'),'# 标题 🚲');
  assert.equal(await value('name'),'guide.MD');
  assert.equal(await text('view'),'');
  await click('preview');
  assert.equal(await $('view').locator('h1').textContent(),'标题 🚲');
  await click('clear');
  assert.ok(await $('take').isDisabled());
  assert.equal((await calls()).length,1);
  await mount();
  await take();
  await reply({value:invocation('A'.repeat(16384))});
  await wait('Selection imported');
  assert.equal((await value('source')).length,16384);
  for (const response of [{error:'private refusal detail'}, {value:null},
    ...[invocation('A'.repeat(16385)),invocation('测',{end:8}),invocation('x',{start:-1,end:0}),
      invocation('x',{path:'../x'}),invocation('x',{kind:'editor'}),{...invocation(),action:'preview'},
      {...invocation(),slot:'editor.preview.providers'}].map(value => ({value}))]) {
    await mount();
    await take();
    await reply(response);
    await wait('No valid selection');
    assert.equal(await value('source'),'');
    assert.equal(await value('name'),'');
    assert.doesNotMatch(await text('status'),/private/);
    assert.ok(await $('take').isDisabled());
  }
  await mount();
  await take();
  await fill('source','mine');
  await reply({value:invocation('late')});
  await theme('zh-CN','dark'); // Barrier on the same port.
  await wait('可手动输入');
  assert.equal(await value('source'),'mine');
  await mount();
  await take();
  await $('take').evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide')));
  await reply({value:invocation('after leave')});
  await wait('unavailable');
  assert.equal(await value('source'),'');
  assert.ok(await $('take').isDisabled());
  await mount();
  await take();
  await page.evaluate(() => { window.staleReply = workInspectorPanelReply; });
  await mount(); // Reinstallation with the same component and a new transport.
  await take();
  await page.evaluate(value => staleReply(JSON.stringify({id:'1',value})),invocation('stale'));
  await reply({error:'revoked'});
  await wait('No valid selection');
  assert.equal(await value('source'),'');
  await mount();
  await page.evaluate(() => { delete window.webkit; });
  await click('take');
  await wait('No valid selection');
  assert.equal(await value('source'),'');
  await mount();
  await take();
  await $('status').filter({hasText:'No valid selection'}).waitFor({timeout:13000});
  await reply({value:invocation('expired')});
  await theme('zh-CN','dark');
  await wait('无有效选区');
  assert.equal(await value('source'),'');
  await page.close();
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch();
  try {
    await run(browser);
    console.log(`Document Lab passed · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error); process.exitCode = 1;});
