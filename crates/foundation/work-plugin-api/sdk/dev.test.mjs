import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {request} from 'node:http';
import {mkdtempSync, readFileSync, rmSync, writeFileSync, symlinkSync, linkSync, mkdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {crc32, deflateSync} from 'node:zlib';
import {desktopVersion, directory, snapshot, source} from './dev/archive.mjs';
import {screenshots} from './dev/screenshots.mjs';
import {serve} from './dev/server.mjs';
import {simulate, simulator} from './dev/simulator.mjs';

const cli = fileURLToPath(new URL('./dev.mjs', import.meta.url));
function project(t) {
  const base = directory(mkdtempSync(join(tmpdir(), 'work-sdk-')));
  t.after(() => rmSync(base, {recursive:true, force:true}));
  const path = join(base, 'sample');
  const create = id => spawnSync(process.execPath, [cli, 'init', path, '--id', id], {encoding:'utf8'});
  assert.equal(create('../bad').status, 1);
  assert.equal(create('example.hello').status, 0);
  assert.equal(create('example.overwrite').status, 1);
  return {base, path};
}

test('CLI scaffold copies the SDK and builds deterministic POSIX tar including prefix fields', t => {
  const {path, base} = project(t);
  const plugin = JSON.parse(readFileSync(join(path, 'plugin.json')));
  assert.equal(plugin.engines.work, '>=' + desktopVersion());
  assert.equal(plugin.id, 'example.hello');
  assert.deepEqual(readFileSync(join(path, 'panels/client/work.mjs')), readFileSync(new URL('./work.mjs', import.meta.url)));
  const long = 'long'.repeat(23) + '.mjs';
  writeFileSync(join(path, 'panels/client', long), 'throw Error("never executed")');
  const bytes = snapshot(path);
  assert.deepEqual(source(path)(), bytes);
  assert.deepEqual(bytes.subarray(-1024), Buffer.alloc(1024));
  const tar = join(base, 'archive.tar');
  writeFileSync(tar, bytes);
  assert.deepEqual(source(tar)(), bytes);
  const list = spawnSync('tar', ['-tf',tar], {encoding:'utf8'});
  assert.equal(list.status, 0, list.stderr);
  assert.ok(list.stdout.split('\n').includes(`panels/client/${long}`));
  assert.ok(list.stdout.split('\n').includes('plugin.json'));
});

test('source rejects symlinks, hardlinks, private files, traversal names and oversized paths', t => {
  const {base, path} = project(t);
  const outside = join(base, 'outside');
  writeFileSync(outside, 'private');
  const attack = join(path, 'link');
  for (const type of ['file', 'dir']) {
    symlinkSync(type === 'file' ? outside : base, attack, type);
    assert.throws(() => snapshot(path));
    assert.throws(() => source(attack)());
    rmSync(attack);
  }
  linkSync(outside, attack);
  assert.throws(() => snapshot(path));
  rmSync(attack);
  for (const name of ['.env', 'a'.repeat(97), 'private key', '..encoded']) {
    writeFileSync(join(path, name), '');
    assert.throws(() => snapshot(path));
    rmSync(join(path, name));
  }
  mkdirSync(attack);
  assert.throws(() => snapshot(path));
});

const report = {
  panels:[{id:'project',scope:'project'}, {id:'device',scope:'device'}],
  actions:{notify:{capability:'desktop.notify'}, local:{capability:'desktop.files.list', localOnly:true, projectOnly:true},
    restricted:{capability:'desktop.files.read', localOnly:true, projectOnly:true, deniedEmptyArgs:true}}
};
test('probe matrix checks declared capabilities, locality, empty-argument limits and scope', async () => {
  const grants = Object.values(report.actions).map(spec => spec.capability);
  assert.deepEqual((await simulate(report, [], true)).map(r => r.allowed), Array(6).fill(false));
  assert.deepEqual((await simulate(report, grants, true)).map(r => r.allowed), [true,true,false,true,false,false]);
  assert.deepEqual((await simulate(report, grants, false)).map(r => r.allowed), [true,false,false,true,false,false]);
  await assert.rejects(simulate(report, ['unknown'], true));
  const host = simulator(report, report.panels[0], grants, true);
  assert.deepEqual(await host.panel.call('notify', {text:'Hello'}), {shown:true});
  await assert.rejects(host.panel.call('local'), /Missing fixture/);
  await assert.rejects(host.panel.call('notify', {text:'你好'.repeat(50)}));
  host.revoke('desktop.notify');
  await assert.rejects(host.panel.call('notify', {text:'retired'}), /denied/);
  const pending = host.panel.call('local');
  host.close();
  await assert.rejects(pending, /closed/);
  await assert.rejects(host.panel.call('notify'), /closed/);
  const inspector = {panels:[{slot:'sidebar.tabs'},{slot:'inspector.tabs'}],
    actions:{take:{capability:'desktop.takeSlashCommand', inspectorOnly:true}}};
  assert.deepEqual((await simulate(inspector, ['desktop.takeSlashCommand'], true)).map(r => r.allowed), [false,true]);
});

test('HTTP accepts only loopback exact host/origin and fixed routes, retires invalid snapshots', async t => {
  let input = 'a', builds = 0;
  const server = await serve(() => Buffer.from(input), bytes => {
    builds++;
    if (bytes.toString() === 'bad') throw new Error('invalid archive fixture');
    return report;
  });
  t.after(server.close);
  const url = new URL(server.url);
  function get(path, headers = {}, method = 'GET') {
    return new Promise((resolve, reject) => {
      request(url, {method, path:url.pathname + path, headers}, res => {
        let body = '';
        res.setEncoding('utf8').on('data', part => body += part).on('end', () => resolve({body, status:res.statusCode, headers:res.headers}));
      }).on('error', reject).end();
    });
  }
  assert.equal(url.hostname, '127.0.0.1');
  assert.equal((await get('', {Host:'localhost:' + url.port})).status, 403);
  for (const Origin of ['null', 'https://example.org', url.origin + '/']) assert.equal((await get('', {Origin})).status, 403);
  assert.equal((await get('', {'Sec-Fetch-Site':'cross-site'})).status, 403);
  assert.equal((await get('', {Origin:[url.origin, url.origin]})).status, 403);
  assert.equal((await get('', {}, 'POST')).status, 405);
  for (const path of ['../plugin.json','%2e%2e/secret','dev/%2e%2e/main','panels/index.html','snapshot?x','dev/archive.mjs']) {
    assert.equal((await get(path)).status, 404);
  }
  assert.equal(builds, 0);
  const first = await get('snapshot', {Origin:url.origin});
  assert.equal(first.status, 200);
  assert.equal(first.headers['cache-control'], 'no-store');
  assert.match(first.headers['content-security-policy'], /frame-ancestors 'none'/);
  assert.equal((await get('snapshot', {'If-None-Match':first.headers.etag})).status, 304);
  assert.equal(builds, 1);
  input = 'bad';
  const bad = JSON.parse((await get('snapshot')).body);
  assert.deepEqual(bad, {serial:2,error:true});
  assert.deepEqual(JSON.parse((await get('snapshot')).body), bad);
  assert.equal(builds, 2);
  input = 'a';
  assert.equal(JSON.parse((await get('snapshot')).body).serial, 3);
});

function png() {
  const chunk = (name, payload) => {
    const bytes = Buffer.alloc(payload.length + 12);
    bytes.writeUInt32BE(payload.length);
    bytes.write(name,4);
    payload.copy(bytes,8);
    bytes.writeUInt32BE(crc32(bytes.subarray(4,-4)), bytes.length - 4);
    return bytes;
  };
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'), chunk('IHDR', Buffer.from('00000001000000010802000000','hex')),
    chunk('IDAT',deflateSync(Buffer.from([0,255,255,255]))),chunk('IEND',Buffer.alloc(0))]);
}
test('screenshot sidecars require bounded valid PNG data and stay outside the tar', t => {
  const {base, path} = project(t);
  const dir = join(base, 'evidence');
  mkdirSync(dir);
  assert.throws(() => screenshots(dir));
  const file = join(dir, 'panel.png'), bytes = png();
  writeFileSync(file, bytes);
  assert.equal(screenshots(dir)[0].width, 1);
  assert.equal(snapshot(path).includes(bytes), false);
  bytes[38] ^= 1;
  writeFileSync(file, bytes);
  assert.throws(() => screenshots(dir));
  writeFileSync(file, png());
  writeFileSync(join(dir, 'panel.svg'), '<svg/>');
  assert.throws(() => screenshots(dir));
});
