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
