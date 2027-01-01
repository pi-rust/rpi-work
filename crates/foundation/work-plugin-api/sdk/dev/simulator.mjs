import {mockHost} from '../devtools.mjs';
import {tr} from './strings.mjs';

// Faults run inside the admitted mock route, after every scope, limit and grant check.
export const faults = ['failure','timeout','revoke','navigate'];
export const FAULT_TIMEOUT_MS = 15;
function checkFault(fault) {
  if (fault !== undefined && !faults.includes(fault)) throw new Error(tr('Invalid fault', '故障类型无效'));
}

// The inspector requires the launch grant for independent workspaces. The native
// view never receives a panel bridge, including for shared storage and draft grants.
export function nativeWorkspace(report) {
  return Object.values(report.actions).some(spec => spec.capability === 'desktop.workspace.launch');
}

// Only probes have a synthetic response for arbitrary capabilities. The panel gets
// actual fixtures only, so a simulated grant cannot masquerade as a successful write.
export function simulator(report, panel, grants, local, probe = false, fault) {
  checkFault(fault);
  if (fault && !probe) throw new Error(tr('Faults require a probe', '故障注入仅适用于探测'));
  let host, injected = false;
  function fixture(_, {action, signal}) {
    if (!fault) return true;
    injected = true;
    if (fault === 'failure') throw new Error();
    if (fault === 'timeout') return new Promise(resolve => signal.addEventListener('abort', () => resolve(true), {once:true}));
    if (fault === 'revoke') host.revoke(actions[action].capability);
    else host.navigate();
    return true; // A late success must be ignored by mockHost.
  }
  const actions = nativeWorkspace(report) ? {} : Object.fromEntries(Object.entries(report.actions).filter(([, spec]) =>
    (!spec.projectOnly || panel.scope === 'project') &&
    (!spec.inspectorOnly || panel.slot === 'inspector.tabs') && (!probe || !spec.deniedEmptyArgs)));
  const handlers = probe
    ? Object.fromEntries(Object.values(actions).map(({capability}) => [capability, fixture]))
    : {'desktop.notify': args => {
        if (typeof args?.text !== 'string' || !args.text.trim() || /[\r\n]/.test(args.text) ||
            new TextEncoder().encode(args.text).length > 256) throw new Error(tr('Invalid notification', '通知无效'));
        return {shown:true};
      }};
  host = mockHost(actions, handlers, {local, grants});
  return fault ? Object.freeze({...host, injected:() => injected}) : host;
}

export async function simulate(report, grants, local, fault) {
  checkFault(fault);
  const declared = new Set(Object.values(report.actions).map(s => s.capability));
  if (typeof local !== 'boolean' || !Array.isArray(grants) || grants.length !== new Set(grants).size ||
      grants.some(grant => !declared.has(grant))) throw new Error(tr('Invalid or duplicate grant', '授权项无效或重复'));
  const rows = [];
  for (const panel of report.panels) {
    for (const [action, spec] of Object.entries(report.actions)) {
      // Isolate injections so revoking one capability cannot mask another probe.
      const host = simulator(report, panel, grants, local, true, fault);
      try {
        const allowed = await host.panel.call(action, {}, fault === 'timeout' ? FAULT_TIMEOUT_MS : undefined).catch(() => false);
        const row = {panel:panel.id, action, capability:spec.capability, allowed};
        if (fault) Object.assign(row, {fault, injected:host.injected(),
          outcome:JSON.parse(host.panel.exportDiagnostics()).recent.at(-1).outcome});
        rows.push(row);
      } finally { host.close(); }
    }
  }
  return rows;
}
