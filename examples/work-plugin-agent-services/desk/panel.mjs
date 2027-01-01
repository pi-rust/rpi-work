window.addEventListener('work-ready', ({detail:client}) => {
  const scope = client.scope();
  const $ = id => document.getElementById(id);
  const {tr} = client.i18n({
    en:{title:'Local text agents', notice:'Discovery wakes two approved plugins for up to {seconds} seconds of review. Only Run sends the text below. Each click runs one step.',
      discover:'Discover', cancel:'Cancel', filter:'Filter by capability or plugin', source:'Sample text',
      explain:'Team plan · Clean spacing, then count whitespace-separated words and Unicode code points in the cleaned text.',
      single:'Run selected', start:'Run team · 1/3', next:'Run {name}',
      'text.clean':'Clean spacing','text.words':'Count words','text.characters':'Count characters',
      idle:'Discover before running.', visible:'Select one capability or run the team.', waiting:'Waiting…',
      blank:'Enter some text.', ready:'Review the result before continuing.', completed:'Completed', cancelled:'Cancelled locally. An active call may finish.',
      failed:'Call failed or binding expired. Check grants and rediscover.', unavailable:'Unavailable or expired. Check both plugins and their grants before rediscovering.',
      unknown:'No confirmed reply. Check the outcome before running again.'},
    'zh-CN':{title:'本机文本 Agent', notice:'发现会唤醒两个已授权插件，目录可用 {seconds} 秒。点击执行才发送下方文本，每次只执行一步。',
      discover:'发现服务',cancel:'取消',filter:'按能力或插件筛选',source:'示例文本',
      explain:'团队方案 · 整理空白，再分别统计整理后的空白分隔词数和 Unicode 码点数。',
      single:'执行所选',start:'执行团队 · 1/3',next:'执行{name}',
      'text.clean':'整理空白','text.words':'统计词数','text.characters':'统计字符数',
      idle:'请先发现服务。',visible:'请选择一个能力或执行团队方案。',waiting:'等待回执…',
      blank:'请输入文本。',ready:'请核对结果后再继续。',completed:'已完成',cancelled:'已在面板取消，正在执行的调用仍可能完成。',
      failed:'调用失败或绑定已失效，请检查授权并重新发现。',unavailable:'服务不可用或已过期，请检查双方插件和授权后重新发现。',
      unknown:'未确认结果，请先核对再决定是否重新执行。'}
  });
  const labels = ['title','notice','discover','cancel','filter','source','explain','single','start'];
  let ticket, timer, busy = false, closed = false, state = 'idle', selected, catalog = [], plan = [], log = [];
  $('text').maxLength = textLimit;
  function render() {
    if (closed) return;
    for (const id of labels) $(id).textContent = tr(id, {seconds:lifetimeMs / 1000});
    const canRun = !busy && catalog.length > 0 && !plan.length;
    const next = plan[log.length];
    $('discover').disabled = !!ticket;
    $('cancel').disabled = !ticket;
    $('text').disabled = busy || !!plan.length;
    $('search').disabled = !canRun;
    $('single').disabled = !canRun || !selected;
    $('start').disabled = !canRun;
    $('next').hidden = !next;
    $('next').disabled = busy || !next;
    $('next').textContent = next ? tr('next', {name:tr(next.name)}) : '';
    $('status').textContent = tr(busy ? 'waiting' : state);
    const filter = $('search').value.trim().toLowerCase();
    $('list').replaceChildren();
    for (const agent of catalog) {
      if (![agent.provider, agent.name, tr(agent.name)].some(s => s.toLowerCase().includes(filter))) continue;
      const button = document.createElement('button');
      button.textContent = tr(agent.name) + ' · ' + agent.name;
      const detail = document.createElement('small');
      detail.textContent = `${agent.provider} · ${agent.version} · ${agent.input} → ${agent.output}`;
      button.append(detail);
      button.disabled = !canRun;
      button.setAttribute('aria-pressed',String(selected === agent.name));
      button.onclick = () => { selected = agent.name; render(); $('single').focus(); };
      $('list').append(button);
    }
    $('receipts').replaceChildren(...log.map(({receipt:r, value}) => {
      const li = document.createElement('li');
      li.textContent = `${tr(r.name)} · ${tr(r.outcome)}\n${r.provider} · ${r.version}`;
      if (value !== undefined) li.textContent += `\n${value}`;
      return li;
    }));
  }
  function reset(outcome) {
    clearTimeout(timer);
    ticket = selected = undefined;
    catalog = []; plan = []; busy = false; state = outcome;
    if (outcome !== 'completed' && outcome !== 'failed') log = [];
  }
  function matches(agent, spec) {
    return agent?.name === spec.name && agent.provider === spec.provider && agent.input === spec.input &&
      agent.output === spec.output && typeof agent.version === 'string' && /^[0-9][0-9a-zA-Z.+-]{0,63}$/.test(agent.version);
  }
  async function request(op, fields = {}) {
    const current = ticket;
    busy = true;
    render();
    try {
      const reply = await scope.call('send', {input:{op, ticket:current, ...fields}});
      if (closed || current !== ticket) return;
      if (reply?.state === 'unavailable') reset('unavailable');
      else if (op === 'discover') {
        if (reply.state !== 'visible' || !Array.isArray(reply.agents) || reply.agents.length !== agents.length ||
          !agents.every((spec, i) => matches(reply.agents[i], spec))) throw new Error();
        catalog = reply.agents;
        state = 'visible';
      } else {
        const {receipt, value} = reply;
        const task = plan[log.length];
        const spec = catalog.find(a => a.name === task.name);
        const done = log.length + 1 === plan.length;
        if (!matches(receipt, spec) || receipt.version !== spec.version || receipt.id !== task.id) throw new Error();
        if (reply.state === 'failed' && receipt.outcome === 'failed' && value === undefined) {
          log.push({receipt}); reset('failed');
        } else {
          if (receipt.outcome !== 'completed' || reply.state !== (done ? 'completed' : 'ready') ||
              (spec.output === 'number' ? !Number.isSafeInteger(value) || value < 0 || value > textLimit :
                typeof value !== 'string' || value.length > textLimit)) throw new Error();
          log.push({receipt, value});
          if (done) reset('completed');
          else state = 'ready';
        }
      }
    } catch {
      if (closed || current !== ticket) return;
      reset('unknown');
    }
    busy = false;
    render();
  }
  $('discover').onclick = () => {
    ticket = newRequestId();
    log = []; $('search').value = '';
    timer = setTimeout(() => { reset(busy ? 'unknown' : 'unavailable'); render(); }, lifetimeMs);
    request('discover');
  };
  $('cancel').onclick = () => {
    const current = ticket;
    reset('cancelled'); render();
    scope.call('send', {input:{op:'cancel',ticket:current}}).catch(() => {});
  };
  $('search').oninput = () => { selected = undefined; render(); };
  function run(choice) {
    const text = $('text').value;
    if (!text.trim()) { state = 'blank'; render(); return; }
    plan = choice === 'team' ? team : team.filter(t => t.name === choice);
    request('run', {choice, text});
  }
  $('single').onclick = () => run(selected);
  $('start').onclick = () => run('team');
  $('next').onclick = () => request('next', {index:log.length});
  client.theme.subscribe(theme => {
    const html = document.documentElement;
    html.lang = theme.locale ?? 'en';
    html.style.colorScheme = theme.mode ?? 'light dark';
    for (const [name, color] of Object.entries(theme.values)) html.style.setProperty(name, color);
    render();
  });
  window.addEventListener('pagehide', () => {
    closed = true; reset('idle');
    for (const id of ['status','list','receipts']) $(id).replaceChildren();
    $('text').value = $('search').value = '';
    for (const item of document.querySelectorAll('button,input,textarea')) item.disabled = true;
  }, {once:true});
}, {once:true});
