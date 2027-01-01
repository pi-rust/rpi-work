import {tr} from './strings.mjs';
import {pluginTests, releaseReview} from './checks.mjs';
import {apiView} from './api-view.mjs';
import {simulator, faults, FAULT_TIMEOUT_MS} from './simulator.mjs';
import {debugPanel} from '../devtools.mjs';
import {editor} from './editor.mjs';
import {element, button, select, group, table, json} from './views.mjs';

const POLL_MS = 1500, TIMEOUT_MS = 15000;
const main = document.querySelector('main'), nav = document.querySelector('nav');
const status = document.querySelector('output');
document.documentElement.lang = tr('en', 'zh-CN');
const yes = tr('Yes', '是'), no = tr('No', '否');
const pass = tr('Pass', '通过'), fail = tr('Failed', '失败');
const panelText = tr('Panel', '面板'), capabilityText = tr('Capability', '能力');
const hostText = tr('Host', '宿主版本');

function overview(report) {
  const {plugin, version, schemaVersion, target, requires, sha256, archiveBytes, dependencies, hosts} = report;
  const summary = group(`${plugin} · ${version}`);
  summary.append(element('p', `${target} · ${hostText} ${requires} · ${archiveBytes} B · schema ${schemaVersion}`),
    element('pre', `SHA-256 ${sha256}`));
  const compatibility = group(tr('Compatibility', '兼容性'));
  compatibility.append(table([hostText, tr('Archive inspection', '归档校验')], hosts.map(row => [row.host, row.accepted ? pass : fail])));
  const deps = group(tr('Dependencies', '依赖'));
  deps.append(table([tr('Kind', '类型'), tr('Name', '名称'), tr('Version', '版本要求'), 'SHA-256', tr('External', '外部依赖')],
    dependencies.map(d => [d.kind, d.name, d.version, d.pinned ? yes : no, d.external ? yes : no])));
  const panels = group(tr('Compiled panels', '编译后的面板'));
  panels.append(table([panelText, tr('Slot', '槽位'), tr('Scope', '作用域'), 'B'],
    report.panels.map(p => [p.id, p.slot, p.scope, p.bytes])));
  main.append(summary, compatibility, deps, panels);
}

function explorer({registry, slots, nested}) {
  const section = group(tr('Desktop slots', '桌面槽位'));
  const search = element('input'), results = element('div');
  search.type = 'search';
  search.placeholder = tr('Filter by slot or alias', '搜索槽位或别名');
  search.setAttribute('aria-label', search.placeholder);
  function filter() {
    const term = search.value.toLowerCase();
    const rows = registry.filter(r => r.slot.includes(term) || r.alias?.includes(term));
    results.replaceChildren(table([tr('Slot', '槽位'), tr('Alias', '别名'), tr('In this plugin', '当前插件')],
      rows.map(r => [r.slot, r.alias ?? '', slots.filter(s => s.slot === r.slot).map(s => `${s.id} (${s.scope})`).join(', ')])));
  }
  search.oninput = filter;
  filter();
  const children = group(tr('Nested slots in this plugin', '当前插件的嵌套槽位'));
  children.append(json(nested));
  section.append(search, results);
  main.append(children, section);
}

function diagnostics(report, signal) {
  const policy = group(tr('Permission inspector', '权限检查器'));
  policy.append(element('p', tr('Mock admission with empty arguments. Worker permissions are listed separately.',
    '仅用空参数模拟准入。后台权限单独列出。')), json({workerPermissions:report.workerPermissions, limited:report.limited}),
    table([tr('Action', '操作'), capabilityText, tr('Restrictions', '限制')], Object.entries(report.actions).map(([id, spec]) =>
      [id, spec.capability, Object.keys(spec).filter(k => spec[k] === true).join(', ')])));
  main.append(policy);
  if (!report.panels.length || !Object.keys(report.actions).length) return;
  const panel = select(panelText, report.panels.map(p => p.id));
  const action = select(tr('Action', '操作'), Object.keys(report.actions));
  const remote = element('input'), location = element('label');
  remote.type = 'checkbox';
  location.append(remote, tr('Remote', '远程'));
  const events = group(tr('Events and calls', '事件与调用'));
  const profile = group(tr('Mock call performance', '模拟调用性能'));
  const history = element('div'), stats = element('div');
  const fault = select(tr('Fault injection','故障注入'), ['', ...faults]);
  const labels = [tr('No fault','不注入'),tr('Handler failure','处理失败'),tr('Timeout','超时'),tr('Revoke during call','调用期间撤权'),tr('Navigate during call','调用期间切换页面')];
  for (const [i,option] of [...fault.options].entries()) option.textContent = labels[i];
  const outcome = element('output');
  let host, debug;
  const grants = new Set();
  function display() {
    history.replaceChildren(table(['#', tr('Type', '类型'), tr('Name', '名称'), tr('Result', '结果')],
      debug.history().map(r => [r.id, r.type, r.name, r.type === 'event' ? '' : r.ok ? tr('Allowed', '允许') : tr('Denied', '拒绝')])));
    stats.replaceChildren(table([tr('Action', '操作'), tr('Calls', '调用数'), tr('Errors', '错误数'), tr('Total ms', '总耗时 ms'), tr('Peak ms', '峰值 ms')],
      debug.profile().map(r => [r.action, r.count, r.errors, r.totalMs.toFixed(2), r.peakMs.toFixed(2)])));
  }
  function close() {
    debug?.detach();
    host?.close();
  }
  function reset() {
    close();
    const entry = report.panels.find(p => p.id === panel.value);
    outcome.textContent = '';
    host = simulator(report, entry, grants, !remote.checked, true, fault.value || undefined);
    debug = debugPanel(host.panel);
    display();
  }
  signal.addEventListener('abort', close, {once:true});
  panel.onchange = remote.onchange = fault.onchange = reset;
  policy.append(panel, location);
  for (const capability of new Set(Object.values(report.actions).map(s => s.capability))) {
    const box = element('input'), label = element('label');
    box.type = 'checkbox';
    box.onchange = () => {
      if (box.checked) grants.add(capability);
      else { host.revoke(capability); grants.delete(capability); }
      reset();
    };
    label.append(box, capability);
    policy.append(label);
  }
  const probe = button(tr('Probe', '探测'), async () => {
    // Each fault gets a fresh mock so denied calls cannot inherit an earlier injection.
    if (fault.value) reset();
    const attached = debug;
    probe.disabled = true;
    await attached.call(action.value,{},fault.value === 'timeout' ? FAULT_TIMEOUT_MS : undefined).catch(() => {});
    probe.disabled = false;
    if (debug !== attached || signal.aborted) return;
    if (fault.value) {
      outcome.textContent = host.injected() ? tr('Fault injected','已注入故障') : tr('Denied before injection','注入前已拒绝');
      if (fault.value === 'timeout') host.navigate();
    }
    display();
  });
  events.append(action, fault, probe, outcome, button(tr('Emit theme', '模拟主题事件'), () => {
    host.emit({type:'theme', mode:'light', values:{}});
    display();
  }), button(tr('Clear', '清空'), reset), history);
  profile.append(stats);
  main.append(events, profile);
  reset();
}

function release(report, signal) {
  const section = group(tr('Local checks', '本地检查')), results = element('div');
  const run = button(tr('Run plugin tests', '运行插件测试'), async () => {
    run.disabled = true;
    results.replaceChildren();
    try {
      const tests = await pluginTests(report);
      if (signal.aborted) return;
      const {passed, advice} = releaseReview(report, report.hosts, tests);
      results.append(element('h3', passed ? pass : fail),
        table([tr('Test', '测试'), tr('Probes', '探测次数'), tr('Failures', '失败数')], tests.map(r => [r.name, r.count, r.failed])),
        ...advice.map(text => element('p', text)));
    } catch { results.append(element('p', fail)); }
    finally { run.disabled = false; }
  });
  section.append(element('p', tr('Checks the source snapshot, including the host matrix. No publishing.',
    '校验源快照及宿主矩阵。不会发布。')), run, results);
  const scan = group(tr('Offline scan','离线扫描'));
  scan.append(element('p',tr('Heuristic checks of compiled panels and declarations. Review worker code separately.',
    '启发式检查编译后的面板和声明。后台代码需单独复核。')),
    element('strong',report.scan.passed ? pass : fail),
    table([tr('Rule','规则'),tr('Target','目标'),tr('Severity','级别')],report.scan.findings.map(f => [f.rule,f.target,f.severity])));
  main.append(section,scan);
}

const pages = new Map([[tr('Package', '归档'), overview], [tr('Manifest & playground', '清单与组件'), editor],
  [tr('SDK & files','SDK 与生成文件'), apiView], [tr('Slots', '槽位'), explorer], [tr('Permissions & events', '权限与事件'), diagnostics], [tr('Release', '发布检查'), release]]);
let page = overview, snapshot, session, closed = false;
function render() {
  session?.abort();
  main.replaceChildren();
  nav.replaceChildren();
  if (!snapshot || snapshot.error) {
    status.textContent = tr('Studio stopped. Check the source.', '工作室已暂停，请检查源文件。');
    return;
  }
  session = new AbortController();
  status.textContent = `${snapshot.plugin} · ${snapshot.host} · #${snapshot.serial}`;
  for (const [name, view] of pages) {
    const tab = button(name, () => { if (view !== page) { page = view; render(); } });
    tab.setAttribute('aria-pressed', String(view === page));
    nav.append(tab);
  }
  page(snapshot, session.signal, main);
}
async function poll() {
  try {
    const headers = snapshot ? {'If-None-Match':`"${snapshot.serial}"`} : {};
    const response = await fetch('snapshot', {headers, credentials:'omit', redirect:'error', signal:AbortSignal.timeout(TIMEOUT_MS)});
    if (response.status !== 304) {
      snapshot = response.ok ? await response.json() : null;
      if (!closed) render();
    }
  } catch { if (!closed) { snapshot = null; render(); } }
  if (!closed) setTimeout(poll, POLL_MS);
}
window.addEventListener('pagehide', () => { closed = true; session?.abort(); }, {once:true});
poll();
