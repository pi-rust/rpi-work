import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {MANIFEST_BYTES, source} from './dev/archive.mjs';
import {matrix, metadata, pluginTests, releaseReview, targets} from './dev/checks.mjs';
import {serve} from './dev/server.mjs';
import {studioOptions} from './dev/studio-server.mjs';
import {template, templates} from './dev/templates.mjs';

const host = '1.0.0', id = 'example.studio';
const cli = fileURLToPath(new URL('./dev.mjs', import.meta.url));
function init(t) {
  const base = mkdtempSync(join(tmpdir(),'studio-'));
  t.after(() => rmSync(base, {recursive:true, force:true}));
  return base;
}
const action = {capability:'desktop.notify', localOnly:true};
const external = {kind:'skill', name:'sample', version:'^1'};
const report = {host, plugin:id, version:host, slots:[], nested:{contributions:[{id:'child',key:'private key'}]}, workerPermissions:['background.run'],
  dependencies:[external,{...external, name:'included', sha256:'abc'}], external:[external],
  actions:{notify:action, blocked:{...action, deniedEmptyArgs:true}, project:{...action, projectOnly:true}},
  panels:[{id:'hello',scope:'device',slot:'sidebar.tabs',html:'private HTML'}]};

test('CLI templates, bilingual defaults, no overwrite and canonical slot aliases', t => {
  const base = init(t);
  function run(...args) { return spawnSync(process.execPath,[cli,...args],{encoding:'utf8',env:{...process.env,LC_ALL:'zh_CN'}}); }
  for (const kind of templates) {
    const dir = join(base,kind);
    const args = ['init',dir,'--host',host,'--id',id,'--template',kind];
    assert.equal(run(...args).status,0);
    const manifest = JSON.parse(readFileSync(join(dir,'plugin.json')));
    assert.match(manifest.name,/\p{Script=Han}/u);
    assert.equal(manifest.id,id);
    assert.equal(run(...args).status,1);
  }
  assert.throws(() => template('__proto__',id,host));
  assert.equal(run('init',join(base,'bad'),'--id',id,'--template','../prompt').status,1);
  assert.deepEqual(JSON.parse(run('slots','browser.toolbar.actions').stdout),
    [{slot:'browser.toolbar',alias:'browser.toolbar.actions'}]);
});

test('matrix deduplicates, bounds calls, hides diagnostics and separates release advice', async () => {
  assert.throws(() => targets('bad'));
  assert.throws(() => targets(host,Array.from({length:8},(_,i)=>`2.0.${i}`)));
  const versions = targets(host,[host,'0.9.0']);
  const hosts = matrix(Buffer.alloc(0),versions,() => { throw Error('sensitive'); }, report);
  assert.deepEqual(hosts,[{host,accepted:true},{host:'0.9.0',accepted:false}]);
  const info = metadata(report);
  assert.equal(JSON.stringify(info).includes('private'),false);
  assert.deepEqual(info.dependencies.map(d => [d.external,d.pinned]),[[true,false],[false,true]]);
  const checks = await pluginTests(info);
  assert.deepEqual(checks.map(r => [r.name,r.count,r.failed]),
    ['defaultDenied','local','remote','revoked'].map(name => [name,3,0]));
  assert.equal(releaseReview(info,hosts,checks).passed,false);
  assert.equal(releaseReview(info,hosts.slice(0,1),checks).passed,true);
  assert.equal(releaseReview(info,hosts.slice(0,1),[{failed:1,count:1}]).passed,false);
  assert.ok(releaseReview(info,hosts,checks).advice.length >= 3);
});

test('directory overlay preserves exact other files, never mutates the package and is unavailable on tar', t => {
  const dir = init(t);
  writeFileSync(join(dir,'a.txt'),'first');
  writeFileSync(join(dir,'z.txt'),'last');
  const file = join(dir,'plugin.json');
  writeFileSync(file,'original');
  let overlay;
  const load = source(dir), bytes = load((_, edit) => { overlay = edit; });
  assert.throws(() => overlay(bytes,Buffer.alloc(MANIFEST_BYTES + 1)));
  for (const size of [1,512,513,MANIFEST_BYTES]) {
    const draft = Buffer.alloc(size, 65);
    const edited = overlay(bytes,draft);
    assert.equal(readFileSync(file,'utf8'),'original');
    writeFileSync(file,draft);
    assert.deepEqual(edited,load());
    writeFileSync(file,'original');
  }
  const tar = join(dir,'fixture.tar');
  writeFileSync(tar,bytes);
  source(tar)((_, edit) => assert.equal(edit,undefined));
});

test('Studio rejects cross-origin drafts, stale revisions, oversized JSON and malformed source without disclosure', async t => {
  const dir = init(t), file = join(dir,'plugin.json');
  writeFileSync(file,'original');
  const inspect = bytes => {
    if (bytes.includes('reject')) throw new Error('sensitive');
    return {...report, plugin:bytes.includes('edited') ? 'example.edited' : id};
  };
  const server = await serve(source(dir), inspect, 0, studioOptions([host],inspect));
  t.after(server.close);
  const {origin} = new URL(server.url);
  const snapshot = () => fetch(server.url+'snapshot').then(r => r.json());
  const draft = (body,headers={}) => fetch(server.url+'validate',{method:'POST',body,
    headers:{Origin:origin,'If-Match':'"1"','Content-Type':'application/json',...headers}});
  const first = await snapshot();
  assert.equal(first.editable,true);
  assert.doesNotMatch(JSON.stringify(first),/private HTML|original/);
  assert.equal((await fetch(server.url+'dev/preview.mjs')).status,404);
  assert.equal((await fetch(server.url+'validate',{method:'POST',body:'{}'})).status,403);
  for (const Origin of ['null',origin+'/', 'https://example.invalid']) assert.equal((await draft('{}',{Origin})).status,403);
  assert.equal((await draft('{}',{'Content-Type':'text/plain'})).status,415);
  assert.equal((await draft('x'.repeat(MANIFEST_BYTES+1))).status,413);
  assert.equal((await draft('{}',{'If-Match':'"0"'})).status,409);
  const bad = await draft('reject');
  assert.equal(bad.status,422);
  assert.equal(await bad.text(),'');
  const valid = await (await draft('edited')).json();
  assert.equal(valid.plugin,'example.edited');
  assert.equal(readFileSync(file,'utf8'),'original');
  assert.equal((await snapshot()).serial,1);
  const replacement = join(dir,'new.json');
  writeFileSync(replacement,'original');
  renameSync(replacement,file);
  assert.equal((await draft('edited')).status,409);
  assert.equal((await snapshot()).serial,2);
  writeFileSync(file,'reject');
  assert.deepEqual(await snapshot(),{serial:3,error:true});
  assert.equal((await draft('edited',{'If-Match':'"3"'})).status,409);
});
