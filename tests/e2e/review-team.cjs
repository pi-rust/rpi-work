// node tests/e2e/review-team.cjs — synthetic samples in the packed desktop sandbox.
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {readFileSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('node:module').createRequire(require.resolve('../../tools/package.json'))('playwright');
const root = path.resolve(__dirname,'../..');
const example = path.join(root,'examples/work-plugin-review-team');
const archive = execFileSync('python3',[path.join(example,'pack.py')]);
const tar = (...args) => execFileSync('tar',args,{input:archive,encoding:'utf8'});
const read = name => tar('-xOf','-',name);
assert.deepEqual(tar('-tf','-').trim().split('\n'),['plugin.json','panels/component.json','panels/review.html']);
const manifest = JSON.parse(read('plugin.json'));
const component = JSON.parse(read('panels/component.json'));
assert.equal(manifest.schemaVersion,2);
assert.equal(manifest.id,'example.review-team');
assert.deepEqual(manifest.engines,{work:'>=0.1.94, <0.2.0'});
assert.deepEqual(Object.keys(manifest).sort(),['contributions','engines','id','name','schemaVersion','version']);
assert.equal(component.schemaVersion,1);
assert.equal(component.id,manifest.id);
assert.equal(component.version,manifest.version);
assert.deepEqual(component.actions,{});
assert.equal(component.panels.length,1);
assert.equal(manifest.contributions.length,2);
const [panel] = component.panels;
assert.equal(panel.slot,'inspector.tabs');
assert.equal(panel.protocol,1);
assert(manifest.contributions.every(c => c.type === 'ui' && c.scope === 'project'));
assert(manifest.contributions.some(c => c.id === panel.id && c.slot === panel.slot));
assert(manifest.contributions.some(c => c.slot === 'project.row.menu' && c.action.type === 'openPanel' && c.action.target === panel.id));
const html = read(`panels/${panel.entry}`);
assert(Buffer.byteLength(html) <= 64*1024);
assert(html.includes(readFileSync(path.join(root,'crates/foundation/work-plugin-api/sdk/agents.mjs'),'utf8')));
assert(html.includes(readFileSync(path.join(example,'panels/rules.mjs'),'utf8')));
const bridge = readFileSync(path.join(root,'apps/work-desktop/src/plugins/panel_bridge.js'),'utf8');

async function mount(browser) {
  const page = await browser.newPage({offline:true,locale:'en-US',viewport:{width:320,height:720}});
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('request',req => errors.push(req.resourceType()));
  page.on('pageerror',e => errors.push(e.message));
  await page.setContent('<style>body{margin:0}iframe{width:100%;height:100vh;border:0}</style>');
  await page.evaluate(() => {
    window.calls = [];
    window.webkit = {messageHandlers:{workInspectorPanel:{postMessage:value => calls.push(value)}}};
  });
  await page.addScriptTag({content:bridge});
  await page.evaluate(source => workInspectorPanelMount(source),html);
  await page.waitForFunction(() => calls.includes('ready'));
  assert.equal(await page.locator('iframe').getAttribute('sandbox'),'allow-scripts');
  const frame = page.frameLocator('iframe');
  const $ = id => frame.locator('#'+id);
  const state = (role,s) => frame.locator(`#job[data-role="${role}"][data-state="${s}"]`).waitFor();
  const fit = async () => assert(await frame.locator('body').evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const clean = async () => {
    assert.deepEqual(await page.evaluate(() => calls),['ready']);
    assert.deepEqual(errors,[]);
  };
  return {page,frame,$,state,fit,clean};
}
async function run(browser) {
  const {page,frame,$,state,fit,clean} = await mount(browser);
  const click = id => $(id).click();
  const text = id => $(id).textContent();
  async function submit(role,raw) {
    await $('role').selectOption(role);
    await $('source').fill('');
    if (raw === undefined) await click('example');
    else await $('source').fill(raw);
    await $('confirmed').check();
    await click('enqueue');
  }
  async function reject(role,raw,error) {
    await submit(role,raw);
    assert.match(await text('notice'),error);
    assert.equal(await $('source').inputValue(),raw);
    assert(await $('job').isHidden());
  }
  async function finish(role) {
    await state(role,'approval');
    await click('approve');
    await state(role,'completed');
    await fit();
    return text('report');
  }
  async function release() {
    await click('release');
    assert.equal(await text('report'),'');
    assert.equal(await text('input'),'');
    assert.equal(await $('source').inputValue(),'');
    assert(await $('editor').isVisible());
  }
  assert.equal(await $('role').locator('option').count(),10);
  await fit();
  await $('source').fill('one');
  await $('confirmed').check();
  await $('source').fill('two');
  await click('enqueue');
  assert.match(await text('notice'),/redaction box/);
  await reject('code','  ',/non-empty/);
  await reject('code','x'.repeat(181),/limits/);
  await reject('code',Array(31).fill('ok').join('\n'),/limits/);
  await reject('code',Array(9).fill('a'.repeat(180)).join('\n'),/limits/);
  for (const invalid of ['token','a@invalid','https://invalid','abc\u202edef','12345678']) {
    await reject('code',invalid,/Remove/);
  }
  const examples = [
    ['code',/1\/3 lines flagged\nL2 · resolve work marker/],
    ['sql',/Source · stock\n2 columns · item, qty\nKeep rows where qty > 2\nSort · qty DESC\nAt most 5 rows/],
    ['docs',/3 headings[\s\S]*L3 H3 Build · skipped level[\s\S]*L4 H2 Build · duplicate/],
    ['logs',/store \/ TIMEOUT ×2 \(L2, L3\).*Review latency/],
    ['notes',/\[DocB L3\] 2\/2 · Clear build cache\n\[DocA L2\] 1\/2/],
    ['plan',/Span 5 days · Work 6 task-days\nCritical path · design → write/],
    ['stats',/Count 4 · Range -2 … 8\nSum 12.000 · Mean 3.000\nMedian 3.0000/],
    ['web',/All terms · 2 source labels\n\[PageA L2\].*\n\[PageC L4\]/],
    ['ui',/Contrast 4.478:1\nAA normal .*fail\nAA large .*pass/]
  ];
  for (const [role,expected] of examples) {
    await submit(role);
    const result = await finish(role);
    assert.match(result,expected);
    assert.match(await text('trace'),/Awaiting approval.*Queued.*Running.*Completed/);
    await release();
  }
  for (const [role,raw,error] of [
    ['sql','SELECT * FROM stock; SELECT * FROM qty',/format/],['sql','UPDATE stock SET qty = 2',/format/],
    ['sql','SELECT count(qty) FROM stock',/format/],['docs','plain text',/format/],
    ['tests','a SKIP 0',/PASS/],['tests','a PASS 1\na FAIL 2',/unique/],['tests','a PASS 1\nb SKIP 1',/PASS/],
    ['logs','INFO store TIMEOUT',/format/],['notes','question only',/format/],
    ['plan','app 1 later\nlater 1 -',/earlier/],['plan','app 366 -',/earlier/],
    ['stats','1,,3',/format/],['stats','1e5',/format/],['stats','1000001',/format/],
    ['web','query\nno excerpt label',/row/],['ui','#zzz #FFFFFF',/format/]
  ]) await reject(role,raw,error);
  await submit('tests');
  await state('tests','approval');
  assert(await $('takeOver').isHidden());
  await click('approve');
  await state('stats','approval');
  assert.match(await text('report'),/Pass rate · 2\/3 \(66.7%\)\nSkipped 1 · Sum 60 ms\nFailed 1 · L2 merge/);
  assert.equal(await text('input'),'10,\n40,\n10');
  await page.evaluate(() => workInspectorPanelEvent(JSON.stringify({type:'approve',step:1})));
  await page.evaluate(() => workInspectorPanelTheme(JSON.stringify({mode:'dark',locale:'zh-CN'})));
  await $('title').filter({hasText:'离线评审组'}).waitFor();
  assert.equal(await frame.locator('html').evaluate(el => el.style.colorScheme),'dark');
  assert.match(await text('report'),/通过率/);
  assert.match(await finish('stats'),/失败 1 · L2 merge[\s\S]*均值 20.000\n中位数 10.0000/);
  assert.match(await text('trace'),/已交接.*Y08.*待审批.*已完成/);
  await click('language');
  assert.match(await text('report'),/Mean 20.000/);
  await release();
  await submit('tests','one PASS 7\ntwo FAIL 9');
  await click('approve');
  await state('stats','approval');
  await click('takeOver');
  await state('stats','manual');
  await $('replacement').fill('token');
  await $('manualCheck').check();
  await click('supply');
  assert.match(await text('notice'),/Remove/);
  const manual = '<img src="blocked"> inspect both timings';
  await $('replacement').fill(manual);
  assert.equal(await $('manualCheck').isChecked(),false);
  await click('language');
  assert.equal(await $('replacement').inputValue(),manual);
  await $('manualCheck').check();
  await click('supply');
  await state('stats','completed');
  assert.match(await text('report'),/累计 16 ms[\s\S]*人工结果/);
  assert((await text('report')).endsWith(manual));
  assert.equal(await frame.locator('img').count(),0);
  await click('language');
  const other = await mount(browser);
  assert(await other.$('job').isHidden());
  assert.equal(await other.$('source').inputValue(),'');
  assert.equal(await other.$('report').textContent(),'');
  await other.clean();
  await other.page.close();
  await release();
  await submit('tests',Array.from({length:30},(_,i) => `t${i} PASS 999999`).join('\n'));
  await click('approve');
  assert.match(await finish('stats'),/Count 30[\s\S]*Mean 999999.000/);
  await release();
  for (const [role,raw,expected] of [
    ['code','data  \n'+'a'.repeat(81),/L1 · trim end\nL2 · wrap \(81\)/],
    ['sql','SELECT * FROM demo',/All columns\nOrder unspecified\nNo row limit/],
    ['web','blue green\nA | Green only',/No matching evidence/],
    ['notes','审批\nGuide | 先审批再提交',/\[Guide L2\] 1\/1/],
    ['docs','# Main\n## Goal',/2 headings\nL1 H1 Main\n  L2 H2 Goal/],
    ['logs','WARN sample TIMEOUT\nERROR sample RETRY',/^sample \/ RETRY .*Errors 1 .*Review retry counts/],
    ['plan','a 1 -\nb 3 a\nc 6 -',/Span 6 days · Work 10 task-days\nCritical path · c/],
    ['stats','-0.5, 4.625',/Median 2.0625/],
    ['stats','1.001, 1',/Mean 1.001\nMedian 1.0005/],
    ['stats','-1.001, -1',/Mean -1.001\nMedian -1.0005/],
    ['ui','#000000 #ffffff',/21.000:1[\s\S]*normal .*pass/]
  ]) {
    await submit(role,raw);
    assert.match(await finish(role),expected);
    await release();
  }
  await submit('tests');
  await click('approve');
  await state('stats','approval');
  await click('cancel');
  await state('stats','cancelled');
  assert.equal(await text('input'),'');
  assert.equal(await text('report'),'');
  await release();
  await submit('code','draft');
  await click('takeOver');
  await $('replacement').fill('clear this');
  await $('title').evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  assert.equal(await $('replacement').inputValue(),'');
  assert.equal(await text('input'),'');
  assert.equal(await text('report'),'');
  assert(await $('enqueue').isDisabled());
  assert.match(await text('notice'),/Expired/);
  await clean();
  await page.close();
}
(async () => {
  const browser = await chromium.launch();
  try {
    await run(browser);
    console.log(`Review Team · offline Chromium ${browser.version()} · ${Buffer.byteLength(html)} bytes · Y01–10, validation, approval, handoff, takeover, isolation, teardown, zero requests and action calls`);
  } finally { await browser.close(); }
})().catch(error => {console.error(error);process.exitCode = 1;});
