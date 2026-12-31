import {copyFileSync, mkdirSync, writeFileSync, constants} from 'node:fs';
import {join} from 'node:path';
import {tr} from './strings.mjs';

export function scaffold(path, id, host) {
  if (!id || id.length > 64 || id === 'workrpi.host' || !id.split('.').every(part => /^[a-z][a-z0-9-]*$/.test(part) && !part.endsWith('-')) ||
      !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(host)) {
    throw new Error(tr('Expected a plugin ID and stable host version', '需要插件 ID 和稳定版宿主版本号'));
  }
  const version = '1.0.0', title = tr('Example panel', '示例面板');
  const panel = {id:'hello', title, slot:'inspector.tabs'};
  const json = (file, value) => writeFileSync(join(path, file), JSON.stringify(value, null, 2) + '\n', {flag:'wx'});
  mkdirSync(path, {mode:0o700});
  mkdirSync(join(path, 'panels'));
  mkdirSync(join(path, 'panels/client'));
  json('plugin.json', {schemaVersion:2, id, version, name:title, engines:{work:`>=${host}`},
    contributions:[{type:'ui', ...panel, scope:'project'}]});
  json('panels/component.json', {schemaVersion:1, id, version, title, description:title,
    panels:[{...panel, entry:'index.html', protocol:1}], actions:{notify:{capability:'desktop.notify'}}});
  json('panels/client.json', {'index.html':{module:'client/work.mjs'}});
  copyFileSync(new URL('../work.mjs', import.meta.url), join(path, 'panels/client/work.mjs'), constants.COPYFILE_EXCL);
  writeFileSync(join(path, 'panels/index.html'), `<!doctype html><meta charset="utf-8">
<style>:root{color-scheme:light dark;font:1rem/1.5 system-ui}button{font:inherit;padding:.4em 1em}</style>
<button disabled></button> <output role="status"></output>
<script>
window.addEventListener('work-ready', ({detail:work}) => {
  const button = document.querySelector('button'), output = document.querySelector('output');
  const {tr} = work.i18n({
    en:{send:'Send notification', hello:'Hello', shown:'Shown', busy:'Rate limited', unavailable:'Unavailable'},
    'zh-CN':{send:'发送通知', hello:'你好', shown:'已显示', busy:'操作频繁', unavailable:'不可用'}
  });
  let result;
  function render() {
    document.documentElement.style.colorScheme = work.theme.getSnapshot().mode ?? 'light dark';
    button.textContent = tr('send');
    output.textContent = result ? tr(result) : '';
  }
  work.theme.subscribe(render);
  render();
  button.disabled = false;
  button.onclick = async () => {
    try {
      const {shown} = await work.call('notify', {text:tr('hello')});
      result = shown ? 'shown' : 'busy';
    } catch { result = 'unavailable'; }
    render();
  };
}, {once:true});
</script>\n`, {flag:'wx'});
}
