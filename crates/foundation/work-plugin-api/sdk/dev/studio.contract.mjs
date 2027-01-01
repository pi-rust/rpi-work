// Runs with `dev.mjs test` against the checkout's locked Rust inspector.
import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {templates} from './templates.mjs';

const cli = fileURLToPath(new URL('../dev.mjs',import.meta.url));
function run(status,command,path,...args) {
  const child = spawnSync(process.execPath,[cli,command,path,'--host','1.0.0',...args],{encoding:'utf8'});
  assert.equal(child.status,status,`${command} ${child.stderr}`);
  return JSON.parse(child.stdout || child.stderr || 'null');
}

test('Rust-backed plugin-test, release checks and compatibility do not run package scripts', t => {
  const base = mkdtempSync(join(tmpdir(),'studio-contract-'));
  t.after(() => rmSync(base,{recursive:true,force:true}));
  for (const kind of templates) {
    const path = join(base,kind);
    run(0,'init',path,'--id','example.plugin','--template',kind);
    const result = run(0,'plugin-test',path);
    assert.equal(result.passed,true);
    assert.equal(result.tests[0].count,kind === 'panel' ? 1 : 0);
  }
  const panel = join(base,'panel'), manifest = join(panel,'plugin.json');
  const tar = join(base,'panel.tar');
  run(0,'pack',panel,'--out',tar);
  const targets = ['--against','0.9.0','--against','2.0.0'];
  const compat = run(1,'compat',tar,...targets);
  assert.deepEqual(compat.hosts.map(row => row.accepted),[true,false,true]);
  const failed = run(1,'release-check',tar,...targets);
  assert.equal(failed.passed,false);
  assert.deepEqual(failed.hosts,compat.hosts);
  const value = JSON.parse(readFileSync(manifest));
  value.dependencies = [{kind:'skill',name:'sample',version:'^1'}];
  writeFileSync(manifest,JSON.stringify(value));
  const valid = run(0,'release-check',panel);
  assert.equal(valid.passed,true);
  assert.equal(valid.dependencies[0].external,true);
  assert.ok(valid.advice.length);
  assert.equal(valid.panels[0].html,undefined);
  writeFileSync(join(panel,'rogue.test.mjs'),'throw Error("private fixture")');
  const rejected = run(1,'plugin-test',panel);
  assert.ok(rejected.error);
  assert.doesNotMatch(rejected.error,/rogue|private fixture/);
});

test('CLI derives types, reference, scans and migration decisions from inspected archives', t => {
  const base = mkdtempSync(join(tmpdir(),'authoring-contract-'));
  t.after(() => rmSync(base,{recursive:true,force:true}));
  const dir = join(base,'panel'), previous = join(base,'v1.tar');
  run(0,'init',dir,'--id','example.studio');
  run(0,'pack',dir,'--out',previous);
  const generate = (command,...args) => {
    const result = spawnSync(process.execPath,[cli,command,dir,'--host','1.0.0',...args],{encoding:'utf8'});
    assert.equal(result.status,0,result.stderr);
    return result.stdout;
  };
  assert.match(generate('types'),/"notify": "desktop.notify"/);
  assert.match(generate('docs'),/notify.*desktop.notify.*text:string/);
  assert.equal(run(0,'complete',previous,'--filter','notify')[0].action,'notify');
  assert.equal(run(0,'migrate',dir,'--previous',previous).passed,true);
  assert.equal(run(0,'scan',previous).passed,true);
  assert.match(generate('listing'),/inspector\.tabs[\s\S]+desktop.notify/);
  const pending = run(1,'audit',previous);
  assert.equal(pending.status,'review');
  assert.ok(pending.manual.includes('missingScreenshots'));
  assert.equal(pending.tests.find(t=>t.name==='revoked').failed,0);
  assert.equal(pending.baseline,null);
  const probe = run(0,'simulate',dir,'--grant','desktop.notify','--fault','revoke').probes[0];
  assert.equal(probe.injected,true);
  assert.equal(probe.allowed,false);
  const component = join(dir,'panels/component.json');
  const value = JSON.parse(readFileSync(component));
  value.actions = {toast:value.actions.notify};
  writeFileSync(component,JSON.stringify(value));
  const diff = run(1,'migrate',dir,'--previous',previous);
  assert.equal(diff.reusedVersion,true);
  assert.deepEqual(diff.changes.map(row => row.key),['action/notify','action/toast']);
  assert.match(generate('release-notes','--previous',previous),/action\/toast/);
  const html = join(dir,'panels/index.html');
  writeFileSync(html,readFileSync(html,'utf8') + '<!-- eval(privateFixture) -->');
  const review = run(1,'scan',dir);
  assert.ok(review.findings.some(row => row.rule === 'dynamicCode'));
  assert.doesNotMatch(JSON.stringify(review),/privateFixture/);
  const audit = run(1,'audit',dir,'--previous',previous,'--against','0.9.0');
  assert.equal(audit.status,'blocked');
  assert.deepEqual(audit.errors,['host','scan','reusedVersion']);
  assert.deepEqual(audit.baseline.changes.map(row=>row.key),['action/notify','action/toast']);
  assert.doesNotMatch(JSON.stringify(audit),/privateFixture|index\.html|component\.json/);
});

test('Rust inspector accepts all workbench location presets and native card kinds',async () => {
  const {catalog} = await import('./catalog.mjs');
  const {MANIFEST_BYTES,inspect} = await import('./archive.mjs');
  const {positions,cardKinds,newCard,compileLayout,layoutArchive} = await import('./designer.mjs');
  const host = '1.0.0', id = 'example.visual', registry = catalog();
  for (const {kind} of cardKinds) {
    const {title,component} = newCard(kind,[],{host,plugin:id});
    const rows = positions(registry).map(({slot},i) => ({id:`card-${i}`,title,slot,component}));
    const {source,manifest} = compileLayout({id,version:host,name:'Workbench',rows},{registry,host,manifestBytes:MANIFEST_BYTES});
    const report = inspect(Buffer.from(layoutArchive(source)),host);
    assert.deepEqual(report.slots,manifest.contributions.map(({id,slot,scope}) => ({id,slot,scope})));
    assert.deepEqual(report.dependencies,[]);
    assert.deepEqual(report.actions,{});
    assert.deepEqual(report.panels,[]);
  }
});
