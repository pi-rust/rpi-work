import {mockHost} from '../devtools.mjs';
import {tr} from './strings.mjs';

// Only probes have a synthetic response for arbitrary capabilities. The panel gets
// actual fixtures only, so a simulated grant cannot masquerade as a successful write.
export function simulator(report, panel, grants, local, probe = false) {
  const actions = Object.fromEntries(Object.entries(report.actions).filter(([, spec]) =>
    (!spec.projectOnly || panel.scope === 'project') &&
    (!spec.inspectorOnly || panel.slot === 'inspector.tabs') && (!probe || !spec.deniedEmptyArgs)));
  const handlers = probe
    ? Object.fromEntries(Object.values(actions).map(({capability}) => [capability, () => true]))
    : {'desktop.notify': args => {
        if (typeof args?.text !== 'string' || !args.text.trim() || /[\r\n]/.test(args.text) ||
            new TextEncoder().encode(args.text).length > 256) throw new Error(tr('Invalid notification', '通知无效'));
        return {shown:true};
      }};
  return mockHost(actions, handlers, {local, grants});
}

export async function simulate(report, grants, local) {
  const declared = new Set(Object.values(report.actions).map(s => s.capability));
  if (grants.some(grant => !declared.has(grant))) throw new Error(tr('Undeclared grant', '授权项未声明'));
  const rows = [];
  for (const panel of report.panels) {
    const host = simulator(report, panel, grants, local, true);
    try {
      for (const [action, spec] of Object.entries(report.actions)) {
        const allowed = await host.panel.call(action).catch(() => false);
        rows.push({panel:panel.id, action, capability:spec.capability, allowed});
      }
    } finally { host.close(); }
  }
  return rows;
}
