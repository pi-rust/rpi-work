// Bundled with workflow.mjs. Inputs are deliberately narrower than provider payloads.
const $=id=>document.getElementById(id);
const words={Quality:['Coverage','覆盖率'],Errors:['Error counts','错误计数'],Gateway:['Gateway quota','网关配额'],title:['Project signals','项目事件'],language:['中文','English'],source:['Event source','事件来源'],
  note:['Paste only the listed fields from a sanitized sample. No service is contacted.','仅粘贴脱敏样本中列出的字段，不会连接外部服务。'],
  input:[' JSON sample',' JSON 样本'],example:['Fill example','填入示例'],run:['Run locally','本地运行'],start:['Start listening','开始监听'],stop:['Stop','停止'],clear:['Clear','清空'],
  subscription:['Local metadata only. Start once per panel. Reopen after stopping.','仅本机元数据。每次打开面板可启动一次，停止后请重新打开。'],
  idle:['Ready','就绪'],waiting:['Waiting for a receipt…','等待回执…'],listening:['Listening','监听中'],stopped:['Stopped. Reopen to subscribe again.','已停止。重新打开方可再次订阅。'],
  invalid:['Invalid or unsupported sample. Check the example.','样本无效或不支持，请核对示例。'],lost:['Interrupted. Check grants and reopen the panel.','订阅中断，请检查授权并重新打开面板。'],
  imported:['Manual sample','手动样本'],local:['Local host','本机宿主'],review:['Review needed','待复核'],recorded:['Recorded','已记录'],
  opened:['Session opened','会话打开'],closed:['Session closed','会话关闭'],inactive:['Workspace idle','工作区空闲'],
  tests:['Test result','测试结果'],budget:['Over budget','超出预算'],change:['Record revision','记录版本'],service:['Service failure','服务异常'],
  network:['Connection restored','连接恢复'],release:['Release record','版本发布记录']};
const receipts=24, deadline=15000, maxInput=2048;
let zh=navigator.language.startsWith('zh'),manualLocale=false,port,used=false,expired=false,engine,feed,pending,serial=0,status='idle';
const history=[],mount=new AbortController(),tr=k=>words[k]?.[Number(zh)]??k;
function exact(raw,keys){shape(raw,keys);return raw;}
function result(key,map){
  return raw=>{
    exact(raw,[key]);const value=raw[key];
    requireThat(typeof value==='string'&&own(map,value));
    return {kind:'build.finished',status:map[value]};
  };
}
const pull=raw=>{
  exact(raw,['state','merged','draft']);
  requireThat(['open','closed'].includes(raw.state)&&typeof raw.merged==='boolean'&&typeof raw.draft==='boolean');
  requireThat(!raw.merged||raw.state==='closed');
  return {kind:'pr.status',status:raw.merged?'merged':raw.state==='closed'?'closed':raw.draft?'draft':'open'};
};
// Numeric projections only. Provider names, URLs, headers, prompts and error bodies are never required.
function counters(key,example,evaluate) {
  return [example, raw=>{
    exact(raw,Object.keys(example));
    for(const n of Object.values(raw))range(n,0,Number.MAX_SAFE_INTEGER);
    const [bad,value]=evaluate(raw);
    return {kind:'data.changed',key:bad?'review':key,value};
  }];
}
function spans(raw) {
  exact(raw,['durationsMs','errors']);
  const {durationsMs,errors}=raw;
  requireThat(Array.isArray(durationsMs));range(durationsMs.length,1,limits.early);
  range(errors,0,durationsMs.length);
  const values=durationsMs.map(n=>{range(n,0,Number.MAX_SAFE_INTEGER);return n;}).sort((a,b)=>a-b);
  const p95=values[Math.ceil(values.length*0.95)-1];
  return {kind:'data.changed',key:errors?'review':'latency',value:`p95 ${p95} ms · ${errors}/${values.length}`};
}
const samples={
  Docker:counters('container',{running:2,exited:1},({running,exited})=>{
    const total=running+exited;range(total,1,Number.MAX_SAFE_INTEGER);return [exited>0,`${running}/${total}`];
  }),
  Kubernetes:counters('replicas',{readyReplicas:2,replicas:3},({readyReplicas,replicas})=>{
    requireThat(readyReplicas<=replicas);return [readyReplicas<replicas,`${readyReplicas}/${replicas}`];
  }),
  HTTP:counters('response',{status:503,elapsedMs:104},({status,elapsedMs})=>{
    range(status,100,599);return [status>=400,`HTTP ${status} · ${elapsedMs} ms`];
  }),
  Quality:counters('coverage',{covered:39,total:50,minimumPercent:80},({covered,total,minimumPercent})=>{
    range(total,1,Math.floor(Number.MAX_SAFE_INTEGER/100));range(covered,0,total);range(minimumPercent,0,100);
    return [100*covered<minimumPercent*total,`${(100*covered/total).toFixed(2)}% / ${minimumPercent}%`];
  }),
  Errors:counters('delta',{previous:3,current:7},({previous,current})=>[current>previous,`${previous} → ${current} (Δ ${current-previous})`]),
  Langfuse:[{durationsMs:[120,52,990,37],errors:1},spans],
  Gateway:counters('tokens',{inputTokens:400,outputTokens:120,limit:512},({inputTokens,outputTokens,limit})=>{
    const usage=inputTokens+outputTokens;range(usage,0,Number.MAX_SAFE_INTEGER);range(limit,1,Number.MAX_SAFE_INTEGER);
    return [usage>limit,`${usage}/${limit}`];
  }),
  GitHub:[{state:'open',merged:false,draft:true},pull],Gitea:[{state:'closed',merged:true,draft:false},pull],
  GitLab:[{state:'opened'},raw=>{exact(raw,['state']);requireThat(['opened','closed','merged'].includes(raw.state));return {kind:'pr.status',status:raw.state==='opened'?'open':raw.state};}],
  'GitHub Actions':[{conclusion:'failure'},result('conclusion',{success:'passed',failure:'failed',cancelled:'cancelled',timed_out:'timeout'})],
  Jenkins:[{result:'SUCCESS'},result('result',{SUCCESS:'passed',FAILURE:'failed',ABORTED:'cancelled'})],
  tests:[{passed:10,failed:1},raw=>{exact(raw,['passed','failed']);range(raw.passed,0,Number.MAX_SAFE_INTEGER);range(raw.failed,0,Number.MAX_SAFE_INTEGER);requireThat(raw.passed||raw.failed);return {kind:'test.finished',status:raw.failed?'failed':'passed'};}],
  budget:[{spent:8,budget:5},raw=>({kind:'budget.exceeded',...exact(raw,['spent','budget'])})],
  change:[{key:'board',revision:7},raw=>{exact(raw,['key','revision']);range(raw.revision,0,Number.MAX_SAFE_INTEGER);return {kind:'data.changed',key:raw.key,value:String(raw.revision)};}],
  release:[{version:'1.2.3'},raw=>{exact(raw,['version']);requireThat(typeof raw.version==='string'&&/^\d{1,6}\.\d{1,6}\.\d{1,6}$/.test(raw.version));return {kind:'data.changed',key:'release',value:raw.version};}],
  service:[{name:'example'},raw=>{exact(raw,['name']);name(raw.name);return {kind:'service.failed',name:raw.name};}],
  network:[{before:'offline',after:'online'},raw=>{exact(raw,['before','after']);requireThat(raw.before==='offline'&&raw.after==='online');return {kind:'network.restored'};}]
};
const local={opened:'session.opened',closed:'session.closed',inactive:'workspace.idle'};
for(const key of [...Object.keys(samples),...Object.keys(local)])$('source').add(new Option(key,key));
function paint(){
  document.documentElement.lang=zh?'zh-CN':'en';
  for(const part of document.querySelectorAll('[data-t]'))part.textContent=tr(part.dataset.t);
  for(const option of $('source').options)option.textContent=tr(option.value);
  const observing=own(local,$('source').value),locked=!!engine||!!feed||expired;
  $('manual').hidden=observing;$('subscription').hidden=!observing;
  $('source').disabled=$('example').disabled=$('input').disabled=locked;
  $('start').textContent=tr(observing?'start':'run');$('start').disabled=locked||!port||(observing&&used);
  $('stop').disabled=!engine||!observing;$('clear').disabled=locked;
  $('status').textContent=tr(status);
  $('history').replaceChildren(...history.map(r=>{
    const li=document.createElement('li');li.dataset.review=String(r.review);
    li.textContent=`${tr(r.channel)} · ${tr(r.source)} · ${tr(r.review?'review':'recorded')}`;
    const code=document.createElement('pre');code.textContent=r.output;li.append(code);return li;
  }));
}
function request(subscribe){
  return new Promise((resolve,reject)=>{
    if(expired||pending||!port)return reject(Error('closed'));
    const id=String(++serial);pending={id,resolve,reject,timer:setTimeout(expire,deadline)};
    try {port.postMessage({type:'call',action:'observe',arguments:{subscribe},id});}catch{expire();}
  });
}
let receive;
const adapter={observe:request,onEvent(fn){receive=fn;return ()=>{receive=undefined;};}};
function expire(){
  if(expired)return;expired=true;mount.abort();port?.close();port=undefined;
  clearTimeout(pending?.timer);pending?.reject(Error('closed'));pending=undefined;
  history.length=0;$('input').value='';status='lost';paint();
}
function connect(event){
  if(expired||port||event.source!==parent||event.data?.type!=='rpi-component-init'||event.data.protocol!==1||event.ports.length!==1)return;
  port=event.ports[0];port.onmessageerror=expire;port.addEventListener('close',expire);
  port.onmessage=({data})=>{
    if(expired)return;
    if(data?.type==='theme'){
      if(!manualLocale&&['en','zh-CN'].includes(data.locale))zh=data.locale==='zh-CN';
      if(['dark','light'].includes(data.mode))document.documentElement.style.colorScheme=data.mode;
      for(const k of ['--fg','--bg','--card','--accent','--red','--line']){
        const v=data.values?.[k];if(typeof v==='string'&&/^#[0-9a-f]{6}$/i.test(v))document.documentElement.style.setProperty(k,v);
      }
      paint();
    } else if(data?.type==='result'&&pending&&pending.id===data.id){
      const item=pending;pending=undefined;clearTimeout(item.timer);
      if(own(data,'error'))item.reject(Error('refused'));else item.resolve(data.value);
    } else receive?.(data);
  };paint();
}
function runner(source,trigger,flag=false){
  const input=['{{event.kind}}',...fields[trigger].map(k=>`{{event.${k}}}`)].join(' · ');
  const tasks=[{id:'record',role:'copy',needs:[],input}];
  for(const [i,flag] of ['failed','timeout'].entries()){
    if(fields[trigger].includes('status'))tasks.push({id:'flag'+i,role:'copy',needs:['record'],input:'{{out.record}}',when:{from:'record',equals:trigger+' · '+flag}});
  }
  const current=createWorkflow({trigger,parallel:1,vars:{},roles:{copy:{executor:'copy',template:'{{input}}'}},executors:{copy:['trim']},tasks},{
    signal:mount.signal,isCurrent:()=>!expired&&engine===current,onChange(state){
      if(engine!==current||expired||state.status!=='completed')return;
      const review=flag||state.nodes.slice(1).some(row=>row.status==='done')||['budget','service'].includes(source);
      history.unshift({source,channel:own(local,source)?'local':'imported',review,output:state.nodes[0].output});
      if(history.length>receipts)history.pop();paint();
    }
  });
  engine=current;return current.start();
}
$('start').onclick=async e=>{
  if(!e.isTrusted||$('start').disabled)return;
  const source=$('source').value;
  if(own(local,source)){
    used=true;status='waiting';const handle=feed=watchLifecycle(runner(source,local[source]),adapter);paint();
    if(await handle.ready&&!expired&&feed===handle){status='listening';paint();}
    const ok=await handle.closed;
    if(expired||feed!==handle)return;
    feed=undefined;engine?.dispose();engine=undefined;status=ok?'stopped':'lost';paint();return;
  }
  try {
    const raw=$('input').value;requireThat(bytes(raw)<=maxInput);
    const projected=samples[source][1](copyData(JSON.parse(raw)));
    const active=runner(source,projected.kind,projected.kind==='data.changed'&&projected.key==='review'&&source!=='change');paint();const out=await active.emit(1,projected);
    requireThat(out.status==='completed');status='recorded';
  } catch {status='invalid';}
  finally {engine?.dispose();engine=undefined;if(!expired)paint();}
};
$('stop').onclick=()=>{status='waiting';engine?.stop();paint();};
$('example').onclick=()=>{$('input').value=JSON.stringify(samples[$('source').value][0],null,2);};
$('clear').onclick=()=>{history.length=0;$('input').value='';status='idle';paint();};
$('source').onchange=()=>{status='idle';paint();};
$('language').onclick=()=>{manualLocale=true;zh=!zh;paint();};
window.addEventListener('pagehide',expire,{once:true});window.addEventListener('message',connect);paint();
if(parent!==window)parent.postMessage({type:'rpi-component-ready',protocol:1},'*');
