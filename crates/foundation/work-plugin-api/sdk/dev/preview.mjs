import {simulator} from './simulator.mjs';
import {tr} from './strings.mjs';

const POLL_MS = 650, POLL_TIMEOUT_MS = 15000, MAX_REQUEST_BYTES = 16 * 1024;
const sandbox = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'";
const select = document.querySelector('select'), remote = document.querySelector('#remote');
const permissions = document.querySelector('section'), status = document.querySelector('output');
select.setAttribute('aria-label', tr('Panel', '面板'));
remote.nextElementSibling.textContent = tr('Simulate remote', '模拟远程');
let report, retire = () => {}, closed = false;
const grants = new Set();

function mount() {
  retire();
  const panel = report?.panels?.find(entry => entry.id === select.value);
  if (!panel) return;
  const frame = document.createElement('iframe');
  frame.title = panel.id;
  frame.setAttribute('sandbox', 'allow-scripts');
  frame.referrerPolicy = 'no-referrer';
  const host = simulator(report, panel, grants, !remote.checked);
  let active = true, port, loaded = false;
  const dark = matchMedia('(prefers-color-scheme: dark)');
  function theme() {
    if (active) port?.postMessage({type:'theme', id:'preview', mode:dark.matches ? 'dark' : 'light',
      locale:tr('en', 'zh-CN'), values:{}});
  }
  function ready(event) {
    if (!active || port || event.source !== frame.contentWindow || event.origin !== 'null' ||
        event.data?.type !== 'rpi-component-ready' || event.data.protocol !== 1) return;
    const channel = new MessageChannel();
    port = channel.port1;
    port.onmessage = async ({data}) => {
      if (!active || data?.type !== 'call' || typeof data.id !== 'string' || !/^[\w-]{1,64}$/.test(data.id)) return;
      const result = {type:'result',id:data.id};
      try {
        if (typeof data.action !== 'string' || !Object.hasOwn(report.actions, data.action) ||
            new TextEncoder().encode(JSON.stringify(data.arguments)).length > MAX_REQUEST_BYTES) throw new Error();
        result.value = await host.panel.call(data.action, data.arguments);
      } catch { result.error = tr('Denied or missing fixture', '未授权或没有模拟数据'); }
      if (!active) return;
      status.textContent = result.error ?? tr('Simulated notification', '已模拟通知');
      port.postMessage(result);
    };
    frame.contentWindow.postMessage({type:'rpi-component-init', protocol:1}, '*', [channel.port2]);
    dark.addEventListener('change', theme);
    theme();
    status.textContent = tr('Simulator connected', '已连接模拟器');
  }
  const dispose = () => {
    if (!active) return;
    active = false;
    window.removeEventListener('message', ready);
    dark.removeEventListener('change', theme);
    port?.close();
    host.close();
    frame.remove();
  };
  retire = dispose;
  window.addEventListener('message', ready);
  frame.onload = () => { if (loaded) dispose(); loaded = true; };
  status.textContent = tr('Isolated preview', '隔离预览');
  frame.srcdoc = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${sandbox}">` + panel.html;
  document.querySelector('main').append(frame);
}

function replace(next) {
  retire();
  const previous = select.value;
  report = next;
  grants.clear();
  select.replaceChildren();
  permissions.replaceChildren();
  if (!next || next.error) {
    status.textContent = tr('Preview stopped. Check terminal.', '预览已停止，请查看终端。');
    return;
  }
  for (const {id} of next.panels) select.add(new Option(id, id, false, id === previous));
  for (const capability of new Set(Object.values(next.actions).map(spec => spec.capability))) {
    const label = document.createElement('label'), box = document.createElement('input');
    box.type = 'checkbox';
    box.addEventListener('change', () => {
      if (box.checked) grants.add(capability); else grants.delete(capability);
      mount();
    });
    label.append(box, tr('Simulate ', '模拟授权 ') + capability);
    permissions.append(label);
  }
  mount();
}
select.onchange = remote.onchange = mount;
window.addEventListener('pagehide', () => { closed = true; retire(); }, {once:true});
async function poll() {
  try {
    const headers = report ? {'If-None-Match':`"${report.serial}"`} : {};
    const response = await fetch('snapshot', {credentials:'omit', headers, redirect:'error', signal:AbortSignal.timeout(POLL_TIMEOUT_MS)});
    if (response.status !== 304) {
      const next = response.ok ? await response.json() : null;
      if (!closed) replace(next);
    }
  } catch { if (!closed) replace(null); }
  if (!closed) setTimeout(poll, POLL_MS);
}
poll();
