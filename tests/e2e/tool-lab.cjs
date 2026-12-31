// Real desktop CSP, sandbox and MessagePort bridge. All native actions are fixtures.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const plugin = path.join(root,'examples/work-plugin-tool-lab');
const read = file => fs.readFileSync(path.join(plugin,file),'utf8');
const manifest = JSON.parse(read('plugin.json'));
const bundle = JSON.parse(read('panels/component.json'));
const html = read('panels/'+bundle.panels[0].entry);
const bridge = fs.readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
assert.ok(Buffer.byteLength(html) < 65536);
assert.deepEqual(fs.readdirSync(plugin).sort(),['panels','plugin.json']);
assert.deepEqual(fs.readdirSync(path.join(plugin,'panels')).sort(),['component.json','lab.html']);
assert.equal(bundle.id,manifest.id);
assert.equal(bundle.version,manifest.version);
assert.deepEqual(manifest.limits,{directTools:['read']});
assert.deepEqual(manifest.contributions.map(c => c.slot),['inspector.tabs','project.row.menu','editor.context.menu']);
assert.ok(manifest.contributions.every(c => c.scope === 'project'));
assert.equal(bundle.panels[0].id,manifest.contributions[0].id);
for (const c of manifest.contributions.slice(1)) assert.deepEqual(c.action,{type:'openPanel',target:bundle.panels[0].id});
assert.deepEqual(bundle.actions,Object.fromEntries(Object.entries({bind:'sessions.open',catalog:'tools.list',read:'tools.call',receipt:'tools.status',release:'sessions.release'})
  .map(([k,v]) => [k,{capability:'desktop.'+v,localOnly:true}])));
const handle = '00000000-0000-4000-8000-000000000001';
const generation = '00000000-0000-4000-8000-000000000002';
const firstId = '00000000-0000-4000-8000-000000000003';
const secondId = '00000000-0000-4000-8000-000000000004';
const schemaId = 'a'.repeat(64);
const attack = '<img src="https://example.invalid/leak" onerror="alert(1)"><script>alert(2)</script>';
const tool = {name:'read',description:attack,schemaId,parameters:{type:'object',required:['path'],properties:{path:{type:'string'},offset:{type:'integer'},limit:{type:'number',maximum:100}}}};
const catalog = {supported:true,generation,truncated:false,tools:[tool]};
const result = (callId,text,extra={}) => ({callId,text,isError:false,truncated:false,...extra});
(async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:700,height:880},locale:'en-US'});
    page.setDefaultTimeout(3500);
    const errors = [], requests = [];
    page.on('pageerror',e => errors.push(e.message));
    page.on('dialog',async d => { errors.push(d.message()); await d.dismiss(); });
    await page.route('**/*',route => {requests.push(route.request().url());return route.abort();});
    const frame = page.frameLocator('iframe');
    const at = id => frame.locator('#'+id);
    const click = id => at(id).click();
    const fill = (id,value) => at(id).fill(value);
    const select = (id,value) => at(id).selectOption(value);
    const text = id => at(id).innerText();
    const expect = (id,hasText) => at(id).filter({hasText}).waitFor();
    const graph = frame.locator('#graph button');
    const calls = () => page.evaluate(() => window.calls);
    const last = async action => {
      await page.waitForFunction(action => window.calls.at(-1)?.action === action,action);
      return (await calls()).at(-1);
    };
    const reply = (req,value,error) => page.evaluate(data => workInspectorPanelReply(JSON.stringify(data)),{id:req.id,value,error});
    const event = (result,target=handle) => page.evaluate(value => workInspectorPanelEvent(JSON.stringify({type:'hostState',field:'toolResult',value})),{handle:target,result});
    const approve = async () => { await at('accept').check(); await click('confirm'); };
    const theme = data => page.evaluate(d => workInspectorPanelTheme(JSON.stringify(d)),data);
    const compact = async () => assert.ok(await frame.locator('html').evaluate(el => el.scrollWidth <= el.clientWidth));
    async function mount(host=true) {
      await page.goto('about:blank');
      await page.setContent('<style>body{margin:0}iframe{display:block;border:0;width:100%;height:100vh}</style><body></body>');
      await page.evaluate(() => {
        window.calls = [];
        window.webkit = {messageHandlers:{workInspectorPanel:{postMessage(raw){
          if (raw !== 'ready') window.calls.push(JSON.parse(raw));
        }}}};
      });
      if (host) {
        await page.addScriptTag({content:bridge});
        await page.evaluate(html => workInspectorPanelMount(html),html);
        await expect('connection','no session bound');
      } else {
        await page.evaluate(html => {
          const f = document.createElement('iframe');
          f.sandbox = 'allow-scripts'; f.srcdoc = html; document.body.append(f);
        },html);
        await expect('connection','unavailable');
      }
      assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
      assert.ok(await at('live').isDisabled());
      assert.equal(await graph.count(),0);
      assert.deepEqual(await calls(),[]);
    }
    async function bind(value=catalog) {
      await click('open');
      const request = await last('bind');
      assert.deepEqual(request.arguments,{});
      await reply(request,{handle});
      const list = await last('catalog');
      assert.deepEqual(list.arguments,{handle});
      await reply(list,value);
      await expect('connection',value === catalog ? 'read available' : 'No compatible');
    }
    async function submit() {
      await click('live');
      assert.ok(await at('confirm').isDisabled());
      assert.ok(!(await text('snapshot')).includes('sample-private'));
      const before = (await calls()).length;
      await approve();
      await page.waitForFunction(n => window.calls.length > n,before);
      const request = await last('read');
      assert.match(request.arguments.requestId,/^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/);
      assert.ok(await at('live').isDisabled());
      return request;
    }
    async function lookup(request,value,error) {
      const n = (await calls()).length;
      await click('status');
      await page.waitForFunction(n => window.calls.length > n,n);
      const query = await last('receipt');
      assert.deepEqual(query.arguments,{handle,requestId:request.arguments.requestId});
      await reply(query,value,error);
    }
    await mount(false);
    assert.ok(await at('open').isDisabled());
    await click('sample'); await click('mock'); await approve();
    await expect('verdict','Passed');
    await mount();
    await click('mock'); await expect('notice','Check file');
    await click('sample'); await at('mock').press('Enter');
    assert.ok(await at('confirm').isDisabled());
    await at('accept').check(); await fill('limit','0');
    await expect('notice','Input changed'); assert.ok(await at('approval').isHidden());
    await click('mock'); await expect('notice','Check file');
    await click('sample'); await click('mock'); await at('accept').press('Escape');
    await expect('notice','rejected');
    await click('mock'); await approve(); await expect('verdict','Passed');
    assert.equal(await text('output'),'{"color":"amber"}');
    await select('view','pretty'); await expect('output','"color": "amber"');
    await fill('rate','1'); await expect('stats','$0.016602');
    await fill('rate','-1'); await expect('stats','six decimals');
    await select('after','1'); await fill('source','A\nnot amber'); await click('mock'); await approve();
    await expect('verdict','JSON type'); await expect('graph','#1 → #2');
    await select('view','pretty'); await expect('output','Invalid');
    await select('view','numbered'); await expect('output','1  not amber');
    await click('clear');
    await frame.locator('#suiteBox summary').click();
    await click('demo'); await click('suite'); await approve();
    assert.deepEqual(await graph.evaluateAll(nodes => nodes.map(n => n.dataset.state)),['pass','pass','fail','blocked']);
    await expect('graph','#2 + #3 → #4');
    assert.equal(await frame.locator('#links path').count(),2);
    assert.deepEqual(await frame.locator('#links text').allTextContents(),['#4','#2','#3']); await expect('stats','3 attempts · 2 passed · 1 blocked');
    await graph.nth(2).click(); await expect('verdict','Required text');
    const example = {id:'a',path:'README.md',source:'demo'};
    for (const bad of ['{',[],[example,example],[{...example,path:'../README.md'}],[{...example,after:['a']}],
      [{...example,after:['b']}],[{...example,offset:'2'}],[{...example,action:'read'}],[{...example,source:'你'.repeat(2800)}],
      Array.from({length:17},(_,i) => ({...example,id:'a'+i})), '[{"id":"a","path":"README.md","source":"ok","__proto__":{}}]']) {
      await fill('cases',typeof bad === 'string' ? bad : JSON.stringify(bad)); await click('suite');
      await expect('notice','valid cases'); assert.ok(await at('approval').isHidden());
    }
    await fill('cases',JSON.stringify([{...example,id:'child',after:['a']},{...example,source:attack}]));
    await click('suite'); await approve(); await expect('graph','#5 → #6'); await graph.nth(4).click();
    assert.equal(await text('output'),attack); assert.equal(await frame.locator('img').count(),0);
    assert.deepEqual(await calls(),[]);
    await page.setViewportSize({width:280,height:600});
    await theme({locale:'zh-CN',mode:'dark',values:{'--bg':'#121234','--line':'url(bad)'}});
    await expect('verdict','校验通过'); await compact();
    assert.deepEqual(await frame.locator('html').evaluate(e => [e.lang,e.style.colorScheme,e.style.getPropertyValue('--bg'),e.style.getPropertyValue('--line')]),['zh-CN','dark','#121234','']);
    await click('locale'); await theme({mode:'light',locale:'zh-CN'}); await expect('verdict','Passed');
    await click('clear'); await bind();
    await frame.locator('#schemaBox summary').click(); assert.equal(JSON.parse(await text('schema')).description,attack); assert.equal(await frame.locator('img').count(),0); await compact();
    await page.setViewportSize({width:740,height:840});
    await click('sample'); await fill('source','sample-private');
    await fill('limit','101'); await click('live'); await expect('notice','schema');
    await fill('limit','2'); await fill('timeout','181'); await click('live'); await expect('notice','wait limit');
    await fill('timeout','30'); await click('live'); await click('reject');
    assert.equal((await calls()).length,2);
    const one = await submit();
    assert.deepEqual(one.arguments,{handle,generation,schemaId,requestId:one.arguments.requestId,arguments:{path:'README.md',offset:2,limit:2}});
    await event(result(firstId,'{"amber":1}'));
    await reply(one,{callId:firstId}); await expect('verdict','Passed');
    await event(result(firstId,'late')); await select('after','1');
    assert.equal(await text('output'),'{"amber":1}');
    const two = await submit();
    assert.notEqual(one.arguments.requestId,two.arguments.requestId);
    await reply(two,{callId:secondId}); await expect('verdict','Submitted');
    await event(result(firstId,'stale')); await event(result(secondId,'foreign'),generation);
    await event(result(secondId,attack,{truncated:true})); await expect('verdict','Incomplete');
    assert.equal(await text('output'),attack); await expect('graph','#1 → #2');
    await click('release');
    const release = await last('release'); assert.deepEqual(release.arguments,{handle});
    await reply(release,{released:true}); await expect('notice','Released');
    await event(result(secondId,'old')); assert.equal(await graph.count(),0); assert.equal(await text('output'),'');
    await mount();
    await click('open'); await reply(await last('bind'),undefined,'denied'); await expect('connection','denied');
    assert.ok(await at('live').isDisabled());
    await mount(); await click('open'); await reply(await last('bind'),{handle});
    await reply(await last('catalog'),undefined,'missing grant'); await expect('connection','denied');
    assert.ok(await at('live').isDisabled()); assert.equal((await calls()).length,2);
    await mount(); await bind({supported:false,truncated:false,tools:[]}); assert.ok(await at('live').isDisabled());
    await mount(); await bind({...catalog,tools:[{...tool,name:'write'}]}); assert.ok(await at('live').isDisabled());
    await mount(); await bind({...catalog,truncated:true}); assert.ok(await at('live').isDisabled());
    await mount(); await bind({...catalog,tools:[{...tool,schemaId:'invalid'}]}); assert.ok(await at('live').isDisabled());
    await mount(); await bind(); await click('sample'); await click('mock'); await approve();
    await select('after','1'); await click('live'); await expect('notice','same mode');
    assert.ok(await at('approval').isHidden()); assert.equal((await calls()).length,2);
    await mount(); await bind(); await select('path','LICENSE'); await fill('timeout','1');
    const lost = await submit();
    await expect('verdict','timed out'); assert.ok(await at('release').isDisabled()); await reply(lost,{callId:firstId}); await event(result(firstId,'late'));
    await lookup(lost,{state:'notFound'}); await expect('verdict','No receipt');
    await lookup(lost,{state:'unknown',callId:firstId,result:{callId:firstId,unknown:true}}); await expect('verdict','unknown');
    await lookup(lost,{state:'pending',callId:firstId}); await expect('verdict','check receipt again');
    await lookup(lost,{state:'completed',callId:firstId,result:result(secondId,'wrong')}); await expect('notice','mismatched');
    await lookup(lost,{state:'completed',callId:firstId,result:result(firstId,'oversized'.repeat(1024))}); await expect('notice','mismatched');
    assert.ok(await at('live').isDisabled()); assert.equal(await text('output'),'');
    await lookup(lost,{state:'completed',callId:firstId,result:result(firstId,'verified')}); await expect('verdict','Passed');
    assert.equal(await text('output'),'verified');
    assert.equal((await calls()).filter(c => c.action === 'read').length,1);
    const another = await submit(); await reply(another,{callId:secondId}); await expect('verdict','Submitted');
    await lookup(another,undefined,'revoked'); await expect('connection','denied');
    await event(result(secondId,'revoked output')); assert.equal(await graph.count(),0); assert.equal(await text('output'),'');
    assert.ok(await at('live').isDisabled());
    await mount(); await bind(); await select('path','README.md');
    const refused = await submit(); await reply(refused,undefined,'native denied'); await expect('verdict','unknown');
    assert.ok(await at('live').isDisabled()); assert.equal((await calls()).length,3);
    await mount(); await bind(); await select('path','README.md');
    const errorRead = await submit(); await reply(errorRead,{callId:firstId}); await expect('verdict','Submitted');
    await lookup(errorRead,{state:'failed',callId:firstId,result:result(firstId,'read error',{isError:true})});
    await expect('verdict','Tool error'); assert.equal(await text('output'),'read error');
    const cancelled = await submit(); await reply(cancelled,{callId:secondId}); await expect('verdict','Submitted');
    await event({callId:secondId,cancelled:true}); await expect('verdict','Cancelled');
    await mount(); await bind(); await select('path','README.md');
    const switched = await submit();
    await frame.locator('html').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
    await reply(switched,{callId:firstId}); await event(result(firstId,'detached')); await expect('connection','unavailable');
    assert.equal(await graph.count(),0); assert.ok(await at('open').isDisabled());
    await mount(); await event(result(firstId,'reinstalled')); assert.equal(await graph.count(),0);
    await page.clock.install();
    await click('sample'); await click('mock'); await at('accept').check();
    await page.clock.fastForward(61000); await expect('notice','expired'); assert.ok(await at('approval').isHidden());
    assert.deepEqual(await calls(),[]);
    await click('open');
    const expired = await last('bind');
    await page.clock.fastForward(61000); await expect('connection','No response');
    await reply(expired,{handle}); await click('sample'); await click('mock'); await approve();
    await expect('verdict','Passed'); assert.equal((await calls()).length,1);
    assert.ok(await at('live').isDisabled());
    assert.deepEqual(errors,[]); assert.deepEqual(requests,[]);
    console.log(`Tool Lab passed · Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes · no network`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
