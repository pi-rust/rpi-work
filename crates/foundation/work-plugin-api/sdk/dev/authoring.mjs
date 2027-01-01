import {tr} from './strings.mjs';
import {nativeWorkspace} from './simulator.mjs';

// Component protocol 1 identifier and action bounds. All declarations come from the inspector.
const MAX_ACTIONS = 32, ID_LENGTH = 96;
const restrictions = ['localOnly','projectOnly','inspectorOnly','deniedEmptyArgs'];
function actions(info) {
  if (!info?.actions || typeof info.actions !== 'object' || Array.isArray(info.actions)) {
    throw new Error(tr('Invalid action map', '操作映射无效'));
  }
  const entries = Object.entries(info.actions);
  if (entries.length > MAX_ACTIONS || entries.some(([id,spec]) => !/^[\w.-]+$/.test(id) || id.length > ID_LENGTH ||
      id === '.' || id === '..' || typeof spec?.capability !== 'string' || !spec.capability ||
      restrictions.some(key => spec[key] !== undefined && typeof spec[key] !== 'boolean'))) {
    throw new Error(tr('Invalid action map', '操作映射无效'));
  }
  return entries.sort(([a],[b]) => a < b ? -1 : a > b ? 1 : 0);
}

/** Match action IDs and SDK names. Suggestions never treat a grant name as an action ID. */
export function complete(api, filter = '', info) {
  if (typeof filter !== 'string' || filter.length > ID_LENGTH || /[^\w.-]/.test(filter)) {
    throw new Error(tr('Invalid API filter', 'API 筛选条件无效'));
  }
  const match = value => value.toLowerCase().includes(filter.toLowerCase());
  if (!info) return api.filter(row => match(row.capability));
  const byName = new Map(api.map(row => [row.capability,row]));
  const declared = actions(info);
  const native = nativeWorkspace(info);
  return declared.filter(([id,spec]) => match(id) || match(spec.capability)).map(([action,spec]) => {
    const row = byName.get(spec.capability);
    if (native || row?.signature === 'never') {
      const shared = ['desktop.storage.get','desktop.storage.set','desktop.insertDraft'].includes(spec.capability);
      const valid = native && spec.localOnly && row && (row.signature === 'never' || shared);
      return {action, capability:spec.capability, signature:valid ? 'never' : null,
        restrictions:[...restrictions.filter(key => spec[key]),'nativeOnly'], insertText:null};
    }
    const args = /^(?:\[|\{ input: )(?:NoArgs|Record<string,never>)[,;]/.test(row?.signature) ? '{}' : 'args';
    return {action, capability:spec.capability, signature:row?.signature ?? null,
      restrictions:restrictions.filter(key => spec[key]),
      insertText:row ? `await work.call(${JSON.stringify(action)}, ${args})` : null};
  });
}

/** Emit a type-only companion to work.d.mts. Never guess argument types for unknown operations. */
export function types(info, api) {
  const rows = complete(api,'',info);
  if (rows.some(row => !row.signature)) throw new Error(tr('Missing SDK declaration', '缺少 SDK 类型声明'));
  const map = rows.map(({action,capability}) => `  ${JSON.stringify(action)}: ${JSON.stringify(capability)};`);
  if (nativeWorkspace(info)) return ['export type WorkspaceGrants = {', ...map, '};'].join('\n');
  return [`import type {ProjectClient, ProjectOperations} from './work.mjs';`,
    'export type Actions = {', ...map, '};', 'export type Work = ProjectClient<Actions>;',
    'export type Input<K extends keyof Actions> = ProjectOperations[Actions[K]][0];',
    'export type Output<K extends keyof Actions> = ProjectOperations[Actions[K]][1];'].join('\n');
}

// Strip Markdown delimiters, bidi and control characters.
const code = value => '`' + String(value).replace(/[`\p{Cc}\p{Cf}]/gu,' ') + '`';
function section(title, rows) {
  return rows.length ? ['',`## ${title}`,'',...rows.map(row => `- ${row}`)] : [];
}
function identity(info) {
  return [`# ${code(info.plugin)} ${code(info.version)}`, '',
    `WorkrPi ${code(info.requires)} · ${code(info.target)} · schema ${code(info.schemaVersion)}`,
    '',`SHA-256 ${code(info.sha256)}`];
}
const slotsTitle = () => tr('UI contributions', '界面贡献');
const workerTitle = () => tr('Worker permissions', '后台权限');
const dependenciesTitle = () => tr('Dependencies', '依赖');
const actionsTitle = () => tr('Panel actions', '面板操作');

/** Build a Markdown reference from a sanitized inspector snapshot and matching SDK types. */
export function reference(info, api) {
  return [...identity(info), ...section(slotsTitle(),info.slots.map(s => [s.id,s.slot,s.scope].map(code).join(' · '))),
    ...section(actionsTitle(),complete(api,'',info).map(row => [row.action,row.capability,...row.restrictions,
      row.signature ?? tr('Unknown signature','签名未知')].map(code).join(' · '))),
    ...section(workerTitle(),(info.workerPermissions ?? []).map(code)),
    ...section(dependenciesTitle(),info.dependencies.map(d => [d.kind,d.name,d.version,
      d.external ? tr('External','外部') : tr('Bundled','已打包'), d.pinned ? tr('Pinned','已锁定') : tr('Unpinned','未锁定')].map(code).join(' · '))),
    '',tr('Declarations require separate host grants. Verify scope and limits before use.',
      '声明的操作需宿主另行授权。使用前请核对作用域与限制。')].join('\n');
}

// Compare inspector-owned metadata only. Keep paths and nested key values private.
function surface(info) {
  const map = new Map();
  const put = (kind,id,detail) => map.set(`${kind}/${id}`,detail);
  for (const field of ['schemaVersion','requires','limited']) put('plugin',field,info[field]);
  for (const {id,scope,slot} of info.slots) put('ui',id,{scope,slot});
  for (const {id,scope,slot} of info.panels) put('panel',id,{scope,slot});
  for (const [id,spec] of actions(info)) put('action',id,[spec.capability,...restrictions.filter(key => spec[key])]);
  for (const permission of info.workerPermissions ?? []) put('worker',permission,true);
  for (const d of info.dependencies) put('dependency',`${d.kind}/${d.name}`,{
    version:d.version,external:d.external,pinned:d.pinned,sha256:d.sha256,bundle:d.bundle});
  for (const [kind,rows] of Object.entries(info.nested)) for (const row of rows) put(kind,row.id,row);
  return map;
}

// The inspector accepts SemVer. Compare numeric fields without JS number rounding.
function versionOrder(a,b) {
  const parts = version => version.split('+')[0].split(/-(.*)/s);
  const [aCore,aPre] = parts(a), [bCore,bPre] = parts(b);
  function compare(left,right) {
    const l = left.split('.'), r = right.split('.');
    for (let i = 0; i < Math.min(l.length,r.length); i++) {
      if (l[i] === r[i]) continue;
      const ln = /^\d+$/.test(l[i]), rn = /^\d+$/.test(r[i]);
      if (ln !== rn) return ln ? -1 : 1;
      if (ln && l[i].length !== r[i].length) return l[i].length-r[i].length;
      return l[i] < r[i] ? -1 : 1;
    }
    return l.length-r.length;
  }
  return compare(aCore,bCore) || (aPre && bPre ? compare(aPre,bPre) : Number(!!bPre)-Number(!!aPre));
}

/** Review both inspected versions. Changes in limits or unexposed payloads still need manual review. */
export function migration(before, after, api) {
  if (before.plugin !== after.plugin || before.target !== after.target) throw new Error(tr('Different plugins or targets','插件或目标平台不同'));
  const old = surface(before), next = surface(after), changes = [];
  for (const key of [...new Set([...old.keys(),...next.keys()])].sort()) {
    if (JSON.stringify(old.get(key)) === JSON.stringify(next.get(key))) continue;
    const change = !old.has(key) ? 'added' : !next.has(key) ? 'removed' : 'changed';
    changes.push({key,change,before:old.get(key),after:next.get(key)});
  }
  const unknown = complete(api,'',after).filter(r => !r.signature).map(r => r.action);
  const order = versionOrder(before.version,after.version);
  const downgrade = order > 0;
  const reusedVersion = order === 0 && before.sha256 !== after.sha256;
  const reviewLimits = Boolean(before.limited || after.limited);
  return {plugin:after.plugin,from:before.version,to:after.version,changes,unknown,reusedVersion,downgrade,reviewLimits,
    passed:!unknown.length && !downgrade && !reusedVersion && !reviewLimits && changes.every(c => c.change === 'added' &&
      /^(ui|panel|declarations|contributions)\//.test(c.key))};
}

/** Produce a draft without package text, code or user data. */
export function releaseNotes(info, api, previous) {
  const diff = previous && migration(previous,info,api);
  const labels = {added:tr('Added','新增'),removed:tr('Removed','移除'),changed:tr('Changed','变更')};
  const list = diff ? diff.changes.map(c => `${labels[c.change]} ${code(c.key)} ${code(JSON.stringify(c.before) ?? '–')} → ${code(JSON.stringify(c.after) ?? '–')}`)
    : [...surface(info)].map(([key,value]) => `${code(key)} ${code(JSON.stringify(value))}`);
  return [...identity(info),'',diff ? `${tr('Previous version','上个版本')} ${code(diff.from)}` : tr('Initial inventory','初始清单'),
    ...section(tr('Changes','变更'),list), '',diff && !diff.passed ? tr('Migration review required. Run migrate.','需复核迁移，请运行 migrate。') :
      tr('Review behavior and permissions before publishing.', '发布前请复核行为与授权。')].join('\n');
}

/** Draft human-readable store copy and setup steps from trusted field names only. */
export function listing(info, api) {
  const slots=[...new Set(info.slots.map(s=>s.slot))];
  const actions=complete(api,'',info);
  const grants=[...new Set(actions.map(a=>a.capability))];
  const worker=info.workerPermissions??[];
  const counts=tr(`${slots.length} UI locations · ${info.panels.length} panels · ${grants.length} panel permissions · ${worker.length} worker permissions`,
    `${slots.length} 个界面位置 · ${info.panels.length} 个面板 · ${grants.length} 项面板权限 · ${worker.length} 项后台权限`);
  return [...identity(info),'',counts,'',tr('Draft for review. Add the purpose and the data handled before publication.',
    '这是一份审核草稿。发布前请补充实际用途与数据处理说明。'),
    ...section(slotsTitle(),info.slots.map(s=>[s.slot,s.scope,s.id].map(code).join(' · '))),
    ...section(actionsTitle(),actions.map(a=>[a.capability,a.action,...a.restrictions].map(code).join(' · '))),
    ...section(workerTitle(),worker.map(code)),
    ...section(dependenciesTitle(),info.dependencies.map(d=>[d.name,d.version,d.external?tr('External','外部'):tr('Bundled','已打包')].map(code).join(' · '))),
    '',`## ${tr('Try locally','本机试用')}`,'',
    tr('1. Check the publisher, archive digest and desktop version before importing in plugin management.',
      '1. 核对发布者、归档摘要和桌面版本后，在插件管理中导入。'),
    tr('2. Review each requested permission. Decline the installation if the scope is unexpected.',
      '2. 逐项复核所需授权。若范围超出预期，请拒绝安装。'),
    slots.length?tr('3. Enable the plugin and open the declared location in its matching scope.',
      '3. 启用插件后，在对应作用域中打开上方列出的位置。'):
      tr('3. Confirm the activation instructions with the author. No UI location is declared.',
        '3. 此包未声明界面位置，请向作者核对启用方法。'),
    tr('4. Disable the plugin in management when finished. Review retained data separately.',
      '4. 使用结束后可在插件管理中停用插件，另行检查保留的数据。')].join('\n');
}
