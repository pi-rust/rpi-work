const $ = id => document.getElementById(id);
const fields = {topic:80, progress:200, next:200, reference:9};
const destinations = {
  message:['feishu','wecom','ding','slack'],
  task:['jira','linear','trello'],
  page:['notion','wiki'],
  mail:['email'],
};
const labels = {
  title:['Handoff drafts','协作交接草稿'], lang:['中文','English'],
  notice:['Offline samples only. Remove private details first. Checks can miss sensitive data. Nothing is saved or sent.',
    '仅限离线脱敏样本。请先移除隐私信息，检测可能漏判。面板不会保存或发送内容。'],
  purpose:['Purpose','交接用途'], destination:['Template','平台模板'],
  message:['Team update','协作消息'], task:['Task','任务'], page:['Knowledge page','知识页'], mail:['Email','邮件'],
  feishu:['Feishu','飞书'], wecom:['WeCom','企业微信'], ding:['DingTalk','钉钉'],
  slack:['Slack','Slack'], jira:['Jira','Jira'], linear:['Linear','Linear'], trello:['Trello','Trello'],
  notion:['Notion','Notion'], wiki:['Enterprise wiki','企业知识库'], email:['Subject and body','主题与正文'],
  source:['1 · Choose fields to include','1 · 逐项选择要导出的字段'],
  rules:['Use one line per field. Omit names, contact details, links, paths and secrets. Use a fictional reference such as DEMO-42.',
    '每项限一行。请勿填写姓名、联系方式、链接、路径或凭据。关联编号限 DEMO-42 这样的虚构代号。'],
  sample:['Try a sample','填入示例'], clear:['Clear all','全部清空'], include:['Include','纳入'],
  topic:['Title','标题'], progress:['Progress','进展'], next:['Next step','下一步'], reference:['Related item','关联编号'],
  sampleTopic:['Welcome guide','入门指南'], sampleProgress:['The first draft is ready','初稿已完成'],
  sampleNext:['Check the setup steps','复核配置步骤'], review:['2 · Review the preview','2 · 复核预览'],
  json:['Selected JSON fields only · incomplete request','仅展示部分 JSON 字段，无法直接请求'],
  plain:['Plain text','纯文本'], waiting:['Waiting for panel','等待面板连接'],
  choose:['Select the title and at least one of progress or next step.','请勾选标题，并至少勾选进展或下一步中的一项。'],
  needTask:['Select the title and next step for a task.','任务需勾选标题和下一步。'],
  ready:['Fields included','已纳入字段'], blocked:['Fix the marked fields, including excluded ones.','请修正标记的字段，包括未勾选项。'],
  invalid:['Remove sensitive patterns, markup, symbols or line breaks.','请移除疑似敏感内容、标记、特殊符号或换行。'],
  alias:['Use DEMO-1 through DEMO-9999.','请使用 DEMO-1 至 DEMO-9999。'],
  limit:['Too long. Shorten the sample.','超出长度限制，请缩短样本。'], empty:['Enter a value or exclude this field.','请填写内容或取消勾选。'],
  approve:['I checked the purpose, audience and every included field for privacy.','我已核对用途、接收范围和各项内容，确认可以分享。'],
  generate:['Confirm and prepare text','确认并生成文本'], copy:['Select and copy manually. Verify the recipient before sharing.','请手动选择并复制，分享前核对接收方。'],
  update:['Update','动态'], request:['Follow-up','待跟进'], action:['Action','操作'],
  subject:['Subject','主题'], hello:['Hello,','大家好，'], thanks:['Thank you.','谢谢。'],
  article:['Handoff note','交接记录'],
};
let zh = navigator.language.startsWith('zh');
const t = key => labels[key][zh ? 1 : 0];
let host = null;
let reviewed = null;
let approved = null;

// Constrain the alphabet as well as checking common patterns. These checks are
// conservative and cannot establish that arbitrary prose has been anonymized.
const allowed = /^[\p{Script=Han}A-Za-z0-9 ,.!?，。！？、()（）'’“”\-]+$/u;
const credentials = /password|passwd|passphrase|passcode|secret|token|bearer|cookie|authorization|credential|privatekey|apikey|accesskey|sessionid|sessionkey|\b(?:pwd|oauth|jwt|cvv|otp)\b|密码|口令|令牌|凭据|密钥|秘钥|验证码|私钥|身份证|手机号|银行卡|护照号|住址|收件人/i;
const sensitive = /(?:^|[^a-z0-9])(?:sk-|gh[pousr]-|xox[baprs]-|akia|asia[A-Z0-9]{8}|ssh-|eyJ[A-Za-z0-9-]{6})|[a-z0-9]{24}|(?:\d[ .(),-]*){7}|[a-z0-9-]+\.[a-z]{2,}|(?:\d{1,3}\.){3}\d{1,3}|\b(?:https?|ftp|www)\b/i;
function problem(key, raw, included) {
  if (raw.length > fields[key]) return 'limit';
  if (!raw) return included ? 'empty' : '';
  if (key === 'reference') return /^DEMO-[1-9][0-9]{0,3}$/.test(raw) ? '' : 'alias';
  const normalized = raw.normalize('NFKC');
  if (!allowed.test(raw) || !/[\p{Script=Han}A-Za-z]/u.test(raw) || sensitive.test(normalized) ||
      credentials.test(normalized) || credentials.test(normalized.replace(/[ .-]/g,''))) return 'invalid';
  return '';
}

// Each template returns the exact fields for review. Only the last user action
// serializes these fragments into a single selectable draft.
function draft(target, {topic, progress, next, reference}) {
  const line = (name,value) => value && `${t(name)} · ${value}`;
  const join = (...parts) => parts.filter(Boolean).join('\n');
  const update = line('progress', progress);
  const step = line('next', next);
  const ref = line('reference', reference);
  const body = join(update, step, ref);
  switch (target) {
    case 'feishu': return [`【${t('update')}】${topic}`, body];
    case 'wecom': return {msgtype:'text', text:{content:join(topic, body)}};
    case 'ding': return [`【${t('request')}】${topic}`, line('action', next), update, ref].filter(Boolean);
    case 'slack': return {text:join(`*${topic}*`, body)};
    case 'jira': return {fields:{summary:topic, description:body}};
    case 'linear': return {title:topic, description:join(`- [ ] ${next}`, update, ref)};
    case 'trello': return {name:topic, desc:join(step, update, ref)};
    case 'notion': return [`# ${topic}`, progress && `\n## ${t('progress')}\n${progress}`, next && `\n## ${t('next')}\n${next}`, ref].filter(Boolean);
    case 'wiki': return [`${t('article')} · ${topic}`, ref, progress && `\n${t('progress')}\n${progress}`, next && `\n${t('next')}\n${next}`].filter(Boolean);
    case 'email': return [line('subject',topic), t('hello'), body, t('thanks')];
  }
}

const rows = Object.keys(fields).map(key => {
  const row = document.createElement('div');
  const head = document.createElement('div');
  head.className = 'field-head';
  const caption = document.createElement('label');
  caption.htmlFor = key;
  caption.dataset.t = key;
  const count = document.createElement('small');
  const check = document.createElement('label');
  check.className = 'check';
  const include = document.createElement('input');
  include.type = 'checkbox';
  include.id = `include-${key}`;
  const name = document.createElement('span');
  name.dataset.t = 'include';
  check.append(include,name);
  head.append(caption,count,check);
  const input = document.createElement('textarea');
  input.id = key;
  input.rows = fields[key] > fields.topic ? 2 : 1;
  // One extra code unit lets the validator reject an oversized paste even if
  // the browser truncates it to maxlength.
  input.maxLength = fields[key] + 1;
  input.autocomplete = 'off';
  input.spellcheck = false;
  const error = document.createElement('small');
  error.className = 'error';
  error.id = `error-${key}`;
  input.setAttribute('aria-describedby',error.id);
  row.append(head,input,error);
  $('fields').append(row);
  return {key,input,include,count,error};
});

function inspect() {
  const purpose = $('purpose').value;
  const target = $('destination').value;
  const selected = {};
  let invalid = false;
  const snapshot = [zh,purpose,target];
  for (const {key,input,include,count,error} of rows) {
    const value = input.value;
    const issue = problem(key,value,include.checked);
    invalid ||= !!issue;
    error.textContent = issue ? t(issue) : '';
    input.setAttribute('aria-invalid',String(!!issue));
    count.textContent = `${value.length}/${fields[key]}`;
    snapshot.push(value,include.checked);
    if (include.checked && !issue) selected[key] = value.trim();
  }
  if (!host) return {issue:'waiting'};
  if (invalid || !Object.hasOwn(destinations,purpose) || !destinations[purpose].includes(target)) return {issue:'blocked'};
  if (purpose === 'task' && (!selected.topic || !selected.next)) return {issue:'needTask'};
  if (!selected.topic || !(selected.progress || selected.next)) return {issue:'choose'};
  return {snapshot:JSON.stringify(snapshot),target,selected};
}

function revoke() {
  approved = null;
  $('approve').checked = false;
  $('generate').disabled = true;
  $('result').hidden = true;
  $('output').value = '';
}
function update() {
  revoke();
  reviewed = inspect();
  const {issue,target,selected} = reviewed;
  $('sample').disabled = rows.some(({input,include}) => input.value || include.checked);
  $('approve').disabled = !!issue;
  $('preview').replaceChildren();
  $('format').textContent = '';
  $('status').setAttribute('role',issue === 'blocked' ? 'alert' : 'status');
  $('status').textContent = issue ? t(issue) : `${t('ready')} · ${Object.keys(selected).length}/${rows.length}`;
  if (issue) return;
  const content = draft(target,selected);
  const plain = Array.isArray(content);
  $('format').textContent = `${t(target)} · ${t(plain ? 'plain' : 'json')}`;
  function show(key,value) {
    if (typeof value === 'object') {
      for (const [name,part] of Object.entries(value)) show(key ? `${key}.${name}` : name,part);
      return;
    }
    if (key) {
      const label = document.createElement('strong');
      label.textContent = key;
      $('preview').append(label);
    }
    const part = document.createElement('div');
    part.textContent = value;
    $('preview').append(part);
  }
  if (plain) {
    for (const part of content) show('',part);
  } else show('',content);
}
function options(id, keys) {
  const select = $(id);
  const current = select.value;
  select.replaceChildren(...keys.map(key => new Option(t(key),key)));
  if (keys.includes(current)) select.value = current;
}
function excludeAll() {
  for (const {include} of rows) include.checked = false;
  update();
}
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  for (const el of document.querySelectorAll('[data-t]')) el.textContent = t(el.dataset.t);
  for (const {include,key} of rows) include.setAttribute('aria-label',`${t('include')} ${t(key)}`);
  options('purpose',Object.keys(destinations));
  options('destination',destinations[$('purpose').value]);
  $('controls').disabled = !host;
  update();
}
function clear() {
  for (const {input} of rows) input.value = '';
  excludeAll();
}
$('lang').onclick = () => { zh = !zh; render(); };
$('purpose').oninput = () => {
  options('destination',destinations[$('purpose').value] ?? []);
  excludeAll();
};
$('destination').oninput = excludeAll;
$('fields').oninput = update;
$('clear').onclick = clear;
$('sample').onclick = () => {
  $('topic').value = t('sampleTopic');
  $('progress').value = t('sampleProgress');
  $('next').value = t('sampleNext');
  $('reference').value = 'DEMO-42';
  excludeAll();
};
$('approve').onclick = event => {
  if (!event.isTrusted) { event.preventDefault(); return; }
  if (!host || !reviewed.snapshot || inspect().snapshot !== reviewed.snapshot) return update();
  if (!$('approve').checked) return revoke();
  approved = reviewed.snapshot;
  $('generate').disabled = false;
};
$('generate').onclick = event => {
  if (!event.isTrusted) return;
  const current = inspect();
  if (!host || !approved || !$('approve').checked || current.snapshot !== approved) return update();
  const content = draft(current.target,current.selected);
  $('output').value = Array.isArray(content)
    ? content.join(current.target === 'email' ? '\n\n' : '\n')
    : JSON.stringify(content,null,2);
  $('result').hidden = false;
  $('output').focus();
};

function leave() {
  window.removeEventListener('message',connect);
  host?.close();
  host = null;
  $('controls').disabled = true;
  clear();
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message',connect);
  const port = host = event.ports[0];
  port.onmessage = ({data}) => {
    if (host !== port || data?.type !== 'theme') return;
    if (['dark','light'].includes(data.mode)) document.documentElement.style.colorScheme = data.mode;
    if (['zh-CN','en'].includes(data.locale) && zh !== (data.locale === 'zh-CN')) {
      zh = data.locale === 'zh-CN';
      render();
    }
  };
  port.onmessageerror = leave;
  port.addEventListener('close',leave);
  render();
}
render();
window.addEventListener('message',connect);
window.addEventListener('pagehide',leave);
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
