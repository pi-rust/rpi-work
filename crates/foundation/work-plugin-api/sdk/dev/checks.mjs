import {simulate, simulator, nativeWorkspace} from './simulator.mjs';
import {tr} from './strings.mjs';

// Small matrix to bound synchronous inspector work per source revision.
const MAX_HOSTS = 8;
export function targets(host, extra = []) {
  const versions = [...new Set([host, ...extra])];
  if (versions.length > MAX_HOSTS || versions.some(v => v.length > 64 ||
      !/^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/.test(v))) {
    throw new Error(tr('Use up to eight stable host versions', '最多指定八个稳定版宿主版本号'));
  }
  return versions;
}

export function matrix(bytes, versions, inspect, verified) {
  return versions.map(host => {
    try {
      const report = verified?.host === host ? verified : inspect(bytes, host);
      return {host, accepted:report.host === host};
    } catch { return {host, accepted:false}; }
  });
}

// Only inspector metadata enters Studio. Never forward panel HTML, manifest bodies,
// dependency paths, configuration, inspector exceptions or runtime payloads.
export function metadata(report) {
  const {plugin, version, schemaVersion, host, requires, target, sha256, archiveBytes, actions,
    limited, slots, nested, workerPermissions, dependencies, external} = report;
  return {plugin, version, schemaVersion, host, requires, target, sha256, archiveBytes, actions,
    limited, slots, workerPermissions,
    nested:{declarations:nested.declarations ?? [], contributions:(nested.contributions ?? []).map(
      ({id, target, component, key, operation, priority}) => ({id, target, component, keyed:key != null, operation, priority}))},
    panels:report.panels.map(({id, scope, slot, bytes}) => ({id, scope, slot, bytes})),
    dependencies:dependencies.map(({kind, name, version, sha256}) => ({kind, name, version,
      pinned:Boolean(sha256), external:external.some(dep => dep.kind === kind && dep.name === name)}))};
}

// Synthetic empty-argument admission only. Never import a plugin or invoke its tests.
export async function pluginTests(report) {
  const grants = [...new Set(Object.values(report.actions).map(spec => spec.capability))];
  const denied = await simulate(report, [], true);
  const local = await simulate(report, grants, true);
  const remote = await simulate(report, grants, false);
  const panels = new Map(report.panels.map(panel => [panel.id, panel]));
  const checks = [];
  function record(name, rows, expected) {
    checks.push({name, count:rows.length, failed:rows.filter(row => row.allowed !== expected(row)).length});
  }
  const eligible = ({action, panel}) => {
    const spec = report.actions[action], entry = panels.get(panel);
    return !nativeWorkspace(report) && !spec.deniedEmptyArgs && (!spec.projectOnly || entry.scope === 'project') &&
      (!spec.inspectorOnly || entry.slot === 'inspector.tabs');
  };
  record('defaultDenied', denied, () => false);
  record('local', local, eligible);
  record('remote', remote, row => eligible(row) && !report.actions[row.action].localOnly);
  const revoked = [];
  for (const panel of report.panels) {
    const host = simulator(report, panel, grants, true, true);
    try {
      const pending = Object.keys(report.actions).map(action =>
        host.panel.call(action).then(() => ({allowed:true}), () => ({allowed:false})));
      for (const grant of grants) host.revoke(grant);
      revoked.push(...await Promise.all(pending));
    } finally { host.close(); }
  }
  record('revoked', revoked, () => false);
  return checks;
}

export function releaseReview(info, hosts, tests, evidence) {
  const advice = [];
  if (hosts.some(row => !row.accepted)) advice.push(tr('Review rejected host versions', '检查未通过的宿主版本'));
  if (tests.some(row => row.failed)) advice.push(tr('Resolve permission failures', '修复权限测试失败项'));
  if (!tests.some(row => row.count)) advice.push(tr('No panel actions to probe', '没有可探测的面板操作'));
  if (info.dependencies.some(d => d.external)) advice.push(tr('Verify external resources at install time', '安装时确认外部资源'));
  if (nativeWorkspace(info)) advice.push(tr('Review native workspace grants and runtime separately', '单独审核原生工作区授权和运行包'));
  if (info.workerPermissions?.length) advice.push(tr('Review worker grants separately', '单独审核后台授权'));
  if (info.slots.length && !evidence?.length) advice.push(tr('Review screenshots for private content', '检查截图及其中的隐私内容'));
  return {passed:hosts.every(row => row.accepted) && tests.every(row => !row.failed), advice};
}
