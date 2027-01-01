// Real offline archive checks for `dev.mjs test`, separate from the Node-only SDK suite.
import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {digest} from './dev/archive.mjs';

const cli = fileURLToPath(new URL('./dev.mjs', import.meta.url));
function run(expected, ...args) {
  const p = spawnSync(process.execPath, [cli, ...args], {encoding:'utf8'});
  assert.equal(p.status, expected, `${args[0]} ${p.stderr}`);
  return JSON.parse((expected ? p.stderr : p.stdout) || 'null');
}

test('CLI round trip uses host parsing, compiled byte limits, dependencies, slots and capabilities', t => {
  const base = mkdtempSync(join(tmpdir(), 'sdk-contract-'));
  t.after(() => rmSync(base, {recursive:true,force:true}));
  const path = join(base, 'panel'), tar = join(base, 'panel.tar');
  run(0, 'init', path, '--host', '1.0.0', '--id', 'example.panel');
  const host = ['--host','1.0.0'];
  const valid = run(0, 'pack', path, '--out', tar, ...host);
  assert.equal(valid.sha256, digest(readFileSync(tar)));
  assert.equal(valid.panels[0].html, undefined);
  assert.equal(valid.panels[0].slot, 'inspector.tabs');
  assert.ok(valid.panels[0].bytes > readFileSync(join(path, 'panels/index.html')).length);
  assert.deepEqual(run(0, 'report', tar, ...host), valid);
  assert.equal(run(0, 'simulate', tar, ...host).probes[0].allowed, false);
  assert.equal(run(0, 'simulate', tar, '--grant', 'desktop.notify', ...host).probes[0].allowed, true);
  assert.match(run(1, 'check', tar, '--host', '0.9.9').error, /requires WorkrPi/);
  run(1, 'pack', path, '--out', tar, ...host);
  assert.equal(valid.sha256, digest(readFileSync(tar)));
  const rejected = join(base, 'invalid.tar');
  function reject(name, change, pattern) {
    const file = join(path, name), original = readFileSync(file, 'utf8');
    writeFileSync(file, change(original));
    assert.match(run(1, 'pack', path, '--out', rejected, ...host).error, pattern);
    assert.equal(existsSync(rejected), false);
    writeFileSync(file, original);
  }
  reject('plugin.json', s => s.replace('inspector.tabs', 'unknown.slot'), /unknown.slot/);
  reject('plugin.json', s => JSON.stringify({...JSON.parse(s), dependencies:[{kind:'skill',name:'tool',version:'invalid'}]}), /version requirement/i);
  reject('panels/component.json', s => s.replace('desktop.notify','desktop.unsupported'), /Unsupported desktop capability/);
  reject('panels/client.json', s => s.replace('client/work.mjs', 'client/../work.mjs'), /Invalid client resource/);
  reject('panels/index.html', s => s + 'x'.repeat(50 * 1024), /compiled client document exceeds/);
  writeFileSync(join(path, 'rogue.mjs'), 'throw Error("never execute")');
  assert.match(run(1, 'check', path, ...host).error, /Every payload file/);
});

test('offline generators reject conflicting templates and SBOM uses the checked archive digest',t=>{
  const base=mkdtempSync(join(tmpdir(),'sdk-bom-'));
  t.after(()=>rmSync(base,{recursive:true,force:true}));
  const dir=join(base,'src'),id=['--id','demo.card'];
  run(1,'init',dir,...id,'--template','card','--language','rust');
  assert(!existsSync(dir));
  run(0,'init',dir,...id,'--language','rust');
  assert(existsSync(join(dir,'main.rs')));
  const pkg=join(base,'example'),tar=join(base,'card.tar');
  run(0,'init',pkg,...id,'--template','card');
  run(0,'pack',pkg,'--out',tar);
  const bom=run(0,'sbom',tar);
  assert.equal(bom.metadata.component.name,'demo.card');
  assert.equal(bom.metadata.component.hashes[0].content,digest(readFileSync(tar)));
  assert.deepEqual(bom.components,[]);
  writeFileSync(tar,'broken');run(1,'sbom',tar);
});
