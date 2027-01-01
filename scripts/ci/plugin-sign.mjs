#!/usr/bin/env node
// Offline publisher tool. The private PKCS#8 PEM is supplied on stdin only.
import { createHash, createPrivateKey, createPublicKey, sign } from 'node:crypto';
import { constants, closeSync, fstatSync, openSync, readSync } from 'node:fs';

// Match work-plugin-api archive limits and policy v1 version fields.
const maxArchiveBytes = 32 * 1024 * 1024;
const maxPemBytes = 4096;
const maxVersionBytes = 64;
const maxIdBytes = 64;
const maxU64 = 0xffff_ffff_ffff_ffffn;
const delegate = '--delegate';
const blockSize = 512;
const idPart = /^[a-z](?:[a-z0-9-]*[a-z0-9])?$/;
const versionPattern = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*))?(?:\+[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*)?$/;

function validVersion(version) {
  if (version.length > maxVersionBytes) return false;
  const match = versionPattern.exec(version);
  return match && match.slice(1, 4).every(n => BigInt(n) <= maxU64)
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

function rawPublicKey(key) {
  const { x } = createPublicKey(key).export({ format: 'jwk' });
  return Buffer.from(x, 'base64url').toString('base64');
}

function signature(key, message) {
  return sign(null, Buffer.from(message), key).toString('base64');
}

async function signInput() {
  const args = process.argv.slice(2);
  const delegation = args[0] === delegate;
  if (delegation) args.shift();
  const [id, value, target, publicKey] = args;
  if (args.length !== (delegation ? 4 : 3) || id.length > maxIdBytes
    || !id.split('.').every(part => idPart.test(part)) || process.stdin.isTTY) throw Error();
  if (delegation) {
    // Decimal Unix seconds must round-trip through the host's u64 parser.
    if (!/^[1-9]\d{0,19}$/.test(value) || BigInt(value) > maxU64) throw Error();
    // Raw Ed25519 public keys encode 32 bytes in 44 padded Base64 characters.
    if (publicKey.length !== 44 || target === publicKey) throw Error();
    const raw = Buffer.from(publicKey, 'base64');
    if (raw.length !== 32 || raw.toString('base64') !== publicKey) throw Error();
    const root = await signingKey();
    if (rawPublicKey(root) !== target) throw Error();
    // Omit the trust anchor. Administrators must supply it independently.
    const message = `workrpi-plugin-publisher-v2\n${id}\n${publicKey}\n${value}\n`;
    return { id, publicKey, signature: signature(root, message) };
  }
  if (!validVersion(value)) throw Error();
  const sha256 = digest(target);
  const key = await signingKey();
  const message = `workrpi-plugin-v1\n${id}\n${value}\n${sha256}\n`;
  return { id, version: value, sha256, publicKey: rawPublicKey(key), signature: signature(key, message) };
}

try {
  console.log(JSON.stringify(await signInput()));
} catch {
  // Never echo input, paths or OpenSSL diagnostics.
  console.error('plugin_sign_failed');
  process.exitCode = 1;
}
