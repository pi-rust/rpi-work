// Real Chromium and production bridge. Only the native vault/confirmation endpoint is simulated.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const read = file => fs.readFileSync(path.join(root,file),'utf8');
const plugin = file => read('examples/work-plugin-agent-graph/'+file);
const manifest = JSON.parse(plugin('plugin.json'));
const component = JSON.parse(plugin('panels/component.json'));
const html = plugin('panels/'+component.panels[0].entry);
const bridge = read('apps/work-desktop/src/plugins/panel_bridge.js');
assert.equal(manifest.engines.work,'>=0.1.94, <0.2.0');
assert.equal(manifest.schemaVersion,2);
assert.equal(component.schemaVersion,1);
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.equal(component.panels[0].protocol,1);
assert.equal(component.panels.length,1);
assert.deepEqual(component.actions,{read:{capability:'desktop.vault.get',localOnly:true},save:{capability:'desktop.vault.set',localOnly:true}});
assert.ok(manifest.contributions.some(c=>c.slot==='inspector.tabs'&&c.id===component.panels[0].id&&c.scope==='project'));
assert.ok(Buffer.byteLength(html)<=64*1024);
assert.doesNotMatch(html,/\b(?:eval|Function|fetch|XMLHttpRequest|localStorage|sessionStorage|innerHTML|insertAdjacentHTML)\b/);

(async()=>{
  const browser=await chromium.launch();
  try{
    const page=await browser.newPage({viewport:{width:760,height:920},locale:'en-US',offline:true});
    const errors=[],requests=[],documents=new Map();
    page.setDefaultTimeout(4000);
    page.on('pageerror',e=>{errors.push(e.message);console.error(e);});
    await page.route('**/*',route=>{requests.push(route.request().url());return route.abort();});
    const frame=page.frameLocator('iframe');
    const at=id=>frame.locator('#'+id);
    const text=id=>at(id).textContent();
    const click=id=>at(id).click();
    const fill=(id,value)=>at(id).fill(value);
    const wait=(id,s)=>at(id).filter({hasText:s}).waitFor();
    const node=id=>at('node-'+id);
    const state=async(id,status)=>assert.equal(await node(id).getAttribute('data-state'),status,id);
    const phase=s=>wait('phase',s);
    const count=()=>page.evaluate(()=>calls.length);
    const reply=(id,payload)=>page.evaluate(({id,payload})=>workInspectorPanelReply(JSON.stringify({id,...payload})),{id,payload});
    const theme=()=>page.evaluate(()=>workInspectorPanelTheme(JSON.stringify({locale:'zh-CN',mode:'dark',values:{'--fg':'#abababff','--bg':'url(https://invalid.example)'}})));
    const noOverflow=async()=>assert.ok(await frame.locator('html').evaluate(el=>el.scrollWidth<=el.clientWidth));
    let binding;
    async function mount({project='one',archive='original',session='a',native=true}={}){
      binding={key:project+'/'+archive,session,grant:true};
      await page.goto('about:blank');
      await page.setContent('<style>body{margin:0}iframe{border:0;width:100%;height:100vh}</style><body></body>');
      await page.evaluate(()=>{
        window.calls=[];
        window.webkit={messageHandlers:{workInspectorPanel:{postMessage(raw){
          if(raw==='ready')window.connected=true;
          else calls.push(JSON.parse(raw));
        }}}};
      });
      if(native){
        await page.addScriptTag({content:bridge});
        await page.evaluate(s=>workInspectorPanelMount(s),html);
        await wait('vaultStatus','Read to check');
      }else{
        await page.evaluate(s=>{
          const iframe=document.createElement('iframe');iframe.sandbox='allow-scripts';iframe.srcdoc=s;document.body.append(iframe);
        },html);
        await wait('vaultStatus','unavailable');
      }
      await phase('Ready to start');
      assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
      assert.equal(await count(),0);
    }
    async function send(action){
      const before=await count();await click(action);
      assert.equal(await count(),before);
      await click('confirm');await page.waitForFunction(n=>calls.length===n+1,before);
      const call=await page.evaluate(()=>calls.at(-1));
      assert.equal(call.action,action);
      assert.ok(Buffer.byteLength(JSON.stringify(call.arguments))<=15*1024);
      if(action==='read')assert.deepEqual(call.arguments,{});
      else assert.deepEqual(Object.keys(call.arguments).sort(),['expectedVersion','value']);
      return call;
    }
    async function nativeReply(call,confirmed=true){
      const current=documents.get(binding.key)??{version:0,found:false,value:null};
      if(!binding.grant||!confirmed)return reply(call.id,{error:'denied'});
      if(call.action==='read')return reply(call.id,{value:current});
      const {expectedVersion,value}=call.arguments;
      if(expectedVersion!==current.version)return reply(call.id,{error:'plugin_data_conflict'});
      const version=current.version+1;
      documents.set(binding.key,{version,value,found:true});
      await reply(call.id,{value:{version}});
    }
    const readDoc=async()=>nativeReply(await send('read'));
    const saveDoc=async()=>nativeReply(await send('save'));
    async function edit(plan){
      if(!(await at('source').isVisible()))await frame.locator('#designer > summary').click();
      await fill('source',typeof plan==='string'?plan:JSON.stringify(plan));
      await click('apply');
    }
    async function toggleHistory(){await frame.locator('#history summary').click();}
    const output=async()=>JSON.parse(await text('results')).out;
    await mount();
    const sample=JSON.parse(await at('source').inputValue());
    assert.equal(await frame.locator('svg path').count(),4);
    await state('report','waiting');await state('colors','ready');
    await click('test');assert.match(await text('preview'),/AMBER\nJADE/);await state('colors','ready');
    await at('run').press('Enter');await state('colors','running');await state('count','running');
    await click('pause');await phase('Paused');await state('report','ready');await state('alternate','skipped');
    assert.deepEqual(await output(),{colors:'AMBER\nJADE',count:'3'});
    await click('run');await phase('Needs approval');await state('publish','waiting');
    assert.equal((await output()).report,undefined);
    await click('approve');assert.match(await text('notice'),/Check the output/);
    await at('checked').check();await click('approve');await state('publish','ready');
    await click('run');await phase('Complete');assert.equal(JSON.parse((await output()).publish).summary,'AMBER\nJADE / 3\n');
    await toggleHistory();await frame.locator('#events button').nth(1).click();
    await phase('History');await state('report','ready');assert.ok(await at('run').isDisabled());
    await click('live');await state('publish','done');assert.equal(await count(),0);
    console.log('PASS concurrent pipelines, pause, condition, bounded loop, approval barrier, result transfer and replay');

    await mount();await theme();await wait('run','运行');
    assert.deepEqual(await frame.locator('html').evaluate(el=>[el.style.colorScheme,el.style.getPropertyValue('--fg'),el.style.getPropertyValue('--bg')]),['dark','#abababff','']);
    await click('language');await page.setViewportSize({width:300,height:820});
    const injection='<img src=x onerror=alert(1)>{{var.colors}} $&';
    const plan={parallel:1,vars:{seed:'  red red  '},executors:{copy:['trim'],format:['trim',{op:'replace',find:'red',with:'Blue'},{op:'wrap',key:'value'}],extract:[{op:'pick',key:'value'},'lower']},
      roles:{clerk:{executor:'copy',template:'{{input}}'},writer:{executor:'format',template:'{{input}} {{message}}'},auditor:{executor:'extract',template:'{{upstream}}'}},
      tasks:[{id:'draft',role:'clerk',needs:[],input:'{{var.seed}}',schema:{value:'string'},review:true},
        {id:'check',role:'auditor',needs:['draft'],input:'',contains:'blue blue'}]};
    await edit(plan);await state('draft','ready');await click('delegate');assert.match(await text('notice'),/note/);
    await at('role').selectOption('writer');await fill('note',injection);await click('delegate');
    assert.match(await text('owner'),/writer/);await click('run');await phase('Needs approval');
    assert.ok((await text('brief')).includes(injection));assert.equal(await frame.locator('img').count(),0);
    await noOverflow();await click('reject');await state('draft','review');await fill('note','Fix content');await click('reject');
    await phase('Failed');await state('check','waiting');assert.deepEqual(await output(),{});
    await click('undo');await click('confirm');await phase('Compensated');await state('check','cancelled');
    await click('restart');await click('confirm');await state('draft','ready');
    plan.tasks[0].role='writer';plan.tasks[0].review=false;
    await edit(plan);await click('run');await phase('Complete');assert.equal((await output()).check,'blue blue');
    assert.equal(await count(),0);await noOverflow();
    console.log('PASS custom executor, role handoff, non-recursive templates, typed JSON, rejection, compensation, theme and narrow view');

    await mount();await frame.locator('#builder > summary').click();
    await click('blankPlan');await click('confirm');await click('apply');
    assert.match(await text('issue'),/limit/);
    async function add(kind,name,value,configure){
      await at('kind').selectOption(kind);await fill('identifier',name);await fill('field',value);
      if(configure)await configure();
      await click('append');assert.match(await text('formStatus'),/Added/);
    }
    await add('vars','words',' apple\nbanana\napple ');
    await add('executors','list','unique, sort, upper');
    await add('roles','author','{{input}}',()=>at('binding').selectOption('list'));
    await add('tasks','fruit','{{var.words}}',async()=>{
      await at('binding').selectOption('author');await at('human').uncheck();
    });
    await add('tasks','print','{{out.fruit}}',async()=>{
      await at('condition').selectOption('fruit');await fill('equals','other');
    });
    await click('apply');await click('run');await phase('Complete');
    assert.deepEqual(await output(),{fruit:'APPLE\nBANANA'});await state('print','skipped');
    assert.equal(await count(),0);await noOverflow();
    console.log('PASS building a workflow with the variable, executor, role, task and branch forms');

    await mount();
    for(const [mutate,expected] of [
      [p=>p.parallel=5,/limit/],[p=>p.tasks[0].needs=['publish'],/reference/],
      [p=>p.tasks[1].repeat=9,/limit/],[p=>p.tasks[1].input='{{out.colors}}',/reference/],
      [p=>p.tasks[0].review='false',/Invalid/],[p=>p.tasks[1].id='colors',/reference/],
      [p=>p.tasks[0].input='\u202e',/Unsafe/],[p=>p.vars.start='\ud800',/Unsafe/],
      [p=>p.executors.clean=['eval'],/Invalid/],[p=>p.executors.clean=[{op:'fetch',url:'file:///'}],/Invalid/],
      [p=>p.roles.editor.executor='toString',/Invalid/],[p=>p.tasks[0].retry=2,/Invalid/],
      [p=>p.tasks[0].schema={ok:'code'},/JSON fields/],[p=>p.tasks[0].input='x'.repeat(2049),/limit/]
    ]){
      const invalid=structuredClone(sample);mutate(invalid);await edit(invalid);
      assert.match(await text('issue'),expected);assert.ok(await at('run').isDisabled());
    }
    await edit('{"__proto__":{"x":true}}');assert.match(await text('issue'),/Unsafe/);
    await edit('['.repeat(500)+'0'+']'.repeat(500));assert.match(await text('issue'),/limit/);
    await edit('{');assert.match(await text('issue'),/Invalid JSON/);
    const fail=structuredClone(sample);fail.tasks[1].until='9';
    await edit(fail);await click('run');await phase('Failed');assert.match(await text('brief'),/Loop limit/);
    await state('colors','done');await state('report','waiting');await click('undo');await click('confirm');
    await state('colors','withdrawn');assert.deepEqual(await output(),{});
    await click('restart');await click('confirm');
    fail.tasks[1].until='3';fail.tasks[2].schema.summary='integer';
    await edit(fail);await click('run');await phase('Failed');assert.match(await text('brief'),/JSON fields/);
    await state('publish','waiting');assert.equal(await count(),0);
    await click('undo');await click('confirm');
    assert.deepEqual(JSON.parse(await text('results')).withdrawn,['count','colors']);
    await readDoc();await wait('vaultStatus','No document');await saveDoc();await wait('vaultStatus','Version 1');
    await mount({session:'after-failure'});await readDoc();await wait('question','Replace local');await click('confirm');
    await phase('Compensated');assert.deepEqual(await output(),{});await state('colors','withdrawn');
    await state('publish','cancelled');documents.clear();
    await mount();
    const bomb=structuredClone(sample);
    bomb.vars.colors='x'.repeat(2048);bomb.executors.clean=[{op:'replace',find:'x',with:'X'.repeat(320)}];
    await edit(bomb);await click('run');await phase('Failed');assert.match(await text('brief'),/limit exceeded/);
    await state('count','done');await state('report','waiting');
    console.log('PASS malformed plans, script rejection, output validation, loop exhaustion, withdrawal of published results');

    await mount();assert.ok(await at('save').isDisabled());
    await at('read').evaluate(el=>el.click());assert.ok(await at('confirmBox').isHidden());
    await click('read');await click('cancel');assert.equal(await count(),0);
    await readDoc();await wait('vaultStatus','No document');
    await click('step');await phase('Paused');await click('save');await click('cancel');assert.equal(await count(),1);
    await saveDoc();await wait('vaultStatus','acknowledged');
    const first=structuredClone(documents.get(binding.key));assert.equal(first.version,1);
    assert.equal(first.value.log.length,1);
    await mount({session:'b'});await state('colors','ready');await readDoc();await wait('question','Replace local');
    await state('colors','ready');await click('cancel');await state('colors','ready');
    await readDoc();await wait('question','Replace local');await click('confirm');await phase('Paused');
    await state('report','ready');assert.deepEqual(await output(),{colors:'AMBER\nJADE',count:'3'});
    await click('run');await phase('Needs approval');await saveDoc();await wait('vaultStatus','Version 2');
    await mount({project:'two'});await readDoc();await wait('vaultStatus','No document');
    await mount({archive:'replacement'});await readDoc();await wait('vaultStatus','No document');
    await mount({session:'reinstalled'});await nativeReply(await send('read'),false);await wait('vaultStatus','Unconfirmed');
    assert.ok(await at('save').isDisabled());await state('report','waiting');
    await readDoc();await wait('question','Replace local');await click('confirm');await phase('Needs approval');
    assert.ok(!(await at('checked').isChecked()));await state('publish','waiting');
    await at('checked').check();await click('approve');await click('run');await phase('Complete');
    const conflict=await send('save');assert.equal(conflict.arguments.expectedVersion,2);
    const next={...documents.get(binding.key),version:3};documents.set(binding.key,next);
    await nativeReply(conflict);await wait('vaultStatus','Unconfirmed');assert.ok(await at('save').isDisabled());
    assert.deepEqual(documents.get(binding.key),next);assert.equal(await count(),3);
    await readDoc();await wait('question','Replace local');await click('cancel');await phase('Complete');
    const revoked=await send('save');binding.grant=false;await nativeReply(revoked);await wait('vaultStatus','Unconfirmed');
    assert.equal(documents.get(binding.key).version,3);assert.equal(await count(),5);
    console.log('PASS explicit gestures, per-project restore across sessions, archive isolation, reinstall approval, conflicts and revocation');

    await mount();
    for(const corrupt of [
      d=>d.value.format=2,d=>d.version=0,d=>d.value.plan.tasks[0].role='ghost',
      d=>d.value.log[0][1][0].output='forged',d=>d.value.log.push(['approved','report','']),
      d=>d.value.log.push(['batch',[]]),d=>d.value.log.push(['retry','report']),
      d=>d.value.plan.executors.clean=['script'],d=>d.value.log[0][1].reverse(),
      d=>d.value.plan.vars.start='\u202e',d=>d.value.extra=true,d=>d.value.plan.vars.extra='x'.repeat(16000)
    ]){
      const bad=structuredClone(first);corrupt(bad);await reply((await send('read')).id,{value:bad});
      await wait('vaultStatus','Unconfirmed');assert.ok(await at('save').isDisabled());await state('colors','ready');
    }
    await reply((await send('read')).id,{value:{found:false,value:null,version:0}});
    await wait('vaultStatus','No document');await reply((await send('save')).id,{value:{version:2}});
    await wait('vaultStatus','Unconfirmed');assert.ok(await at('save').isDisabled());
    const old=await send('read');await click('lock');await click('confirm');await wait('vaultStatus','closed');
    await reply(old.id,{value:first});await state('colors','ready');assert.ok(await at('confirmBox').isHidden());
    await mount();const stale=await send('read');await reply('88',{value:first});assert.ok(await at('read').isDisabled());
    await reply(stale.id,{error:'revoked'});await wait('vaultStatus','Unconfirmed');
    const fresh=await send('read');await reply(stale.id,{value:first});assert.ok(await at('read').isDisabled());
    await reply(fresh.id,{value:{found:false,version:0,value:null}});await wait('vaultStatus','No document');
    const big=structuredClone(sample);big.vars={...big.vars,a:'字'.repeat(2000),b:'字'.repeat(2000),c:'字'.repeat(2000)};
    await edit(big);await click('save');await wait('vaultStatus','15 KiB');assert.equal(await count(),2);
    await mount({project:'lost-receipt'});await readDoc();await wait('vaultStatus','No document');
    await click('step');await phase('Paused');await page.clock.install();
    const lost=await send('save');
    documents.set(binding.key,{found:true,version:1,value:lost.arguments.value});
    await page.clock.fastForward(61000);await wait('vaultStatus','closed');
    await reply(lost.id,{value:{version:1}});assert.equal(await count(),2);
    await state('colors','ready');assert.ok(await at('save').isDisabled());
    await mount({project:'lost-receipt',session:'verify'});await readDoc();await wait('question','Replace local');await click('confirm');
    await phase('Paused');await state('colors','done');assert.equal(await count(),1);
    console.log('PASS uncertain write is not retried, explicit read after remount verifies the committed batch');
    const timeout=await send('read');await page.clock.fastForward(61000);
    await wait('vaultStatus','closed');await reply(timeout.id,{value:first});assert.ok(await at('read').isDisabled());
    assert.equal(await count(),2);assert.ok(await at('confirmBox').isHidden());
    await mount({native:false});assert.ok(await at('read').isDisabled());assert.ok(await at('save').isDisabled());
    await click('step');await phase('Paused');assert.equal(await count(),0);
    assert.deepEqual(requests,[]);assert.deepEqual(errors,[]);
    console.log(`PASS malformed documents, stale and late replies, UTF-8 request limit, timeout, no bridge, no network · Chromium ${browser.version()} · ${Buffer.byteLength(html)} B`);
  }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
