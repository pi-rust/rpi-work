// node tests/e2e/session-lab.cjs [path/to/rpi-work]
// Offline Chromium, desktop bridge, synthetic data. With a CLI, also check the
// installed component bytes and the complete local TAR lifecycle in a fresh home.
const assert = require('node:assert/strict');
const {execFileSync,spawnSync} = require('node:child_process');
const {createHash} = require('node:crypto');
const {readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');
const tar = execFileSync('python3',[path.join(root,'examples/work-plugin-session-lab/pack.py')]);
const read = file => execFileSync('tar',['-xOf','-',file],{input:tar,encoding:'utf8'});
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
const clients = JSON.parse(read('panels/client.json'));
const slots = {
  compare:['project','session.preview.actions','session.saved.row.actions'],
  presets:['device','model.parameters.sections'],
  report:['project','test.explorer.providers','test.result.actions']
};
assert.equal(manifest.id,'example.session-lab');
assert.equal(manifest.schemaVersion,2);
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.deepEqual(component.actions,{});
assert.deepEqual(component.panels.map(p => p.id),Object.keys(slots));
assert.equal(manifest.contributions.length,8);
const files = {};
for (const {id,slot,entry,protocol} of component.panels) {
  assert.equal(slot,'inspector.tabs');
  assert.equal(protocol,1);
  const [scope,...outlets] = slots[id];
  assert(manifest.contributions.some(c => c.id === id && c.slot === slot && c.scope === scope));
  for (const outlet of outlets) {
    const c = manifest.contributions.find(c => c.slot === outlet && c.scope === scope);
    assert.deepEqual(c.action,{type:'openPanel',target:id});
  }
  // Mirror panels/client.rs for standalone browser runs without a prebuilt CLI.
  const spec = clients[entry];
  const assets = {style:read('panels/'+spec.assets.style)};
  const payload = JSON.stringify(JSON.stringify([read('panels/'+spec.module),assets])).replaceAll('<','\\u003c');
  files[entry] = read('panels/'+entry) + '<script data-work-plugin-client>' +
    '(() => {const [code, assets] = JSON.parse(' + payload +
    "); Object.defineProperty(globalThis, 'workPluginAssets', {value:Object.freeze(Object.assign(Object.create(null), assets))}); const module = document.createElement('script'); module.type = 'module'; module.textContent = code; document.head.append(module);})();</script>";
  assert(Buffer.byteLength(files[entry]) <= 65536);
}
function install(cli) {
  const cwd = mkdtempSync(path.join(require('node:os').tmpdir(),'session-lab-'));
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
    const archive = path.join(cwd,'session-lab.tar');
    writeFileSync(archive,tar);
    const digest = createHash('sha256').update(tar).digest('hex');
    const stored = file => JSON.parse(readFileSync(path.join(env.RPI_WORK_CONFIG_DIR,file),'utf8'));
    assert.equal(ok('list'),'');
    const extra = run('install',archive,'--grant-panel','desktop.sessions.list');
    assert(extra.status > 0,'undeclared grants must be rejected');
    assert.equal(ok('list'),'');
    for (let attempt=0; attempt<2; attempt++) {
      ok('install',archive);
      assert.equal(ok('list').split('\t')[0],manifest.id);
      const {records} = stored('gpui-plugin-archives-v2.json');
      assert.equal(records.length,1);
      const [record] = records;
      assert.equal(record.sha256,digest);
      assert.equal(record.enabled,true);
      assert.deepEqual(record.inspector_grants ?? [],[]);
      assert.equal(record.manifest.id,manifest.id);
      assert.equal(record.manifest.version,manifest.version);
      // Registry serialization adds default fields to UI contributions.
      assert.equal(record.manifest.contributions.length,manifest.contributions.length);
      manifest.contributions.forEach((c,i) => {
        for (const key of Object.keys(c)) assert.deepEqual(record.manifest.contributions[i][key],c[key]);
      });
      const bundle = stored(`gpui-plugin-inspectors/${digest}.json`);
      assert.equal(bundle.sha256,record.inspector_bundle_sha256);
      assert.deepEqual(bundle.files,files);
      ok('remove',manifest.id);
      assert.equal(ok('list'),'');
    }
    console.log(`Session Lab USTAR verified · ${digest} · zero grants, install, remove, reinstall, compiled HTML`);
  } finally { rmSync(cwd,{recursive:true,force:true}); }
}
if (process.argv[2]) install(path.resolve(process.argv[2]));

async function mounted(browser,id,test,legacy=false) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:720}});
  page.setDefaultTimeout(4500);
  const errors = [];
  page.on('pageerror',error => errors.push(error.message));
  page.on('request',request => errors.push(request.resourceType()));
  await page.setContent('<style>body{margin:0}iframe{border:0;width:100%;height:100vh}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage:message => calls.push(message)}}};
  });
  await page.addScriptTag({content:bridge});
  const html = files[component.panels.find(p => p.id === id).entry];
  await page.evaluate(source => workInspectorPanelMount(source),legacy ? html.replace('protocol:1','protocol:0') : html);
  const frame = page.frameLocator('iframe');
  const $ = key => frame.locator('#'+key);
  const click = key => $(key).click();
  const fill = (key,data) => $(key).fill(String(data));
  const text = key => $(key).textContent();
  const value = key => $(key).inputValue();
  const theme = locale => page.evaluate(locale => workInspectorPanelTheme(JSON.stringify({locale,mode:'dark',values:{}})),locale);
  const fit = async () => assert(await frame.locator('body').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await $('title').waitFor();
  if (!legacy) {
    await page.waitForFunction(() => calls.includes('ready'));
    await theme('zh-CN');
    await $('language').filter({hasText:'English'}).waitFor();
    assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme),'dark');
    await click('language');
  }
  assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
  await test({$,click,fill,text,value,fit,frame});
  await $('title').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  await theme('zh-CN');
  await page.evaluate(() => workInspectorPanelEvent(JSON.stringify({type:'result',id:'1',value:'stale'})));
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await text('language'),'中文');
  assert.equal(await text('status'),'');
  for (const field of await frame.locator('textarea').all()) assert.equal(await field.inputValue(),'');
  if (id === 'presets') assert.equal(await $('list').locator('option').count(),3);
  assert.deepEqual(await page.evaluate(() => calls),legacy ? [] : ['ready']);
  assert.deepEqual(errors,[]);
  await page.close();
}

async function compare({$,click,fill,text,value,fit,frame}) {
  await click('compare');
  assert.match(await text('status'),/Enter both/);
  const raw = '<img src="https://example.invalid/" onerror="throw 1">';
  await fill('a','Start\nA\nA\nDone');
  await fill('b',`Start\n${raw}\nA\nDone`);
  await click('compare');
  assert.equal(await text('status'),'3 unchanged · 1 removed · 1 added');
  assert.equal(await frame.locator('.added').textContent(),'+ B2'+raw);
  assert.equal(await frame.locator('img').count(),0);
  await click('filter');
  assert.equal(await frame.locator('#diff div').count(),2);
  await fit();
  await click('language');
  assert.match(await text('status'),/相同 3 行/);
  await click('language');
  await click('swap');
  assert.equal(await text('diff'),'');
  assert.equal(await value('b'),'Start\nA\nA\nDone');
  await click('compare');
  assert.equal(await frame.locator('.removed').textContent(),'− A2'+raw);
  for (const bad of ['\u202eA','x'.repeat(16001),'x\n'.repeat(300)]) {
    await fill('a',bad);
    assert.equal(await text('diff'),'');
    await click('compare');
    assert.match(await text('status'),/Enter both/);
  }
  await fill('a','x\n'.repeat(299)+'x');
  await fill('b',await value('a'));
  await click('compare');
  assert.match(await text('status'),/^300 unchanged/);
  await click('clear');
  assert.equal(await value('a'),'');
  await fill('a','Transient');
}

async function presets({$,click,fill,text,value,fit}) {
  assert.equal(await value('temperature'),'0');
  await $('list').selectOption({index:1});
  await click('load');
  assert.equal(await value('temperature'),'0.7');
  await fill('name','审核 1');
  await fill('temperature',2);
  await fill('topP',0);
  await fill('maxOutputTokens',1000000);
  await click('save');
  await click('save');
  assert.match(await text('status'),/new name/);
  await click('export');
  const json = await value('output');
  assert.deepEqual(JSON.parse(json),{version:1,name:'审核 1',temperature:2,topP:0,maxOutputTokens:1000000});
  await fit();
  for (const [field,bad] of [['temperature',2.1],['topP',-1],['maxOutputTokens',1.1],['maxOutputTokens',1000001],
    ['temperature',''],['temperature','Infinity'],['name','<script>']]) {
    await fill(field,bad);
    assert.equal(await value('output'),'');
    await click('export');
    assert.match(await text('status'),/Check the name/);
    await click('load');
    assert.equal(await value('temperature'),'2');
  }
  await click('remove');
  assert.equal(await $('list').locator('option').count(),3);
  await click('load');
  for (const data of ['not JSON','x'.repeat(2049),json.replace('"version": 1','"version": 2'),
    json.replace('"topP": 0','"topP": "0"'),json.replace('{','{"__proto__":{},')]) {
    await fill('input',data);
    await click('import');
    assert.match(await text('status'),/unchanged/);
    assert.equal(await value('temperature'),'0');
  }
  await fill('input',json);
  await click('import');
  await click('export');
  assert.equal(await value('output'),json);
  await click('language');
  assert.match(await text('status'),/模型设置未改变/);
  await click('language');
  await click('save');
  for (let i=1; i<=16; i++) {
    await fill('name','Draft '+i);
    await click('save');
  }
  assert.match(await text('status'),/limit 16/);
  assert.equal(await $('list').locator('option').count(),19);
}

async function report({$,click,fill,text,value,fit,frame}) {
  const xml = `<?xml version="1.0"?><testsuites tests="4" failures="1" errors="1" skipped="1">
    <testsuite name="Parser"><testcase name="ok"/><testcase name="skip"><skipped/></testcase>
      <testcase classname="View" name="literal" file="src/view.rs" line="17">
        <failure message="Mismatch"><![CDATA[<img src=x onerror="throw 1">]]></failure>
        <system-out>hidden diagnostic</system-out></testcase>
      <testsuite name="nested"><testcase name="timeout"><error type="time">late</error></testcase></testsuite>
    </testsuite></testsuites>`;
  await fill('source',xml);
  await click('parse');
  assert.equal(await text('status'),'Total 4 · Passed 1 · Failed 1 · Errors 1 · Skipped 1');
  assert.match(await text('failures'),/Parser › View › literal/);
  assert.match(await text('failures'),/src\/view.rs:17/);
  assert.match(await text('failures'),/<img src=x/);
  assert.doesNotMatch(await text('failures'),/hidden diagnostic/);
  assert.equal(await frame.locator('img').count(),0);
  await fill('search','TIMEOUT');
  assert.equal(await frame.locator('article').count(),1);
  assert.match(await text('failures'),/#4 · Error · Parser \/ nested/);
  await fill('search','view.rs:17');
  await click('language');
  assert.match(await text('status'),/跳过 1/);
  assert.equal(await value('search'),'view.rs:17');
  await fit();
  await click('language');
  for (const [bad,error] of [
    [xml.replace('tests="4"','tests="5"'),/disagree/],
    ['<!DOCTYPE x [<!ENTITY e SYSTEM "https://example.invalid/">]>'+xml,/Expected/],
    ['<testsuite><testcase name="danger"><failure>&#x202e;txt</failure></testcase></testsuite>',/Expected/],
    ['<testsuite><testcase name="missing" status="failed"/></testsuite>',/Expected/],
    ['<testsuite><testcase name="missing" result="error"/></testsuite>',/Expected/],
    ['<testsuite><testcase name="missing">failed</testcase></testsuite>',/Expected/],
    ['<testsuite name="'+'x'.repeat(513)+'"><testcase name="large"/></testsuite>',/Check size/],
    ['<testsuite><testcase name="bad"><failed/></testcase></testsuite>',/Expected/],
    ['<testsuite><testcase name="bad">',/Expected/],['<testsuite/>',/Expected/],
    ['<testsuite>'+'<testcase name="ok"/>'.repeat(1001)+'</testsuite>',/Check size/],
    ['<testsuite>'.repeat(13)+'</testsuite>'.repeat(13),/Check size/],['x'.repeat(262145),/Check size/]
  ]) {
    await fill('source',bad);
    assert.equal(await text('failures'),'');
    await click('parse');
    assert.match(await text('status'),error);
    assert(await $('results').isHidden());
  }
  await fill('source','<testsuite><testcase name="done" status="run" result="completed"/></testsuite>');
  await click('parse');
  assert.match(await text('status'),/Passed 1/);
  assert(await $('results').isHidden());
}
(async () => {
  const browser = await chromium.launch();
  try {
    await mounted(browser,'compare',compare);
    await mounted(browser,'presets',presets);
    await mounted(browser,'report',report);
    await mounted(browser,'compare',async ({fill,click,text}) => {
      await fill('a','A'); await fill('b','B'); await click('compare');
      assert.match(await text('status'),/1 removed/);
    },true);
    console.log(`Session Lab passed · offline Chromium ${browser.version()} · 3 panels, no requests or host calls`);
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
