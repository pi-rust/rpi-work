(() => {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const esc = (value) =>
    String(value ?? '').replace(
      /[&<>"']/g,
      (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
    );
  const strokes = {
    chat: 'M20 14a3 3 0 0 1-3 3H9l-5 4v-5a3 3 0 0 1-1-2V6a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3z',
    message: 'M20 14a3 3 0 0 1-3 3H9l-5 4v-5a3 3 0 0 1-1-2V6a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3z',
    file: 'M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z M14 2v6h6 M8 13h8 M8 17h5',
    folder: 'M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
    panel: 'M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z M9 4v16',
    layers: 'm12 3 9 5-9 5-9-5z M3 12l9 5 9-5 M3 16l9 5 9-5',
    text: 'M4 5h16 M12 5v15 M8 20h8',
    actions: 'M4 6h16v11H9l-5 4z M8 10h8',
    pulse: 'M2 12h5l3-7 4 14 3-7h5',
    chevron: 'm9 5 7 7-7 7',
    arrow: 'M12 19V5m-6 6 6-6 6 6',
    moon: 'M20.5 14.2A8.6 8.6 0 0 1 9.8 3.5a8.8 8.8 0 1 0 10.7 10.7z',
    sun: 'M12 8a4 4 0 1 0 .01 0 M12 2v2m0 16v2M2 12h2m16 0h2M5 5l2 2m10 10 2 2m0-14-2 2M7 17l-2 2',
    nodes: 'M7 6a2 2 0 1 0 0 .01 M7 10v7a2 2 0 0 0 2 2h4 M11 6h6a2 2 0 1 1 0 4h-4',
    copy: 'M9 9h11v12H9z M15 6V3H3v12h3',
    thumb: 'M7 10v11H3V10z M9 10l4-7q3 0 2 4l-1 3h5q2 0 2 2l-2 7q-.4 2-3 2H9',
    check: 'm4 12 5 5L20 6',
    x: 'm6 6 12 12m0-12L6 18',
    pause: 'M7 5v14M17 5v14',
    stop: 'M6 6h12v12H6z',
    alert: 'm12 3 10 17H2z M12 9v4m0 3v.5',
    info: 'M12 3a9 9 0 1 0 .01 0 M12 11v5m0-9v.1',
    clock: 'M12 3a9 9 0 1 0 .01 0 M12 7v5l3 2',
    target: 'M12 3a9 9 0 1 0 .01 0 M12 7a5 5 0 1 0 .01 0 M12 11a1 1 0 1 0 .01 0',
    terminal: 'm4 6 6 6-6 6m8 0h8',
    search: 'M10 3a7 7 0 1 0 .01 0 M15.5 15.5l5 5',
    branch: 'M6 3v15m0 2a2 2 0 1 0 .01 0 M6 15c8 0 12-3 12-10m0-1a2 2 0 1 0 .01 0',
    code: 'm8 6-6 6 6 6m8-12 6 6-6 6m-3-15-2 18',
    diff: 'M7 3v8m-4-4h8m2 10h8',
    list: 'M4 6h.1M8 6h12M4 12h.1M8 12h12M4 18h.1M8 18h12',
    book: 'M4 5q4-2 8 1 4-3 8-1v14q-4-2-8 0-4-2-8 0z M12 6v13',
    globe: 'M12 3a9 9 0 1 0 .01 0 M3 12h18 M12 3c5 4 5 14 0 18-5-4-5-14 0-18',
    image: 'M3 3h18v18H3z M3 17l6-6 4 4 3-3 5 5 M15 7h.1',
    download: 'M12 3v12m-4-4 4 4 4-4 M4 16v4h16v-4',
    blocks: 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
    'file-plus': 'M14 2H5v20h14V7z M14 2v6h5 M9 14h6m-3-3v6',
    loader: 'M20 12a8 8 0 1 1-8-8',
    sliders: 'M3 7h7m4 0h7M3 17h11m4 0h3 M10 4v6m4 4v6',
    clip: 'm7 14 7-7a3 3 0 0 1 4 4l-9 9a5 5 0 0 1-7-7l10-10',
    resend: 'M3 10a9 9 0 1 1 1 7m-1-7V4m0 6h6',
  };
  function icon(name, cls = '') {
    return `<svg aria-hidden="true" class="${cls}" viewBox="0 0 24 24"><path d="${strokes[name] || strokes.blocks}"/></svg>`;
  }
  const imagePath = '../tool-messages/model-settings.jpg';
  const pages = [
    ['thread', '完整对话', 'chat'],
    ['user', '用户与附件', 'clip'],
    ['reply', '助手与正文', 'text'],
    ['tools', '工具与结果', 'layers'],
    ['input', '提问与审批', 'actions'],
    ['states', '运行与通知', 'pulse'],
  ];
  const fileRows = [
    ['same', 12, 12, '.article-body {'],
    ['old', 13, null, '  max-width: none;'],
    ['new', null, 13, '  max-width: 68ch;'],
    ['new', null, 14, '  margin-inline: auto;'],
    ['same', 14, 15, '}'],
  ];
  const snippet = '.article-body {\n  max-width: 68ch;\n  margin-inline: auto;\n}';
  const exampleFiles = {
    'article.css': { type: 'CSS', text: '.article-body {\n  max-width: none;\n}' },
    'reading-notes.md': {
      type: 'Markdown',
      text: '# 阅读反馈\n\n长段落在宽屏上很难跟行。\n手机两侧的空白合适，希望保留。',
    },
  };
  const state = {
    page: 'thread',
    family: 'files',
    theme: 'light',
    turns: [],
    attachment: '',
    stage: 'waiting',
    timer: 0,
    toast: 0,
    answers: {},
    votes: new Map(),
  };
  function head(title, meta = '') {
    return `<header class="page-head"><h1>${title}</h1>${meta ? `<div class="meta">${meta}</div>` : ''}</header>`;
  }
  function section(title, body) {
    return `<section class="demo-section"><h2>${title}</h2>${body}</section>`;
  }
  function user(text, time = '10:42', attachments = '') {
    return `<div class="user" aria-label="用户消息">${text ? `<div class="user-text">${esc(text)}</div>` : ''}${attachments}<div class="user-foot">${text ? `<button class="icon-button" data-copy-user aria-label="复制用户消息" title="复制消息">${icon('copy')}</button>` : ''}<time>${esc(time)}</time></div></div>`;
  }
  function fileChip(name) {
    return `<button class="attachment" data-file="${esc(name)}">${icon('file')}<span><b>${esc(name)}</b><small>${exampleFiles[name].type} 文档</small></span></button>`;
  }
  function imageChip() {
    return `<button class="attachment" data-image><img src="${imagePath}" alt=""><span><b>model-settings.jpg</b><small>图片 · 点击预览</small></span></button>`;
  }
  const fileTypes = [
    ['文章校样.pdf', 'PDF 文档'],
    ['文章测量.csv', '电子表格'],
    ['阅读笔记.docx', '文档'],
    ['评审稿.pptx', '演示文稿'],
    ['项目快照.zip', '压缩包'],
    ['样式数据.bin', '通用文件'],
  ];
  function mediaChips() {
    return `<div class="attachments"><button class="attachment" data-media="audio">${icon('pulse')}<span><b>完成提示音.wav</b><small>音频 · 1 秒</small></span></button><button class="attachment" data-media="video">${icon('image')}<span><b>阅读宽度对比.webm</b><small>视频 · 3 秒</small></span></button></div>`;
  }
  function fileTypeChips() {
    return (
      '<div class="attachments">' +
      fileTypes
        .map(
          ([name, kind]) =>
            `<div class="attachment static-file">${icon('file')}<span><b>${esc(name)}</b><small>${esc(kind)}</small></span></div>`,
        )
        .join('') +
      '</div>'
    );
  }
  function activity(label, rows) {
    return `<details class="group"><summary class="activity-summary">${icon('nodes')}<span>${esc(label)}</span>${icon('chevron', 'chev')}</summary><div class="activity-list">${rows.map(([msg, time]) => `<div class="activity-line"><span>${esc(msg)}</span><time>${esc(time)}</time></div>`).join('')}</div></details>`;
  }
  function diff(path, rows, open = true) {
    const count = (type) => rows.filter(([kind]) => kind === type).length;
    return `<details class="file-box" ${open ? 'open' : ''}><summary class="file-head">${icon('code')}<code>${esc(path)}</code><span class="tail"><span class="up">+${count('new')}</span><span class="down">−${count('old')}</span>${icon('chevron', 'chev')}</span></summary><div class="diff" tabindex="0" aria-label="文件改动"><div class="diff-body">${rows.map(([kind, old, newLine, line]) => `<div class="diff-line ${kind}"><span class="num">${newLine ?? old}</span><span class="sign">${{ old: '−', new: '+', same: ' ' }[kind]}</span><code>${esc(line)}</code></div>`).join('')}</div></div></details>`;
  }
  function code(text, lang, start = 1) {
    const lines = text
      .split('\n')
      .map((line, i) => `<span data-line="${start + i}">${esc(line)}</span>`)
      .join('\n');
    return `<div class="code-box"><div class="file-head"><code>${esc(lang)}</code><button class="tool-action" data-copy-code aria-label="复制代码">${icon('copy')}复制</button></div><pre class="numbered" tabindex="0"><code>${lines}</code></pre></div>`;
  }
  function actions(id) {
    return `<div class="actions"><button class="icon-button" data-copy-reply aria-label="复制回复" title="复制回复">${icon('copy')}</button><button class="icon-button" data-vote="${esc(id)}" aria-pressed="${state.votes.has(id)}" aria-label="回复有帮助" title="回复有帮助">${icon('thumb')}</button></div>`;
  }
  function reply(id, body) {
    return `<div class="reply" aria-label="助手回复"><div class="answer">${body}</div>${actions(id)}</div>`;
  }
  function dots() {
    return '<span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>';
  }
  function notice(title, detail = '', tone = '', symbol = 'info') {
    return `<div class="notice ${tone}">${icon(symbol)}<div><strong>${esc(title)}</strong>${detail ? `<p>${esc(detail)}</p>` : ''}</div></div>`;
  }
  function thread() {
    const prompt = '把文章正文收窄一点，长段落有些难读。手机上的边距保持原样。';
    const content =
      activity('查看了 2 个文件，修改了 1 处样式', [
        ['读取 article.css', '0.2 s'],
        ['查看移动端布局规则', '0.4 s'],
        ['更新文章正文样式', '0.3 s'],
      ]) +
      `<div class="prose"><p>已把文章正文的最大行宽设为 <code>68ch</code>。宽屏上，段落会居中排版；手机上仍沿用原来的 <code>20px</code> 边距。</p></div>${diff('article.css', fileRows)}<p class="afterword">调整只作用于正文，标题和插图继续使用原来的宽度。</p>`;
    return (
      '<h1 class="sr-only thread-heading">调整文章的阅读宽度</h1>' +
      user(prompt) +
      reply('thread-main', content) +
      '<div id="turns"></div>'
    );
  }
  function users() {
    return (
      head('用户与附件') +
      section('短消息', user('先把文章页的行宽调窄一点。')) +
      section(
        '多段消息与文件',
        user(
          '宽屏读长文时，换行后很容易找错下一行。\n\n附件里有现在的样式和阅读反馈。',
          '10:44',
          `<div class="attachments">${fileChip('article.css')}${fileChip('reading-notes.md')}</div>`,
        ),
      ) +
      section(
        '带图消息',
        user(
          '这是设置页的截图。帮我看一下内容的对齐。',
          '10:46',
          `<div class="attachments">${imageChip()}</div>`,
        ),
      ) +
      section('音频与视频', user('这是提示音和阅读宽度的演示。', '10:47', mediaChips())) +
      section('其他文件类型', fileTypeChips())
    );
  }
  function replies() {
    return (
      head('助手与正文') +
      section(
        '简短进度',
        `<p class="afterword">已找到文章页样式，正在核对移动端断点。</p>` +
          activity('查看工作摘要', [['已读取文章容器和移动端断点的样式。', '10:42']]),
      ) +
      section(
        '长回复',
        reply(
          'long',
          `<div class="prose"><h2>正文宽度与页面留白</h2><p>正文限制在 <strong>68 个字符单位</strong>左右。窗口更宽时，把多出的空间留在两侧，阅读下一行时更容易找到起点。</p>
  <blockquote>“希望长文更好读，也保留手机上原有的呼吸感。”</blockquote>
  <h3>改动范围</h3><ul><li>桌面端由 <del>通栏</del> 改为居中的阅读列。</li><li>移动端沿用 <em>原有边距</em>，代码块可以横向滚动。</li></ul>
  ${code(snippet, 'CSS')}<div class="table-wrap"><table><thead><tr><th>场景</th><th>正文宽度</th><th>两侧留白</th></tr></thead><tbody><tr><td>宽屏窗口</td><td><code>68ch</code> 上限</td><td>自动居中</td></tr><tr><td>手机窗口</td><td>可用宽度</td><td>各 20px</td></tr></tbody></table></div>
  <h3>检查顺序</h3><ol><li>打开一篇有长段落的文章。</li><li>缩小窗口，检查表格和代码块。</li></ol>
  <p>实现细节见 <a href="#tools">工具与结果</a>。</p></div>`,
        ),
      ) +
      section(
        '带附件的回复',
        reply(
          'with-attachments',
          `<div class="prose"><p>整理好的反馈和参考截图在这里。</p></div><div class="attachments">${fileChip('reading-notes.md')}${imageChip()}</div>`,
        ),
      )
    );
  }
  const toolNames = {
    'read-file': '读取文件',
    'read-skill': '读取技能说明',
    'read-image': '查看图片',
    'list-files': '列出目录',
    'write-file': '创建文件',
    'edit-file': '编辑文件',
    'apply-patch': '应用补丁',
    grep: '搜索内容',
    find: '查找文件',
    'codegraph-search': '查找代码符号',
    docs: '查阅文档',
    websearch: '搜索网页',
    webfetch: '读取网页',
    'resource-download': '下载资源',
    'ask-user': '询问用户',
    todo: '待办清单',
    plan: '执行计划',
    'delegate-task': '委托任务',
    codemode: '运行工具程序',
    extension: '扩展调用',
  };
  const statusText = {
    done: '已完成',
    ready: '可开始',
    running: '运行中',
    failed: '失败',
    cancelled: '已停止',
    waiting: '等待中',
    unobserved: '结果未知',
  };
  function list(items) {
    return `<ul>${items.map((item) => `<li>${item}</li>`).join('')}</ul>`;
  }
  function delegateMeter(d, compact = false) {
    const percent = d.progressPercent;
    if (d.kind !== 'delegation' || !Number.isInteger(percent) || percent < 0 || percent > 100) return '';
    const label = d.estimated ? '按执行时间估算的进度' : '工具上报的进度';
    const value = `${d.estimated ? '≈' : ''}${percent}%`;
    return `<span class="delegate-meter ${compact ? 'compact-meter' : 'detail-meter'} ${d.status === 'done' ? 'complete-meter' : ''}" role="progressbar" aria-label="${label}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${percent}" aria-valuetext="${label} ${value}" title="${label} · ${value}"><svg class="progress-ring" viewBox="0 0 24 24" aria-hidden="true"><circle class="ring-track" cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="10" pathLength="100" stroke-dasharray="${percent} 100" transform="rotate(-90 12 12)"/></svg><span>${value}</span></span>`;
  }

  function result(d) {
    switch (d.kind) {
      case 'file':
        return code(d.lines.join('\n'), d.target, d.start);
      case 'image':
        return imageChip();
      case 'diff':
        return d.files.map((f) => diff(f.path, f.rows)).join('');
      case 'document':
        return `<b>${esc(d.title)}</b>${list(d.points.map(esc))}`;
      case 'entries':
        return list(d.items.map(([, name, detail]) => `<code>${esc(name)}</code> · ${esc(detail)}`));
      case 'matches':
        return list(
          d.items.map(([path, line, match]) => `<code>${esc(path)}:${line}</code><br>${esc(match)}`),
        );
      case 'links':
        return list(
          d.items.map(
            ([label, url, description]) =>
              `<a href="https://${esc(url)}" target="_blank" rel="noopener noreferrer">${esc(label)}</a><br>${esc(description)}`,
          ),
        );
      case 'terminal':
        return (
          code('$ ' + d.args.command, '终端') +
          (d.stdout ? `<pre>${esc(d.stdout)}</pre>` : '') +
          (d.stderr ? notice('错误输出', d.stderr, 'error', 'alert') : '') +
          (d.exit != null ? `<p>退出码 <code>${d.exit}</code></p>` : '') +
          (d.note ? `<p>${esc(d.note)}</p>` : '')
        );
      case 'download':
        return `<p><progress value="${d.percent}" max="100" aria-label="下载进度"></progress> ${d.percent}%</p>`;
      case 'question':
        return `<p>${esc(d.title)}</p>${list(d.options.map(esc))}<a href="#input">查看交互样式</a>`;
      case 'delegation':
        return (
          '<div class="delegate-result">' +
          delegateMeter(d) +
          '<strong>' +
          esc(d.info) +
          '</strong></div>' +
          list(
            d.items.map(
              ([status, task, time, note]) =>
                '<span class="status ' +
                status +
                '">' +
                esc(statusText[status]) +
                '</span> · ' +
                esc(task) +
                ' ' +
                esc([time, note].filter(Boolean).join(' · ')),
            ),
          )
        );
      case 'tasks':
        return list(
          d.items.map(
            ([s, name, ...rest]) =>
              `<span class="status ${s}">${esc(statusText[s] || s)}</span> · ${esc(name)} ${esc(rest.filter(Boolean).join(' · '))}`,
          ),
        );
      case 'codemode':
        return (
          list([
            ...d.logs.map(([type, line]) => `${esc(type)} · ${esc(line)}`),
            ...d.items.map(
              ([s, name, time, detail]) =>
                `${esc(name)} · ${esc(statusText[s])} · ${esc(time)} · ${esc(detail)}`,
            ),
          ]) + code(JSON.stringify(d.result, null, 2), 'JSON')
        );
      default:
        return code(JSON.stringify(d.result ?? {}, null, 2), 'JSON');
    }
  }
  function sampleOutput(d) {
    if (d.kind === 'terminal') return [d.stdout, d.stderr].filter(Boolean).join('\n');
    if (d.kind === 'file') return d.lines.join('\n');
    if (d.kind === 'diff')
      return d.files
        .map(
          (f) =>
            `--- a/${f.path}\n+++ b/${f.path}\n${f.rows.map(([kind, , , line]) => ({ new: '+', old: '-', same: ' ' })[kind] + line).join('\n')}`,
        )
        .join('\n');
    if (d.kind === 'image') return JSON.stringify({ type: 'image', path: d.target }, null, 2);
    if (d.kind === 'delegation')
      return JSON.stringify(
        {
          status: d.status,
          ...(Number.isInteger(d.progressPercent) && !d.estimated
            ? { progressPercent: d.progressPercent }
            : {}),
          items: d.items,
        },
        null,
        2,
      );
    if (d.kind === 'download') return JSON.stringify({ file: d.target, percent: d.percent }, null, 2);
    if (d.kind === 'question') return '';
    if (d.kind === 'codemode')
      return JSON.stringify({ result: d.result, logs: d.logs, calls: d.items }, null, 2);
    return JSON.stringify(d.result ?? d.items ?? d.points, null, 2) || '';
  }
  function toolCard(d, open = false) {
    const status = d.status || 'done',
      raw = sampleOutput(d);
    const shape = {
      done: 'check',
      running: 'loader',
      failed: 'alert',
      waiting: 'clock',
      cancelled: 'stop',
      unobserved: 'info',
    }[status];
    const tabs = [
      ['result', '结果', 'list'],
      ['args', '调用参数', 'sliders'],
    ];
    if (raw) tabs.push(['raw', '原始输出', 'code']);
    const counts = d.files?.flatMap((f) => f.rows.map(([kind]) => kind));
    const changes = counts
      ? `<span class="diff-count"><span class="up">+${counts.filter((k) => k === 'new').length}</span><span class="down">−${counts.filter((k) => k === 'old').length}</span></span>`
      : '';
    const buttons = tabs
      .map(
        ([id, label, mark], i) =>
          `<button type="button" role="tab" data-tool-tab="${id}" id="${d.id}-tab-${id}" aria-controls="${d.id}-panel" aria-selected="${i === 0}" tabindex="${i === 0 ? 0 : -1}" title="${label}" aria-label="${label}">${icon(mark)}</button>`,
      )
      .join('');
    const statusIcon = `<span class="status tool-status ${status}" role="img" title="${statusText[status]}" aria-label="${statusText[status]}">${icon(shape)}</span>`;
    const statusIndicator = (status === 'running' && delegateMeter(d, true)) || statusIcon;
    return `<details class="tool" data-sample="${d.id}" ${open ? 'open' : ''}><summary title="${esc(toolNames[d.id] || '运行命令')} · ${esc(d.target)}">${icon(d.icon)}<span class="tool-main"><b>${esc(d.name)}</b><code>${esc(d.target)}</code></span>${changes}${statusIndicator}${d.time ? `<span class="tool-duration">${esc(d.time)}</span>` : ''}${icon('chevron', 'chev')}</summary><div class="tool-result"><div class="tool-tabs"><div role="tablist" aria-label="${esc(d.name)} 详情">${buttons}</div><button type="button" data-copy-output aria-label="复制输出" title="复制输出" ${raw ? '' : 'disabled'}>${icon('copy')}</button></div><div class="tool-panel" role="tabpanel" id="${d.id}-panel" aria-labelledby="${d.id}-tab-result">${result(d)}</div></div></details>`;
  }
  function selectToolTab(button) {
    const card = button.closest('[data-sample]');
    const d = cardSample(card.dataset.sample);
    const mode = button.dataset.toolTab;
    card.querySelectorAll('[data-tool-tab]').forEach((tab) => {
      tab.setAttribute('aria-selected', String(tab === button));
      tab.tabIndex = tab === button ? 0 : -1;
    });
    const panel = card.querySelector('.tool-panel');
    panel.setAttribute('aria-labelledby', button.id);
    panel.innerHTML =
      mode === 'result'
        ? result(d)
        : `<pre class="raw-panel" tabindex="0">${esc(mode === 'args' ? JSON.stringify(d.args, null, 2) : sampleOutput(d))}</pre>`;
    const copyButton = card.querySelector('[data-copy-output]');
    copyButton.title = mode === 'args' ? '复制参数' : '复制输出';
    copyButton.setAttribute('aria-label', copyButton.title);
    copyButton.disabled = mode !== 'args' && !sampleOutput(d);
  }
  function toolsList() {
    const filtered = demos.filter((d) => d.family === state.family);
    const expanded = {
      files: 'edit-file',
      search: 'grep',
      execution: 'bash-success',
      collaboration: 'delegate-task',
    };
    return (
      head('工具与结果') +
      `<div class="filters" aria-label="工具分类">${families.map((f) => `<button data-family="${f.id}" aria-pressed="${f.id === state.family}">${esc(f.title)}</button>`).join('')}</div>` +
      filtered.map((d) => toolCard(d, d.id === expanded[state.family])).join('')
    );
  }

  function prompt(key, title, options, type = 'radio') {
    if (Object.hasOwn(state.answers, key))
      return (
        notice(
          key === 'approval' ? '审批结果' : '已回复',
          state.answers[key],
          state.answers[key] === '已拒绝' ? 'warn' : '',
          'check',
        ) + `<button class="quiet" data-reset="${key}">重新预览</button>`
      );
    const controls =
      type === 'approval'
        ? `<div class="buttons"><button class="secondary" data-approve="已拒绝">拒绝</button><button class="solid" data-approve="允许本次执行">允许本次</button></div>`
        : `<form data-question="${key}">${type === 'text' ? `<input name="answer" type="text" aria-label="补充说明" placeholder="输入你的回答" required>` : options.map((opt) => `<label><input name="answer" type="${type}" value="${esc(opt)}">${esc(opt)}</label>`).join('')}<div class="buttons"><button type="submit" class="solid" disabled>提交回答</button></div></form>`;
    return `<div class="prompt-box"><p>${esc(title)}</p>${type === 'approval' ? code('cargo test --locked', '待执行命令') : ''}${controls}</div>`;
  }
  function inputs() {
    return (
      head('提问与审批') +
      section('单选', prompt('one', '文章页采用哪种宽度？', ['舒适行宽 · 68ch', '略宽 · 76ch'])) +
      section(
        '多选',
        prompt('many', '本轮需要检查哪些视图？', ['桌面宽屏', '手机竖屏', '深色主题'], 'checkbox'),
      ) +
      section('文字回复', prompt('free', '还有哪些阅读细节需要保留？', [], 'text')) +
      section('执行审批', prompt('approval', '允许在当前项目运行测试吗？', [], 'approval'))
    );
  }
  const stages = {
    ready: ['就绪', '本轮可以接收新消息。', 'check'],
    accepted: ['已接收', '节点已收到本轮消息。', 'check'],
    waiting: ['等待回复', '正在等待第一段回复。', 'clock'],
    preparing: ['准备中', '正在准备本轮上下文。', 'clock'],
    tool: ['工具运行中', '正在读取 article.css。', 'terminal'],
    delegateReported: ['委派 · 已上报进度', '', 'branch'],
    delegateEstimated: ['委派 · 耗时估算', '', 'branch'],
    delegateUnknown: ['委派 · 等待进度', '', 'branch'],
    delegateDone: ['委派 · 已完成', '', 'check'],
    stream: ['正在输出', '正文宽度已经调整，正在核对手机上的留白。', 'text'],
    input: ['等待回答', '有一个选项需要确认。', 'message'],
    settling: ['等待确认', '回复已显示，正在等待节点确认完成。', 'clock'],
    done: ['已完成', '本轮回复已完成。', 'check'],
    cancelling: ['正在停止', '停止请求已发出。', 'stop'],
    stopped: ['已停止', '已收到的正文和工具输出保留在这里。', 'stop'],
    failed: ['回复失败', '节点连接中断，尚未收到完整回复。', 'alert'],
    suspended: ['已暂停', '会话可在稍后继续。', 'pause'],
    compacted: ['已压缩上下文', '较早的内容已整理为摘要。', 'layers'],
    declined: ['已拒绝执行', '本次请求已结束。', 'stop'],
    unknown: ['结果待核对', '节点尚未报告最终结果。', 'info'],
  };
  const delegateDemo = demos.find((item) => item.id === 'delegate-task');
  const delegateStates = {
    delegateReported: delegateDemo,
    delegateEstimated: { ...delegateDemo, estimated: true },
    delegateUnknown: { ...delegateDemo, progressPercent: undefined },
    delegateDone: {
      ...delegateDemo,
      status: 'done',
      progressPercent: 100,
      info: '窄窗口布局已核对',
      items: [delegateDemo.items[0], ['done', '检查 768 px 窗口', '2.6 s', '项目区和会话区的分隔清晰。']],
    },
  };
  function cardSample(id) {
    return state.page === 'states' && delegateStates[state.stage]?.id === id
      ? delegateStates[state.stage]
      : demos.find((item) => item.id === id);
  }
  function stateExample() {
    const [title, detail, symbol] = stages[state.stage];
    const delegate = delegateStates[state.stage];
    if (delegate) {
      const summaryMeter =
        delegate.status === 'running' ? delegateMeter(delegate, true) || icon('loader') : icon('check');
      return `<details class="group delegate-group"><summary class="activity-summary">${icon('layers')}<span>委派任务 1 次</span><span class="group-meter">${summaryMeter}</span>${icon('chevron', 'chev')}</summary>${toolCard(delegate, true)}</details>`;
    }
    if (state.stage === 'stream')
      return `<div class="state-line streaming"><span class="minor">${title}</span><p><span id="stream-text">${esc(detail)}</span><i class="caret" aria-hidden="true"></i></p></div>`;
    if (state.stage === 'tool')
      return `<div class="state-line"><div class="notice"><i class="spinner" aria-hidden="true"></i><div><strong>${title}</strong><p>${detail}</p></div></div></div>`;
    if (['waiting', 'preparing'].includes(state.stage))
      return `<div class="state-line"><div class="notice">${dots()}<div><strong>${title}</strong><p>${detail}</p></div></div></div>`;
    return `<div class="state-line">${notice(title, detail, state.stage === 'failed' ? 'error' : '', symbol)}</div>`;
  }
  function states() {
    return (
      head('运行与通知') +
      section(
        '本轮状态',
        `<div class="buttons"><select id="stage" aria-label="选择运行状态">${Object.entries(stages)
          .map(
            ([id, [title]]) =>
              `<option value="${id}" ${id === state.stage ? 'selected' : ''}>${title}</option>`,
          )
          .join(
            '',
          )}</select><button class="secondary" data-play>播放一轮</button></div><div id="state-example" aria-live="polite">${stateExample()}</div>`,
      ) +
      section(
        '连接状态',
        notice('正在重连', '已显示的消息可继续阅读。', 'warn', 'resend') +
          notice('正在同步', '正在核对断开期间的消息。', '', 'clock') +
          notice('已离线', '草稿已保留。', 'warn', 'info'),
      ) +
      section(
        '目标通知',
        notice('目标已开始', '统一文章正文的阅读宽度。', '', 'target') +
          notice('目标已恢复', '已从暂停处继续。', '', 'target') +
          notice('继续目标', '还需检查移动端边距。', '', 'target') +
          notice('目标进度', '宽屏和手机视图均已检查。', '', 'check'),
      ) +
      section('队列消息', notice('已加入队列', '当前轮结束后发送这条补充消息。', '', 'clock'))
    );
  }
  const views = { thread, user: users, reply: replies, tools: toolsList, input: inputs, states };
  function nav() {
    const link = ([id, label, shape]) =>
      `<a href="#${id}" ${id === state.page ? 'aria-current="page"' : ''}>${icon(shape)}<span>${label}</span></a>`;
    $('navigation').innerHTML =
      `<h2>项目</h2><div class="project">${icon('folder')}notebook</div>${link(['thread', '调整文章的阅读宽度', 'chat'])}<h2>消息样式</h2>${pages.slice(1).map(link).join('')}`;
    for (const id of ['thread', 'tools']) {
      const item = $('rail-' + id);
      if (state.page === id) item.setAttribute('aria-current', 'page');
      else item.removeAttribute('aria-current');
    }
  }
  function render(reset = true) {
    $('content').innerHTML = views[state.page]();
    $('section-title').textContent = state.page === 'thread' ? '调整文章的阅读宽度' : '消息样式';
    $('composer-area').hidden = state.page !== 'thread';
    if (state.page === 'thread') renderTurns();
    nav();
    if (reset) $('scroll').scrollTop = 0;
  }
  function showMenu(open) {
    document.body.classList.toggle('menu-open', open);
    $('scrim').hidden = !open;
    syncNav();
  }
  function syncNav() {
    const mobile = matchMedia('(max-width:700px)').matches;
    $('nav-toggle').setAttribute(
      'aria-expanded',
      String(
        mobile
          ? document.body.classList.contains('menu-open')
          : !document.body.classList.contains('focused'),
      ),
    );
    document.querySelector('main').inert = mobile && document.body.classList.contains('menu-open');
  }
  function route(first = false) {
    const id = location.hash.slice(1);
    if (id === 'content') {
      if (!$('content').childElementCount) render();
      $('content').focus();
      return;
    }
    closePreview(false);
    state.page = Object.hasOwn(views, id) ? id : 'thread';
    clearInterval(state.timer);
    showMenu(false);
    render();
    if (!first) $('content').focus({ preventScroll: true });
  }
  function toast(msg) {
    clearTimeout(state.toast);
    $('feedback').textContent = msg;
    state.toast = setTimeout(() => ($('feedback').textContent = ''), 1600);
  }
  async function copy(text) {
    try {
      await navigator.clipboard.writeText(text);
      toast('已复制');
    } catch {
      const input = document.createElement('textarea');
      input.value = text;
      document.body.append(input);
      input.select();
      const ok = document.execCommand('copy');
      input.remove();
      toast(ok ? '已复制' : '当前浏览器未允许复制');
    }
  }
  function renderTurns() {
    $('turns').innerHTML = state.turns
      .map(
        (t, i) =>
          user(t.text, t.time, t.file ? fileChip(t.file) : '') +
          (t.status === 'pending'
            ? `<div class="notice">${dots()}正在等待示例回复</div>`
            : t.status === 'stopped'
              ? notice('已停止生成', '', '', 'stop')
              : reply(
                  'local-' + i,
                  '<div class="prose"><p>已收到你的补充。这是本地示例回复，用来预览连续对话的间距和阅读顺序。</p></div>',
                )),
      )
      .join('');
    updateComposer();
  }
  function pending() {
    return state.turns.at(-1)?.status === 'pending';
  }
  function updateComposer() {
    const button = $('composer').querySelector('.send');
    $('draft-file').hidden = !state.attachment;
    $('draft-file').innerHTML = state.attachment
      ? icon('file') +
        esc(state.attachment) +
        '<button type="button" id="remove-draft-file" aria-label="移除附件">×</button>'
      : '';
    button.disabled = !pending() && !$('draft').value.trim() && !state.attachment;
    button.innerHTML = icon(pending() ? 'stop' : 'arrow');
    button.setAttribute('aria-label', pending() ? '停止生成' : '发送示例消息');
    button.title = button.getAttribute('aria-label');
  }
  function previewImage() {
    return `<img src="${imagePath}" alt="模型服务商设置页面截图">`;
  }
  let previewTrigger;
  function openPreview(name, body) {
    previewTrigger = document.activeElement;
    $('preview-title').textContent = name;
    $('preview-content').innerHTML = body;
    $('preview').hidden = false;
    document.body.classList.add('preview-open');
    $('dismiss').focus({ preventScroll: true });
  }
  function closePreview(restoreFocus = true) {
    if ($('preview').hidden) return;
    $('preview').hidden = true;
    document.body.classList.remove('preview-open');
    $('preview-content').replaceChildren();
    if (restoreFocus && previewTrigger?.isConnected) previewTrigger.focus({ preventScroll: true });
    previewTrigger = undefined;
  }
  function setTheme(next) {
    state.theme = next;
    document.documentElement.dataset.theme = next;
    $('theme').innerHTML = icon(next === 'dark' ? 'sun' : 'moon');
    $('theme').title = next === 'dark' ? '切换浅色' : '切换深色';
    $('theme').setAttribute('aria-label', $('theme').title);
  }
  function setStage(id) {
    state.stage = id;
    $('stage').value = id;
    $('state-example').innerHTML = stateExample();
  }
  function play() {
    clearInterval(state.timer);
    setStage('waiting');
    let tick = 0;
    const chars = Array.from(stages.stream[1]);
    state.timer = setInterval(() => {
      tick++;
      if (tick === 6) setStage('tool');
      if (tick === 12) setStage('stream');
      if (tick >= 12 && tick < 12 + chars.length)
        $('stream-text').textContent = chars.slice(0, tick - 11).join('');
      if (tick >= 16 + chars.length) {
        setStage('done');
        clearInterval(state.timer);
      }
    }, 85);
  }
  document.addEventListener('click', (event) => {
    const b = event.target.closest('button');
    if (!b) return;
    if (b.hasAttribute('data-copy-user')) copy(b.closest('.user').querySelector('.user-text').textContent);
    if (b.hasAttribute('data-tool-tab')) selectToolTab(b);
    if (b.hasAttribute('data-copy-output')) {
      const card = b.closest('[data-sample]');
      const demo = cardSample(card.dataset.sample);
      const mode = card.querySelector('[aria-selected="true"]').dataset.toolTab;
      copy(mode === 'args' ? JSON.stringify(demo.args, null, 2) : sampleOutput(demo));
    }
    if (b.id === 'remove-draft-file') {
      state.attachment = '';
      updateComposer();
      $('draft').focus();
    }
    if (b.id === 'theme') setTheme(state.theme === 'light' ? 'dark' : 'light');
    if (b.id === 'nav-toggle') {
      if (matchMedia('(max-width:1023px)').matches) closePreview(false);
      if (matchMedia('(max-width:700px)').matches) {
        const open = !document.body.classList.contains('menu-open');
        showMenu(open);
        if (open) $('navigation').querySelector('[aria-current]').focus();
      } else {
        document.body.classList.toggle('focused');
        syncNav();
      }
    }
    if (b.id === 'scrim') {
      showMenu(false);
      $('nav-toggle').focus();
    }
    if (b.id === 'dismiss') closePreview();
    if (b.hasAttribute('data-image')) openPreview('model-settings.jpg', previewImage());
    if (b.dataset.media === 'audio')
      openPreview(
        '完成提示音.wav',
        '<audio aria-label="完成提示音" controls preload="metadata" src="media/completion.wav"></audio>',
      );
    if (b.dataset.media === 'video')
      openPreview(
        '阅读宽度对比.webm',
        '<video aria-label="阅读宽度对比" controls playsinline preload="metadata" src="media/reading-width.webm"></video>',
      );
    if (b.dataset.file)
      openPreview(
        b.dataset.file,
        code(exampleFiles[b.dataset.file].text, exampleFiles[b.dataset.file].type),
      );
    if (b.hasAttribute('data-copy-code')) copy(b.closest('.code-box').querySelector('pre').textContent);
    if (b.hasAttribute('data-copy-reply'))
      copy(b.closest('.reply').querySelector('.answer').innerText.trim());
    if (b.dataset.vote) {
      const id = b.dataset.vote;
      if (state.votes.has(id)) state.votes.delete(id);
      else state.votes.set(id, true);
      b.setAttribute('aria-pressed', String(state.votes.has(id)));
    }
    if (b.dataset.family) {
      state.family = b.dataset.family;
      render(false);
      $('content').querySelector('[aria-pressed=true]').focus();
    }
    if (b.dataset.approve) {
      state.answers.approval = b.dataset.approve;
      render(false);
      $('content').querySelector('[data-reset=approval]').focus();
    }
    if (b.dataset.reset) {
      const id = b.dataset.reset;
      delete state.answers[id];
      render(false);
      $('content')
        .querySelector(id === 'approval' ? '[data-approve]' : `[data-question="${id}"] input`)
        .focus();
    }
    if (b.hasAttribute('data-play')) play();
  });
  document.addEventListener('input', (event) => {
    if (event.target.id === 'draft') updateComposer();
    const f = event.target.closest('[data-question]');
    if (f) f.querySelector('button').disabled = !new FormData(f).getAll('answer').some((v) => v.trim());
  });
  document.addEventListener('change', (event) => {
    if (event.target.id === 'attach-choice') {
      state.attachment = event.target.value;
      event.target.value = '';
      updateComposer();
      $('draft').focus();
    }
    if (event.target.id === 'stage') {
      clearInterval(state.timer);
      setStage(event.target.value);
    }
  });
  document.addEventListener('submit', (event) => {
    event.preventDefault();
    const f = event.target;
    if (f.dataset.question) {
      const vals = new FormData(f)
        .getAll('answer')
        .map((v) => v.trim())
        .filter(Boolean);
      if (!vals.length) return;
      state.answers[f.dataset.question] = vals.join('、');
      render(false);
      $('content').querySelector(`[data-reset="${f.dataset.question}"]`).focus();
      return;
    }
    if (f.id !== 'composer') return;
    if (pending()) {
      state.turns.at(-1).status = 'stopped';
      renderTurns();
      return;
    }
    const text = $('draft').value.trim();
    if (!text && !state.attachment) return;
    const t = {
      text,
      time: new Date().toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false }),
      status: 'pending',
    };
    t.file = state.attachment;
    state.attachment = '';
    state.turns.push(t);
    $('draft').value = '';
    renderTurns();
    $('scroll').scrollTop = $('scroll').scrollHeight;
    setTimeout(() => {
      if (t.status !== 'pending') return;
      t.status = 'done';
      if (state.page === 'thread') {
        const s = $('scroll'),
          follow = s.scrollHeight - s.scrollTop - s.clientHeight < 60;
        renderTurns();
        if (follow) s.scrollTop = s.scrollHeight;
      }
    }, 1000);
  });
  $('draft').addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && e.keyCode !== 229) {
      e.preventDefault();
      if (!pending()) $('composer').requestSubmit();
    }
  });
  $('navigation').addEventListener('click', (e) => {
    if (e.target.closest('a')?.hash === '#' + state.page) {
      showMenu(false);
      $('content').focus();
    }
  });
  document.addEventListener('keydown', (e) => {
    const tab = e.target.closest('[data-tool-tab]');
    if (tab && ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) {
      const tabs = [...tab.closest('[role=tablist]').querySelectorAll('button')];
      const step = e.key === 'ArrowLeft' ? -1 : 1;
      const i =
        e.key === 'Home'
          ? 0
          : e.key === 'End'
            ? tabs.length - 1
            : (tabs.indexOf(tab) + step + tabs.length) % tabs.length;
      e.preventDefault();
      selectToolTab(tabs[i]);
      tabs[i].focus();
      return;
    }
    if (e.key === 'Escape' && !$('preview').hidden) {
      e.preventDefault();
      closePreview();
      return;
    }
    if (e.key === 'Escape' && document.body.classList.contains('menu-open')) {
      showMenu(false);
      $('nav-toggle').focus();
    }
  });
  window.addEventListener('hashchange', () => route());
  matchMedia('(max-width:700px)').addEventListener('change', () => showMenu(false));
  $('rail-thread').innerHTML = icon('chat');
  $('rail-tools').innerHTML = icon('blocks');
  $('nav-toggle').innerHTML = icon('panel');
  $('dismiss').innerHTML = icon('x');
  setTheme('light');
  route(true);
})();
