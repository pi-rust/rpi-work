// Production sandbox and panel. The native selection and acknowledgement are fixtures.
const assert = require('node:assert/strict');
const path = require('node:path');
const {readFileSync} = require('node:fs');
const root = path.resolve(__dirname,'../..');
const {chromium} = require('node:module').createRequire(path.join(root,'tools/package.json'))('playwright');
const source = readFileSync(path.join(root,'examples/work-plugin-editor-services/panels/editor.html'),'utf8');
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');

async function run(browser) {
  const page = await browser.newPage({viewport:{width:360,height:540},offline:true});
  page.setDefaultTimeout(5000);
  const errors=[];
  page.on('request', request=>errors.push(request.resourceType()));
  page.on('pageerror', error=>errors.push(error.message));
  await page.setContent('<style>body{margin:0}iframe{border:none;width:100%;height:100vh}</style>');
  await page.evaluate(()=>{
    window.calls=[];
    window.webkit={messageHandlers:{workInspectorPanel:{postMessage(message) {
      if (message!=='ready') calls.push(JSON.parse(message));
    }}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(html=>workInspectorPanelMount(html),source);
  await page.waitForFunction(()=>calls.length===1);
  assert.deepEqual(await page.evaluate(()=>calls[0]),{id:'1',action:'take',arguments:{}});
  const text='🌱 = Path("树")  \n';
  const reply = (id,value)=>page.evaluate(r=>workInspectorPanelReply(JSON.stringify(r)),{id,value});
  await reply('1',{slot:'editor.selection.actions',action:'suggest',editorReference:'fixture',
    context:{kind:'editorSelection',start:0,end:Buffer.byteLength(text),text,path:'sample.py'}});
  const frame=page.frameLocator('iframe');
  const action=frame.locator('#lsp');
  await action.filter({hasText:'Local LSP'}).waitFor();
  await page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark',values:{}})));
  await action.filter({hasText:'本机 LSP'}).click();
  await page.waitForFunction(()=>calls.length===2);
  const result=await page.evaluate(()=>calls[1]);
  assert.equal(result.action,'offer');
  assert.equal(result.arguments.reference,'fixture');
  const [diagnostic,format,fix]=result.arguments.items;
  assert.deepEqual(diagnostic.range,{start:Buffer.byteLength(text)-3,end:Buffer.byteLength(text)-1});
  assert.equal(format.edits[0].expected,'  ');
  assert.equal(fix.edits[0].text,'from pathlib import Path\n');
  await reply('2',{offered:3});
  await frame.locator('#status').filter({hasText:'已提交建议'}).waitFor();
  assert.ok(await action.isDisabled());
  assert.equal(await page.evaluate(()=>calls.length),2);
  assert.deepEqual(errors,[]);
}
(async()=>{
  const browser=await chromium.launch();
  try {await run(browser);console.log('Editor language tools passed, offline Chromium '+browser.version());}
  finally {await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
