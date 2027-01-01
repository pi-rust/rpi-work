// Pure local fixtures. Each adapter declares the population and one subset.
// Only these two counters can reach a receipt. There is no transport callback.
const frozen = Object.freeze;
const labels = (en, zh) => frozen({en, 'zh-CN': zh});
const samples = new Map();
function adapter(category, id, name, cn, total, totalCn, subset, subsetCn, count, flagged) {
  samples.set(id, frozen({count, flagged}));
  return frozen({category, id, name:labels(name, cn), total:labels(total, totalCn), subset:labels(subset, subsetCn)});
}

/** Version 1 closed catalog. Localized fields describe synthetic counts only. */
export const connectorCatalog = frozen([
  adapter('development','github','GitHub','GitHub','Pull requests','拉取请求','Awaiting review','待评审',12,3),
  adapter('development','gitlab','GitLab','GitLab','Merge requests','合并请求','With conflicts','有冲突',9,2),
  adapter('development','gitea','Gitea','Gitea','Issues','工单','Unassigned','未指派',16,5),
  adapter('development','jenkins','Jenkins','Jenkins','Builds','构建','Unstable','不稳定',25,4),
  adapter('development','github-actions','GitHub Actions','GitHub Actions','Workflow runs','工作流运行','Queued','排队中',18,2),
  adapter('development','docker','Docker','Docker','Images','镜像','Untagged','无标签',14,3),
  adapter('development','kubernetes','Kubernetes','Kubernetes','Pods','Pod','Pending','等待中',32,6),
  adapter('development','database','Database','数据库','Tables','表','Missing descriptions','缺少说明',27,9),
  adapter('development','api-debug','API debugging','API 调试','Test cases','测试用例','Schema mismatches','结构不匹配',15,2),
  adapter('development','logs','Log analysis','日志分析','Events','事件','Warnings','警告',64,7),
  adapter('development','remote-dev','Remote development','远程开发环境','Workspaces','工作区','Idle','空闲',8,3),
  adapter('office','feishu','Feishu','飞书','Approvals','审批单','Pending','待审批',19,6),
  adapter('office','wecom','WeCom','企业微信','Notices','通知','Unread','未读',24,7),
  adapter('office','dingtalk','DingTalk','钉钉','Tasks','任务','Overdue','逾期',11,1),
  adapter('office','slack','Slack','Slack','Threads','讨论串','Without replies','未回复',20,4),
  adapter('office','notion','Notion','Notion','Pages','页面','Drafts','草稿',17,5),
  adapter('office','jira','Jira','Jira','Tickets','工单','Blocked','受阻',23,4),
  adapter('office','linear','Linear','Linear','Issues','事项','In progress','进行中',18,8),
  adapter('office','trello','Trello','Trello','Cards','卡片','Due soon','即将到期',22,5),
  adapter('office','email','Email','邮件','Messages','邮件','Unread','未读',40,11),
  adapter('office','calendar','Calendar','日历','Meetings','会议','Overlapping','时间冲突',10,2),
  adapter('office','knowledge','Enterprise knowledge base','企业知识库','Articles','文章','Due for review','待复核',36,7),
  adapter('ai','local-model','Local models','本地模型','Model profiles','模型配置','Disabled','已禁用',6,2),
  adapter('ai','model-gateway','Model gateway','模型网关','Requests','请求','Throttled','受限流',48,5),
  adapter('ai','langfuse','Langfuse','Langfuse','Traces','追踪记录','Unscored','未评分',21,4),
  adapter('ai','vector-db','Vector database','向量数据库','Collections','集合','Unindexed','未建索引',13,2),
  adapter('ai','rag','RAG','RAG','Answers','回答','Missing citations','缺少引用',30,3),
  adapter('ai','ocr','OCR','OCR','Pages','页面','Low confidence','置信度低',28,4),
  adapter('ai','speech','Speech recognition','语音识别','Segments','片段','Unaligned','未对齐',50,8),
  adapter('ai','image','Image generation','图片生成','Jobs','任务','Awaiting review','待审核',16,3),
  adapter('ai','multimodal','Multimodal analysis','多模态分析','Items','样本','Missing labels','缺少标注',35,6),
]);

/** Demo policy, per panel instance and service/account pair. No host grants. */
export const connectorPolicy = frozen({
  accounts:frozen(['A','B']), scopes:frozen(['summary','breakdown']),
  lifetimesMs:frozen([30_000, 300_000]), windowMs:60_000, limit:3, history:8,
});
const policy = connectorPolicy;
function reject(code) { throw new Error(code); }

/** Create one synchronous offline registry per panel. Dispose it on unmount. */
export function createOfflineConnectors(version) {
  if (version !== 1) reject('unsupportedVersion');
  const pairs = new Map();
  let closed = false, last = 0;
  function close() {
    closed = true;
    for (const pair of pairs.values()) pair.clear();
    pairs.clear();
  }
  function clock() {
    if (closed) reject('closed');
    const now = Date.now();
    if (!Number.isSafeInteger(now) || now < last || !Number.isSafeInteger(now + policy.windowMs + policy.lifetimesMs.at(-1))) {
      close();
      reject('invalidClock');
    }
    last = now;
    return now;
  }
  function bind(service, account) {
    clock();
    if (!samples.has(service) || !policy.accounts.includes(account)) reject('invalidBinding');
    const key = `${service}/${account}`;
    if (!pairs.has(key)) pairs.set(key, makePair(samples.get(service), account, clock));
    return pairs.get(key).connection;
  }
  return frozen({bind, close});
}

function makePair(sample, account, clock) {
  const audit = [], times = [], receipts = new Map();
  let status = 'ungranted', scope = null, expiresAt = null, lease = null, sequence = 0;
  function record(event) {
    if (audit.length === policy.history) audit.shift();
    audit.push(event);
  }
  function deny(code) {
    record(code);
    reject(code);
  }
  function reset(next) {
    receipts.clear();
    lease = scope = expiresAt = null;
    status = next;
    record(next);
  }
  function refresh() {
    const now = clock();
    if (lease && now >= expiresAt) reset('expired');
    while (times.length && now - times[0] >= policy.windowMs) times.shift();
    return now;
  }
  function state() {
    refresh();
    const remaining = policy.limit - times.length;
    return frozen({status, scope, expiresAt, remaining, refillAt:times.length ? times[0] + policy.windowMs : null,
      audit:frozen([...audit])});
  }
  function grant(requested, lifetimeMs) {
    const now = refresh();
    if (status === 'disconnected') deny('disconnected');
    if (!policy.scopes.includes(requested) || !policy.lifetimesMs.includes(lifetimeMs)) deny('invalidGrant');
    reset('granted');
    scope = requested;
    expiresAt = now + lifetimeMs;
    function check() {
      const time = refresh();
      if (current !== lease) deny('staleGrant');
      return time;
    }
    function prepare(view) {
      const time = check();
      if (!policy.scopes.includes(view) || (scope === 'summary' && view !== scope)) deny('scopeDenied');
      if (times.length >= policy.limit) deny('rateLimited');
      if (receipts.size >= policy.history) deny('historyFull');
      const ticket = frozen({id:++sequence, view});
      times.push(time);
      receipts.set(ticket, frozen({status:'awaitingReview', synthetic:true}));
      record('awaitingReview');
      return ticket;
    }
    function receipt(ticket) {
      check();
      const result = receipts.get(ticket);
      if (!result) deny('invalidTicket');
      return result;
    }
    function confirm(ticket) {
      const prior = receipt(ticket);
      if (prior.status === 'previewOnly') return prior;
      // A and B are separate, fixed datasets. A summary never contains the subset.
      const offset = account === 'A' ? 0 : 1;
      const result = frozen({status:'previewOnly', synthetic:true, total:sample.count + offset,
        ...(ticket.view === 'breakdown' ? {subset:sample.flagged + offset} : {})});
      receipts.set(ticket, result);
      record('previewOnly');
      return result;
    }
    const current = frozen({prepare, confirm, receipt});
    lease = current;
    return current;
  }
  const connection = frozen({state, grant,
    revoke() { refresh(); if (status !== 'disconnected') reset('revoked'); },
    disconnect() { refresh(); reset('disconnected'); },
    reconnect() { refresh(); if (status !== 'disconnected') deny('invalidState'); reset('ungranted'); },
  });
  return {connection, clear() { reset('disconnected'); audit.length = times.length = 0; }};
}
