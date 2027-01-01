// Pure, bounded parsers and reports for the ten local queue executors.
// Keep even a full outline and the test → statistics handoff below SDK field limits.
const bounds = Object.freeze({size:1600, rows:30, width:180, codeWidth:80, samples:100,
  magnitude:1_000_000, days:365, hits:5, terms:5, aa:4.5, largeAA:3});
function requireSample(ok, code = 'format') {
  if (!ok) throw Error(code);
}
function sampleLines(raw) {
  requireSample(raw.trim() && raw.length <= bounds.size, 'size');
  // A coarse rejection filter only. The operator must verify redaction separately.
  requireSample(!/[\p{Cf}\p{Zl}\p{Zp}\x00-\x08\x0b-\x1f\x7f-\x9f]|@|:\/\/|www\.|\d{8}|\b(?:\d{1,3}\.){3}\d{1,3}\b/iu.test(raw) &&
    !/(?:bearer\s|authorization|cookie|password|secret|api[_ -]?key|token|private key|密码|密钥|令牌|凭据)/iu.test(raw), 'sensitive');
  const rows = raw.replace(/\n$/, '').split('\n');
  requireSample(rows.length <= bounds.rows && rows.every(s => s.length <= bounds.width), 'size');
  return rows;
}
function report(pairs) {
  const join = index => pairs.map(row => row[index]).join('\n');
  return {en:join(0), cn:join(1)};
}
function recordRows(rows, pattern) {
  return rows.map((line, i) => {
    const match = line.trim().match(pattern);
    requireSample(match, 'line');
    return {line:`L${i+1}`, fields:match.slice(1)};
  });
}
function uniqueNames(records) {
  requireSample(new Set(records.map(r => r.fields[0])).size === records.length, 'duplicate');
  return records;
}
function reviewCode(rows) {
  const findings = [];
  rows.forEach((line, i) => {
    const en = [], cn = [];
    if (/\b(TODO|FIXME)\b/i.test(line)) { en.push('resolve work marker'); cn.push('处理待办标记'); }
    if (/[ \t]$/.test(line)) { en.push('trim end'); cn.push('清理行尾空白'); }
    if (line.length > bounds.codeWidth) { en.push(`wrap (${line.length})`); cn.push(`折行 (${line.length})`); }
    if (en.length) findings.push([`L${i+1} · ${en.join(', ')}`,`L${i+1} · ${cn.join('，')}`]);
  });
  return report([[`${findings.length}/${rows.length} lines flagged`,`${rows.length} 行中 ${findings.length} 行需复核`],...findings]);
}

// One complete teaching grammar. No comments, expressions, functions, strings or separators.
function parseSelect(rows) {
  const sql = rows.join(' ').trim();
  const parts = sql.match(/^select\s+(\*|[a-z]\w*(?:\s*,\s*[a-z]\w*)*)\s+from\s+([a-z]\w*)(?:\s+where\s+([a-z]\w*)\s*(<=|>=|=|<|>)\s*(\d{1,6}))?(?:\s+order\s+by\s+([a-z]\w*)(?:\s+(asc|desc))?)?(?:\s+limit\s+([1-9]\d{0,5}))?$/i);
  requireSample(parts);
  const [,columns,table,field,op,value,order,direction,limit] = parts;
  const names = columns.split(/\s*,\s*/);
  const reserved = /^(select|from|where|order|by|limit|asc|desc|insert|delete|update|into|drop|create|alter|join|union|exec|call|with|set|grant|truncate)$/i;
  requireSample([...names,table,field,order].every(n => !n || !reserved.test(n)));
  return {names,table,field,op,value,order,direction,limit};
}
function explain({names,table,field,op,value,order,direction,limit}) {
  const cols = names.join(', ');
  const lines = [[`Source · ${table}`,`来源表 · ${table}`],
    cols === '*' ? ['All columns','全部列'] : [`${names.length} columns · ${cols}`,`${names.length} 列 · ${cols}`]];
  if (field) lines.push([`Keep rows where ${field} ${op} ${value}`,`保留满足 ${field} ${op} ${value} 的行`]);
  const sort = `${order} ${(direction || 'ASC').toUpperCase()}`;
  lines.push(order ? [`Sort · ${sort}`,`排序 · ${sort}`] : ['Order unspecified','未指定顺序'],
    limit ? [`At most ${limit} rows`,`至多 ${limit} 行`] : ['No row limit','未限制行数']);
  return report(lines);
}
function headings(rows) {
  const outline = [];
  rows.forEach((s, i) => {
    requireSample(!/^\s*(?:```|~~~)/.test(s));
    if (!s.startsWith('#')) return;
    const match = s.match(/^(#{1,6})\s+(.+)$/);
    requireSample(match && match[2].trim());
    outline.push({line:`L${i+1}`,level:match[1].length,title:match[2].trim()});
  });
  requireSample(outline.length);
  return outline;
}
function outlineReport(items) {
  let previous = 0;
  const seen = new Set();
  const lines = items.map(({line,level,title}) => {
    const jump = level > previous+1, duplicate = seen.has(title);
    previous = level;
    seen.add(title);
    const heading = `${'  '.repeat(level-1)}${line} H${level} ${title}`;
    return [heading+(jump?' · skipped level':'')+(duplicate?' · duplicate':''),
      heading+(jump?' · 标题跳级':'')+(duplicate?' · 重复':'')];
  });
  return report([[`${items.length} headings`,`${items.length} 个标题`],...lines]);
}
function testSummary(records) {
  const failed = records.filter(r => r.fields[1] === 'FAIL');
  const skipped = records.filter(r => r.fields[1] === 'SKIP').length;
  const ran = records.filter(r => r.fields[1] !== 'SKIP');
  const times = ran.map(r => Number(r.fields[2]));
  const passed = ran.length - failed.length;
  const rate = `${passed}/${ran.length} (${(100*passed/ran.length).toFixed(1)}%)`;
  const total = times.reduce((a,b) => a+b,0);
  const refs = failed.map(r => `${r.line} ${r.fields[0]}`).join(', ');
  return {text:times.join(',\n'), ...report([
    [`Pass rate · ${rate}`,`通过率 · ${rate}`],
    [`Skipped ${skipped} · Sum ${total} ms`,`跳过 ${skipped} · 累计 ${total} ms`],
    [`Failed ${failed.length} · ${refs || '—'}`,`失败 ${failed.length} · ${refs || '—'}`]
  ])};
}
function diagnose(records) {
  const groups = new Map();
  const hints = {TIMEOUT:['Review latency','复核延迟'],BUSY:['Review capacity','复核容量'],
    RETRY:['Review retry counts','复核重试次数'],OK:['No warning','无告警']};
  for (const {line, fields:[level,service,signal]} of records) {
    const key = `${service} / ${signal}`;
    if (!groups.has(key)) groups.set(key,{signal,errors:0,refs:[]});
    const group = groups.get(key);
    if (level === 'ERROR') group.errors++;
    group.refs.push(line);
  }
  return report([...groups].sort((a,b) => b[1].errors-a[1].errors).map(([key,g]) => {
    const ref = `${key} ×${g.refs.length} (${g.refs.join(', ')})`;
    return [`${ref} · Errors ${g.errors} · ${hints[g.signal][0]}`,`${ref} · ${g.errors} 次错误 · ${hints[g.signal][1]}`];
  }));
}
function evidence([query,...rows]) {
  const terms = [...new Set(query.trim().toLowerCase().split(/\s+/))];
  requireSample(query.trim() && terms.length <= bounds.terms && rows.length &&
    terms.every(s => /^[\p{L}\p{N}_-]+$/u.test(s)));
  const entries = recordRows(rows,/^([a-z][\w-]{0,15})\s*\|\s*([^|]+)$/i);
  return {terms, entries:entries.map(({fields:[source,quote]},i) => ({source,quote,line:`L${i+2}`,
    matches:terms.filter(t => quote.toLowerCase().includes(t)).length}))};
}
function citations({terms,entries}, web) {
  const hits = entries.filter(e => e.matches && (!web || e.matches === terms.length));
  if (!hits.length) return report([['No matching evidence.','没有匹配证据。']]);
  if (!web) hits.sort((a,b) => b.matches-a.matches);
  const count = new Set(hits.map(e => e.source)).size;
  const lines = [web ? [`All terms · ${count} source labels`,`全部词命中 · ${count} 个来源标签`] :
    [`Ranked by distinct terms · ${hits.length} hits`,`按不同命中词数排序 · ${hits.length} 条匹配`]];
  for (const {line,source,quote,matches} of hits.slice(0,bounds.hits)) {
    const ref = `[${source} ${line}] ${matches}/${terms.length} · ${quote}`;
    lines.push([ref,ref]);
  }
  return report(lines);
}
function parseTasks(rows) {
  const tasks = uniqueNames(recordRows(rows,/^([a-z][\w-]{0,15})\s+([1-9]\d{0,2})\s+(-|[a-z][\w-]{0,15})$/i));
  const seen = new Set();
  for (const {fields:[name,days,dep]} of tasks) {
    requireSample(Number(days) <= bounds.days && (dep === '-' || seen.has(dep)), 'dependency');
    seen.add(name);
  }
  return tasks;
}
function scheduleTasks(tasks) {
  const finish = new Map();
  let longest = 0, path = [], effort = 0;
  const rows = [];
  for (const {fields:[name,duration,dep]} of tasks) {
    const prior = finish.get(dep) ?? {end:0,path:[]};
    const end = prior.end + Number(duration);
    const chain = [...prior.path,name];
    finish.set(name,{end,path:chain});
    effort += Number(duration);
    if (end > longest) { longest = end; path = chain; }
    rows.push([`${name} · days ${prior.end+1}–${end}`,`${name} · 第 ${prior.end+1}–${end} 天`]);
  }
  const critical = path.join(' → ');
  return report([[`Span ${longest} days · Work ${effort} task-days`,`工期 ${longest} 天 · 工作量 ${effort} 任务天`],
    [`Critical path · ${critical}`,`关键路径 · ${critical}`],...rows]);
}
function numbers(rows) {
  const tokens = rows.join(' ').trim().split(/\s*,\s*/);
  requireSample(tokens.length <= bounds.samples && tokens.every(s => /^-?\d+(?:\.\d{1,3})?$/.test(s) &&
    Math.abs(Number(s)) <= bounds.magnitude));
  return tokens.map(Number);
}
function statistics(values) {
  const sorted = [...values].sort((a,b) => a-b);
  const n = sorted.length, mid = Math.floor(n/2);
  const median = n%2 ? sorted[mid] : (sorted[mid-1]+sorted[mid])/2;
  // Inputs have at most three decimals. Accumulate exact thousandths and round ties away from zero.
  const scale = 1000;
  const units = sorted.reduce((a,b) => a+Math.round(b*scale),0);
  const sum = (units/scale).toFixed(3);
  const mean = (Math.sign(units)*Math.round(Math.abs(units)/n)/scale).toFixed(3);
  const range = `${sorted[0]} … ${sorted.at(-1)}`;
  return report([[`Count ${n} · Range ${range}`,`数量 ${n} · 范围 ${range}`],
    [`Sum ${sum} · Mean ${mean}`,`合计 ${sum} · 均值 ${mean}`],
    [`Median ${median.toFixed(4)}`,`中位数 ${median.toFixed(4)}`]]);
}
// WCAG 2.x sRGB relative luminance. Compare before rounding for display.
function contrast(colors) {
  const lum = colors.map(hex => {
    const [r,g,b] = hex.slice(1).match(/../g).map(pair => {
      const c = parseInt(pair,16)/255;
      return c <= 0.04045 ? c/12.92 : ((c+0.055)/1.055)**2.4;
    });
    return 0.2126*r + 0.7152*g + 0.0722*b;
  });
  const ratio = (Math.max(...lum)+0.05)/(Math.min(...lum)+0.05);
  const verdict = limit => ratio >= limit ? ['pass','通过'] : ['fail','未通过'];
  const normal = verdict(bounds.aa), large = verdict(bounds.largeAA);
  const score = ratio.toFixed(3)+':1';
  return report([[`Contrast ${score}`,`对比度 ${score}`],
    [`AA normal (≥${bounds.aa}) · ${normal[0]}`,`AA 正文 (≥${bounds.aa}) · ${normal[1]}`],
    [`AA large (≥${bounds.largeAA}) · ${large[0]}`,`AA 大字 (≥${bounds.largeAA}) · ${large[1]}`]]);
}

const citationHint = [`First line has 1–${bounds.terms} words. Then one label | excerpt per line. Show up to ${bounds.hits} quotes.`,
  `首行填 1–${bounds.terms} 个空格分隔的词。之后每行填 标签 | 摘录。最多展示 ${bounds.hits} 条引文。`];
const reviewers = [
  {id:'code', title:['Code review','代码审查'],
    hint:[`Paste a snippet. Flags TODO/FIXME, trailing spaces and lines over ${bounds.codeWidth} characters.`,
      `粘贴代码片段。标注 TODO/FIXME、行尾空白和超过 ${bounds.codeWidth} 字符的行。`],
    example:'const size = 2\n// TODO rename size\nreturn size', parse:rows => rows, analyze:reviewCode},
  {id:'sql', title:['SQL structure','SQL 结构分析'],
    hint:['Single SELECT only. Optional integer filter, sort and positive LIMIT. No semicolon. Never executed.',
      '仅限单表 SELECT，可加整数条件、排序及正数 LIMIT。省略分号。不会执行。'],
    example:'SELECT item, qty FROM stock WHERE qty > 2 ORDER BY qty DESC LIMIT 5',parse:parseSelect,analyze:explain},
  {id:'docs', title:['Document outline','技术文档大纲'],
    hint:['Markdown headings (# to ######) at line start. No fenced blocks. Flags gaps and repeats.',
      '使用行首 Markdown 标题（# 到 ######），不含围栏代码块。检查跳级与重复。'],
    example:'# Setup\nOverview\n### Build\n## Build',parse:headings,analyze:outlineReport},
  {id:'tests',title:['Test summary → Statistics','测试汇总 → 数据分析'],
    hint:['One unique case per line, PASS/FAIL/SKIP and integer ms (0–999999). SKIP requires 0. Sends non-skipped times to Y08 after approval. No tests run.',
      '每行填唯一用例名、PASS/FAIL/SKIP 和整数毫秒（0–999999）。SKIP 填 0。审批后由 Y08 分析未跳过用例的耗时。不会运行测试。'],
    example:'sort PASS 10\nmerge FAIL 40\ncopy SKIP 0\ntrim PASS 10',
    parse(rows) {
      const records = uniqueNames(recordRows(rows,/^([A-Za-z][\w-]{0,23})\s+(PASS|FAIL|SKIP)\s+(\d{1,6})$/));
      requireSample(records.some(r => r.fields[1] !== 'SKIP') &&
        records.every(r => r.fields[1] !== 'SKIP' || Number(r.fields[2]) === 0), 'skipped');
      return records;
    },analyze:testSummary},
  {id:'logs',title:['Service signals','服务诊断'],
    hint:['One event per line. INFO alias OK or WARN/ERROR alias TIMEOUT/BUSY/RETRY. Hints only.',
      '每行一条事件。INFO 别名 OK 或 WARN/ERROR 别名 TIMEOUT/BUSY/RETRY。仅给出复核线索。'],
    example:'INFO app OK\nERROR store TIMEOUT\nWARN store TIMEOUT',
    parse(rows) {
      const events = recordRows(rows,/^(INFO|WARN|ERROR)\s+([A-Za-z][\w-]{0,15})\s+(OK|TIMEOUT|BUSY|RETRY)$/);
      requireSample(events.every(({fields:[level,,signal]}) => (level === 'INFO') === (signal === 'OK')));
      return events;
    },analyze:diagnose},
  {id:'notes',title:['Knowledge lookup','知识引用检索'],
    hint:[`${citationHint[0]} Rank by matching substrings.`,`${citationHint[1]} 按子串命中词数排序。`],
    example:'build cache\nDocA | Build steps\nDocB | Clear build cache',parse:evidence,analyze:data => citations(data,false)},
  {id:'plan',title:['Project planning','项目规划'],
    hint:[`Task, days (1–${bounds.days}), earlier task or - per line. Independent tasks run in parallel.`,
      `每行填任务名、天数（1–${bounds.days}）、前序任务名或 -。独立任务并行。`],
    example:'design 2 -\nwrite 3 design\ncheck 1 design',parse:parseTasks,analyze:scheduleTasks},
  {id:'stats',title:['Statistics','数据分析'],
    hint:[`Up to ${bounds.samples} comma-separated numbers, absolute value ≤ ${bounds.magnitude}, at most 3 decimal places.`,
      `逗号分隔，最多 ${bounds.samples} 个数字，绝对值 ≤ ${bounds.magnitude}，最多三位小数。`],
    example:'8, -2, 4, 2',parse:numbers,analyze:statistics},
  {id:'web',title:['Pasted web evidence','手贴网页证据'],
    hint:[`Plain text only, no URLs. ${citationHint[0]} Requires all terms.`,
      `只贴纯文本，不填网址。${citationHint[1]} 仅选命中全部词的摘录。`],
    example:'green tile\nPageA | One green tile\nPageB | Blue tile\nPageC | Tile in green',parse:evidence,analyze:data => citations(data,true)},
  {id:'ui',title:['UI contrast','UI 对比度'],
    hint:['Two opaque #RRGGBB colors separated by a space. WCAG AA text thresholds.',
      '两个不透明 #RRGGBB 色值，用空格分隔。按 WCAG AA 文字阈值判断。'],
    example:'#777777 #FFFFFF',parse(rows) {
      const colors = rows.join(' ').trim().split(/\s+/);
      requireSample(colors.length === 2 && colors.every(c => /^#[a-f0-9]{6}$/i.test(c)));
      return colors;
    },analyze:contrast}
];
