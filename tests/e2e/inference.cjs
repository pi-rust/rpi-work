// node tests/e2e/inference.cjs [path/to/rpi-work]
// Offline only. The real sandbox bridge terminates at a scripted host in memory.
const assert = require('node:assert/strict');
const {execFileSync,spawnSync} = require('node:child_process');
const {createHash} = require('node:crypto');
const {readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const pack = () => execFileSync('python3',[path.join(root,'examples/work-plugin-inference/pack.py')]);
const tar = pack();
assert.deepEqual(pack(),tar);
const read = name => execFileSync('tar',['-xOf','-',name],{input:tar,encoding:'utf8'});
const plugin = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const html = read('panels/inference.html');
assert.equal(plugin.id,'example.inference');
assert.equal(plugin.engines.work,'>=0.1.94, <0.2.0');
assert.equal(plugin.id,component.id);
assert.equal(plugin.version,component.version);
assert.deepEqual(plugin.contributions.map(c => [c.scope,c.slot]),[['project','inspector.tabs'],['project','project.row.menu']]);
assert.deepEqual(plugin.contributions[1].action,{type:'openPanel',target:component.panels[0].id});
assert.equal(component.panels[0].protocol,1);
assert.equal(component.panels[0].entry,'inference.html');
assert(Buffer.byteLength(html) <= 65536);
const actions = {catalog:'capabilities',start:'stream',read:'read',cancel:'cancel'};
assert.deepEqual(component.actions,Object.fromEntries(Object.entries(actions).map(([name,op]) =>
  [name,{capability:`desktop.models.${op}`,localOnly:true}])));

function install(cli) {
  const cwd = mkdtempSync(path.join(require('node:os').tmpdir(),'inference-install-'));
  const env = {PATH:process.env.PATH,TMPDIR:cwd};
  function run(...args) { return spawnSync(cli,args,{cwd,env,timeout:30000,encoding:'utf8'}); }
  function ok(...args) {
    const result = run(...args);
    assert.equal(result.status,0,result.error?.message ?? result.stderr);
    return result.stdout;
  }
  try {
    for (const key of ['HOME','RPI_WORK_CONFIG_DIR','RPI_WORK_DATA_DIR','RPI_CODING_AGENT_DIR','RPI_HOME',
      'XDG_CACHE_HOME','XDG_DATA_HOME','XDG_CONFIG_HOME','XDG_STATE_HOME']) {
      env[key] = path.join(cwd,key);
      mkdirSync(env[key],{mode:0o700});
    }
    const archive = path.join(cwd,'inference.tar');
    writeFileSync(archive,tar);
    const digest = createHash('sha256').update(tar).digest('hex');
    const stored = file => JSON.parse(readFileSync(path.join(env.RPI_WORK_CONFIG_DIR,file),'utf8'));
    assert.equal(ok('list'),'');
    const grants = Object.values(component.actions).map(a => a.capability).sort();
    const grantArgs = items => items.flatMap(g => ['--grant-panel',g]);
    for (const invalid of [[],grants.slice(1),[...grants,'desktop.sessions.list']]) {
      assert(run('install',archive,...grantArgs(invalid)).status > 0);
      assert.equal(ok('list'),'');
    }
    ok('install',archive,...grantArgs(grants));
    const [record] = stored('gpui-plugin-archives-v2.json').records;
    assert.deepEqual(record.inspector_grants,grants);
    assert.equal(record.sha256,digest);
    assert.equal(record.enabled,true);
    assert.deepEqual(stored(`gpui-plugin-inspectors/${digest}.json`).files,{'inference.html':html});
    ok('remove',plugin.id);
    assert.equal(ok('list'),'');
  } finally { rmSync(cwd,{recursive:true,force:true}); }
}
if (process.argv[2]) install(path.resolve(process.argv[2]));

async function exercise(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:760}});
  const errors = [];
  page.on('pageerror',error => errors.push(error.message));
  page.on('request',request => errors.push(request.resourceType()));
  page.setDefaultTimeout(4000);
  await page.clock.install();
  await page.setContent('<style>body{margin:0}iframe{border:0;width:100%;height:100vh}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage:message => {
      calls.push(message === 'ready' ? message : JSON.parse(message));
    }}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(source => workInspectorPanelMount(source),html);
  const frame = page.frameLocator('iframe');
  const $ = key => frame.locator('#'+key);
  const click = key => $(key).click();
  const fill = (key,value) => $(key).fill(String(value));
  const status = text => $('status').filter({hasText:text}).waitFor();
  const fit = async () => assert(await frame.locator('body').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const counts = () => page.evaluate(() => calls.length);
  let index = 1;
  async function take(action,args) {
    await page.waitForFunction(i => calls.length > i,index);
    const call = await page.evaluate(i => calls[i],index++);
    assert.deepEqual(call,{id:String(index-1),action,arguments:args});
    return call.id;
  }
  const reply = (id,value,error) => page.evaluate(result => workInspectorPanelReply(JSON.stringify(result)),{id,value,error});
  const theme = locale => page.evaluate(locale => workInspectorPanelTheme(JSON.stringify({locale,mode:'dark',values:{}})),locale);
  const tick = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await status('Enter budgets');
  assert.deepEqual(await page.evaluate(() => calls),['ready']);
  assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
  await theme('zh-CN');
  await status('每次请求');
  await click('language');
  await status('Enter budgets');
  await click('load');
  await reply(await take('catalog',{}),null,'private denial');
  await status('Catalog unavailable');
  const base = {provider:'sample',id:'small',text:true,reasoning:false,contextWindow:2048,maxTokens:128};
  const revision = 'b'.repeat(64);
  const catalog = {revision,truncated:true,models:[base,{...base,id:'large',reasoning:true},
    {...base,id:'unknown',text:null},{...base,id:'narrow',contextWindow:512}]};
  const prompt = 'Draw a blue circle. 鱼';
  const stream = '11111111-2222-3333-4444-555555555555';
  const expected = {revision,model:{provider:'sample',id:'large'},prompt,maxOutputTokens:64,maxTotalTokens:1024,maxCostMicros:1200};
  const cards = frame.locator('article');
  const choose = () => cards.last().locator('input[type=radio]').check();
  async function load() {
    await click('load');
    await reply(await take('catalog',{}),catalog);
    await status('Choose a model');
    assert(await $('preview').isDisabled());
    assert.equal(await frame.locator('input:checked[type=radio]').count(),0);
  }
  await fill('total',1024);
  await fill('out',64);
  await fill('prompt',prompt);
  await load();
  assert.equal(await cards.count(),2);
  assert.match(await $('catalogInfo').textContent(),/truncated/);
  for (const [i,input] of ['2','1'].entries()) {
    const pair = cards.nth(i).locator('input[type=text]');
    await pair.first().fill(input);
    await pair.last().fill('2');
  }
  await choose();
  await click('preview');
  await status('Check the prompt');
  await fill('cost',1000);
  await click('preview');
  assert.match(await cards.last().textContent(),/1088 Over cap/);
  await fill('cost',1200);
  assert.match(await cards.first().textContent(),/2048 Over cap/);
  assert.doesNotMatch(await cards.last().textContent(),/Over cap/);
  await fit();
  await click('preview');
  assert.match(await $('details').textContent(),/1088/);
  assert((await $('details').textContent()).includes(prompt));
  assert(await $('prompt').isDisabled());
  await $('confirm').evaluate(el => el.click());
  await tick();
  assert.equal(await counts(),index);
  await page.clock.fastForward(31000);
  await status('Expired');
  assert.equal(await counts(),index);
  await $('reasoning').check();
  async function start() {
    await load();
    assert.equal(await cards.count(),1);
    await choose();
    await click('preview');
    assert.equal(await counts(),index);
    await click('confirm');
    return take('start',expected);
  }
  await reply(await start(),null,'private denial');
  await status('Denied or failed');
  assert(!((await frame.locator('body').textContent()).includes('private denial')));
  const late = await start();
  await click('cancel');
  await status('Stopped locally');
  await reply(late,{stream});
  await reply(await take('cancel',{stream}),{cancelled:true});
  await reply(await start(),{stream});
  const first = await take('read',{stream,offset:0});
  await reply(first,{delta:'鱼',offset:3,error:null,done:false,usage:null});
  const unsafe = '<img src=x onerror="throw 1">';
  const last = await take('read',{stream,offset:3});
  await reply(last,{delta:unsafe,offset:3+unsafe.length,error:null,done:true,usage:{inputTokens:4,outputTokens:2,costMicros:8}});
  await status('Completed');
  assert.equal(await $('answer').textContent(),'鱼'+unsafe);
  assert.equal(await frame.locator('img').count(),0);
  await theme('zh-CN');
  await status('已完成');
  assert.match(await $('status').textContent(),/4 \/ 2 · 8/);
  await fit();
  await click('language');
  await reply(await start(),{stream});
  const old = await take('read',{stream,offset:0});
  await $('prompt').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  await reply(await take('cancel',{stream}),{cancelled:true});
  await reply(old,{delta:'late',offset:4,error:null,done:true,usage:null});
  await theme('zh-CN');
  await tick();
  await status('Waiting for the desktop host');
  assert.equal(await $('prompt').inputValue(),'');
  assert.equal(await $('answer').textContent(),'');
  assert(await $('load').isDisabled());
  assert.equal(await counts(),index);
  assert.deepEqual(errors,[]);
  await page.close();
}
(async () => {
  const browser = await chromium.launch();
  try { await exercise(browser); }
  finally { await browser.close(); }
  console.log('Inference offline sandbox passed');
})().catch(error => { console.error(error); process.exitCode = 1; });
