// node tests/e2e/debug-lab.cjs · real desktop sandbox, MessagePorts and adapter.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {createRequire} = require('node:module');
const path = require('node:path');
const root = path.resolve(__dirname, '../..');
const {chromium} = createRequire(path.join(root,'tools/package.json'))('playwright');
const read = file => readFileSync(path.join(root,file),'utf8');
const dir = 'examples/work-plugin-debug-lab/';
const manifest = JSON.parse(read(dir+'plugin.json'));
const component = JSON.parse(read(dir+'panels/component.json'));
const [panel] = component.panels;
const html = read(dir+'panels/'+panel.entry);
const bridge = read('apps/work-desktop/src/plugins/panel_bridge.js');
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.deepEqual(component.actions,{});
assert.equal(panel.protocol,1);
assert.equal(panel.slot,'inspector.tabs');
assert.deepEqual(manifest.contributions.map(c => c.slot),[panel.slot,'debug.toolbar.actions','debug.variable.actions']);
assert.equal(manifest.contributions[0].id,panel.id);
for (const c of manifest.contributions) {
  assert.equal(c.scope,'project');
  if (c.id !== panel.id) assert.deepEqual(c.action,{type:'openPanel',target:panel.id});
}
assert.ok(Buffer.byteLength(html) <= 65536);

async function run(browser) {
  const page = await browser.newPage({viewport:{width:320,height:700},locale:'en-US',offline:true});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('pageerror',e => errors.push(e.message));
  page.on('request',r => errors.push(r.resourceType()));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:none}</style>');
  await page.addInitScript(() => {
    addEventListener('message',e => {
      if (e.source === parent && e.data?.type === 'rpi-component-init') window.panelPort = e.ports[0];
    });
  });
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#'+id);
  const click = id => $(id).click();
  const fill = (id,value) => $(id).fill(value);
  const text = id => $(id).textContent();
  const wait = (id,re) => $(id).filter({hasText:re}).waitFor({state:'attached'});
  const status = re => wait('status',re);
  const messages = () => $('source').evaluate(() => window.packets);
  async function mount(old = false) {
    await page.evaluate(() => {
      document.querySelector('iframe')?.remove();
      window.calls ??= [];
      window.NativeChannel ??= MessageChannel;
      window.MessageChannel = class extends NativeChannel {
        constructor() { super(); window.hostPort = this.port1; }
      };
      window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(m){ calls.push(m); }}}};
    });
    await page.addScriptTag({content:bridge});
    await page.evaluate(html => workInspectorPanelMount(html),old ? html.replace('protocol:1','protocol:0') : html);
    await status(old ? /Waiting/ : /Ready/);
    assert.equal(await $('start').isDisabled(),old);
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    if (old) return;
    // Observe the actual wire, injecting faults only for explicitly selected cases.
    await $('source').evaluate(() => {
      window.packets = [];
      const send = MessagePort.prototype.postMessage;
      MessagePort.prototype.postMessage = function(data,...rest) {
        window.packets.push(structuredClone(data));
        if (data.command === 'initialize' && data.type === 'request') window.client = this;
        if (window.fault === 'crossed' && data.event === 'stopped' && data.body.reason === 'breakpoint') {
          window.releaseStop = () => send.call(this,data);
          return;
        }
        if (window.releaseStop && data.type === 'request' && ['pause','terminate'].includes(data.command)) {
          window.releaseStop();
          delete window.releaseStop;
        }
        if (window.fault === 'stale' && data.command === 'variables' && data.type === 'request') {
          data.arguments.variablesReference--;
        }
        if (data.command === 'variables' && data.type === 'response') {
          if (window.fault === 'malformed') data.body.variables = [{name:'x',value:'<img src=x>',variablesReference:0}];
          if (window.fault === 'mismatch') data.request_seq++;
          if (window.fault === 'late') {
            const deliver = window.client.onmessage;
            window.deliver = () => { deliver({data}); deliver({data:{...data,success:false,message:'overflow'}}); };
            return;
          }
        }
        return send.call(this,data,...rest);
      };
    });
    assert.equal(await $('source').inputValue(),'');
    assert.deepEqual(await messages(),[]);
  }
  const fault = name => $('source').evaluate((_,name) => { window.fault = name; },name);
  const start = async () => { await click('start'); await status(/Paused at entry/); };
  const theme = locale => page.evaluate(locale => workInspectorPanelTheme(JSON.stringify({locale,mode:'dark'})),locale);
  await mount(true);
  await mount();
  await click('example');
  await $('start').focus();
  await page.keyboard.press('Enter');
  await status(/Paused at entry/);
  assert.match(await text('stack'),/main · 1  set x 3/);
  assert.equal(await text('watches'),'x = unset\ny = unset');
  await theme('zh-CN');
  await status(/入口/);
  assert.match(await text('watches'),/未赋值/);
  assert.equal(await $('source').evaluate(() => document.documentElement.style.colorScheme),'dark');
  await click('lang');
  await click('resume');
  await status(/Breakpoint hit/);
  assert.equal(await text('locals'),'x = 3\ny = 4');
  assert.equal(await text('stack'),'main · 3  mul x y');
  await click('step');
  await status(/Step complete/);
  assert.equal(await text('watches'),'x = 12\ny = 4');
  await click('resume');
  await status(/Finished/);
  assert.equal(await text('locals'),'x = 14\ny = 4');
  assert.equal(await text('stack'),'—');
  const wire = await messages();
  const requests = wire.filter(m => m.type === 'request');
  assert.deepEqual(requests.slice(0,9).map(m => m.command),['initialize','launch','setBreakpoints','configurationDone',
    'stackTrace','scopes','variables','evaluate','evaluate']);
  assert.deepEqual(requests[2].arguments.breakpoints,[{line:3}]);
  assert.deepEqual(wire.filter(m => m.event === 'stopped').map(m => m.body.reason),['entry','breakpoint','step']);
  assert.deepEqual(wire.filter(m => m.command === 'stackTrace' && m.type === 'response').map(m => m.body.stackFrames[0].id),[1,2,3]);
  assert.equal(wire.at(-1).event,'terminated');
  const replies = wire.filter(m => m.type !== 'request');
  for (const side of [requests,replies]) side.forEach((m,i) => assert.equal(m.seq,i+1));
  for (const req of requests) {
    const matches = replies.filter(m => m.request_seq === req.seq && m.command === req.command);
    assert.equal(matches.length,1);
    if (!matches[0].success) assert.equal(matches[0].message,'unbound');
  }

  await click('reset');
  await fill('source','set total -8\nsub total -1\nmul total 3\nset copy total\nadd total copy\n');
  await fill('breaks','2,5');
  await fill('watch','copy');
  await start();
  assert.ok(await $('source').isDisabled());
  await fill('breaks','6');
  await click('apply');
  await wait('problem',/line numbers/);
  assert.ok(await $('resume').isDisabled());
  await fill('breaks','4');
  await fill('watch','copy,total');
  await click('apply');
  await wait('watches',/total = unset/);
  await click('resume');
  await status(/^Running$/);
  await click('pause');
  await status(/^Paused$/);
  await click('resume');
  await status(/Breakpoint hit/);
  assert.equal(await text('stack'),'main · 4  set copy total');
  assert.equal(await text('watches'),'copy = unset\ntotal = -21');
  await click('step');
  await status(/Step complete/);
  assert.equal(await text('watches'),'copy = -21\ntotal = -21');
  await click('stop');
  await status(/^Stopped$/);
  assert.equal(await text('locals'),'—');
  assert.ok((await messages()).some(m => m.command === 'terminate' && m.success));
  await start();
  await click('resume');
  await status(/^Running$/);
  await click('stop');
  await status(/^Stopped$/);
  await click('reset');
  for (const [program,re] of [['',/Enter 1/],['set x 1\n<img src=x>',/Line 2/],['set x document.URL',/Line 1/],
    ['set __proto__ 1',/Line 1/],['set x 1; add x 2',/Line 1/],['div x 0',/Line 1/],['set x 9007199254740992',/Line 1/],
    ['set x 1\n'.repeat(129),/Enter 1/],['a'.repeat(8193),/Enter 1/]]) {
    await fill('source',program);
    await click('start');
    await wait('problem',re);
    assert.ok(await $('resume').isDisabled());
  }
  await fill('source','set x 1');
  for (const [id,bad,re] of [['breaks','1,1',/line numbers/],['breaks','0',/line numbers/],
    ['watch','x+1',/names/],['watch','a,b,c,d,e,f,g,h,i',/names/],['watch','<img src=x>',/names/]]) {
    await fill(id,bad);
    await click('start');
    await wait('problem',re);
    await fill(id,'');
  }
  for (const [program,re] of [['add x 1',/Line 1 .*before assignment/],['set x 9007199254740991\nadd x 1',/Line 2 .*safe integer/]]) {
    await fill('source',program);
    await start();
    await click('resume');
    await wait('problem',re);
    assert.equal(await text('locals'),'—');
  }
  await fill('source','set constructor 1\nadd constructor 1');
  for (const bad of ['malformed','mismatch']) {
    await fault(bad);
    await click('start');
    await wait('problem',/Invalid or missing/);
    assert.equal(await text('locals'),'—');
    assert.equal(await frame.locator('img').count(),0);
  }
  await fault(null);
  await start();
  await fault('stale');
  await click('step');
  await wait('problem',/Invalid or missing/);
  assert.ok((await messages()).some(m => m.command === 'variables' && m.success === false));
  await fill('breaks','2');
  await fault('crossed');
  for (const command of ['pause','stop']) {
    await start();
    await click('resume');
    await status(/^Running$/);
    await page.frames().find(f => f.parentFrame()).waitForFunction(() => Boolean(window.releaseStop));
    await click(command);
    if (command === 'pause') {
      await status(/Breakpoint hit/);
      assert.equal(await text('locals'),'constructor = 1');
      await click('stop');
    }
    await status(/^Stopped$/);
    assert.equal(await text('problem'),'');
  }
  async function holdReply() {
    await $('source').evaluate(() => { delete window.deliver; });
    await click('start');
    await page.frames().find(f => f.parentFrame()).waitForFunction(() => Boolean(window.deliver));
    await status(/Reading frame/);
  }
  await fault('late');
  await holdReply();
  await $('source').evaluate(() => {
    const now = performance.now();
    performance.now = () => now + 6000;
    deliver();
    delete performance.now;
  });
  await wait('problem',/Invalid or missing/);
  await holdReply();
  await click('reset');
  await fault(null);
  await fill('source','set z 42\nadd z 1');
  await start();
  await click('step');
  await status(/Step complete/);
  await $('source').evaluate(() => deliver());
  await page.evaluate(() => workInspectorPanelEvent(JSON.stringify({type:'event',event:'terminated',seq:1,body:{}})));
  await theme('zh-CN');
  await status(/单步完成/);
  assert.equal(await text('locals'),'z = 42');
  assert.equal(await text('problem'),'');
  assert.ok(await $('source').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await click('resume');
  await status(/运行中/);
  await $('source').evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide')));
  await status(/等待/);
  assert.equal(await $('source').inputValue(),'');
  assert.equal(await text('trace'),'');
  assert.ok(await $('start').isDisabled());
  await mount();
  await fill('source','set x 1\n'.repeat(128));
  await start();
  await click('step');
  await status(/Step complete/);
  assert.equal(await text('locals'),'x = 1');
  // Chromium has no peer-close event. Exercise actual iframe teardown and a new bridge.
  await page.evaluate(() => { window.previousPort = hostPort; });
  await mount();
  await page.evaluate(() => {
    previousPort.postMessage({type:'theme',locale:'zh-CN'});
    previousPort.close();
  });
  await theme('en');
  await status(/^Ready$/);
  assert.equal(await text('locals'),'—');
  assert.ok(await $('step').isDisabled());
  await click('example');
  await start();
  await $('source').evaluate(() => panelPort.dispatchEvent(new MessageEvent('messageerror')));
  await status(/Waiting/);
  assert.equal(await $('source').inputValue(),'');
  assert.ok(await $('start').isDisabled());
  assert.deepEqual(await page.evaluate(() => calls),['ready','ready','ready']);
  assert.deepEqual(errors,[]);
}
(async () => {
  const browser = await chromium.launch({args:['--disable-background-networking']});
  try {
    await run(browser);
    console.log(`Debug Lab passed · Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
