// Standalone protocol 1 panel. The port receives theme changes only.
const style = document.createElement('style');
style.textContent = globalThis.workPluginAssets.style;
document.head.append(style);
const $ = id => document.getElementById(id);
let zh = navigator.language.startsWith('zh'), port;
const tr = (en,cn) => zh ? cn : en;
const {setup,reset,render} = window.workflow($,tr);
function language(chinese) {
  zh = chinese;
  document.documentElement.lang = tr('en','zh-CN');
  $('language').textContent = tr('中文','English');
  $('clear').textContent = tr('Clear all','全部清空');
  render();
}
function leave() {
  window.removeEventListener('message',connect);
  port?.close();
  port = null;
  reset();
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message',connect);
  const active = port = event.ports[0];
  active.onmessage = ({data}) => {
    if (port !== active || data?.type !== 'theme') return;
    if (['light','dark'].includes(data.mode)) document.documentElement.style.colorScheme = data.mode;
    if (['en','zh-CN'].includes(data.locale)) language(data.locale === 'zh-CN');
  };
  active.onmessageerror = leave;
  active.addEventListener('close',leave);
}
setup();
$('language').onclick = () => language(!zh);
$('clear').onclick = reset;
reset();
language(zh);
window.addEventListener('pagehide',leave);
window.addEventListener('message',connect);
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
