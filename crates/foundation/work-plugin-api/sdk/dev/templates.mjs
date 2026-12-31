import {tr} from './strings.mjs';

// Shared by init and the in-memory editor. Only panel needs bundled client files.
export const templates = ['panel', 'card', 'prompt', 'settings'];
export function template(kind, id, host) {
  if (!templates.includes(kind) || !id || id.length > 64 || id === 'workrpi.host' ||
      !id.split('.').every(part => /^[a-z][a-z0-9-]*$/.test(part) && !part.endsWith('-')) ||
      !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(host)) {
    throw new Error(tr('Expected a template, plugin ID and stable host version', '需要模板、插件 ID 和稳定版宿主版本号'));
  }
  const panel = tr('Example panel', '示例面板'), card = tr('Build progress', '构建进度');
  const prompt = tr('Review changes', '审查改动'), settings = tr('Quick start', '快速入门');
  const contribution = {
    panel:{type:'ui', id:'hello', title:panel, slot:'inspector.tabs', scope:'project'},
    card:{type:'ui', id:'build', title:card, slot:'workspace.tasks.items', scope:'project', component:{kind:'progress', percent:60}},
    prompt:{type:'promptTemplate', id:'review', command:'review', label:prompt,
      text:tr('Summarize the selected changes and list missing tests.', '概述所选改动，列出缺失的测试。')},
    settings:{type:'settingsPanel', id:'guide', title:settings, fields:[{
      label:tr('Privacy', '隐私'), text:tr('This example runs offline.', '本示例离线运行。')}]}
  }[kind];
  return {schemaVersion:2, id, version:'1.0.0', name:contribution.title ?? contribution.label,
    engines:{work:`>=${host}`}, contributions:[contribution]};
}
