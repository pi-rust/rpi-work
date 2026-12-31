import {constants, lstatSync, openSync, closeSync, fstatSync, readSync, readdirSync, realpathSync} from 'node:fs';
import {resolve, dirname, basename, join} from 'node:path';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {tr} from './strings.mjs';

// Bound disk reads before allocating. Archive::parse owns the actual contract.
const BLOCK = 512, ARCHIVE_BYTES = 32 * 1024 * 1024, MAX_ENTRIES = 512;
const MAX_DEPTH = 12, MAX_PATH = 160, MAX_COMPONENT = 96;
export const MANIFEST_BYTES = 64 * 1024;
const root = fileURLToPath(new URL('../../../../../', import.meta.url));
const invalid = () => new Error(tr('Unsafe or excessive package input', '归档输入不安全或超出限额'));

export function directory(path) {
  const abs = resolve(path);
  if (!lstatSync(abs).isDirectory()) throw invalid();
  return realpathSync(abs);
}

// All archive paths come from directory entries, never HTTP input or manifest values.
export function readRegular(path, limit) {
  const before = lstatSync(path);
  if (!before.isFile() || before.nlink !== 1 || before.size > limit || realpathSync(path) !== path) throw invalid();
  const fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const file = fstatSync(fd);
    if (file.dev !== before.dev || file.ino !== before.ino || file.size !== before.size ||
        !file.isFile() || file.nlink !== 1 || realpathSync(path) !== path) throw invalid();
    const bytes = Buffer.alloc(file.size);
    let offset = 0;
    while (offset < file.size) {
      const n = readSync(fd, bytes, offset, file.size - offset);
      if (!n) throw invalid();
      offset += n;
    }
    if (fstatSync(fd).size !== file.size) throw invalid();
    return bytes;
  } finally { closeSync(fd); }
}

function header(name, size) {
  // POSIX ustar numeric fields, no owner names, timestamps, links or extended records.
  const h = Buffer.alloc(BLOCK);
  const octal = (value, length) => value.toString(8).padStart(length, '0');
  const split = name.length > 100 ? name.lastIndexOf('/') : -1;
  h.write(name.slice(split + 1));
  if (split >= 0) h.write(name.slice(0, split), 345);
  h.write('0000644\0' + '0000000\0' + '0000000\0' + octal(size, 11) + '\0' + octal(0, 11) + '\0        0', 100);
  h.write('ustar\x0000', 257);
  h.write(octal(h.reduce((sum, byte) => sum + byte, 0), 6) + '\0 ', 148);
  return h;
}

// The offset comes exclusively from this encoder. Never edit an incoming tar.
function overlay(start, end) {
  return (archive, draft) => {
    const padding = Buffer.alloc((BLOCK - draft.length % BLOCK) % BLOCK);
    if (!draft.length || draft.length > MANIFEST_BYTES ||
        archive.length - (end - start) + BLOCK + draft.length + padding.length > ARCHIVE_BYTES) throw invalid();
    return Buffer.concat([archive.subarray(0, start), header('plugin.json', draft.length),
      draft, padding, archive.subarray(end)]);
  };
}

export function snapshot(base, observe) {
  const chunks = [], paths = new Set();
  const identity = observe && createHash('sha256');
  let edit;
  let total = 2 * BLOCK, count = 0;
  function walk(dir, prefix, depth) {
    if (depth > MAX_DEPTH || realpathSync(dir) !== dir || !lstatSync(dir).isDirectory()) throw invalid();
    const names = readdirSync(dir).sort();
    if (!names.length) throw invalid();
    for (const name of names) {
      const rel = prefix + name, key = rel.toLowerCase();
      if (rel.length > MAX_PATH || name.length > MAX_COMPONENT || !/^[\w-][\w.-]*$/.test(name) ||
          name.endsWith('.') || paths.has(key) || paths.size >= MAX_ENTRIES * MAX_DEPTH) throw invalid();
      paths.add(key);
      const path = join(dir, name), stat = lstatSync(path);
      identity?.update(`${stat.dev}/${stat.ino}/${stat.ctimeMs}\n`);
      if (stat.isDirectory()) { walk(path, rel + '/', depth + 1); continue; }
      if (++count > MAX_ENTRIES) throw invalid();
      const bytes = readRegular(path, ARCHIVE_BYTES - total - BLOCK);
      const padding = Buffer.alloc((BLOCK - bytes.length % BLOCK) % BLOCK);
      const start = total - 2 * BLOCK;
      total += BLOCK + bytes.length + padding.length;
      if (observe && rel === 'plugin.json') edit = overlay(start, total - 2 * BLOCK);
      if (total > ARCHIVE_BYTES) throw invalid();
      chunks.push(header(rel, bytes.length), bytes, padding);
    }
  }
  walk(base, '', 1);
  observe?.(identity.digest('hex'), edit);
  return Buffer.concat([...chunks, Buffer.alloc(2 * BLOCK)], total);
}

export function source(path) {
  if (lstatSync(path).isDirectory()) {
    const base = directory(path);
    return observe => snapshot(base, observe);
  }
  const absolute = resolve(path);
  const parent = directory(dirname(absolute));
  const file = join(parent, basename(absolute));
  return observe => {
    if (observe) {
      const stat = lstatSync(file);
      observe(`${stat.dev}/${stat.ino}/${stat.ctimeMs}`);
    }
    return readRegular(file, ARCHIVE_BYTES);
  };
}

export function digest(bytes) { return createHash('sha256').update(bytes).digest('hex'); }

export function desktopVersion() {
  const manifest = join(root, 'apps/work-desktop/Cargo.toml');
  return readRegular(manifest, MANIFEST_BYTES).toString().match(/^version\s*=\s*"([^"]+)"/m)[1];
}

// Resolve one trusted build artifact per CLI process. Hot reload still parses every
// changed archive in a fresh process without waiting on Cargo's workspace lock.
let inspector;
function buildInspector() {
  const build = spawnSync('cargo', ['build', '--offline', '--locked', '--message-format=json',
    '-p', 'work-plugin-api', '--example', 'dev_inspect'], {cwd:root, encoding:'utf8', maxBuffer:ARCHIVE_BYTES});
  if (build.error) throw build.error;
  if (build.status === 0) {
    for (const line of build.stdout.trim().split('\n')) {
      const event = JSON.parse(line);
      if (event.reason === 'compiler-artifact' && event.target.name === 'dev_inspect' &&
          event.target.kind.includes('example') && event.executable) return event.executable;
    }
  }
  throw new Error(build.stderr || tr('Inspector build failed', '检查器构建失败'));
}

// Prepare the trusted toolchain before listening. No package data is read
// until a validated browser request reaches the snapshot route.
export function prepareInspector() {
  inspector ??= buildInspector();
}

export function inspect(bytes, host) {
  prepareInspector();
  const result = spawnSync(inspector, [host], {cwd:root, input:bytes, encoding:'utf8', maxBuffer:ARCHIVE_BYTES});
  if (result.error) throw result.error;
  if (!result.stdout) throw new Error(result.stderr || tr('Inspector failed', '检查器运行失败'));
  const report = JSON.parse(result.stdout);
  if (report.error) throw new Error(report.error);
  if (result.status !== 0 || report.sha256 !== digest(bytes) || report.host !== host) throw invalid();
  return report;
}
