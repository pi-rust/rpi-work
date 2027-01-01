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
    const [title,fields] = palette.get(source);
    item = template('card',report.plugin,report.host).contributions[0];
    item.title = title;
    if (fields) item.component = {kind:source,...structuredClone(fields)};
    const ids = new Set(rows.map(row => row.id));
    let n = 0;
    do { item.id = `${source}-${++n}`; } while (ids.has(item.id));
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
  let drag;
  const status = element('output');
  function apply(source,target) {
    try { commit(arrange(value,source,target,report)); }
    catch { status.textContent = tr('Edit rejected. Check draft size and fields.','编辑被拒绝，请检查草稿大小和字段。'); }
  }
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
      apply(drag,typeof drag === 'number' ? Math.min(count-1,index) : index);
      drag = undefined;
    };
  }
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
