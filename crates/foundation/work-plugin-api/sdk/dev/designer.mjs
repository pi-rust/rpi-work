import {tr} from './strings.mjs';
import {template} from './templates.mjs';
import {element, button} from './views.mjs';

// Manifest::validate caps schema 2 contributions. The card template owns the target slot and scope.
export const MAX_CONTRIBUTIONS = 32;
const palette = new Map([
  ['progress', [tr('Progress','进度'),null]],
  ['badge', [tr('Badge','徽章'),{label:tr('Ready','就绪')}]],
  ['metric', [tr('Metric','指标'),{label:tr('Tasks','任务'),value:'3'}]],
  ['alert', [tr('Alert','提示'),{level:'info',message:tr('Check the result','请检查结果')}]],
  ['empty', [tr('Empty state','空状态'),{message:tr('No tasks','暂无任务')}]],
  ['list', [tr('List','列表'),{items:[tr('Build','构建'),tr('Test','测试')]}]],
]);
function editable(value) {
  return value?.schemaVersion === 2 && Array.isArray(value.contributions) && value.contributions.length <= MAX_CONTRIBUTIONS &&
    value.contributions.every(row => row && typeof row === 'object' && typeof row.id === 'string');
}

/** Apply an internal palette kind or an existing row index. A null destination deletes an existing row. */
export function arrange(value, source, destination, report) {
  const invalid = () => new Error(tr('Cannot apply this edit','无法应用此编辑'));
  if (!editable(value)) throw invalid();
  const rows = value.contributions.slice();
  let item;
  if (palette.has(source)) {
    if (rows.length >= MAX_CONTRIBUTIONS || destination === null) throw invalid();
    item = newCard(source,rows,report);
  } else {
    if (!Number.isInteger(source) || source < 0 || source >= rows.length) throw invalid();
    [item] = rows.splice(source,1);
  }
  if (destination !== null) {
    if (!Number.isInteger(destination) || destination < 0 || destination > rows.length) throw invalid();
    rows.splice(destination,0,item);
  }
  const text = JSON.stringify({...value,contributions:rows},null,2);
  if (new TextEncoder().encode(text).length > report.manifestBytes) throw invalid();
  return text;
}

/** Bind each drag to this draft only. Never parse dropped text, files, URLs or HTML. */
export function designer(value, report, cards, commit) {
  const tools = element('div');
  if (!report.editable || !editable(value)) return tools;
  const count = value.contributions.length;
  const status = element('output');
  function apply(source,target) {
    try { commit(arrange(value,source,target,report)); }
    catch { status.textContent = tr('Edit rejected. Check draft size and fields.','编辑被拒绝，请检查草稿大小和字段。'); }
  }
  const {draggable,target} = cardDrag((source,index) => apply(source,
    typeof source === 'number' ? Math.min(count-1,index) : index));
  tools.append(element('p',tr('Drag or click to add a project task card. Move cards to reorder manifest entries. Explicit order fields are preserved.',
    '拖入或点击添加项目任务卡片。移动卡片可调整清单条目顺序，保留已有 order 字段。')));
  for (const [kind,[label]] of palette) {
    const add = button('+ '+label,() => apply(kind,count));
    add.disabled = count >= MAX_CONTRIBUTIONS;
    if (!add.disabled) draggable(add,kind);
    tools.append(add);
  }
  for (const [index,card] of [...cards.children].entries()) {
    draggable(card,index);
    target(card,index);
    const up = button(tr('Up','上移'),() => apply(index,index-1));
    const down = button(tr('Down','下移'),() => apply(index,index+1));
    up.disabled = !index;
    down.disabled = index === count-1;
    card.append(element('code',value.contributions[index].id), up, down, button(tr('Remove','移除'),() => apply(index,null)));
  }
  const end = element('div',tr('Drop at end','拖放到末尾'));
  end.className = 'drop';
  target(end,count);
  cards.append(end);
  tools.append(status);
  return tools;
}

/** Keep drag state local to a single rendering. Only trusted controls supply sources. */
export function cardDrag(apply) {
  let drag;
  function draggable(node,source) {
    node.draggable = true;
    node.ondragstart = event => {
      drag = source;
      event.dataTransfer.effectAllowed = 'copyMove';
      event.dataTransfer.setData('application/x-workrpi-card','card');
    };
    node.ondragend = () => { drag = undefined; };
  }
  function target(node,index) {
    node.ondragover = event => {
      event.preventDefault();
      if (drag !== undefined) event.dataTransfer.dropEffect = typeof drag === 'string' ? 'copy' : 'move';
    };
    node.ondrop = event => {
      event.preventDefault();
      event.stopPropagation();
      if (drag === undefined) return;
      const source = drag;
      drag = undefined;
      apply(source,index);
    };
  }
  return {draggable,target};
}

/** Shared defaults for the original manifest editor and the independent layout canvas. */
export function newCard(kind,rows,report) {
  const [title,fields] = palette.get(kind);
  const item = template('card',report.plugin,report.host).contributions[0];
  item.title = title;
  if (fields) item.component = {kind,...structuredClone(fields)};
  const ids = new Set(rows.map(row => row.id));
  let n = 0;
  do { item.id = `${kind}-${++n}`; } while (ids.has(item.id));
  return item;
}

// A curated subset of UiSlot::supports_component. Require a current registry entry
// as well. Each preset chooses one permitted scope and never infers a grant.
const locations = [
  ['top','workspace.welcome.sections','device',tr('Welcome','欢迎页')],
  ['top','workspace.dashboard.cards','project',tr('Dashboard','仪表盘')],
  ['top','workspace.notification.items','device',tr('Notifications','通知')],
  ['left','file.tree.providers','project',tr('File tree','文件树')],
  ['left','workspace.tasks.items','project',tr('Tasks','任务')],
  ['left','test.explorer.providers','project',tr('Tests','测试')],
  ['left','agent.details.sections','device',tr('Agents','智能体')],
  ['center','conversation.agent.header','session',tr('Conversation header','会话顶部')],
  ['center','conversation.goal.status','session',tr('Goal status','目标状态')],
  ['center','conversation.tool.running','session',tr('Running tool','工具运行中')],
  ['center','composer.preflight.sections','session',tr('Composer','输入框')],
  ['right','browser.inspector.sections','project',tr('Browser inspector','浏览器检查器')],
  ['right','git.review.sections','project',tr('Git review','Git 审查')],
  ['right','model.parameters.sections','device',tr('Model parameters','模型参数')],
  ['right','provider.detail.sections','device',tr('Provider details','提供商详情')],
  ['bottom','terminal.status.items','project',tr('Terminal','终端')],
  ['bottom','editor.statusbar','project',tr('Editor status','编辑器状态')],
  ['bottom','workspace.global.status','device',tr('Global status','全局状态')],
];

/** Bilingual location search, including the checkout's canonical aliases. */
export function positions(registry,query = '') {
  const bySlot = new Map(registry.map(r => [r.slot,r.alias]));
  const term = query.trim().toLowerCase();
  return locations.filter(([,slot,scope,name]) => bySlot.has(slot) &&
    [slot,scope,name,bySlot.get(slot)].some(value => value?.toLowerCase().includes(term)))
    .map(([region,slot,scope,name]) => ({region,slot,scope,name}));
}

/** Presentation-only scenarios. No paths, callbacks, expressions or host events. */
export const stages = [tr('Queued','排队中'),tr('Running','运行中'),tr('Passed','已通过'),tr('Failed','失败')];
const samples = new Map([
  ['build.percent',[0,60,100,40]],
  ['build.tasks',['0','3','5','2']],
  ['build.state',stages],
  ['build.steps',[[tr('Waiting','等待')],[tr('Build','构建'),tr('Test','测试')],[tr('Done','完成')],[tr('Check logs','检查日志')]]],
]);
const fields = new Map([
  ['progress',['percent','build.percent']], ['metric',['value','build.tasks','build.state']],
  ['badge',['label','build.state','build.tasks']], ['alert',['message','build.state']],
  ['empty',['message','build.state']], ['list',['items','build.steps']],
]);
export const cardKinds = [...palette].map(([kind,[label]]) => ({kind,label}));
const invalid = () => new Error(tr('Invalid layout','布局无效'));

/** Describe the editable value and the compatible sample fields of a palette card. */
export function bindingOptions(kind) {
  if (!fields.has(kind)) throw invalid();
  const [key,...choices] = fields.get(kind);
  return {key,choices};
}

/** Resolve a fixed binding into a fresh static component. */
export function simulateCard(component,binding,stage) {
  const {key,choices} = bindingOptions(component.kind);
  if (!Number.isInteger(stage) || stage < 0 || stage >= stages.length) throw invalid();
  if (binding === '') return structuredClone(component);
  if (!choices.includes(binding)) throw invalid();
  return {...component,[key]:structuredClone(samples.get(binding)[stage])};
}

// Manifest::validate, ui::valid_contribution and ui_component::valid_for use UTF-8 bytes.
const TITLE_BYTES = 120;
export const CELL_BYTES = 160, BODY_BYTES = 512, MAX_LIST_ROWS = 24;
const encoder = new TextEncoder();
function exact(value,keys) {
  if (!value || typeof value !== 'object' || Array.isArray(value) || Object.keys(value).length !== keys.length ||
      !keys.every(k => Object.hasOwn(value,k))) throw invalid();
}
function text(value,max) {
  if (typeof value !== 'string' || !value.trim() || /[\p{Cc}\p{Cs}]/u.test(value) || encoder.encode(value).length > max) throw invalid();
}
function checkComponent(c) {
  const {key} = bindingOptions(c?.kind);
  const extra = c.kind === 'metric' ? ['label'] : c.kind === 'alert' ? ['level'] : [];
  exact(c,['kind',key,...extra]);
  if (c.kind === 'metric') text(c.label,CELL_BYTES);
  if (c.kind === 'alert' && !['info','success','warning','error'].includes(c.level)) throw invalid();
  if (key === 'percent') {
    if (!Number.isInteger(c.percent) || c.percent < 0 || c.percent > 100) throw invalid();
  } else if (key === 'items') {
    if (!Array.isArray(c.items) || !c.items.length || c.items.length > MAX_LIST_ROWS) throw invalid();
    for (const item of c.items) text(item,CELL_BYTES);
  } else text(c[key],key === 'message' ? BODY_BYTES : CELL_BYTES);
}

// The normal manifest editor accepts objects only. This versioned JSON tuple requests
// inspection of an independent, bounded project on the same revision-checked route.
export const layoutTag = 'workrpi.layout.v1';
/** Compile only plain, typed card values. Scope, order and engine come from trusted inputs. */
export function compileLayout(design,{registry,host,manifestBytes}) {
  exact(design,['id','version','name','rows']);
  const {id,version,name,rows} = design;
  text(id,64);
  text(name,TITLE_BYTES);
  text(version,64);
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version) ||
      !Array.isArray(rows) || !rows.length || rows.length > MAX_CONTRIBUTIONS) throw invalid();
  const slots = new Map(positions(registry).map(p => [p.slot,p.scope])), ids = new Set();
  const contributions = rows.map((row,index) => {
    exact(row,['id','title','slot','component']);
    const {id,title,slot,component} = row;
    text(id,64);
    text(title,TITLE_BYTES);
    if (!/^[a-z][a-z0-9-]*$/.test(id) || id.endsWith('-') || ids.has(id) || !slots.has(slot)) throw invalid();
    ids.add(id);
    checkComponent(component);
    return {type:'ui',id,title,slot,scope:slots.get(slot),order:index,component};
  });
  const manifest = {...template('card',id,host),name,version,contributions};
  const source = JSON.stringify(manifest,null,2) + '\n';
  const request = JSON.stringify([layoutTag,design]);
  if (encoder.encode(source).length > manifestBytes || encoder.encode(request).length > manifestBytes) throw invalid();
  return {source,request,manifest};
}

// Match archive.mjs's reproducible POSIX ustar encoder for these fixed short names.
// The server and browser compute the package independently and compare digests.
export const TAR_BLOCK = 512;
function tar(files) {
  const parts = [];
  const octal = (n,size) => n.toString(8).padStart(size,'0');
  for (const [path,text] of files) {
    const bytes = encoder.encode(text), header = new Uint8Array(TAR_BLOCK);
    header.set(encoder.encode(path));
    header.set(encoder.encode('0000644\x000000000\x000000000\x00'+octal(bytes.length,11)+'\x00'+octal(0,11)+'\x00        0'),100);
    header.set(encoder.encode('ustar\x0000'),257);
    header.set(encoder.encode(octal(header.reduce((sum,b) => sum+b,0),6)+'\x00 '),148);
    parts.push(header,bytes,new Uint8Array((TAR_BLOCK-bytes.length%TAR_BLOCK)%TAR_BLOCK));
  }
  parts.push(new Uint8Array(2*TAR_BLOCK));
  const result = new Uint8Array(parts.reduce((sum,p) => sum+p.length,0));
  let offset = 0;
  for (const part of parts) { result.set(part,offset); offset += part.length; }
  return result;
}

/** Only the generated manifest belongs in the plugin archive. */
export function layoutArchive(source) {
  return tar([['plugin.json',source]]);
}

// Entirely fixed source, with no substitution of titles, paths, code or user data.
const unitTest = `import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read = file => JSON.parse(readFileSync(new URL(file,import.meta.url),'utf8'));
const plugin = read('./plugin/plugin.json');
const evidence = read('./acceptance.json');
test('identity, order and location', () => {
  assert.equal(plugin.schemaVersion,2);
  assert.equal(plugin.id,evidence.plugin);
  assert.equal(plugin.version,evidence.version);
  assert.deepEqual(plugin.contributions.map(({id,slot,scope,order,component}) =>
    ({id,slot,scope,order,kind:component.kind})),evidence.cards);
});
test('declarative only', () => {
  assert.deepEqual(Object.keys(plugin).sort(),['contributions','engines','id','name','schemaVersion','version']);
  for (const row of plugin.contributions) {
    assert.equal(row.type,'ui');
    assert.deepEqual(Object.keys(row).sort(),['component','id','order','scope','slot','title','type']);
  }
});
`;

/** Build a source distribution separate from the inspected, manifest-only package. */
export function projectArchive(source,evidence,storeCopy) {
  const readme = [tr('# WorkrPi card project','# WorkrPi 卡片工程'),'',
    tr('Edit `plugin/plugin.json`. Keep documentation and tests outside `plugin/`. The sample values are static.',
       '编辑 `plugin/plugin.json`，将文档与测试保留在 `plugin/` 外。示例值为静态数据。'),'',
    tr('From this folder, review the files and run the checks manually with Node 22.13+ and a trusted SDK checkout.',
       '请在本目录复核文件后，使用 Node 22.13+ 和可信 SDK 源码手动检查。'),'',
    '```sh','node --test plugin.test.mjs','node "$sdk/dev.mjs" check plugin --host '+evidence.hosts[0].host,
    'node "$sdk/dev.mjs" pack plugin --host '+evidence.hosts[0].host+' --out plugin.tar','```','',
    tr('Set `sdk` to the SDK directory. Compare the original tar digest with `acceptance.json`. Recheck changes and update expectations.',
       '请将 `sdk` 设为 SDK 目录。原始归档摘要见 `acceptance.json`。修改后须重新校验并更新测试预期。'),'',
    ...evidence.cards.map(c => `- ${c.order+1}. \`${c.slot}\` · ${c.scope} · ${c.kind}`)].join('\n');
  const privacy = tr('Static native UI only. No dependencies, actions, panel scripts, workers or permissions. No runtime data binding. Review displayed text before sharing.',
    '仅声明静态原生界面，无依赖、操作、面板脚本、后台任务或权限请求。没有运行时数据绑定。分享前请复核显示文本。');
  return tar([['plugin/plugin.json',source],['plugin.test.mjs',unitTest],['README.md',readme],
    ['LISTING.md',storeCopy],['PERMISSIONS.md',privacy],['acceptance.json',JSON.stringify(evidence,null,2)+'\n']]);
}
