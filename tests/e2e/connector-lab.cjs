// node tests/e2e/connector-lab.cjs [path/to/rpi-work]
const assert = require('node:assert/strict');
const {execFileSync,spawnSync} = require('node:child_process');
const {createHash} = require('node:crypto');
const {readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const pack = () => execFileSync('python3',[path.join(root,'examples/work-plugin-connector-lab/pack.py')]);
const tar = pack();
assert(tar.equals(pack()));
const read = file => execFileSync('tar',['-xOf','-',file],{input:tar,encoding:'utf8'});
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
assert.deepEqual(Object.keys(manifest).sort(),['contributions','engines','id','name','schemaVersion','version']);
assert.equal(manifest.id,'example.connector-lab');
assert.equal(manifest.schemaVersion,2);
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.deepEqual(component.actions,{});
assert.equal(component.panels.length,1);
const [{slot,entry,protocol,id}] = component.panels;
assert.equal(protocol,1);
assert.equal(slot,'inspector.tabs');
assert.equal(manifest.contributions.length,1);
assert(manifest.contributions.every(c => c.scope === 'device' && c.id === id && c.slot === slot && !c.action));
const client = JSON.parse(read('panels/client.json'))[entry];
assert.deepEqual(client,{module:'client/panel.mjs'});
const moduleSource = read('panels/'+client.module);
assert(moduleSource.startsWith(readFileSync(path.join(root,'crates/foundation/work-plugin-api/sdk/connectors.mjs'),'utf8')));
// Same serialization as work-plugin-api/src/panels/client.rs. Compare to the CLI when supplied.
const payload = JSON.stringify(JSON.stringify([moduleSource,{}])).replaceAll('<','\\u003c');
const html = read('panels/'+entry) + '<script data-work-plugin-client>' +
  '(() => {const [code, assets] = JSON.parse(' + payload +
  "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
assert(Buffer.byteLength(html) <= 64 * 1024);
function install(cli) {
  const cwd = mkdtempSync(path.join(require('node:os').tmpdir(),'connector-lab-'));
  const env = {PATH:process.env.PATH,TMPDIR:cwd};
  const run = (...args) => spawnSync(cli,args,{cwd,env,encoding:'utf8',timeout:30000,stdio:['ignore','pipe','pipe']});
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
    const archive = path.join(cwd,'connector-lab.tar');
    writeFileSync(archive,tar);
    const digest = createHash('sha256').update(tar).digest('hex');
    const stored = file => JSON.parse(readFileSync(path.join(env.RPI_WORK_CONFIG_DIR,file),'utf8'));
    assert.equal(ok('list'),'');
    assert(run('install',archive,'--grant-panel','desktop.network.get').status > 0);
    assert.equal(ok('list'),'');
    for (let attempt=0; attempt<2; attempt++) {
      ok('install',archive);
      assert.equal(ok('list').split('\t')[0],manifest.id);
      const {records} = stored('gpui-plugin-archives-v2.json');
      assert.equal(records.length,1);
      assert.equal(records[0].sha256,digest);
      assert.deepEqual(records[0].inspector_grants ?? [],[]);
      const bundle = stored(`gpui-plugin-inspectors/${digest}.json`);
      assert.equal(bundle.sha256,records[0].inspector_bundle_sha256);
      assert.deepEqual(bundle.files,{[entry]:html});
      ok('remove',manifest.id);
      assert.equal(ok('list'),'');
    }
    console.log('Connector Lab CLI verified · extra grant refused, install, compiled HTML, remove, reinstall');
  } finally { rmSync(cwd,{recursive:true,force:true}); }
}
if (process.argv[2]) install(path.resolve(process.argv[2]));

async function verify(browser, legacy = false) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:720}});
  page.setDefaultTimeout(4500);
  const errors = [];
  page.on('pageerror',error => errors.push(error.message));
  page.on('request',request => errors.push(request.resourceType()));
  await page.clock.install({time:new Date('2026-01-01T00:00:00Z')});
  await page.clock.pauseAt(new Date('2026-01-01T00:00:01Z'));
  await page.setContent('<style>body{margin:0}iframe{border:0;width:100%;height:100vh}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage:message => calls.push(message)}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(source => workInspectorPanelMount(source),legacy ? html.replace('protocol:1','protocol:0') : html);
  const frame = page.frameLocator('iframe');
  const $ = key => frame.locator('#'+key);
  const click = key => $(key).click();
  const text = key => $(key).textContent();
  const pick = (key,value) => $(key).selectOption(value);
  const fit = async () => assert(await frame.locator('body').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const theme = locale => page.evaluate(locale => workInspectorPanelTheme(JSON.stringify({locale,mode:'dark',values:{}})),locale);
  await $('title').filter({hasText:'Connector Lab'}).waitFor();
  if (legacy) {
    await page.clock.fastForward(1000);
    assert(await $('grant').isDisabled());
    assert(await $('confirm').isDisabled());
    assert.deepEqual(await page.evaluate(() => calls),[]);
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  await page.waitForFunction(() => calls.includes('ready'),null,{polling:50});
  assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
  assert.equal(await frame.locator('input,textarea,form,a').count(),0);
  assert.equal(await $('service').locator('option').count(),31);
  await theme('zh-CN');
  await $('language').filter({hasText:'English'}).waitFor();
  assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme),'dark');
  assert.match(await text('notice'),/仅显示合成计数/);
  assert(await $('summary').isDisabled());
  await fit();
  await click('language');
  await click('grant');
  assert(await $('breakdown').isDisabled());
  await click('summary');
  await click('query');
  assert.equal(await text('receipt'),'Awaiting local review');
  await click('confirm');
  assert(await $('confirm').isDisabled());
  assert.equal(await text('receipt'),'Sample preview only\nPull requests · 12');
  await pick('account','B');
  assert.equal(await text('receipt'),'');
  assert.equal(await text('status'),'No sample access');
  await pick('scope','breakdown');
  await pick('duration','300000');
  await click('grant');
  await click('breakdown');
  await click('confirm');
  assert.equal(await text('receipt'),'Sample preview only\nPull requests · 13\nAwaiting review · 4');
  await click('summary');
  await click('summary');
  assert(await $('summary').isDisabled());
  assert.match(await text('rate'),/0\/3.*Next slot/);
  await pick('history','0');
  await click('query');
  await fit();
  await click('language');
  assert.equal(await text('receipt'),'仅样本预览\n拉取请求 · 13\n待评审 · 4');
  await pick('account','A');
  assert.equal(await text('receipt'),'仅样本预览\n拉取请求 · 12');
  await page.clock.fastForward(30000);
  assert.equal(await text('status'),'已过期');
  assert.equal(await text('receipt'),'');
  assert(await $('query').isDisabled());
  await pick('account','B');
  assert(await $('summary').isDisabled());
  await page.clock.fastForward(30000);
  assert(await $('summary').isEnabled());
  await click('revoke');
  assert.equal(await text('receipt'),'');
  assert.equal(await text('status'),'已撤权');
  await click('link');
  assert(await $('grant').isDisabled());
  await click('link');
  assert.equal(await text('status'),'未授权');
  for (const [service,metric] of [['wecom','通知 · 25'],['langfuse','追踪记录 · 22']]) {
    await pick('service',service);
    assert(await $('confirm').isDisabled());
    await click('grant');
    await click('summary');
    await click('confirm');
    assert.equal(await text('receipt'),`仅样本预览\n${metric}`);
  }
  await click('auditText');
  assert.equal(await text('audit'),'已授权待本地确认仅样本预览');
  await fit();
  await $('title').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  await theme('en');
  await page.evaluate(() => workInspectorPanelEvent(JSON.stringify({type:'result',id:'1',value:'stale'})));
  await page.clock.fastForward(60000);
  assert.equal(await text('status'),'面板已关闭');
  assert(await $('grant').isDisabled());
  for (const key of ['receipt','history','audit']) assert.equal(await text(key),'');
  assert.deepEqual(await page.evaluate(() => calls),['ready']);
  assert.deepEqual(errors,[]);
  console.log(`Connector Lab offline Chromium verified · ${Buffer.byteLength(html)} bytes, 31 choices, 0 requests, 0 host actions`);
}
(async () => {
  const browser = await chromium.launch();
  try { await verify(browser,true); await verify(browser); } finally { await browser.close(); }
})().catch(error => {console.error(error);process.exitCode = 1;});
