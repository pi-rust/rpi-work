import {readdirSync} from 'node:fs';
import {join} from 'node:path';
import {crc32, inflateSync} from 'node:zlib';
import {directory, readRegular} from './archive.mjs';
import {tr} from './strings.mjs';

// Optional local evidence profile. Screenshots are never archive payloads.
const MAX_IMAGES = 8, MAX_BYTES = 8 * 1024 * 1024, MAX_SIDE = 4096;
const fail = () => { throw new Error(tr('Invalid screenshot set or PNG', '截图集合或 PNG 无效')); };
function dimensions(bytes) {
  if (bytes.subarray(0,8).toString('hex') !== '89504e470d0a1a0a') fail();
  let width, height, stride;
  const data = [];
  for (let offset = 8; offset + 12 <= bytes.length;) {
    const length = bytes.readUInt32BE(offset), start = offset + 8, end = start + length;
    const type = bytes.toString('latin1', offset + 4, start);
    if (end + 4 > bytes.length || crc32(bytes.subarray(offset + 4, end)) !== bytes.readUInt32BE(end)) fail();
    if (offset === 8) {
      if (type !== 'IHDR' || length !== 13) fail();
      width = bytes.readUInt32BE(start);
      height = bytes.readUInt32BE(start + 4);
      const color = bytes[start + 9];
      if (!width || !height || width > MAX_SIDE || height > MAX_SIDE || bytes[start + 8] !== 8 ||
          ![2,6].includes(color) || bytes.subarray(start + 10, end).some(Boolean)) fail();
      stride = width * (color === 2 ? 3 : 4) + 1;
    } else if (type === 'IDAT') data.push(bytes.subarray(start, end));
    else if (type === 'IEND') {
      if (length || end + 4 !== bytes.length || !data.length) fail();
      const pixels = inflateSync(Buffer.concat(data), {maxOutputLength:stride * height});
      if (pixels.length !== stride * height) fail();
      for (let i = 0; i < pixels.length; i += stride) if (pixels[i] > 4) fail();
      return {width, height};
    } else if (!['sRGB','gAMA','pHYs','cHRM'].includes(type)) fail();
    offset = end + 4;
  }
  fail();
}
export function screenshots(path) {
  const base = directory(path), files = readdirSync(base).sort();
  if (!files.length || files.length > MAX_IMAGES) fail();
  return files.map(file => {
    if (!/^[a-z0-9][a-z0-9_-]{0,63}\.png$/.test(file)) fail();
    const bytes = readRegular(join(base, file), MAX_BYTES);
    return {file, bytes:bytes.length, ...dimensions(bytes)};
  });
}
