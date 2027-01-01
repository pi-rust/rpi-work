// Isolated project panel. The port receives theme changes only.
const $ = id => document.getElementById(id);
const labels = {
  title:['Review Lab','离线评审'],lang:['中文','English'],
  notice:['Local samples only. No GitHub connection. Paste sanitized JSON. Importing replaces the current sample and drafts.','仅在本机处理样本，未连接 GitHub。请粘贴脱敏 JSON。导入会替换现有样本和草稿。'],
  entry:['Sanitized sample (JSON)','脱敏样本（JSON）'],sample:['Fill example','填入示例'],load:['Import','导入'],clear:['Clear all','清空全部'],
  waiting:['Waiting for panel protocol 1','等待面板协议 1'],ready:['Ready for import','等待导入'],loaded:['Imported','已导入'],
  invalid:['Invalid sample. Check paths, text and commit links.','样本无效，请核对路径、文本和提交关系。'],limit:['Sample exceeds size or count limits.','样本超出大小或数量限制。'],
  files:['Files','文件'],batch:['Batch','批量'],graph:['Branches','分支图'],review:['PR review','PR 审核'],
  bytes:['UTF-8 bytes','UTF-8 字节'],lines:['lines','行'],chars:['code points','码点'],empty:['Empty','空文件'],noEnd:['No final newline','末行无换行'],mixed:['Mixed','混合'],
  against:['Compare with','比较基准'],before:['Before this change','本文件变更前'],same:['Identical','内容相同'],
  all:['Select all','全选'],none:['Deselect all','取消全选'],mark:['Mark reviewed','标为已审阅'],undo:['Mark pending','标为待审阅'],
  done:['Reviewed','已审阅'],todo:['Pending','待审阅'],selected:['Selected','已选'],
  merge:['Choose lines to keep','选择要保留的行'],mergeHint:['Checked lines enter a temporary draft. Changing the comparison resets choices.','勾选的行进入临时草稿，切换比较会重置选择。'],
  combine:['Preview merge','预览合并'],links:['Literal path mentions','路径文本关联'],out:['Mentions','提到'],incoming:['Mentioned by','被提到'],
  rename:['Batch rename preview','批量改名预览'],renameHint:['Replace literal text in selected names only. No files change.','只替换所选文件名中的文字，不会改动文件。'],
  find:['Find','查找'],replace:['Replace with','替换为'],plan:['Preview names','预览文件名'],
  conflict:['Invalid or conflicting name. Check the entire sample.','文件名无效或冲突，请检查完整样本。'],unchanged:['No matching names','没有匹配的文件名'],
  edges:['Each line connects a commit to a parent below it. Labels in brackets are refs.','连线从提交指向下方的父提交。方括号内为引用名。'],
  choose:['Choose a line to annotate. − is the old version, + is the new version.','选择行号添加评论。− 表示旧版，+ 表示新版。'],
  save:['Save local note','保存本地评论'],remove:['Remove','移除'],verdict:['Local decision','本地意见'],comment:['Comment','评论'],approve:['Approve','同意'],request:['Request changes','要求修改'],
  draft:['Local draft · never submitted','本地草稿 · 不会提交'],pick:['Select a line','请选择一行'],
};
let zh = navigator.language.startsWith('zh');
const t = key => labels[key][Number(zh)];
const bytes = text => new TextEncoder().encode(text).length;
const lines = text => text.match(/[^\n]*\n|[^\n]+$/g) || [];
// Bound input, quadratic LCS table, graph edges, and in-memory annotations separately.
const MAX = {input:96*1024,files:24,text:24*1024,lines:400,path:180,commits:64,subject:120,refs:4,parents:4,notes:64,note:1000};
$('note').maxLength = MAX.note;
function check(ok,reason='invalid') { if (!ok) throw new Error(reason); }
function record(value,required,optional=[]) {
  check(value && typeof value === 'object' && !Array.isArray(value) && required.every(k => Object.hasOwn(value,k)) &&
    Object.keys(value).every(k => required.includes(k) || optional.includes(k)));
}
function list(value,max) {
  check(Array.isArray(value));
  check(value.length <= max,'limit');
  return value;
}
function string(value,max,block=false) {
  check(typeof value === 'string' && !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/u.test(value));
  check(bytes(value) <= max,'limit');
  if (block) check(!/\r(?!\n)/.test(value));
  else check(value && value.trim() === value && !/[\r\n\t\u2028\u2029]/.test(value));
}
function uniquePath(path,seen) {
  string(path,MAX.path);
  check(!seen.has(path) && !/^[~]|[:\\]/.test(path) && path.split('/').every(p => p && p !== '.' && p !== '..'));
  seen.add(path);
}
function parse(input) {
  check(bytes(input) <= MAX.input,'limit');
  const data = JSON.parse(input);
  record(data,['files'],['commits','pr']);
  const paths = new Set(), ids = new Set(), refs = new Set();
  check(list(data.files,MAX.files).length);
  for (const file of data.files) {
    record(file,['path','before','after']);
    uniquePath(file.path,paths);
    for (const text of [file.before,file.after]) {
      string(text,MAX.text,true);
      check(lines(text).length <= MAX.lines,'limit');
    }
  }
  if (!Object.hasOwn(data,'commits')) data.commits = [];
  // Requiring children before parents excludes cycles and dangling links.
  for (const commit of list(data.commits,MAX.commits).slice().reverse()) {
    record(commit,['id','parents','refs','subject']);
    string(commit.subject,MAX.subject);
    check(typeof commit.id === 'string' && /^[a-f0-9]{7,64}$/.test(commit.id) && !ids.has(commit.id));
    const parents = list(commit.parents,MAX.parents);
    check(new Set(parents).size === parents.length && parents.every(id => ids.has(id)));
    ids.add(commit.id);
    for (const ref of list(commit.refs,MAX.refs)) uniquePath(ref,refs);
  }
  if (Object.hasOwn(data,'pr')) {
    record(data.pr,['title','base','head']);
    string(data.pr.title,MAX.subject);
    check(ids.has(data.pr.base) && ids.has(data.pr.head) && data.pr.base !== data.pr.head);
  }
  return data;
}

// Exact lines include their terminators, so a changed final newline is visible.
function diff(before,after) {
  const a = lines(before), b = lines(after);
  const match = Array.from({length:a.length+1},() => new Uint16Array(b.length+1));
  for (let i=a.length-1;i>=0;i--) for (let j=b.length-1;j>=0;j--) {
    match[i][j] = a[i] === b[j] ? match[i+1][j+1]+1 : Math.max(match[i+1][j],match[i][j+1]);
  }
  const rows = [];
  let i=0,j=0;
  while (i<a.length || j<b.length) {
    if (a[i] === b[j]) {
      i++;
      rows.push({key:`L${j+1}`,text:b[j++]});
    } else if (j === b.length || (i<a.length && match[i+1][j] >= match[i][j+1])) {
      rows.push({key:`−${i+1}`,text:a[i++],kind:'del'});
    } else rows.push({key:`+${j+1}`,text:b[j++],kind:'add'});
  }
  return rows;
}
function element(tag,text) {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}
function button(text,run,active) {
  const el = element('button',text);
  if (active !== undefined) el.setAttribute('aria-pressed',active);
  el.onclick = run;
  return el;
}
function options(id,items,current) {
  $(id).replaceChildren(...items.map(([value,label]) => new Option(label,value)));
  $(id).value = current;
}
let host, data, status='waiting', mode, file, base, chosen, reviewed, notes, decision, anchor;
function clearAnchor() {
  anchor = '';
  $('note').value = '';
}
function reset(next) {
  data = null;
  status = next;
  mode = 'files'; file = 0; base = -1;
  chosen = new Set(); reviewed = new Set(); notes = new Map(); decision = 'comment';
  clearAnchor();
  $('combine').onclick=null; $('merged').hidden=true;
  $('find').value=$('replace').value='';
  for (const id of ['links','merged','renames','modes','tabs','path','props','preview','against','comparison','list','totals','tree','pr','changed','patch','anchor','notes','report']) $(id).replaceChildren();
  $('entry').open = true;
  render();
}
function renderDiff(id,left,right,annotate=false) {
  const dest = $(id);
  dest.replaceChildren();
  const keep=[];
  if (!annotate) {
    $('merged').hidden=true;$('merged').textContent='';
    $('combine').disabled=left===right;
    $('combine').onclick=()=>{
      $('merged').textContent=keep.filter(r=>!r.box||r.box.checked).map(r=>r.text).join('')||t('empty');
      $('merged').hidden=false;
    };
  }
  if (left === right) { dest.textContent = t('same'); return; }
  for (const {key,text,kind} of diff(left,right)) {
    const row = element('div','');
    row.className = `diff ${kind || ''}`;
    const line = annotate ? button(key,() => {
      anchor = key;
      $('note').value = notes.get(noteKey()) || '';
      renderReview();
      $('note').focus();
    },anchor === key) : element('span',key);
    if (!annotate) {
      const box=kind?document.createElement('input'):null;
      if(box){
        box.type='checkbox';box.checked=kind==='add';box.setAttribute('aria-label',key);
        box.onchange=()=>{$('merged').hidden=true;$('merged').textContent='';};line.prepend(box);
      }
      keep.push({text,box});
    }
    const end = text.endsWith('\r\n') ? ' ␍␊' : text.endsWith('\n') ? ' ␊' : ` [${t('noEnd')}]`;
    row.append(line,element('code',text.replace(/\r?\n$/,'')+end));
    dest.append(row);
  }
}
function fileTabs(id) {
  $(id).replaceChildren(...data.files.map(({path},i) => button(path,() => {
    if (i === file) return;
    file = i; base = -1; clearAnchor(); render();
  },file === i)));
}
function renderFiles() {
  fileTabs('tabs');
  const {path,before,after} = data.files[file];
  const rows = lines(after);
  const endings = new Set(rows.filter(s => s.endsWith('\n')).map(s => s.endsWith('\r\n') ? 'CRLF' : 'LF'));
  $('path').textContent = path;
  $('props').textContent = [`${bytes(after)} ${t('bytes')}`,`${rows.length} ${t('lines')}`,`${[...after].length} ${t('chars')}`,
    endings.size > 1 ? t('mixed') : [...endings][0],after && !after.endsWith('\n') ? t('noEnd') : ''].filter(Boolean).join(' · ');
  $('preview').textContent = after || t('empty');
  const others=data.files.filter(f=>f.path!==path);
  const related=rows=>rows.map(f=>f.path).join(', ')||'—';
  $('links').textContent=`${t('out')} · ${related(others.filter(f=>after.includes(f.path)))}\n${t('incoming')} · ${related(others.filter(f=>f.after.includes(path)))}`;
  options('against',[[-1,t('before')],...data.files.flatMap((f,i) => i === file ? [] : [[i,f.path]])],base);
  renderDiff('comparison',base < 0 ? before : data.files[base].after,after);
}
function renderBatch() {
  $('list').replaceChildren(...data.files.map(({path},i) => {
    const row = element('label',''), box = element('input','');
    box.type = 'checkbox'; box.checked = chosen.has(i);
    box.onchange = () => { if (box.checked) chosen.add(i); else chosen.delete(i); totals(); };
    row.append(box,element('span',`${path} · ${t(reviewed.has(i)?'done':'todo')}`));
    return row;
  }));
  totals();
}
function totals() {
  const selected = data.files.filter((_,i) => chosen.has(i));
  const size = selected.reduce((n,f) => n+bytes(f.after),0);
  $('totals').textContent = `${t('selected')} ${selected.length} · ${size} ${t('bytes')} · ${t('done')} ${reviewed.size}/${data.files.length}\n${selected.map(f => f.path).join('\n')}`;
  $('renames').textContent='';
  $('mark').disabled = $('undo').disabled = $('plan').disabled = !chosen.size;
}

// A local preview only. Reject ambiguous paths in the entire sample, including unselected files.
for (const id of ['find','replace']) {
  $(id).maxLength=MAX.path;
  $(id).oninput=()=>{$('renames').textContent='';};
}
$('plan').onclick=()=>{
  const from=$('find').value,to=$('replace').value;
  try {
    string(from,MAX.path);
    if(to)string(to,MAX.path);
    check(!/[\\/:]/.test(from+to));
    const seen=new Set(),plan=[];
    for(const [i,{path}] of data.files.entries()){
      const at=path.lastIndexOf('/')+1, old=path.slice(at);
      const name=chosen.has(i)?old.split(from).join(to):old;
      const next=path.slice(0,at)+name;
      check(!/[. ]$/.test(name));
      uniquePath(next.normalize('NFC').toLowerCase(),seen);
      string(next,MAX.path);
      if(next!==path)plan.push(`${path} → ${next}`);
    }
    for(const path of seen){
      const parts=path.split('/');
      while(parts.length>1){parts.pop();check(!seen.has(parts.join('/')));}
    }
    $('renames').textContent=plan.join('\n')||t('unchanged');
  } catch { $('renames').textContent=t('conflict'); }
};

function renderGraph() {
  const svg = (tag,attrs) => {
    const el = document.createElementNS('http://www.w3.org/2000/svg',tag);
    for (const [name,value] of Object.entries(attrs)) el.setAttribute(name,value);
    return el;
  };
  const {commits} = data;
  const positions = new Map(commits.map((commit,i) => [commit.id,i]));
  const row = 34, gap = 16, x = lane => gap*(lane+1), y = i => row*(i+0.5);
  const graph = svg('svg',{height:row*commits.length,role:'img','aria-label':t('graph')});
  $('tree').replaceChildren(graph);
  // Reuse a lane only after the preceding edge has reached its parent.
  // Keep the node column clear when a parent skips intervening commits.
  const ends = [Infinity];
  commits.forEach((commit,i) => {
    for (const id of commit.parents) {
      const parent = positions.get(id);
      let lane = parent === i+1 ? 0 : ends.findIndex(end => end <= i);
      if (lane < 0) lane = ends.length;
      if (lane) ends[lane] = parent;
      const d = `M${x(0)} ${y(i)} L${x(lane)} ${y(i)+gap} V${y(parent)-gap} L${x(0)} ${y(parent)}`;
      const edge = svg('path',{d,fill:'none',stroke:`hsl(${lane*137+203} 65% 52%)`,'stroke-width':2});
      const title = svg('title',{});
      title.textContent = `${commit.id} → ${id}`;
      edge.append(title);
      graph.append(edge);
    }
  });
  const labelX = x(ends.length);
  let width = labelX;
  commits.forEach(({id,subject,refs},i) => {
    graph.append(svg('circle',{cx:x(0),cy:y(i),r:5,fill:'var(--accent)'}));
    const label = svg('text',{x:labelX,y:y(i)+4});
    label.textContent = [id,...refs.map(ref => `[${ref}]`),subject].join(' ');
    graph.append(label);
    width = Math.max(width,labelX+label.getComputedTextLength()+gap);
  });
  graph.setAttribute('width',Math.ceil(width));
}
function noteKey() { return `${file}:${anchor}`; }
function renderReview() {
  const {pr,files} = data;
  $('pr').textContent = `${pr.title} · ${pr.base} → ${pr.head}`;
  fileTabs('changed');
  const {path,before,after} = files[file];
  renderDiff('patch',before,after,true);
  $('anchor').textContent = anchor ? `${path} ${anchor}` : t('pick');
  $('note').disabled = !anchor;
  updateSave();
  const verdicts = ['comment','approve','request'];
  options('decision',verdicts.map(v => [v,t(v)]),decision);
  const report = [t('draft'),$('pr').textContent,t(decision),...files.map((f,i) => `${t(reviewed.has(i)?'done':'todo')} · ${f.path}`)];
  $('notes').replaceChildren();
  for (const [key,text] of notes) {
    const [index,line] = key.split(':');
    const content = `${files[index].path} ${line}\n${text}`;
    report.push(content);
    const row = element('pre',content+'\n');
    row.append(button(t('remove'),() => {
      notes.delete(key);
      if (noteKey() === key) clearAnchor();
      renderReview();
    }));
    $('notes').append(row);
  }
  $('report').textContent = report.join('\n');
}
function updateSave() {
  $('add').disabled = !anchor || !$('note').value.trim() || (notes.size >= MAX.notes && !notes.has(noteKey()));
}
function render() {
  document.documentElement.lang = zh ? 'zh-CN' : 'en';
  for (const el of document.querySelectorAll('[data-t]')) el.textContent = t(el.dataset.t);
  $('controls').disabled = !host;
  $('status').setAttribute('role',['invalid','limit'].includes(status) ? 'alert' : 'status');
  $('status').textContent = t(status);
  $('work').hidden = !data;
  if (!data) return;
  const views = {files:renderFiles,batch:renderBatch,graph:renderGraph,review:renderReview};
  const modes = Object.keys(views).filter(id => (id !== 'graph' || data.commits.length) && (id !== 'review' || data.pr));
  $('modes').replaceChildren(...modes.map(id => button(t(id),() => { mode = id; render(); },mode === id)));
  for (const id of Object.keys(views)) $(id).hidden = id !== mode;
  views[mode]();
}
$('lang').onclick = () => { zh = !zh; render(); };
$('sample').onclick = () => { $('input').value = workPluginAssets.sample; };
$('load').onclick = event => {
  if (!event.isTrusted || !host) return;
  let sample;
  try { sample = parse($('input').value); }
  catch (error) { reset(error.message === 'limit' ? 'limit' : 'invalid'); return; }
  reset('loaded');
  data = sample;
  $('entry').open = false;
  $('input').value = '';
  render();
};
$('clear').onclick = () => { $('input').value = ''; reset('ready'); };
$('against').onchange = () => { base = Number($('against').value); renderFiles(); };
$('all').onclick = () => { chosen = new Set(data.files.keys()); renderBatch(); };
$('none').onclick = () => { chosen.clear(); renderBatch(); };
$('mark').onclick = () => { for (const i of chosen) reviewed.add(i); renderBatch(); };
$('undo').onclick = () => { for (const i of chosen) reviewed.delete(i); renderBatch(); };
$('decision').onchange = () => { decision = $('decision').value; renderReview(); };
$('note').oninput = updateSave;
$('add').onclick = () => {
  const text = $('note').value.trim();
  if (!text || !anchor || text.length > MAX.note || (notes.size >= MAX.notes && !notes.has(noteKey()))) return;
  notes.set(noteKey(),text);
  clearAnchor(); renderReview();
};
function leave() {
  window.removeEventListener('message',connect);
  host?.close(); host = null;
  $('input').value = '';
  reset('waiting');
}
function connect(event) {
  if (parent === window || event.source !== parent || event.data?.type !== 'rpi-component-init' ||
      event.data.protocol !== 1 || event.ports.length !== 1) return;
  window.removeEventListener('message',connect);
  const port = host = event.ports[0];
  port.onmessage = ({data:theme}) => {
    if (host !== port || theme?.type !== 'theme') return;
    if (['dark','light'].includes(theme.mode)) document.documentElement.style.colorScheme = theme.mode;
    if (['zh-CN','en'].includes(theme.locale)) zh = theme.locale === 'zh-CN';
    render();
  };
  port.onmessageerror = leave;
  port.addEventListener('close',leave);
  reset('ready');
}
reset('waiting');
window.addEventListener('message',connect);
window.addEventListener('pagehide',leave);
parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
