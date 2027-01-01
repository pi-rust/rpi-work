#!/usr/bin/env node
// Offline publisher tool. The private PKCS#8 PEM is supplied on stdin only.
import { createHash, createPrivateKey, createPublicKey, sign } from 'node:crypto';
import { constants, closeSync, fstatSync, openSync, readSync } from 'node:fs';

// Match work-plugin-api archive limits and policy v1 version fields.
const maxArchiveBytes = 32 * 1024 * 1024;
const maxPemBytes = 4096;
const maxVersionBytes = 64;
const blockSize = 512;
const idPart = /^[a-z](?:[a-z0-9-]*[a-z0-9])?$/;
const versionPattern = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*))?(?:\+[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*)?$/;

function validVersion(version) {
  if (version.length > maxVersionBytes) return false;
  const match = versionPattern.exec(version);
  return match && match.slice(1, 4).every(n => BigInt(n) <= 0xffff_ffff_ffff_ffffn)
    && !match[4]?.split('.').some(part => /^0\d+$/.test(part));
}

function digest(path) {
  const file = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(file);
    if (!stat.isFile() || stat.size === 0 || stat.size > maxArchiveBytes || stat.size % blockSize) {
      throw Error();
    }
    const bytes = Buffer.alloc(stat.size + 1);
    let offset = 0;
    while (offset < bytes.length) {
      const count = readSync(file, bytes, offset, bytes.length - offset, null);
      if (!count) break;
      offset += count;
    }
    if (offset !== stat.size) throw Error();
    return createHash('sha256').update(bytes.subarray(0, offset)).digest('hex');
  } finally {
    closeSync(file);
  }
}

async function signingKey() {
  const pem = Buffer.alloc(maxPemBytes);
  let length = 0;
  try {
    for await (const chunk of process.stdin) {
      if (length + chunk.length > pem.length) throw Error();
      length += chunk.copy(pem, length);
      chunk.fill(0);
    }
    const key = createPrivateKey({ key: pem.subarray(0, length), format: 'pem' });
    if (key.asymmetricKeyType !== 'ed25519') throw Error();
    return key;
  } finally {
    pem.fill(0);
  }
}

try {
  const [id, version, archive] = process.argv.slice(2);
  if (process.argv.length !== 5 || id.length > 64 || !id.split('.').every(part => idPart.test(part))
    || !validVersion(version) || process.stdin.isTTY) throw Error();
  const sha256 = digest(archive);
  const key = await signingKey();
  const { x } = createPublicKey(key).export({ format: 'jwk' });
  const publicKey = Buffer.from(x, 'base64url').toString('base64');
  const message = Buffer.from(`workrpi-plugin-v1\n${id}\n${version}\n${sha256}\n`);
  const signature = sign(null, message, key).toString('base64');
  console.log(JSON.stringify({ id, version, sha256, publicKey, signature }));
} catch {
  // Never echo input, paths or OpenSSL diagnostics.
  console.error('plugin_sign_failed');
  process.exitCode = 1;
}
