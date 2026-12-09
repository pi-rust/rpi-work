'use strict';

// WorkrPi uses this line-icon vocabulary in the native workbench.
const shapes = {
  file:'<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z M14 2v6h6 M8 13h8 M8 17h5"/>',
  'file-plus':'<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z M14 2v6h6 M9 15h6 m-3-3v6"/>',
  image:'<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-4-4L7 21"/>',
  folder:'<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  book:'<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20 M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2Z M8 6h8 m-8 4h7"/>',
  diff:'<path d="M12 3v8M8 7h8m-8 9h8M6 21h12"/>',
  search:'<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 4 4"/>',
  terminal:'<path d="m4 17 6-6-6-6m8 14h8"/>',
  globe:'<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20ZM2 12h20"/>',
  code:'<path d="m18 16 4-4-4-4m-12 0-4 4 4 4m8.5-12-5 16"/>',
  branch:'<circle cx="6" cy="6" r="2"/><circle cx="6" cy="18" r="2"/><circle cx="18" cy="6" r="2"/><path d="M6 8v8m12-8c0 5-4 5-7 5H6"/>',
  download:'<path d="M12 3v12m-4-4 4 4 4-4M4 17v3h16v-3"/>',
  list:'<path d="M4 6h.01M4 12h.01M4 18h.01M9 6h11M9 12h11M9 18h11"/>',
  sliders:'<path d="M4 6h5m4 0h7M4 12h10m4 0h2M4 18h3m4 0h9M9 4v4m9 2v4m-11 2v4"/>',
  play:'<path d="m8 5 12 7-12 7Z"/>',
  blocks:'<rect width="7" height="7" x="14" y="3" rx="2"/><path d="M10 21V8a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5h-7"/>',
  message:'<path d="M20 11.5a7.5 7.5 0 0 1-7.5 7.5c-1.1 0-2.1-.2-3-.6L4 20l1.5-4.8A7.5 7.5 0 1 1 20 11.5Z"/>',
  check:'<path d="m5 12 4 4L19 6"/>',
  x:'<path d="m6 6 12 12M18 6 6 18"/>',
  clock:'<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  spin:'<path d="M21 12a9 9 0 1 1-9-9"/>',
  stop:'<rect x="6" y="6" width="12" height="12" rx="2"/>',
  unknown:'<circle cx="12" cy="12" r="9"/><path d="M9 9a3 3 0 0 1 6 0c0 2-3 2-3 4m0 3h.01"/>',
  right:'<path d="m9 6 6 6-6 6"/>',
  copy:'<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  moon:'<path d="M20.9 13.1A9 9 0 0 1 10.9 3.1 9 9 0 1 0 20.9 13.1Z"/>',
  sun:'<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5"/>',
  expand:'<path d="M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5"/>',
};

const states = {
  done:['已完成','check'], running:['运行中','spin'], waiting:['等待中','clock'],
  failed:['失败','x'], cancelled:['已取消','stop'], unobserved:['结果未观察','unknown'], ready:['可开始','clock'],
};
const $ = (selector, root = document) => root.querySelector(selector);
const all = (selector, root = document) => [...root.querySelectorAll(selector)];
const byId = Object.fromEntries(demos.map(demo => [demo.id, demo]));
const delegationSample = structuredClone(byId['delegate-task']);
const progressVariants = [
  {id:'delegate-progress-bar', style:'bar', label:'条形进度'},
  {id:'delegate-progress-ring', style:'ring', label:'环形进度'},
];
let comparisonComplete = false;
let comparisonPluginEnabled = false;
const opened = new Map();
const tabs = new Map();
let query = '';
let toastTimer;
let questionChoice = '';
let currentSection = 'thread';
const escape = value => String(value ?? '').replace(/[&<>"]/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'})[c]);
const icon = (name, extra = '') => `<span class="icon ${extra}" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">${shapes[name] ?? shapes.blocks}</svg></span>`;
const completeButton = `<button type="button" class="action icon-action" data-complete aria-label="演示完成" title="演示完成">${icon('check')}</button>`;

function status(state = 'done') {
  const [caption, mark] = states[state];
  return `<span class="status ${state}" role="img" title="${caption}" aria-label="${caption}">${icon(mark)}</span>`;
}

function asJson(value) {
  return JSON.stringify(value, null, 2);
}

function highlight(text) {
  return escape(text).replace(/(&quot;[\s\S]*?&quot;)|(\/\/.*$)|\b(\d+(?:\.\d+)?|const|let|fn|pub|true|false|null)\b/gm,
    (match, quote, comment) => `<span class="${quote ? 'code-key' : comment ? 'code-comment' : 'code-number'}">${match}</span>`);
}

function meta(text, strong = '', glyph = '') {
  return `<div class="result-meta">${glyph ? icon(glyph) : ''}${strong ? `<strong>${escape(strong)}</strong>` : ''}<span>${escape(text)}</span></div>`;
}

function notice(text, state) {
  return `<div class="notice ${state}">${icon(states[state]?.[1] ?? 'clock')}<span>${escape(text)}</span></div>`;
}

function fileLines(demo) {
  return `<div class="codebox surface" role="region" aria-label="文件内容" tabindex="0">${demo.lines.map((line, index) => `<div class="line"><span class="num" aria-hidden="true">${demo.start + index}</span><code class="src">${highlight(line)}</code></div>`).join('')}</div>`;
}

function diffView(demo) {
  return `<div class="surface">${demo.files.map(file => {
    const adds = file.rows.filter(row => row[0] === 'new').length;
    const deletions = file.rows.filter(row => row[0] === 'old').length;
    return `<div class="diff-file"><div class="file-head">${icon('file')}<span class="mono path">${escape(file.path)}</span><span class="changes"><span class="add">+${adds}</span><span class="del">−${deletions}</span></span></div>
    <div class="diff-lines" tabindex="0" role="region" aria-label="${escape(file.path)} 的差异">${file.rows.map(([type, before, after, text]) => `<div class="diff-line ${type}"><span aria-hidden="true">${before ?? ''}</span><span aria-hidden="true">${after ?? ''}</span><span>${type === 'old' ? '−' : type === 'new' ? '+' : ''}</span><code>${highlight(text)}</code></div>`).join('')}</div></div>`;
  }).join('')}</div>`;
}

function subcalls(items, id) {
  return `<div class="surface">${items.map(([state, name, duration, note], i) => `<details class="subcall" data-subcall="${id}-${i}"><summary>${icon('right', 'caret')}${icon('terminal')}<span>${escape(name)}</span>${status(state)}<span class="duration">${escape(duration)}</span></summary><p class="action-note">${escape(note)}</p></details>`).join('')}</div>`;
}

function delegationProgress(demo) {
  if (demo.kind !== 'delegation' || !Number.isInteger(demo.progressTotal) || demo.progressTotal < 1) return null;
  const completed = demo.items.filter(([state]) => state === 'done').length;
  return completed <= demo.progressTotal ? {completed,total:demo.progressTotal} : null;
}

function progressPercent(demo) {
  const value = demo.progressPercent;
  return demo.kind === 'delegation' && Number.isInteger(value) && value >= 0 && value <= 100 ? value : null;
}

function delegationMeter(percent, style, compact = false) {
  const visual = style === 'bar'
    ? `<progress max="100" value="${percent}" aria-hidden="true"></progress>`
    : `<svg class="progress-ring" viewBox="0 0 24 24" fill="none" aria-hidden="true">
        <circle class="ring-track" cx="12" cy="12" r="9"/>
        <circle class="ring-fill" cx="12" cy="12" r="9" pathLength="100" stroke-dasharray="${percent} 100" transform="rotate(-90 12 12)"/>
      </svg>`;
  const label = compact ? '委托进度' : '检查项进度';
  const title = compact ? `运行中 · ${percent}%` : `${label} · ${percent}%`;
  return `<span class="delegate-meter" role="progressbar" aria-label="${label}" title="${title}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${percent}">${visual}<span aria-hidden="true">${percent}%</span></span>`;
}

function summaryStatus(demo) {
  const percent = progressPercent(demo);
  if (demo.status === 'running' && percent !== null) return delegationMeter(percent, demo.progressStyle, true);
  return status(demo.status);
}

function delegation(demo) {
  const progress = delegationProgress(demo);
  const percent = progressPercent(demo);
  const style = demo.progressStyle ?? 'ring';
  const steps = progress ? `<code class="delegate-count" title="已完成 ${progress.completed} 项，共 ${progress.total} 项" aria-label="已完成 ${progress.completed} 项，共 ${progress.total} 项">${progress.completed}/${progress.total}</code>` : '';
  const activity = `<div class="result-meta"><strong>${escape(demo.info)}</strong>${steps}</div>`;
  const detail = percent === null ? activity : `<div class="delegate-detail ${style}" data-status="${demo.status}">${activity}${delegationMeter(percent, style)}</div>`;
  const action = !demo.progressStyle && demo.status === 'running' ? `<div class="result-meta section-gap">${completeButton}</div>` : '';
  return `${detail}${subcalls(demo.items,demo.id)}${action}`;
}

function completeDelegation(demo) {
  demo.status = 'done';
  demo.progressPercent = 100;
  demo.items = demo.items.map(item => item[0] === 'running'
    ? ['done', item[1], '4.9 s', '项目区与会话区之间的分隔保持对齐。']
    : item);
  demo.info = '布局复查完成';
  demo.time = '8.2 s';
}

function terminal(demo) {
  const state = demo.status ?? 'done';
  const result = [demo.stdout, demo.stderr].some(Boolean);
  return `<div class="surface"><div class="cmd"><span aria-hidden="true" class="prompt">$</span><code>${escape(demo.args.command)}</code></div>
    ${demo.exit != null ? `<div class="entry"><span class="${demo.exit === 0 ? 'add' : 'del'}">退出码 ${demo.exit}</span><span class="extra">${escape(demo.info)}</span></div>` : ''}
    ${demo.stdout ? `<pre class="plain" aria-label="标准输出">${escape(demo.stdout)}</pre>` : ''}
    ${demo.stderr ? `<pre class="plain stderr" aria-label="错误输出">${escape(demo.stderr)}</pre>` : ''}
  </div>${demo.note ? notice(demo.note, state) : ''}
  ${demo.interactive && state === 'running' ? `<div class="result-meta section-gap"><span>${result ? '已收到部分输出' : '正在执行'}</span>${completeButton}</div>` : ''}`;
}

function question(demo) {
  if (demo.answer) return notice(`已选择「${demo.answer}」`, 'done');
  if (demo.status === 'cancelled') return notice('已取消，未提交选项。', 'cancelled');
  return `<div class="surface question"><strong>${escape(demo.title)}</strong><div class="option-list" role="group" aria-label="选项">${demo.options.map(text => `<label class="option"><input type="radio" name="question-choice" value="${escape(text)}" ${text === questionChoice ? 'checked' : ''}>${escape(text)}</label>`).join('')}</div>
    <div class="question-actions"><button type="button" class="action quiet" data-cancel-question>取消</button><button type="button" class="action primary" data-answer ${questionChoice ? '' : 'disabled'}>确认选择</button></div></div>`;
}

function renderResult(demo) {
  switch (demo.kind) {
    case 'file':
      return meta(demo.info, demo.target, 'file') + fileLines(demo);
    case 'image':
      return meta(demo.info, demo.target, 'image') + `<figure><button type="button" class="preview surface" data-image aria-label="打开原图预览"><img src="${demo.image}" alt="${escape(demo.alt)}"><span class="file-head">${icon('expand')}打开预览</span></button></figure>`;
    case 'diff':
      return meta(demo.info, '文件差异', 'diff') + diffView(demo);
    case 'entries':
      return meta(demo.info) + `<ul class="surface entries">${demo.items.map(([glyph, label, extra]) => `<li class="entry">${icon(glyph)}<code class="name">${escape(label)}</code><span class="extra">${escape(extra)}</span></li>`).join('')}</ul>`;
    case 'matches':
      return meta(demo.info) + `<div class="surface">${demo.items.map(([path, line, text]) => `<div class="match-entry"><p class="match-path">${escape(path)}<span class="muted">:${line}</span></p><p class="match-code">${escape(text).replaceAll(escape(demo.query), `<mark>${escape(demo.query)}</mark>`)}</p></div>`).join('')}</div>`;
    case 'links':
      return meta(demo.info) + `<div class="surface">${demo.items.map(([name, url, summary]) => `<article class="link-result"><h3>${escape(name)}</h3><code class="url">${escape(url)}</code><p>${escape(summary)}</p></article>`).join('')}</div>`;
    case 'document':
      return meta(demo.info, demo.title, demo.icon) + `<article class="surface link-result">${demo.url ? `<code class="url">${escape(demo.url)}</code>` : ''}${demo.points.map(line => `<p>${escape(line)}</p>`).join('')}</article>`;
    case 'terminal':
      return terminal(demo);
    case 'download':
      return `<div class="surface link-result"><h3>${escape(demo.target)}</h3><div class="progress"><progress max="100" value="${demo.percent}" aria-label="下载进度"></progress><code>${demo.percent}%</code></div>${meta(demo.info)}</div>${demo.status === 'running' ? `<div class="result-meta section-gap">${completeButton}</div>` : ''}`;
    case 'question':
      return question(demo);
    case 'tasks':
      return meta(demo.info) + `<ul class="surface entries">${demo.items.map(([state,label,extra]) => `<li class="entry">${status(state)}<span class="name">${escape(label)}</span>${extra ? `<span class="extra">${escape(extra)}</span>` : ''}</li>`).join('')}</ul>`;
    case 'delegation':
      return delegation(demo);
    case 'codemode':
      return meta('结构化返回值','执行结果','code') + `<pre class="plain surface">${highlight(asJson(demo.result))}</pre>
        <div class="section-gap">${meta('2 条','日志')}
        <ul class="surface entries">${demo.logs.map(([level,text]) => `<li class="entry"><span class="${level === '信息' ? 'add' : 'muted'}">${escape(level)}</span>${escape(text)}</li>`).join('')}</ul></div>
        <div class="section-gap">${meta('2 个','子工具')}${subcalls(demo.items,demo.id)}</div>`;
    default:
      return meta(demo.info ?? '扩展输出') + `<pre class="plain surface">${highlight(typeof demo.result === 'string' ? demo.result : asJson(demo.result))}</pre>`;
  }
}

function rawText(demo) {
  if (demo.kind === 'terminal') return [demo.stdout, demo.stderr].filter(Boolean).join('\n');
  if (demo.kind === 'file') return demo.lines.join('\n');
  if (demo.kind === 'diff') return demo.files.map(file => `--- a/${file.path}\n+++ b/${file.path}\n${file.rows.map(([type,, , text]) => `${type === 'new' ? '+' : type === 'old' ? '-' : ' '}${text}`).join('\n')}`).join('\n');
  if (demo.kind === 'matches') return demo.items.map(row => row.join(':')).join('\n');
  if (demo.kind === 'image') return asJson({type:'image',path:demo.target});
  if (demo.kind === 'question') return demo.answer ? asJson({answer:demo.answer}) : '';
  if (demo.kind === 'download') return asJson({file:demo.target,percent:demo.percent});
  if (demo.kind === 'delegation') return asJson({status:demo.status,progressPercent:progressPercent(demo) ?? undefined,progress:delegationProgress(demo) ?? undefined,items:demo.items});
  if (demo.kind === 'codemode') return asJson({status:'completed',result:demo.result,logs:demo.logs,calls:demo.items});
  return asJson(demo.result ?? demo.items ?? demo.points ?? []);
}

function renderTool(id, defaultOpen = false) {
  const demo = byId[id];
  const active = tabs.get(id) ?? 'result';
  const isOpen = opened.get(id) ?? defaultOpen;
  const tabItems = [['result','结果','list'],['args','参数','sliders'],['raw','原始输出','code']];
  const copyLabel = active === 'args' ? '复制参数' : '复制输出';
  let content = renderResult(demo);
  if (active === 'args' || active === 'raw') {
    const text = active === 'args' ? asJson(demo.args) : rawText(demo);
    content = text ? `<pre class="plain surface" tabindex="0">${highlight(text)}</pre>` : notice('暂无原始输出。', demo.status ?? 'done');
  }
  return `<details class="tool" data-tool="${id}" ${isOpen ? 'open' : ''}>
    <summary>${icon(demo.icon,'tool-icon')}<span class="tool-name">${demo.name}</span><code class="target" title="${escape(demo.target)}">${escape(demo.target)}</code><span class="summary-state">${summaryStatus(demo)}</span><span class="duration">${demo.time ?? ''}</span>${icon('right','caret')}</summary>
    <div class="tool-body"><div class="tool-tabs" role="tablist" aria-label="消息详情">${tabItems.map(([key,label,mark]) => `<button type="button" id="${id}-${key}" data-tab="${key}" role="tab" aria-label="${label}" title="${label}" aria-controls="${id}-panel" aria-selected="${active === key}" tabindex="${active === key ? 0 : -1}">${icon(mark)}</button>`).join('')}
    <button class="action quiet icon-action" type="button" data-copy title="${copyLabel}" aria-label="${copyLabel}" ${active !== 'args' && !rawText(demo) ? 'disabled' : ''}>${icon('copy')}</button></div>
    <div class="panel" id="${id}-panel" role="tabpanel" aria-labelledby="${id}-${active}">${content}</div></div></details>`;
}

function collapsedThread() {
  return ['grep','read-file','edit-file','bash-success'].every(id => opened.get(id) === false);
}

function renderThread() {
  $('#sidebar').innerHTML = `<nav aria-label="会话位置"><h2>项目</h2><div class="nav-row">${icon('folder')}本机</div><div class="nav-row nested">${icon('folder')}rpi-work</div><h2>最近</h2><a class="nav-row" href="#thread" aria-current="page">${icon('message')}精简工作台空状态</a></nav>`;
  $('#view').innerHTML = `<div class="main-width thread">
    <header class="page-head"><h1>精简工作台空状态</h1><button type="button" class="action quiet" data-thread-collapse>${collapsedThread() ? '展开示例' : '收起工具'}</button></header>
    <p class="user-message">把工作台空状态的说明简化一下，顺便确认窄窗口能正常排版。</p>
    <p class="assistant-message">我先定位空状态的文案和布局，再跑布局测试。</p>
    <div class="turn-tools"><details class="group" ${opened.get('thread-group') ?? true ? 'open' : ''}>
      <summary>${icon('right','caret')}<span class="group-label">查找并修改空状态</span><span>3 次工具调用</span></summary>
      <div class="group-items">${renderTool('grep')}${renderTool('read-file')}${renderTool('edit-file',true)}</div>
    </details>${renderTool('bash-success')}</div>
    <p class="assistant-message">已更新空状态标题和说明。4 项布局测试通过，<code>520 px</code> 窗口里说明可换行，主按钮仍然可见。</p>
  </div>`;
}

function renderCatalog() {
  $('#sidebar').innerHTML = `<nav aria-label="工具类型"><h2>工具一览</h2><a href="#all" class="nav-row" ${currentSection === 'all' ? 'aria-current="page"' : ''}>${icon('blocks')}全部<span class="nav-count">${demos.length}</span></a>
  ${families.map(item => `<a class="nav-row" href="#${item.id}" ${currentSection === item.id ? 'aria-current="page"' : ''}>${icon(item.icon)}${item.title}<span class="nav-count">${demos.filter(demo => demo.family === item.id).length}</span></a>`).join('')}</nav>`;
  const label = families.find(item => item.id === currentSection)?.title ?? '工具一览';
  $('#view').innerHTML = `<div class="main-width catalog"><header class="page-head"><h1>${label}</h1><div class="toolbar">${currentSection === 'collaboration' ? '<a href="#compare" class="action">进度对比</a>' : ''}<button type="button" class="action quiet" data-catalog-collapse>全部收起</button><button type="button" class="action quiet" data-catalog-expand>全部展开</button></div></header>
    <nav class="filters" aria-label="工具类型">${[{id:'all',title:'全部'},...families].map(item => `<a href="#${item.id}" class="filter" ${currentSection === item.id ? 'aria-current="page"' : ''}>${item.title}</a>`).join('')}</nav>
    <div class="catalog-intro"><span id="count" role="status"></span><input class="search" type="search" aria-label="搜索示例" placeholder="搜索工具消息" id="search" value="${escape(query)}"></div>
    <div id="examples"></div></div>`;
  renderResults();
}

function currentDemos() {
  const text = query.trim().toLowerCase();
  return demos.filter(demo => (currentSection === 'all' || currentSection === demo.family)
    && `${demo.name} ${demo.target} ${demo.info ?? ''} ${states[demo.status ?? 'done'][0]}`.toLowerCase().includes(text));
}

function renderResults() {
  const results = currentDemos();
  $('#count').textContent = `${results.length} 个示例`;
  $('#examples').innerHTML = results.length ? families.map(item => {
    const rows = results.filter(demo => demo.family === item.id);
    if (!rows.length) return '';
    return `<section class="case-section">${currentSection === 'all' ? `<h2>${item.title}</h2>` : ''}${rows.map((demo,index) => renderTool(demo.id,index === 0)).join('')}</section>`;
  }).join('') : '<p class="empty-catalog">没有匹配的工具消息。</p>';
}

function renderComparison() {
  $('#sidebar').replaceChildren();
  for (const variant of progressVariants) {
    const overridden = comparisonPluginEnabled && variant.style === 'ring';
    const demo = {...structuredClone(delegationSample), id:variant.id, progressStyle:overridden ? 'bar' : variant.style};
    if (comparisonComplete) completeDelegation(demo);
    byId[variant.id] = demo;
  }
  $('#view').innerHTML = `<div class="main-width comparison">
    <header class="page-head"><h1><code>delegate_task</code> 进度对比</h1>
      <div class="toolbar" role="group" aria-label="委托进度演示"><button type="button" class="action icon-action" data-compare-stage="running" aria-label="运行中" title="运行中" aria-pressed="${!comparisonComplete}">${icon('play')}</button><button type="button" class="action icon-action" data-compare-stage="done" aria-label="已完成" title="已完成" aria-pressed="${comparisonComplete}">${icon('check')}</button><button type="button" class="action icon-action" data-compare-plugin aria-label="插件样式覆盖" title="插件样式覆盖" aria-pressed="${comparisonPluginEnabled}">${icon('blocks')}</button></div>
    </header>
    <div class="comparison-grid">${progressVariants.map(variant => `<section><h2>${comparisonPluginEnabled && variant.style === 'ring' ? '插件覆盖 · 条形进度' : variant.label}</h2>${renderTool(variant.id,true)}</section>`).join('')}</div>
  </div>`;
}

function route() {
  const hash = location.hash.slice(1) || document.body.dataset.entry;
  currentSection = ['all','compare',...families.map(item=>item.id)].includes(hash) ? hash : 'thread';
  const thread = currentSection === 'thread';
  $(thread ? '#thread-link' : '#catalog-link').setAttribute('aria-current', 'page');
  $(thread ? '#catalog-link' : '#thread-link').removeAttribute('aria-current');
  document.body.dataset.view = currentSection;
  if (thread) renderThread();
  else if (currentSection === 'compare') renderComparison();
  else renderCatalog();
  window.scrollTo(0,0);
}

function rerenderCard(card, focusSelector) {
  const {tool} = card.dataset;
  opened.set(tool,card.open);
  card.outerHTML = renderTool(tool);
  if (focusSelector) $(`[data-tool="${tool}"] ${focusSelector}`)?.focus({preventScroll:true});
}

function feedback(message) {
  clearTimeout(toastTimer);
  $('#feedback').hidden = false;
  $('#feedback').textContent = message;
  toastTimer = setTimeout(() => { $('#feedback').hidden = true; }, 2100);
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const source = document.createElement('textarea');
    source.value = text;
    source.style.position = 'fixed';
    source.style.opacity = '0';
    const previousFocus = document.activeElement;
    document.body.append(source);
    source.select();
    const copied = document.execCommand('copy');
    source.remove();
    previousFocus?.focus();
    if (!copied) return feedback('可选中文本后复制。');
  }
  feedback('已复制');
}

function updateTheme(theme) {
  document.documentElement.dataset.theme = theme;
  const button = $('#theme');
  const dark = theme === 'dark';
  button.innerHTML = icon(dark ? 'sun' : 'moon');
  button.setAttribute('aria-label',dark ? '切换浅色' : '切换深色');
  button.title = button.getAttribute('aria-label');
}

document.addEventListener('toggle', event => {
  if (!event.target.isConnected) return;
  if (event.target.matches('.tool')) opened.set(event.target.dataset.tool,event.target.open);
  if (event.target.matches('.group')) opened.set('thread-group',event.target.open);
}, true);

document.addEventListener('click', event => {
  const button = event.target.closest('button');
  if (!button) return;
  if (button.id === 'theme') return updateTheme(document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark');
  if (button.id === 'close-image') return $('#image-dialog').close();
  if (button.hasAttribute('data-compare-plugin')) {
    comparisonPluginEnabled = !comparisonPluginEnabled;
    renderComparison();
    $('[data-compare-plugin]').focus({preventScroll:true});
    return;
  }
  if (button.dataset.compareStage) {
    comparisonComplete = button.dataset.compareStage === 'done';
    renderComparison();
    $(`[data-compare-stage="${button.dataset.compareStage}"]`).focus({preventScroll:true});
    return;
  }
  if (button.hasAttribute('data-thread-collapse')) {
    const open = collapsedThread();
    for (const id of ['grep','read-file','edit-file','bash-success']) opened.set(id,open);
    opened.set('thread-group',open);
    renderThread();
    $('[data-thread-collapse]').focus({preventScroll:true});
    return;
  }
  if (button.hasAttribute('data-catalog-collapse') || button.hasAttribute('data-catalog-expand')) {
    for (const demo of currentDemos()) opened.set(demo.id,button.hasAttribute('data-catalog-expand'));
    return renderResults();
  }
  const card = button.closest('.tool');
  if (!card) return;
  const {tool} = card.dataset;
  const demo = byId[tool];
  if (button.dataset.tab) {
    tabs.set(tool,button.dataset.tab);
    return rerenderCard(card,`[data-tab="${button.dataset.tab}"]`);
  }
  if (button.hasAttribute('data-copy')) return copyText(tabs.get(tool) === 'args' ? asJson(demo.args) : rawText(demo));
  if (button.hasAttribute('data-image')) {
    $('#image-title').textContent = demo.target;
    $('#large-image').src = demo.image;
    $('#large-image').alt = demo.alt;
    $('#image-dialog').showModal();
    return;
  }
  if (button.hasAttribute('data-answer') || button.hasAttribute('data-cancel-question')) {
    if (button.hasAttribute('data-answer')) {
      demo.answer = questionChoice;
      demo.status = 'done';
    } else {
      demo.status = 'cancelled';
    }
    return rerenderCard(card,'summary');
  }
  if (button.hasAttribute('data-complete')) {
    demo.status = 'done';
    if (demo.interactive === 'run') {
      demo.stdout += '\ntest open_tool_details ... ok\n\ntest result: ok. 2 passed; 0 failed';
      demo.info = '2 项测试通过';
      demo.time = '3.1 s';
      demo.exit = 0;
    } else if (demo.kind === 'delegation') {
      completeDelegation(demo);
    } else {
      demo.percent = 100;
      demo.info = '5.0 MB / 5.0 MB · 下载完成';
      demo.time = '2.3 s';
    }
    return rerenderCard(card,'summary');
  }
});

document.addEventListener('input', event => {
  if (event.target.id === 'search') {
    query = event.target.value;
    renderResults();
  } else if (event.target.name === 'question-choice') {
    questionChoice = event.target.value;
    $('[data-answer]', event.target.closest('.tool')).disabled = false;
  }
});

document.addEventListener('keydown', event => {
  const tab = event.target.closest('[role="tab"]');
  if (!tab || !['ArrowLeft','ArrowRight','Home','End'].includes(event.key)) return;
  event.preventDefault();
  const choices = all('[role="tab"]', tab.parentElement);
  const index = choices.indexOf(tab);
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? choices.length - 1 : (index + choices.length + (event.key === 'ArrowLeft' ? -1 : 1)) % choices.length;
  choices[next].click();
});

updateTheme(document.documentElement.dataset.theme);
window.addEventListener('hashchange', () => { query = ''; route(); });
route();
