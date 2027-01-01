import {complete, types, reference, releaseNotes} from './authoring.mjs';
import {element, button, group, table, download} from './views.mjs';
import {tr} from './strings.mjs';

/** Local scratch editor. Suggestions can only insert inert text into this textarea. */
export async function apiView(report, signal, main) {
  let api;
  try {
    const response = await fetch('sdk-api.json',{signal,credentials:'omit',redirect:'error'});
    if (!response.ok) throw new Error();
    api = await response.json();
  } catch {
    if (!signal.aborted) main.append(element('p',tr('SDK reference unavailable','SDK 参考不可用')));
    return;
  }
  if (signal.aborted) return;
  const snippets = group(tr('Action completion','操作补全'));
  const input = element('textarea'), suggestions = element('div');
  input.rows = 3;
  input.spellcheck = false;
  input.maxLength = report.manifestBytes;
  input.autocomplete = 'off';
  input.placeholder = 'work.call("';
  input.setAttribute('aria-label',tr('Call draft','调用草稿'));
  const LOOKBEHIND = 128; // Protocol action ID plus the call prefix.
  const rows = complete(api,'',report);
  function suggest() {
    const {selectionStart:start,selectionEnd:end} = input;
    const prefix = input.value.slice(Math.max(0,start-LOOKBEHIND),start).match(/(?:work\.call\(["']?)?([\w.-]*)$/)[0];
    const filter = prefix.replace(/^work\.call\(["']?/,'').toLowerCase();
    suggestions.replaceChildren();
    for (const row of rows) {
      if (![row.action,row.capability].some(name => name.toLowerCase().includes(filter))) continue;
      const insert = button(row.action, () => {
        if (signal.aborted || !row.insertText) return;
        const from = start-prefix.length;
        const call = row.insertText.slice('await '.length);
        input.setRangeText(call,from,end,'end');
        const args = call.lastIndexOf('args)');
        if (args >= 0) input.setSelectionRange(from+args,from+args+4);
        input.focus();
        suggest();
      });
      insert.disabled = !row.insertText;
      const item = element('article');
      item.append(insert,element('code',row.capability),element('code',row.signature ?? tr('Unknown signature','签名未知')));
      suggestions.append(item);
    }
  }
  input.oninput = input.onclick = input.onkeyup = suggest;
  suggest();
  snippets.append(element('p',tr('Type an action or capability and choose a call. Replace args with your input. Nothing runs here.',
    '输入操作或能力名称，选择调用后将 args 换成实参。草稿不会执行。')), input, suggestions);
  if (!rows.length) snippets.append(element('p',tr('No declared panel actions','未声明面板操作')));
  const files = group(tr('Generate files','生成文件'));
  const declaration = button('plugin.d.mts',() => download('plugin.d.mts',types(report,api)));
  declaration.disabled = rows.some(r => !r.signature);
  files.append(declaration,button('API.md',() => download('API.md',reference(report,api))),
    button('RELEASE.md',() => download('RELEASE.md',releaseNotes(report,api))),
    element('p',tr('Place plugin.d.mts next to work.d.mts and scoped-data.d.mts outside the package.',
      '将 plugin.d.mts 与 work.d.mts、scoped-data.d.mts 放在包外同一目录。')));
  const catalog = group(tr('SDK reference','SDK 参考'));
  const filter = element('input'), matches = element('div');
  filter.type = 'search';
  filter.placeholder = tr('Filter capabilities','筛选能力');
  filter.setAttribute('aria-label',filter.placeholder);
  filter.oninput = () => {
    try {
      matches.replaceChildren(table([tr('Capability','能力'),tr('Signature','签名'),tr('Source','来源')],
        complete(api,filter.value).map(row => [row.capability,row.signature,row.file])));
    } catch { matches.replaceChildren(element('p',tr('Invalid filter','筛选条件无效'))); }
  };
  filter.oninput();
  catalog.append(filter,matches);
  main.append(snippets,files,catalog);
}
