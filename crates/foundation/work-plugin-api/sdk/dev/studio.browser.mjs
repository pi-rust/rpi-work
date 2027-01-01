import test from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {digest, inspect, prepareInspector, source} from './archive.mjs';
import {scaffold} from './scaffold.mjs';
import {serve} from './server.mjs';
import {studioOptions} from './studio-server.mjs';

const {chromium} = createRequire(new URL('../../../../../tools/package.json', import.meta.url))('playwright');
const host = '1.0.0', plugin = 'example.studio';
function fixture(bytes, version) {
  if (version !== host || bytes.includes('unknown.slot')) throw new Error('rejected');
  return {host, plugin, version:host, target:'fixture', requires:'>=1.0.0', archiveBytes:bytes.length,
    schemaVersion:2, slots:[{id:'hello',slot:'inspector.tabs',scope:'project'}], nested:{}, dependencies:[], external:[],
    actions:{notify:{capability:'desktop.notify'}}, panels:[{id:'hello',slot:'inspector.tabs',scope:'project',bytes:10,
      html:'<script>throw Error("unexpected execution")</script>'}]};
}

test('Studio edits and downloads drafts, rejects late validation and clears mock grants on replacement', async t => {
  const base = mkdtempSync(join(tmpdir(),'studio-browser-'));
  t.after(() => rmSync(base,{recursive:true,force:true}));
  const dir = join(base,'panel');
  scaffold(dir,plugin,host);
  const file = join(dir,'plugin.json'), original = readFileSync(file,'utf8');
  const parser = process.env.WORK_SDK_CONTRACT === '1' ? inspect : fixture;
  if (process.env.WORK_SDK_CONTRACT === '1') prepareInspector();
  const server = await serve(source(dir), bytes => parser(bytes,host), 0, studioOptions([host,'0.9.0'],parser));
  t.after(server.close);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({locale:'en-US',viewport:{width:390,height:780}});
  page.setDefaultTimeout(6500);
  const errors = [];
  page.on('pageerror',error => errors.push(error.message));
  await page.route('**/*',route => {
    if (route.request().url().startsWith(server.url)) return route.continue();
    errors.push('external request');
    return route.abort();
  });
  const click = name => page.getByRole('button',{name,exact:true}).click();
  const visible = text => page.getByText(text,{exact:true}).first().waitFor();
  await page.goto(server.url);
  await visible('0.9.0');
  await visible('Failed');
  assert.equal(await page.locator('iframe').count(),0);
  await click('Slots');
  await page.getByRole('searchbox').fill('inspector.tabs');
  await visible('hello (project)');
  await click('Manifest & playground');
  await page.getByLabel('Template',{exact:true}).selectOption('card');
  await click('Load template');
  await visible('60%');
  const area = page.locator('textarea');
  await area.fill('{');
  await visible('Invalid or oversized JSON');
  await area.fill(original.replace('inspector.tabs','unknown.slot'));
  await click('Validate draft');
  await visible('Draft rejected. Check host, slots and bundled files.');
  await page.locator('input[type=file]').setInputFiles(file);
  await visible('Unverified draft');
  let release, started;
  const delay = new Promise(resolve => { release = resolve; });
  const intercepted = new Promise(resolve => { started = resolve; });
  await page.route('**/validate',async route => {
    const response = await route.fetch();
    started();
    await delay;
    await route.fulfill({response});
  },{times:1});
  await click('Validate draft');
  await intercepted;
  await area.fill('{');
  const delivered = page.waitForResponse('**/validate');
  release();
  await delivered;
  await visible('Invalid or oversized JSON');
  assert.equal(await page.getByRole('button',{name:'Download plugin.json'}).isDisabled(),true);
  const edited = JSON.parse(original);
  edited.name = '<img src=x onerror="throw Error()">';
  await area.fill(JSON.stringify(edited));
  await click('Validate draft');
  await visible('Draft accepted');
  const download = page.waitForEvent('download');
  await click('Download plugin.json');
  assert.deepEqual(JSON.parse(readFileSync(await (await download).path())),edited);
  assert.equal(readFileSync(file,'utf8'),original);
  assert.equal(await page.locator('img').count(),0);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),true);
  await click('Permissions & events');
  await click('Probe');
  await visible('Denied');
  const grant = page.getByLabel('desktop.notify');
  await grant.check();
  await click('Probe');
  await visible('Allowed');
  await click('Emit theme');
  await visible('theme');
  assert.equal(await page.locator('section').last().locator('tbody tr').count(),1);
  await grant.uncheck();
  await click('Probe');
  await visible('Denied');
  await grant.check();
  const next = join(base,'new.json');
  writeFileSync(next,original);
  renameSync(next,file);
  await page.locator('header output').getByText(/#2$/).waitFor();
  assert.equal(await grant.isChecked(),false);
  await click('Release');
  await click('Run plugin tests');
  await visible('revoked');
  await visible('Failed');
  assert.deepEqual(errors,[]);
  const zh = await browser.newPage({locale:'zh-CN'});
  await zh.goto(server.url);
  await zh.getByRole('button',{name:'权限与事件'}).click({timeout:6500});
  await zh.getByRole('button',{name:'探测'}).click({timeout:6500});
  await zh.getByText('拒绝',{exact:true}).waitFor({timeout:6500});
  await zh.getByLabel('故障注入').selectOption('revoke');
  await zh.getByRole('button',{name:'探测'}).click();
  await zh.getByText('注入前已拒绝',{exact:true}).waitFor({timeout:6500});
  await zh.getByRole('button',{name:'SDK 与生成文件'}).click();
  await zh.getByLabel('调用草稿').fill('notify');
  await zh.getByRole('button',{name:'notify',exact:true}).click();
  assert.equal(await zh.getByLabel('调用草稿').inputValue(),'work.call("notify", args)');
});

test('Studio inserts real action calls, downloads types, injects faults and edits drafts by drag and keyboard', async t => {
  const base = mkdtempSync(join(tmpdir(),'authoring-browser-'));
  t.after(() => rmSync(base,{recursive:true,force:true}));
  const dir = join(base,'panel');
  scaffold(dir,plugin,host);
  const parser = process.env.WORK_SDK_CONTRACT === '1' ? inspect : fixture;
  const server = await serve(source(dir), bytes => parser(bytes,host), 0, studioOptions([host],parser));
  t.after(server.close);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({locale:'en-US'});
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.route('**/*',route => {
    if (route.request().url().startsWith(server.url)) return route.continue();
    errors.push('external request');
    return route.abort();
  });
  const button = name => page.getByRole('button',{name,exact:true});
  const visible = name => page.getByText(name,{exact:true}).first().waitFor();
  await page.goto(server.url);
  await button('SDK & files').click();
  const input = page.getByLabel('Call draft');
  await input.fill('await work.call("not');
  await button('notify').click();
  assert.equal(await input.inputValue(),'await work.call("notify", args)');
  await page.keyboard.type('{text:"Hello"}');
  assert.equal(await input.inputValue(),'await work.call("notify", {text:"Hello"})');
  await page.getByRole('searchbox').fill('desktop.data.commit');
  await visible('desktop.data.commit');
  for (const [name,pattern] of [['plugin.d.mts',/"notify": "desktop.notify"/],['API.md',/desktop.notify/],['RELEASE.md',/action\/notify/]]) {
    const pending = page.waitForEvent('download');
    await button(name).click();
    const text = readFileSync(await (await pending).path(),'utf8');
    assert.match(text,pattern);
    assert.doesNotMatch(text,/unexpected execution|<script>/);
  }
  await button('Permissions & events').click();
  await page.getByLabel('Fault injection').selectOption('timeout');
  await button('Probe').click();
  await visible('Denied before injection');
  await page.getByLabel('desktop.notify').check();
  await button('Probe').click();
  await visible('Fault injected');
  await visible('Denied');
  await button('Release').click();
  await visible('Offline scan');
  await button('Manifest & playground').click();
  const area = page.locator('textarea');
  const ids = async () => JSON.parse(await area.inputValue()).contributions.map(c => c.id);
  await button('Validate draft').click();
  await visible('Draft accepted');
  const drop = page.getByText('Drop at end',{exact:true});
  await button('+ Badge').dragTo(drop);
  assert.deepEqual(await ids(),['hello','badge-1']);
  assert.equal(await button('Download plugin.json').isDisabled(),true);
  await page.locator('article').last().dragTo(page.locator('article').first());
  assert.deepEqual(await ids(),['badge-1','hello']);
  await button('Down').first().press('Enter');
  assert.deepEqual(await ids(),['hello','badge-1']);
  await button('Validate draft').click();
  await visible('Draft accepted');
  await button('Remove').last().click();
  assert.deepEqual(await ids(),['hello']);
  await drop.evaluate(node => {
    const transfer = new DataTransfer();
    transfer.setData('text/plain','<script>throw Error()</script>');
    node.dispatchEvent(new DragEvent('drop',{dataTransfer:transfer,bubbles:true,cancelable:true}));
  });
  assert.deepEqual(await ids(),['hello']);
  assert.deepEqual(errors,[]);
});

// Read only our own generated ustar downloads. Never extract or execute source files.
function entries(bytes) {
  const files = new Map();
  let pos = 0;
  while (bytes[pos]) {
    const path = bytes.toString('ascii',pos,bytes.indexOf(0,pos));
    const size = Number.parseInt(bytes.toString('ascii',pos+124,pos+135),8);
    assert.equal(bytes.toString('ascii',pos+257,pos+262),'ustar');
    assert.equal(files.has(path),false);
    files.set(path,bytes.toString('utf8',pos+512,pos+512+size));
    pos += 512 + Math.ceil(size/512)*512;
  }
  assert.deepEqual(bytes.subarray(pos),Buffer.alloc(1024));
  return files;
}
function generatedFixture(bytes,version) {
  if (!bytes.toString('ascii',0,12).startsWith('plugin.json\0')) return fixture(bytes,version);
  const files = entries(bytes);
  assert.equal(files.size,1);
  const manifest = JSON.parse(files.get('plugin.json'));
  return {...fixture(bytes,version),plugin:manifest.id,version:manifest.version,sha256:digest(bytes),
    actions:{},panels:[],slots:manifest.contributions.map(({id,slot,scope}) => ({id,slot,scope}))};
}

test('Visual workbench edits, binds, drags, validates and exports an isolated project', async t => {
  const base = mkdtempSync(join(tmpdir(),'workbench-')), dir = join(base,'panel');
  t.after(() => rmSync(base,{recursive:true,force:true}));
  scaffold(dir,plugin,host);
  const load = source(dir), original = load();
  const parser = process.env.WORK_SDK_CONTRACT === '1' ? inspect : generatedFixture;
  const server = await serve(load,bytes => parser(bytes,host),0,studioOptions([host,'0.9.0'],parser));
  t.after(server.close);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const context = await browser.newContext({locale:'en-US'}), page = await context.newPage();
  context.setDefaultTimeout(6500);
  const errors = [], downloads = [];
  page.on('pageerror',e => errors.push(e.message));
  page.on('download',d => downloads.push(d.suggestedFilename()));
  await context.route('**/*',route => {
    if (route.request().url().startsWith(server.url)) return route.continue();
    errors.push('external request');
    return route.abort();
  });
  const button = name => page.getByRole('button',{name,exact:true});
  const field = name => page.getByLabel(name,{exact:true});
  const read = async name => {
    const pending = page.waitForEvent('download');
    await button(name).click();
    return readFileSync(await (await pending).path());
  };
  await page.goto(server.url);
  await button('Visual workbench').click();
  const build = 'Check & download source';
  assert.equal(await button(build).isDisabled(),true);
  const search = page.getByRole('searchbox');
  await search.fill('provider.details.sections');
  assert.equal(await page.locator('.map button').count(),1);
  await button('Provider details').click();
  await search.fill('browser.toolbar');
  assert.equal(await page.locator('.map button').count(),0);
  await search.clear();
  await field('Plugin ID').fill('example.visual');
  await field('Card title').fill('<img src=x onerror=alert(0)>');
  await field('Percent (0–100)').fill('101');
  assert.equal(await button(build).isDisabled(),true);
  await field('Percent (0–100)').fill('37');
  await field('Bind sample field').selectOption('build.percent');
  await field('Build stage').selectOption('2');
  await page.getByText('100%',{exact:true}).waitFor();
  await button('+ Badge').dragTo(button('Goal status'));
  await field('Bind sample field').selectOption('build.state');
  await page.getByText('Passed',{exact:true}).last().waitFor();
  await page.locator('article').last().dragTo(page.locator('article').first());
  // Start moving before scrolling the destination into view, as in a cross-screen drag.
  const card = page.locator('article').last();
  await card.scrollIntoViewIfNeeded();
  const {x,y} = await card.boundingBox();
  await page.mouse.move(x+8,y+8);
  await page.mouse.down();
  await page.mouse.move(x+20,y+20,{steps:3});
  await button('Tasks').scrollIntoViewIfNeeded();
  const dest = await button('Tasks').boundingBox();
  await page.mouse.move(dest.x+10,dest.y+10,{steps:8});
  await page.mouse.move(dest.x+12,dest.y+12);
  await page.mouse.up();
  await button('Down').first().press('Enter');
  await button('Append stage').click();
  await field('Build stage').selectOption('3');
  await button('Append stage').click();
  await button('Step through').click();
  await page.getByText('100%',{exact:true}).waitFor();
  await button('Step through').click();
  await page.getByText('40%',{exact:true}).waitFor();
  await page.locator('.map button').first().evaluate(node => {
    const transfer = new DataTransfer();
    transfer.setData('text/html','<script>throw Error()</script>');
    node.dispatchEvent(new DragEvent('drop',{dataTransfer:transfer,bubbles:true,cancelable:true}));
  });
  assert.equal(await page.locator('article').count(),2);
  assert.equal(await page.locator('img,iframe').count(),0);
  const files = entries(await read(build));
  assert.deepEqual([...files.keys()],['plugin/plugin.json','plugin.test.mjs','README.md','LISTING.md','PERMISSIONS.md','acceptance.json']);
  const data = JSON.parse(files.get('plugin/plugin.json'));
  assert.equal(data.id,'example.visual');
  assert.deepEqual(data.contributions.map(c => [c.order,c.slot,c.scope,c.component]),[
    [0,'workspace.tasks.items','project',{kind:'progress',percent:40}],
    [1,'conversation.goal.status','session',{kind:'badge',label:'Failed'}]
  ]);
  assert.match(data.contributions[0].title,/onerror/);
  for (const [path,value] of files) {
    assert.doesNotMatch(value,/example\.studio|unexpected execution|desktop.notify|build\.state/);
    if (path !== 'plugin/plugin.json') assert.doesNotMatch(value,/onerror/);
  }
  const pluginTar = await read('plugin.tar');
  assert.deepEqual(entries(pluginTar),new Map([['plugin.json',files.get('plugin/plugin.json')]]));
  assert.equal((await read('plugin.json')).toString(),files.get('plugin/plugin.json'));
  const acceptance = JSON.parse(await read('acceptance.json'));
  assert.equal(acceptance.sha256,digest(pluginTar));
  assert.deepEqual(acceptance.hosts.map(h => h.accepted),[true,false]);
  assert.equal(acceptance.unitTestsRun,false);
  assert.deepEqual(acceptance,JSON.parse(files.get('acceptance.json')));
  assert.deepEqual(original,load());
  await field('Card title').fill('another');
  assert.equal(await button('plugin.tar').count(),0);
  const rejected = 'Project rejected or source changed. Check the fields and retry.';
  await page.route('**/validate',async route => {
    const response = await route.fetch();
    await route.fulfill({json:{...await response.json(),sha256:'bad'}});
  },{times:1});
  await button(build).click();
  await page.getByText(rejected).waitFor();
  assert.equal(await button('plugin.tar').count(),0);
  let release,started;
  const queued = new Promise(resolve => { started = resolve; });
  const wait = new Promise(resolve => { release = resolve; });
  await page.route('**/validate',async route => {
    const response = await route.fetch();
    started();
    await wait;
    await route.fulfill({response});
  },{times:1});
  await button(build).click();
  await queued;
  await field('Build stage').selectOption('0');
  const delivered = page.waitForResponse('**/validate');
  release();
  await delivered;
  await page.getByText('Unverified project',{exact:true}).waitFor();
  assert.equal(await button('plugin.tar').count(),0);
  const next = join(base,'new.json');
  writeFileSync(next,readFileSync(join(dir,'plugin.json')));
  renameSync(next,join(dir,'plugin.json'));
  await page.locator('header output').getByText(/#2$/).waitFor();
  assert.equal(await page.locator('article').count(),0);
  assert.deepEqual(downloads,['project.tar','plugin.tar','plugin.json','acceptance.json']);
  assert.deepEqual(errors,[]);
  const zh = await browser.newPage({locale:'zh-CN',viewport:{width:390,height:780}});
  zh.setDefaultTimeout(6500);
  await zh.route('**/*',r => r.request().url().startsWith(server.url) ? r.continue() : r.abort());
  await zh.goto(server.url);
  await zh.getByRole('button',{name:'可视化工作台'}).click();
  await zh.getByRole('button',{name:'模型参数'}).click();
  await zh.getByLabel('绑定模拟字段').selectOption('build.percent');
  await zh.getByRole('button',{name:'校验工程'}).click();
  await zh.getByText('主宿主校验通过').waitFor();
  assert.equal(await zh.evaluate(() => document.documentElement.scrollWidth <= innerWidth),true);
});
