import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash, generateKeyPairSync, verify } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('./plugin-sign.mjs', import.meta.url));
const id = 'example.plugin';
const version = '1.0.0-beta.1+build';
const sample = Buffer.alloc(2048, 1);
const { privateKey, publicKey } = generateKeyPairSync('ed25519');
const pem = privateKey.export({ format: 'pem', type: 'pkcs8' });

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'plugin-sign-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'sample.tar');
  writeFileSync(file, sample);
  return file;
}

function run(args, input = pem) {
  return spawnSync(process.execPath, [script, ...args], { input, encoding: 'utf8' });
}

test('signs exact bytes, plugin ID and complete version with an ephemeral key', t => {
  const file = fixture(t);
  const result = run([id, version, file]);
  assert.equal(result.status, 0);
  assert.equal(result.stderr, '');
  const output = JSON.parse(result.stdout);
  const sha256 = createHash('sha256').update(sample).digest('hex');
  const rawKey = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
  const { signature } = output;
  assert.deepEqual(output, { id, version, sha256, publicKey: rawKey.toString('base64'), signature });
  const message = `workrpi-plugin-v1\n${id}\n${version}\n${sha256}\n`;
  const valid = text => verify(null, Buffer.from(text), publicKey, Buffer.from(signature, 'base64'));
  assert.equal(valid(message), true);
  for (const part of [id, version, sha256, 'workrpi-plugin-v1']) {
    assert.equal(valid(message.replace(part, 'other')), false);
  }
  assert.equal(valid(message.trim()), false);
});

test('rejects malformed inputs and other key types without echoing any input', t => {
  const file = fixture(t);
  const other = generateKeyPairSync('ed448').privateKey.export({ format: 'pem', type: 'pkcs8' });
  for (const result of [
    run([id, version, file], other),
    run([id, version, file], 'invalid key'),
    run([id, version, file], Buffer.alloc(8192)),
    run([id, version, file, 'extra']),
    run([id, version, `${file}.missing`]),
    run(['bad\nid', version, file]),
    run([id, '1.2.3\nextra', file]),
    run([id, '1.2.3-01', file]),
    run([id, '18446744073709551616.1.0', file]),
  ]) {
    assert.equal(result.status, 1);
    assert.equal(result.stderr, 'plugin_sign_failed\n');
    assert.equal(result.stdout, '');
  }
  writeFileSync(file, 'truncated');
  assert.equal(run([id, version, file]).status, 1);
});
