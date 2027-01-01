// Offline Chromium + production desktop bridge + three packed scripts in separate
// VM contexts. Rust plugin_workers covers actual QuickJS IPC and host admission.
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {mkdtempSync, rmSync, readFileSync} = require('node:fs');
const {tmpdir} = require('node:os');
const path = require('node:path');
const vm = require('node:vm');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const out = mkdtempSync(path.join(tmpdir(),'agent-services-'));
function packages() {
  execFileSync('python3',[path.join(root,'examples/work-plugin-agent-services/pack.py'),out]);
  const workers = {}, calls = [], timers = new Map();
  let html, seq = 0;
  for (const pkg of ['clean','count','desk']) {
    const file = path.join(out,pkg+'.tar');
    const read = entry => execFileSync('tar',['-xOf',file,entry],{encoding:'utf8'});
    const {id,background,contributions} = JSON.parse(read('plugin.json'));
    assert.equal(id,'example.agent-'+pkg);
    assert.equal(background.activation,'onDemand');
    const desk = pkg === 'desk';
    assert.deepEqual(background.permissions, desk ? ['background.run','background.services.call','background.services.resolve',
      'background.connect.example.agent-clean','background.connect.example.agent-count'] :
      ['background.run','background.services.provide','background.services.bind','background.connect.example.agent-desk']);
    if (desk) {
      const component = JSON.parse(read('panels/component.json'));
      assert.equal(component.id,id);
      assert.deepEqual(component.actions,{send:{capability:'desktop.runtime.message',localOnly:true}});
      const [panel] = component.panels;
      assert.equal(panel.slot,'inspector.tabs');
      assert.equal(panel.id,contributions[0].id);
      const spec = JSON.parse(read('panels/client.json'))[panel.entry];
      const payload = JSON.stringify(JSON.stringify([read('panels/'+spec.module),{}])).replaceAll('<','\\u003c');
      html = read('panels/'+panel.entry) + '<script data-work-plugin-client>' +
        '(() => {const [code, assets] = JSON.parse(' + payload +
        "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
      assert(Buffer.byteLength(html) <= 65536);
    } else assert.equal(contributions,undefined);
    const handlers = {}, services = new Map();
    const work = {id, on(name,fn) { handlers[name] = fn; },
      after(ms,fn) { assert.equal(ms,45000); timers.set(++seq,fn); return seq; },
      cancel(timer) { timers.delete(timer); },
      services:{
        register(name,version,fn,signature) {
          assert(!desk && !services.has(name));
          services.set(name,{version,fn,signature});
          return () => services.delete(name);
        },
        resolve(deps) {
          assert(desk);
          return deps.map(({provider,name,versions,signature}) => {
            const registry = workers[provider].services;
            const item = registry.get(name);
            assert.deepEqual(structuredClone(signature), structuredClone(item.signature));
            assert.equal(versions, name === 'text.clean' ? '^1.1' : '^1');
            return {version:item.version, call(input) {
              if (registry.get(name) !== item) throw new Error('expired');
              calls.push([provider,name,input]);
              return item.fn(input,id);
            }};
          });
        }
      }};
    const source = read('background/main.js');
    assert(Buffer.byteLength(source) <= 256 * 1024);
    vm.runInNewContext(source,{work},{filename:pkg+'.js',timeout:1000});
    handlers.activate?.();
    workers[id] = {services,handlers};
  }
  const message = input => structuredClone(workers['example.agent-desk'].handlers.message(input));
  return {html,message,calls,timers,workers};
}
async function main() {
  const {html,message,calls,timers,workers} = packages();
  const ticket = '12345678-abcd-4abc-8abc-123456789abc';
  const discover = {op:'discover',ticket};
  const run = {op:'run',ticket,choice:'team',text:'test'};
  assert.equal(message({...discover,provider:'unknown'}).state,'unavailable');
  assert.equal(message(discover).state,'visible');
  assert.equal(message({...run,text:'x'.repeat(1025)}).state,'unavailable');
  assert.equal(message(discover).state,'visible');
  assert.equal(message({...run,ticket:ticket.replace('1','2')}).state,'unavailable');
  for (const expire of timers.values()) expire();
  assert.equal(message(run).state,'unavailable');
  assert.equal(timers.size,0);
  assert.deepEqual(calls,[]);
  const browser = await chromium.launch({headless:true});
  try {
    const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:780}});
    page.setDefaultTimeout(4500);
    const errors = [];
    page.on('pageerror',e => errors.push(e.message));
    page.on('request',r => errors.push(r.resourceType()));
    await page.setContent('<style>body{margin:0}iframe{border:0;width:100%;height:100vh}</style>');
    await page.evaluate(() => {
      window.events = [];
      window.webkit = {messageHandlers:{workInspectorPanel:{postMessage:m => events.push(m)}}};
    });
    await page.addScriptTag({content:bridge});
    await page.evaluate(source => workInspectorPanelMount(source),html);
    await page.waitForFunction(() => events[0] === 'ready');
    assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
    const frame = page.frameLocator('iframe');
    const $ = id => frame.locator('#'+id);
    const click = id => $(id).click();
    const wait = (id,text) => $(id).filter({hasText:text}).waitFor();
    let index = 1;
    async function sent(op) {
      await page.waitForFunction(i => events.length > i,index);
      const request = JSON.parse(await page.evaluate(i => events[i],index++));
      assert.equal(request.action,'send');
      assert.deepEqual(Object.keys(request.arguments),['input']);
      const {input} = request.arguments;
      assert.equal(input.op,op);
      return {id:request.id,value:message(input)};
    }
    const reply = result => page.evaluate(result => workInspectorPanelReply(JSON.stringify(result)),result);
    async function submit(id, op, state) {
      await click(id);
      const result = await sent(op);
      assert.equal(result.value.state,state);
      await reply(result);
    }
    await wait('title','Local text agents');
    assert(await $('start').isDisabled());
    assert.deepEqual(await page.evaluate(() => events),['ready']);
    await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark',values:{}})));
    await wait('discover','发现服务');
    await submit('discover','discover','visible');
    await wait('list','整理空白');
    await click('start');
    await wait('status','请输入');
    await $('search').fill('词数');
    assert.equal(await $('list').locator('button').count(),1);
    await $('list').locator('button').click();
    await $('text').fill('一 二');
    assert.deepEqual(calls,[]);
    await submit('single','run','completed');
    await wait('receipts','1.0.0\n2');
    await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({locale:'en',mode:'light',values:{}})));
    await wait('receipts','Count words');
    await submit('discover','discover','visible');
    await $('text').fill('   <img>   two   ');
    await submit('start','run','ready');
    await wait('receipts','<img> two');
    assert.equal(await frame.locator('img').count(),0);
    assert.equal(calls.length,2);
    assert(await $('text').isDisabled());
    await submit('next','next','ready');
    await wait('next','Count characters');
    await submit('next','next','completed');
    await wait('status','Completed');
    assert.equal(await $('receipts').locator('li').count(),3);
    assert.deepEqual(calls.slice(-2).map(x => x[2]),['<img> two','<img> two']);
    assert(await frame.locator('body').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await submit('discover','discover','visible');
    await click('start');
    const pending = await sent('run');
    assert.equal(pending.value.state,'ready');
    await submit('cancel','cancel','cancelled');
    await submit('discover','discover','visible');
    await reply(pending);
    await wait('status','Select one');
    assert.equal(await $('receipts').textContent(),'');
    workers['example.agent-clean'].services.delete('text.clean');
    await submit('start','run','failed');
    await wait('status','Call failed');
    assert(await $('next').isDisabled());
    assert.equal(timers.size,0);
    await click('discover');
    const failed = await sent('discover');
    assert.equal(failed.value.state,'unavailable');
    await $('title').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
    await reply(failed);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    assert.equal(await $('status').textContent(),'');
    assert.equal(await $('text').inputValue(),'');
    assert.equal(await page.evaluate(() => events.length),index);
    assert.deepEqual(errors,[]);
    console.log('Agent services · 3 USTARs · offline Chromium · bilingual panel, explicit steps, expiry, cancellation and stale replies passed');
  } finally { await browser.close(); }
}
main().finally(() => rmSync(out,{recursive:true,force:true})).catch(error => { console.error(error); process.exitCode = 1; });
