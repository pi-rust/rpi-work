// Node-only adapter for the existing, revision-checked Studio directory overlay.
import {digest, MANIFEST_BYTES} from './archive.mjs';
import {matrix} from './checks.mjs';
import {compileLayout,layoutArchive,layoutTag,TAR_BLOCK} from './designer.mjs';

// Only the directory encoder can provide an overlay. Skip unrelated payloads by
// their encoder-owned header lengths. Never search scripts or read an uploaded tar.
function layoutRequest(bytes) {
  const marker = Buffer.from(`["${layoutTag}",`);
  for (let pos = 0; pos + TAR_BLOCK <= bytes.length;) {
    const size = Number.parseInt(bytes.toString('ascii',pos+124,pos+135),8);
    if (!Number.isSafeInteger(size) || size < 0) return;
    const start = pos + TAR_BLOCK;
    if (bytes.toString('ascii',pos,pos+12) === 'plugin.json\0' && bytes[pos+345] === 0) {
      const body = bytes.subarray(start,start+size);
      if (!body.subarray(0,marker.length).equals(marker)) return;
      if (size > MANIFEST_BYTES || size !== body.length) throw new RangeError();
      const tuple = JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(body));
      if (tuple.length !== 2 || tuple[0] !== layoutTag) throw new TypeError();
      return tuple;
    }
    pos = start + Math.ceil(size/TAR_BLOCK)*TAR_BLOCK;
  }
}

/** Return only independent project evidence. Ordinary drafts keep their original validation path. */
export function inspectLayout(overlay,registry,versions,inspect) {
  const tuple = layoutRequest(overlay);
  if (!tuple) return;
  const host = versions[0];
  const {source,manifest} = compileLayout(tuple[1],{registry,host,manifestBytes:MANIFEST_BYTES});
  const bytes = Buffer.from(layoutArchive(source));
  const report = inspect(bytes,host);
  const {plugin,version,sha256,archiveBytes,requires,schemaVersion,target} = report;
  if (plugin !== manifest.id || version !== manifest.version || schemaVersion !== manifest.schemaVersion ||
      requires !== manifest.engines.work || report.host !== host || sha256 !== digest(bytes) || archiveBytes !== bytes.length ||
      report.dependencies.length || report.panels.length || report.workerPermissions != null || Object.keys(report.actions).length ||
      report.slots.length !== manifest.contributions.length || report.slots.some(({id,slot,scope},i) => {
        const expected = manifest.contributions[i];
        return id !== expected.id || slot !== expected.slot || scope !== expected.scope;
      })) throw new TypeError();
  return {layout:layoutTag,plugin,version,sha256,archiveBytes,requires,schemaVersion,target,
    hosts:matrix(bytes,versions,inspect,report)};
}
