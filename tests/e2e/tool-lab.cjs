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
    const page = await browser.newPage({offline:true,viewport:{width:700,height:880},locale:'en-US'});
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
    async function bind(value=catalog,supported=value === catalog) {
      await click('open');
      const request = await last('bind');
      assert.deepEqual(request.arguments,{});
      await reply(request,{handle});
      const list = await last('catalog');
      assert.deepEqual(list.arguments,{handle});
      await reply(list,value);
      await expect('connection',supported ? 'read available' : 'No compatible');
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
    const thirdId = '00000000-0000-4000-8000-000000000005';
    const reads = async () => (await calls()).filter(c => c.action === 'read');
    async function complete(request,id,output,extra) {
      await reply(request,{callId:id});
      await expect('verdict','Submitted');
      await event(result(id,output,extra));
      await frame.locator('#status:disabled').waitFor();
    }
    async function queuePair() {
      await select('path','README.md'); await click('add');
      await select('path','LICENSE'); await click('add');
      await click('batch');
      assert.deepEqual(JSON.parse(await text('snapshot')).map(v => v.arguments.path),['README.md','LICENSE']);
      await approve(); await expect('confirm','Next read');
      assert.equal((await reads()).length,0);
    }
    async function nextRead() {
      const before = (await calls()).length;
      await click('confirm');
      await page.waitForFunction(n => window.calls.length > n,before);
      return last('read');
    }
    const restricted = properties => ({...catalog,tools:[{...tool,parameters:{type:'object',required:['path','limit'],properties}}]});
    const restrictedPath = {type:'string',enum:['LICENSE','../secret','new.txt']};
    for (const properties of [
      {path:restrictedPath}, {path:restrictedPath,limit:{type:'integer',minimum:'1'}},
      {path:restrictedPath,limit:{type:'integer',multipleOf:2}},
      {path:restrictedPath,limit:{type:'number',minimum:501}},
      {path:{type:'string',enum:['secret']},limit:{type:'number'}},
      {path:restrictedPath,limit:{type:'integer',enum:[1,'2']}}
    ]) { await mount(); await bind(restricted(properties)); assert.ok(await at('add').isDisabled()); }
    await mount(); await bind(restricted({path:restrictedPath,limit:{type:'integer',minimum:2,enum:[1,2,4,999]}}),true);
    assert.ok(await at('offset').isDisabled()); assert.ok(await at('limit').evaluate(el => el.required));
    assert.deepEqual(await at('path').evaluate(el => Array.from(el.options,o => o.disabled)),[false,true,false,true]);
    await expect('constraints','2, 4'); await select('path','LICENSE');
    for (const limit of ['', '1','3']) {
      await fill('limit',limit); await click('add'); await expect('notice','schema');
      await click('live'); await expect('notice','schema');
    }
    assert.equal((await reads()).length,0);
    await fill('limit','4'); await select('format','array');
    const constrained = await submit(); assert.deepEqual(constrained.arguments.arguments,{path:'LICENSE',limit:4});
    await complete(constrained,firstId,'[1,2]'); await expect('summary','2 items');
    await select('member','1'); assert.equal(await text('memberValue'),'2');
    await expect('trace','Input checked'); await expect('trace','Call ID received'); await expect('trace','Result event');
    assert.ok(await at('recall').isDisabled());
    await click('locale'); await expect('trace','调用链'); await expect('summary','2 项'); await expect('budget','连续失败');
    await page.setViewportSize({width:280,height:700}); await compact(); await click('locale');
    await page.setViewportSize({width:740,height:840});
    await mount(); await bind(); await select('path','README.md');
    const sampleObject = {[attack]:attack,...Object.fromEntries(Array.from({length:70},(_,i) => ['k'+i,i]))};
    await complete(await submit(),firstId,JSON.stringify(sampleObject));
    await expect('summary','71 keys'); assert.equal(await frame.locator('#member option').count(),64);
    assert.equal(await text('memberValue'),JSON.stringify(attack)); assert.equal(await frame.locator('img').count(),0);
    await click('forget'); assert.equal(await text('memberValue'),''); assert.equal(await frame.locator('#member option').count(),0);
    await mount(); await bind(); await select('path','LICENSE'); await click('add'); await click('add');
    await expect('notice','already queued'); await frame.locator('#queue button').first().click(); await expect('queue','empty');
    for (const path of ['README.md','LICENSE','CHANGELOG.md']) { await select('path',path); await click('add'); }
    assert.ok(await at('add').isDisabled()); assert.equal(await frame.locator('#queue button').count(),3);
    await click('discard'); await expect('queue','empty');
    await queuePair(); await fill('offset','3'); await expect('notice','changed');
    assert.ok(await at('approval').isHidden()); await click('batch'); await click('reject');
    assert.equal((await reads()).length,0);
    await click('batch'); await approve(); await page.clock.fastForward(61000); await expect('notice','expired');
    assert.equal((await reads()).length,0);
    await click('batch'); await approve(); const head = await nextRead();
    assert.deepEqual(head.arguments.arguments,{path:'README.md'}); assert.ok(await at('confirm').isDisabled());
    await complete(head,firstId,'head'); await expect('verdict','Passed');
    const chain = JSON.parse(await text('meta')).chain;
    assert.ok(chain); assert.equal((await reads()).length,1); await expect('snapshot','LICENSE');
    const tail = await nextRead(); assert.deepEqual(tail.arguments.arguments,{path:'LICENSE'});
    assert.notEqual(tail.arguments.requestId,head.arguments.requestId);
    await complete(tail,secondId,'tail'); assert.equal(JSON.parse(await text('meta')).chain,chain);
    await graph.first().click(); assert.equal(await text('output'),''); await graph.last().click(); assert.equal(await text('output'),'');
    assert.ok(await at('recall').isDisabled());
    await mount(); await bind(); await fill('timeout','1'); await queuePair();
    const overdue = await nextRead(); await page.clock.fastForward(1500); await expect('verdict','timed out');
    assert.ok(await at('approval').isHidden()); assert.ok(await at('batch').isDisabled());
    await reply(overdue,{callId:firstId}); await event(result(firstId,'late'));
    await lookup(overdue,{state:'completed',callId:firstId,result:result(firstId,'resolved')});
    await expect('trace','Wait timed out'); await expect('trace','Receipt returned'); await expect('output','resolved');
    assert.equal((await reads()).length,1); assert.ok(await at('approval').isHidden()); await expect('queue','LICENSE');
    await mount(); await bind(); await queuePair();
    await complete(await nextRead(),firstId,'failed',{isError:true}); await expect('budget','1/3 consecutive');
    assert.ok(await at('approval').isHidden()); assert.equal((await reads()).length,1);
    await complete(await submit(),secondId,'   '); await expect('verdict','Empty output');
    await complete(await submit(),thirdId,'incomplete',{truncated:true}); await expect('budget','Paused');
    assert.ok(await at('live').isDisabled()); assert.ok(await at('batch').isDisabled());
    await click('release'); await reply(await last('release'),{released:true}); await expect('notice','Released');
    await bind(); await expect('budget','Paused'); await expect('queue','empty'); assert.ok(await at('live').isDisabled());
    await click('resume'); await expect('budget','Rate limit'); assert.ok(await at('live').isDisabled());
    await page.clock.fastForward(31000); await expect('budget','0/3 reads');
    assert.ok(await at('live').isEnabled()); assert.equal((await reads()).length,3);
    await select('path','LICENSE'); await complete(await submit(),firstId,'checked again');
    await expect('verdict','Passed'); assert.equal((await reads()).length,4);
    await mount(); await bind(); await select('path','README.md');
    await complete(await submit(),firstId,'bad',{isError:true}); await expect('budget','1/3 consecutive');
    await complete(await submit(),secondId,'success'); await expect('budget','0/3 consecutive');
    await complete(await submit(),thirdId,'success'); await expect('budget','Rate limit');
    assert.ok(await at('live').isDisabled()); await page.clock.fastForward(31000);
    assert.ok(await at('live').isEnabled()); assert.equal((await reads()).length,3);
    async function remember() {
      await mount(); await bind(); await select('path','LICENSE');
      assert.ok(!(await at('keep').isChecked())); assert.ok(await at('recall').isDisabled());
      await at('keep').check(); const request = await submit();
      await complete(request,firstId,attack); await expect('cacheState','Saved in memory');
      await click('sample'); await click('mock'); await approve(); await graph.first().click();
      assert.equal(await text('output'),''); assert.ok(await at('recall').isEnabled());
      return request;
    }
    async function recall(request) {
      await click('recall'); const list = await last('catalog'); assert.deepEqual(list.arguments,{handle});
      await reply(list,catalog);
      const receipt = await last('receipt');
      assert.deepEqual(receipt.arguments,{handle,requestId:request.arguments.requestId});
      assert.equal(await text('output'),''); assert.equal((await reads()).length,1);
      return receipt;
    }
    const verified = {state:'completed',callId:firstId,result:result(firstId,attack)};
    const remembered = await remember(); await reply(await recall(remembered),verified);
    await expect('notice','Receipt verified'); assert.equal(await text('output'),attack);
    assert.equal(await frame.locator('img').count(),0); assert.equal((await reads()).length,1);
    await click('forget'); assert.equal(await text('output'),''); assert.ok(await at('recall').isDisabled());
    await graph.last().click(); await graph.first().click(); assert.equal(await text('output'),'');
    await complete(await submit(),secondId,'wrong shape'); await expect('verdict','Check failed');
    assert.ok(await at('recall').isDisabled()); await page.clock.fastForward(61000); assert.equal(await text('output'),'');
    await remember(); const deniedRead = await submit(); assert.ok(await at('recall').isDisabled());
    await reply(deniedRead,undefined,'revoked'); await expect('connection','denied');
    await event(result(secondId,'stale')); assert.equal(await text('output'),''); assert.ok(!(await at('keep').isChecked()));
    await remember(); await at('keep').uncheck(); await expect('cacheState','No saved');
    assert.ok(await at('recall').isDisabled());
    await remember(); await click('release'); await reply(await last('release'),{released:true});
    await expect('notice','Released'); await bind(); assert.ok(!(await at('keep').isChecked()));
    assert.ok(await at('recall').isDisabled()); assert.equal(await graph.count(),0);
    for (const changed of [{...catalog,generation:secondId},{...catalog,tools:[{...tool,schemaId:'b'.repeat(64)}]},null]) {
      await remember(); await click('recall');
      await reply(await last('catalog'),changed,changed ? undefined : 'revoked'); await expect('connection','denied');
      assert.equal(await graph.count(),0); assert.equal(await text('output'),''); assert.ok(await at('recall').isDisabled());
      assert.equal((await calls()).filter(c => c.action === 'receipt').length,0);
    }
    for (const bad of [null,{state:'notFound'},{...verified,result:result(firstId,'changed')},
      {...verified,result:result(secondId,attack)},{...verified,result:result(firstId,attack,{truncated:true})}]) {
      const receipt = await recall(await remember());
      await reply(receipt,bad,bad ? undefined : 'revoked'); await expect('connection','denied');
      assert.equal(await text('output'),''); assert.equal(await graph.count(),0); assert.ok(await at('live').isDisabled());
    }
    for (const end of ['forget','expiry','detach']) {
      const late = await recall(await remember());
      if (end === 'forget') await click('forget');
      if (end === 'expiry') await page.clock.fastForward(61000);
      if (end === 'detach') await frame.locator('html').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
      if (end === 'expiry') await expect('notice','Result expired');
      await reply(late,verified); await theme({locale:'zh-CN'});
      if (end === 'detach') await expect('connection','unavailable');
      else await expect('cacheState','无缓存结果');
      assert.equal(await text('output'),''); assert.ok(await at('recall').isDisabled()); assert.equal((await reads()).length,1);
    }
    await mount(); await bind(); assert.ok(!(await at('keep').isChecked())); assert.equal(await graph.count(),0);
    await at('keep').evaluate(el => { el.checked = true; el.dispatchEvent(new Event('change')); });
    assert.ok(!(await at('keep').isChecked()));
    assert.deepEqual(errors,[]); assert.deepEqual(requests,[]);
    console.log(`Tool Lab passed · Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes · no network`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
