// Exercise the real panel SDK and the isolated desktop bridge. Only the
// registration reply and host-approved click event are simulated here.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {createRequire} = require('node:module');
const {chromium, webkit} = createRequire(require.resolve('../../tools/package.json'))('playwright');
const read = file => readFileSync(join(__dirname, '../..', file), 'utf8');
const bridge = read('apps/work-desktop/src/plugins/panel_bridge.js');
const sdk = read('crates/foundation/work-plugin-api/sdk/work.mjs');
const panel = read('examples/work-plugin-controls/panels/counter.html');
const entry = read('examples/work-plugin-controls/counter.mjs');
const code = JSON.stringify(sdk + '\n' + entry).replaceAll('<','\\u003c');
const document = panel + `<script>const m=document.createElement('script');m.type='module';m.textContent=${code};document.head.append(m)</script>`;

async function verify(engine) {
  const browser = await engine.launch();
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(6000);
    const requests = [];
    await page.route('**/*', route => { requests.push(route.request().url()); return route.abort(); });
    await page.setContent('<body></body>');
    await page.evaluate(() => {
      window.calls = [];
      window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(value) {
        if (value !== 'ready') window.calls.push(JSON.parse(value));
      }}}};
    });
    await page.addScriptTag({content:bridge});
    await page.evaluate(html => window.workInspectorPanelMount(html), document);
    const frame = page.frameLocator('iframe');
    async function reply(index, registration, args) {
      await page.waitForFunction(i => window.calls.length > i, index);
      const call = await page.evaluate(i => window.calls[i], index);
      assert.equal(call.action,'publish');
      assert.deepEqual(call.arguments,args);
      await page.evaluate(data => window.workInspectorPanelReply(JSON.stringify(data)),
        {id:call.id,value:{registration,count:args.items.length}});
      await frame.locator('#publish:enabled').waitFor();
    }
    const click = registration => page.evaluate(key => window.workInspectorPanelEvent(JSON.stringify({
      type:'hostState',field:'uiControl',value:{id:'increment',registration:key}
    })),registration);
    const buttons = {items:[{id:'increment',label:'加一'}]};
    await reply(0,'first',buttons);
    await frame.locator('#add').click();
    await click('first');
    await frame.getByText('2',{exact:true}).waitFor();
    await frame.locator('#publish').click();
    await reply(1,'empty',{items:[],expected:'first'});
    await click('first');
    await frame.locator('#publish').click();
    await reply(2,'second',buttons);
    await click('first');
    await click('second');
    await frame.getByText('3',{exact:true}).waitFor();
    assert.deepEqual(requests,[]);
    console.log('PASS',engine.name(),'registered, clicked, withdrawn and re-registered');
  } finally { await browser.close(); }
}
(async () => {for (const engine of [chromium,webkit]) await verify(engine);})().catch(error=>{console.error(error);process.exitCode=1;});
