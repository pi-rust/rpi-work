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
