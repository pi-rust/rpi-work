// node tests/e2e/plugin-policy.cjs <rpi-work> <model-lab.tar> [--v1-client]
// Use only an isolated test profile and ephemeral, independent fixture keys.
const {generateKeyPairSync, verify} = require('node:crypto');
const {mkdtempSync, mkdirSync, writeFileSync, rmSync} = require('node:fs');
const {join, resolve} = require('node:path');
const {spawnSync} = require('node:child_process');
const {tmpdir} = require('node:os');
const assert = require('node:assert/strict');
const cli = resolve(process.argv[2]);
const archive = resolve(process.argv[3]);
const legacy = process.argv[4] === '--v1-client';
assert.equal(process.argv.length, legacy ? 5 : 4);
const signer = resolve(__dirname, '../../scripts/ci/plugin-sign.mjs');
const root = mkdtempSync(join(tmpdir(), 'plugin-policy-'));
try {
  const env = {PATH: process.env.PATH, TMPDIR: root};
  for (const name of ['HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR']) {
    env[name] = join(root, name);
    mkdirSync(env[name], {mode: 0o700});
  }
  const options = {cwd: root, env, timeout: 15000, encoding: 'utf8'};
  const sign = (key, args, ok = true) => {
    const input = key.privateKey.export({type: 'pkcs8', format: 'pem'});
    const result = spawnSync(process.execPath, [signer, ...args], {...options, input});
    assert.ifError(result.error);
    assert.equal(result.status, ok ? 0 : 1);
    if (ok) return JSON.parse(result.stdout);
    assert.equal(result.stderr, 'plugin_sign_failed\n');
    assert.equal(result.stdout, '');
  };
  const run = (args, error) => {
    const result = spawnSync(cli, args, options);
    assert.ifError(result.error);
    assert.equal(result.status === 0, !error, `unexpected ${args[0]} status ${result.status}: ${result.stderr}`);
    if (error) assert.match(result.stderr, error);
    return result.stdout;
  };
  const id = 'example.model-lab';
  const expiresAt = Math.floor(Date.now() / 1000) + 3600;
  const authority = generateKeyPairSync('ed25519');
  const rootKey = Buffer.from(authority.publicKey.export({format: 'jwk'}).x, 'base64url').toString('base64');
  const release = () => ({...sign(generateKeyPairSync('ed25519'), [id, '1.0.0', archive]),
    versions: '^1.0.0', source: 'direct'});
  const previous = release();
  const current = release();
  const delegate = ['--delegate', id, String(expiresAt), rootKey];
  const binding = sign(authority, [...delegate, current.publicKey]);
  assert.deepEqual(binding, {id, publicKey: current.publicKey, signature: binding.signature});
  const message = `workrpi-plugin-publisher-v2\n${id}\n${current.publicKey}\n${expiresAt}\n`;
  const valid = text => verify(null, Buffer.from(text), authority.publicKey, Buffer.from(binding.signature, 'base64'));
  assert.ok(valid(message));
  for (const field of [id, current.publicKey, String(expiresAt), 'workrpi-plugin-publisher-v2']) {
    assert.ok(!valid(message.replace(field, 'other')));
  }
  for (const args of [[...delegate, rootKey], [...delegate, 'malformed'], [...delegate, current.publicKey + ' '],
    ['--delegate', id, '18446744073709551616', rootKey, current.publicKey],
    ['--delegate', id, '01', rootKey, current.publicKey],
    ['--delegate', 'bad\nid', String(expiresAt), rootKey, current.publicKey],
    ['--delegate', id, String(expiresAt), previous.publicKey, current.publicKey]]) {
    sign(authority, args, false);
  }
  const v1 = {schemaVersion: 1, expiresAt, deny: [], allow: [previous]};
  const v2 = {...v1, schemaVersion: 2, allow: [current], publishers: [{rootKey, ...binding}], denyVersions: []};
  const write = policy => writeFileSync(join(env.RPI_WORK_CONFIG_DIR, 'gpui-plugin-policy.json'),
    JSON.stringify(policy), {mode: 0o600});
  const install = ['install', archive, '--grant-panel', 'desktop.takeUiAction'];
  write({...v1, deny: [id]});
  run(install, /plugin_policy_denied/);
  assert.equal(run(['list']), '');
  write(v1);
  run(install);
  assert.match(run(['list']), /example\.model-lab/);
  write({...v1, allow: [{...previous, signature: 'invalid'}]});
  run(install, /plugin_policy_signature/);
  write(v2);
  if (legacy) {
    run(install, /plugin_policy_invalid/);
    console.log('v1 CLI rejected the v2 policy');
  } else {
    run(install);
    write({...v2, allow: [previous]});
    run(install, /plugin_policy_signature/);
    write({...v2, publishers: [{...binding, rootKey: previous.publicKey}]});
    run(install, /plugin_policy_signature/);
    write({...v2, publishers: [{...binding, rootKey, extra: true}]});
    run(install, /plugin_policy_invalid/);
    write({...v2, denyVersions: [{id, from: '0.9.0', until: '1.0.0'}]});
    run(install);
    write({...v2, denyVersions: [{id, from: '1.0.0', until: '1.0.1'}]});
    run(install, /plugin_policy_version/);
    console.log('Rotated publisher and denied vulnerable versions');
  }
  run(['remove', id]);
  assert.equal(run(['list']), '');
  console.log('Signed TAR, explicit denial, invalid verification and removal passed');
} finally {
  rmSync(root, {recursive: true, force: true});
}
