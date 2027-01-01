// pack.py places work.mjs and inference.mjs in this module's lexical scope.
const $ = id => document.getElementById(id);
const labels = {
  title:['Single request','单次推理'],
  privacy:['Type a non-sensitive example only. No project files, session history or tools. Your provider may charge you.',
    '仅手填非敏感示例。不读取项目文件、会话历史或工具。供应商可能收费。'],
  budget:['1 · Per-request limits','1 · 单次预算'],
  total:['Total tokens','总 token'],out:['Output tokens','输出 token'],cost:['Cap (µUSD)','费用上限（微美元）'],
  prompt:['Text to send','待发送正文'],bytes:['UTF-8 bytes','UTF-8 字节'],minimum:['Minimum total','最低总预算'],
  choose:['2 · Compare and choose one','2 · 比较并选择一个模型'],
  reasoning:['Require reasoning support','要求支持推理'],load:['Read local model capabilities','读取本机模型能力'],
  rates:['Optional local prices in USD per million tokens. Enter both rates or leave both blank. Estimates use the most expensive token mix. 1 USD = 1,000,000 µUSD.',
    '本地试算可选。每百万 token 美元单价须成对填写或同时留空。按最贵的 token 组合估算。1 美元 = 1,000,000 微美元。'],
  inputRate:['Input rate','输入单价'],outputRate:['Output rate','输出单价'],estimate:['Local estimate (µUSD)','本地估算（微美元）'],
  above:['Over cap','超出上限'],invalidRates:['Enter two decimal rates with up to six decimal places.','请填写两个单价，最多六位小数。'],
  noMatch:['No matching model. Check token limits and filters.','暂无匹配模型，请检查 token 上限和筛选条件。'],
  capacity:['Context / output','上下文 / 输出'],available:['Eligible text models with known limits','能力及上限明确的可用文本模型'],
  partial:['Catalog truncated','目录已截断'],preview:['Review exact request','核对请求'],review:['3 · Review before sending','3 · 发送前复核'],
  warning:[`Valid for ${inferenceLimits.reviewMs/1000} s. Verify the final host prompt separately. The node requires configured prices. Actual charges may differ.`,
    `有效期 ${inferenceLimits.reviewMs/1000} 秒。请另行核对宿主最终确认框。节点需配置价格，实际收费可能不同。`],
  confirm:['Request host approval once','请求宿主单次批准'],cancel:['Cancel','取消'],clear:['Clear panel','清空面板'],
  offline:['Waiting for the desktop host','等待桌面宿主'],idle:['Enter budgets and read the catalog for each request.','请填写预算，每次请求均需重新读取目录。'],
  loading:['Reading local catalog…','正在读取本机目录…'],ready:['Choose a model to review.','请选择模型并核对。'],
  invalid:['Check the prompt, byte limit, token budgets, cost cap and selected rates.','请检查正文、字节限制、token 预算、费用上限和所选费率。'],
  limits:[`Enter whole token counts. Output 1–${inferenceLimits.output}, total up to ${inferenceLimits.total}.`,
    `请填写整数 token 数。输出 1–${inferenceLimits.output}，总预算最多 ${inferenceLimits.total}。`],
  unavailable:['Catalog unavailable. Check local permissions and host version.','目录不可用，请检查本机权限和宿主版本。'],
  running:['Awaiting host approval or response…','等待宿主批准或响应…'],completed:['Completed','已完成'],
  unknown:['Usage unavailable','用量未知'],usage:['Input / output tokens · cost (µUSD)','输入 / 输出 token · 费用（微美元）'],
  cancelled:['Stopped locally. Reject any pending host prompt. Charges may still apply.','本地已停止。请拒绝尚未处理的宿主提示，仍可能产生费用。'],
  expired:['Expired. Reject pending approval. Check usage before a new request.','已过期。请拒绝待批准操作，并在下次请求前核对用量。'],
  stale:['Review invalid. Read the catalog again.','核对信息已失效，请重新读取目录。'],
  failed:['Denied or failed. Check permissions, model revision, prices and usage before starting again.','请求被拒绝或失败。再次操作前请核对权限、模型版本、价格和用量。']
};
let zh = navigator.language.startsWith('zh');
const tr = key => labels[key][zh ? 1 : 0];
let service, catalog, review, timer, receipt, generation = 0, state = 'offline';
const fields = new Map();
const busy = () => state === 'running' || state === 'loading';
function number(id) {
  const value = $(id).value;
  return /^\d+$/.test(value) ? Number(value) : NaN;
}
function tokens() {
  return {maxOutputTokens:number('out'),maxTotalTokens:number('total')};
}
function selection() {
  return [...fields.values()].find(row => row.radio.checked);
}
function rates(row) {
  const input = row.input.value, output = row.output.value;
  return input || output ? {input,output} : undefined;
}
function estimate(row) {
  try {
    const result = rates(row) ? estimateMicros(tokens(),rates(row)) : null;
    row.cost.textContent = `${tr('estimate')} · ${result ?? '—'} ${result > number('cost') ? tr('above') : ''}`;
  } catch { row.cost.textContent = tr('invalidRates'); }
}
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  $('language').textContent = zh ? 'English' : '中文';
  for (const el of document.querySelectorAll('[data-msg]')) el.textContent = tr(el.dataset.msg);
  $('draft').disabled = !service || busy() || !!review;
  $('preview').disabled = !selection();
  $('review').hidden = !review;
  $('cancel').hidden = !review && !busy();
  $('clear').disabled = busy();
  $('details').textContent = '';
  if (review) {
    const r = review.request;
    $('details').textContent = [`${r.model.provider} / ${r.model.id}`,`${tr('total')} · ${r.maxTotalTokens}`,
      `${tr('out')} · ${r.maxOutputTokens}`,`${tr('cost')} · ${r.maxCostMicros}`,`${tr('estimate')} · ${review.estimate ?? '—'}`,
      '',tr('prompt'),r.prompt].join('\n');
  }
  $('catalogInfo').textContent = !catalog ? '' : state === 'limits' ? tr('limits') :
    `${tr(fields.size ? 'available' : 'noMatch')} · ${fields.size} / ${catalog.models.length} ${catalog.truncated ? tr('partial') : ''}`;
  for (const row of fields.values()) estimate(row);
  const size = new TextEncoder().encode($('prompt').value).length;
  $('meter').textContent = `${tr('bytes')} · ${size} / ${inferenceLimits.promptBytes} · ${tr('minimum')} · ${size + inferenceLimits.reserve + number('out') || '—'}`;
  const usage = receipt?.usage;
  $('status').textContent = tr(state) + (state === 'completed' ? '\n' + (usage ?
    `${tr('usage')} · ${usage.inputTokens} / ${usage.outputTokens} · ${usage.costMicros ?? '?'}` : tr('unknown')) : '');
  $('answer').textContent = receipt?.text ?? '';
}
function add(parent,tag,props={}) {
  const el = Object.assign(document.createElement(tag),props);
  parent.append(el);
  return el;
}
function list() {
  $('models').replaceChildren();
  fields.clear();
  if (!catalog) return;
  let models;
  try { models = eligibleModels(catalog,tokens(),$('reasoning').checked); }
  catch { state = 'limits'; return; }
  state = 'ready';
  for (const model of models) {
    const card = add($('models'),'article');
    const label = add(card,'label',{className:'row'});
    const radio = add(label,'input',{type:'radio',name:'model',autocomplete:'off'});
    add(label,'bdi',{textContent:`${model.provider} / ${model.id}`});
    const info = add(card,'p');
    add(info,'span').dataset.msg = 'capacity';
    add(info,'span',{textContent:` · ${model.contextWindow} / ${model.maxTokens}`});
    const grid = add(card,'div',{className:'grid'});
    function price(key) {
      const parent = add(grid,'label');
      add(parent,'span').dataset.msg = key;
      return add(parent,'input',{type:'text',inputMode:'decimal',autocomplete:'off'});
    }
    fields.set(model,{model,radio,input:price('inputRate'),output:price('outputRate'),cost:add(card,'output')});
  }
}
function reset(next, clear = false) {
  generation++;
  clearTimeout(timer);
  service?.cancel();
  catalog = review = receipt = undefined;
  if (clear) {
    for (const id of ['total','out','cost','prompt']) $(id).value = '';
    $('reasoning').checked = false;
  }
  state = next;
  list();
  render();
}
$('language').onclick = () => { zh = !zh; render(); };
$('draft').oninput = event => {
  if (review || busy()) return;
  if (['out','total','reasoning'].includes(event.target.id)) list();
  if (state === 'invalid') state = 'ready';
  render();
};
$('load').onclick = async event => {
  if (!event.isTrusted || document.hidden || !service || busy() || review) return;
  reset('loading');
  const version = generation;
  try {
    const result = await service.load();
    if (version !== generation) return;
    catalog = result;
    list();
    render();
  } catch { if (version === generation) reset('unavailable'); }
};
$('preview').onclick = () => {
  const row = selection();
  if (!row || busy() || review) return;
  try {
    review = service.prepare({...tokens(),model:row.model,prompt:$('prompt').value,maxCostMicros:number('cost'),
      reasoning:$('reasoning').checked,rates:rates(row)});
    state = 'review';
    timer = setTimeout(() => reset('expired'),inferenceLimits.reviewMs);
  } catch { state = 'invalid'; }
  render();
  if (review) $('review').scrollIntoView();
};
$('confirm').onclick = async event => {
  if (!event.isTrusted || document.hidden || !review) return;
  const version = generation, ticket = review;
  clearTimeout(timer);
  catalog = review = undefined;
  state = 'running';
  list();
  render();
  const result = await service.confirm(ticket);
  if (version !== generation) return;
  receipt = result;
  state = result.status;
  render();
};
$('cancel').onclick = () => reset(state === 'running' ? 'cancelled' : 'idle');
$('clear').onclick = () => reset(service ? 'idle' : 'offline',true);
document.addEventListener('visibilitychange',() => {
  if (document.hidden && service) reset(state === 'running' ? 'cancelled' : 'idle',true);
});
window.addEventListener('pagehide',() => {
  window.removeEventListener('work-ready',connectInference);
  service?.dispose();
  service = undefined;
  reset('offline',true);
},{once:true});
function connectInference({detail:panel}) {
  service = createInference(panel,{catalog:'catalog',stream:'start',read:'read',cancel:'cancel'});
  state = 'idle';
  panel.theme.subscribe(theme => {
    if (theme.mode) document.documentElement.style.colorScheme = theme.mode;
    if (theme.locale) zh = theme.locale === 'zh-CN';
    render();
  });
}
window.addEventListener('work-ready',connectInference,{once:true});
render();
