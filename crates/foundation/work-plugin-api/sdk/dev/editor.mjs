import {tr} from './strings.mjs';
import {template, templates} from './templates.mjs';
import {designer, MAX_CONTRIBUTIONS} from './designer.mjs';
import {element, button, select, group, json, download} from './views.mjs';

// Only plain text and bounded native elements. Unrecognized components get an outline.
function preview(value) {
  const rows = element('div');
  if (!Array.isArray(value?.contributions)) return rows;
  // Schema v2 contribution limit, with host validation still required for export.
  for (const item of value.contributions.slice(0, MAX_CONTRIBUTIONS)) {
    if (!item || typeof item !== 'object') continue;
    const card = element('article'), component = item.component;
    const text = s => typeof s === 'string' ? s : '';
    card.append(element('h3', text(item.title ?? item.label)), element('code', text(item.slot ?? item.type)));
    if (component?.kind === 'progress' && Number.isInteger(component.percent) &&
        component.percent >= 0 && component.percent <= 100) {
      const bar = element('progress');
      bar.max = 100;
      bar.value = component.percent;
      card.append(bar, element('span', `${bar.value}%`));
    } else if (component?.kind === 'badge') card.append(element('strong', text(component.label)));
    else if (component?.kind === 'metric') card.append(element('p', text(component.label)), element('strong', text(component.value)));
    else if (['empty','alert'].includes(component?.kind)) card.append(element('p',text(component.message)));
    else if (component?.kind === 'list' && Array.isArray(component.items)) {
      const list = element('ul');
      for (const label of component.items.slice(0,MAX_CONTRIBUTIONS)) list.append(element('li',text(label)));
      card.append(list);
    } else if (component) card.append(element('code', text(component.kind)));
    else if (item.type === 'settingsPanel' && Array.isArray(item.fields)) {
      for (const field of item.fields.slice(0, 8)) card.append(element('p', text(field?.label) + ' · ' + text(field?.text)));
    } else card.append(element('p', text(item.text)));
    rows.append(card);
  }
  return rows;
}

export function editor(report, signal, main) {
  const area = group(tr('Manifest editor', '清单编辑器'));
  const kind = select(tr('Template', '模板'), templates);
  const file = element('input'), draft = element('textarea'), status = element('output'), results = element('div');
  file.type = 'file';
  file.accept = '.json';
  file.setAttribute('aria-label', tr('Open local plugin.json', '打开本地 plugin.json'));
  draft.rows = 14;
  draft.spellcheck = false;
  draft.autocomplete = 'off';
  draft.setAttribute('aria-label', 'plugin.json');
  const gallery = group(tr('Local component preview', '本地组件预览'));
  const views = element('div');
  gallery.append(views);
  const invalid = tr('Invalid or oversized JSON', 'JSON 格式错误或过大');
  const rejected = tr('Draft rejected. Check host, slots and bundled files.', '草稿未通过校验，请检查宿主、槽位及配套文件。');
  let revision = 0;
  function invalidate() {
    revision++;
    results.replaceChildren();
    views.replaceChildren();
    validate.disabled = save.disabled = true;
    status.textContent = '';
  }
  function changed() {
    invalidate();
    try {
      if (new TextEncoder().encode(draft.value).length > report.manifestBytes) throw new Error();
      const value = JSON.parse(draft.value);
      if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error();
      const cards = preview(value), current = revision;
      const tools = designer(value,report,cards,text => {
        if (signal.aborted || current !== revision) return;
        draft.value = text;
        changed();
      });
      views.append(tools,cards);
      validate.disabled = !report.editable;
      status.textContent = tr('Unverified draft', '未校验草稿');
    } catch { status.textContent = invalid; }
  }
  function loadTemplate() {
    file.value = '';
    draft.value = JSON.stringify(template(kind.value, report.plugin, report.host), null, 2);
    changed();
  }
  file.onchange = async () => {
    const input = file.files[0];
    if (!input) return;
    invalidate();
    const opened = revision;
    try {
      if (input.size > report.manifestBytes) throw new Error();
      const value = new TextDecoder('utf-8', {fatal:true}).decode(await input.arrayBuffer());
      if (opened !== revision || signal.aborted) return;
      draft.value = value;
      changed();
    } catch { if (opened === revision && !signal.aborted) status.textContent = invalid; }
  };
  draft.oninput = changed;
  const validate = button(tr('Validate draft', '校验草稿'), async () => {
    const sent = revision;
    validate.disabled = save.disabled = true;
    results.replaceChildren();
    status.textContent = tr('Checking…', '校验中…');
    try {
      const response = await fetch('validate', {method:'POST', headers:{'Content-Type':'application/json',
        'If-Match':`"${report.serial}"`}, credentials:'omit', redirect:'error', signal, body:draft.value});
      if (!response.ok) throw new Error();
      const verified = await response.json();
      if (sent !== revision || signal.aborted || verified.serial !== report.serial) return;
      results.append(json({plugin:verified.plugin, version:verified.version, slots:verified.slots,
        dependencies:verified.dependencies, sha256:verified.sha256}));
      status.textContent = tr('Draft accepted', '草稿校验通过');
      save.disabled = false;
    } catch { if (sent === revision && !signal.aborted) status.textContent = rejected; }
    finally { if (sent === revision && !signal.aborted) validate.disabled = false; }
  });
  const save = button(tr('Download plugin.json', '下载 plugin.json'), () => {
    download('plugin.json',draft.value,'application/json');
  });
  area.append(element('p', tr('Open your local manifest or start with a sample. Switching views or reloading the source clears the draft.',
    '可打开本地清单或从示例开始。切换视图或重新加载源文件时将清除草稿。')));
  if (!report.editable) area.append(element('p', tr('Use a source directory for validation and download.', '校验和下载需使用源目录。')));
  area.append(kind, button(tr('Load template', '载入模板'), loadTemplate), file, draft, validate, save, status, results);
  main.append(area, gallery);
  kind.value = report.panels.length ? 'panel' : 'card';
  loadTemplate();
}
