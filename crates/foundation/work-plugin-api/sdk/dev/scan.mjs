import {complete} from './authoring.mjs';

// Fixed linear patterns over bounded compiled HTML. Only rule IDs and inspector IDs leave the scanner.
const rules = [
  ['dynamicCode', /\b(?:eval|Function)\s*\(/],
  ['htmlSink', /\.(?:innerHTML|outerHTML)\s*=|\binsertAdjacentHTML\s*\(/],
  ['network', /\b(?:fetch|WebSocket|EventSource|XMLHttpRequest|sendBeacon)\s*\(|<script\b[^<>]*\bsrc\s*=/i],
  ['persistentStorage', /\b(?:localStorage|indexedDB|document\.cookie)\b/],
  ['privateKey', /-----BEGIN (?:[A-Z0-9]+ )?PRIVATE KEY-----/],
];

/** Offline review of inspected panel HTML and declaration metadata. Does not evaluate package code. */
export function scan(report, api) {
  const findings = [];
  function add(rule, target, severity = 'review') { findings.push({rule,target,severity}); }
  for (const {id,html} of report.panels) {
    if (typeof html !== 'string') { add('missingPanel',id,'error'); continue; }
    for (const [rule,pattern] of rules) if (pattern.test(html)) {
      add(rule,id,['dynamicCode','privateKey'].includes(rule) ? 'error' : 'review');
    }
  }
  for (const row of complete(api,'',report)) {
    if (!row.signature) add('missingType',row.action,'error');
    if (row.capability === 'desktop.workspace.launch') add('nativeWorkspace',row.action);
    if (row.restrictions.includes('deniedEmptyArgs')) add('limitedProbe',row.action);
    if (/^desktop\.(?:network|secrets|vault|tools|browser)\./.test(row.capability)) add('sensitiveAction',row.action);
  }
  for (const {kind,name,sha256} of report.external) if (!sha256) add('unpinnedExternal',`${kind}/${name}`);
  if (report.workerPermissions?.length) add('reviewWorker',report.plugin);
  return {plugin:report.plugin,sha256:report.sha256,panels:report.panels.length,
    passed:!findings.some(row => row.severity === 'error'),findings};
}
