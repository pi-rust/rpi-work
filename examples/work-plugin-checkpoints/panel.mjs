// Immutable recipes contain only numeric steps. The host reviews every mutation separately.
const $=id=>document.getElementById(id);
const labels={title:['Node checkpoints','节点检查点'],language:['中文','English'],notice:['Use public integers only. Refresh after restarting or losing a reply. No commands or model calls.','仅填写非敏感整数。重启或回执不明时请刷新。不执行命令或模型调用。'],
  recipe:['Steps · zero-based references','步骤 · 引用从 0 开始'],list:['Read / refresh','读取或刷新'],sample:['Fill example','填入示例'],create:['Save new plan','保存新计划'],
  runs:['Saved runs','已存记录'],single:['Single step','单步'],advance:['Continue','继续'],confirm:['Confirm value','确认数值'],cancel:['Cancel run','取消运行'],remove:['Remove record','删除记录'],
  ready:['Read this project first.','请先读取当前项目。'],idle:['Loaded','已读取'],empty:['No runs','暂无记录'],waiting:['Waiting for host…','等待宿主…'],invalid:['Check the recipe and references.','请检查步骤和引用。'],
  error:['Unconfirmed or changed. Refresh to verify before continuing.','操作未确认或记录已变化。请先刷新核实。'],completed:['Complete','已完成'],paused:['Paused','已暂停'],review:['Review required','等待复核'],cancelled:['Cancelled','已取消']};
const sample=[{op:'value',value:12},{op:'value',value:5},{op:'multiply',left:0,right:1},{op:'review',source:2},{op:'add',left:3,right:1}];
const int=n=>Number.isInteger(n)&&n>=-2147483648&&n<=2147483647;
const id=s=>typeof s==='string'&&/^[0-9a-f]{32}$/.test(s);
function valid(ok){if(!ok)throw Error('invalid');}
function shape(obj,keys){valid(obj&&typeof obj==='object'&&!Array.isArray(obj)&&Object.keys(obj).length===keys.length&&keys.every(k=>Object.hasOwn(obj,k)));}
function compute(steps){
  valid(Array.isArray(steps)&&steps.length>0&&steps.length<=16);
  const results=[];
  for(const step of steps){
    const at=i=>{valid(Number.isInteger(i)&&i>=0&&i<results.length);return results[i];};
    let value;
    switch(step?.op){
      case 'value':shape(step,['op','value']);value=step.value;break;
      case 'review':shape(step,['op','source']);value=at(step.source);break;
      case 'add':case 'multiply':case 'greater':{
        shape(step,['op','left','right']);const a=at(step.left),b=at(step.right);
        value=step.op==='add'?a+b:step.op==='multiply'?a*b:Number(a>b);break;
      }
      case 'choose':{
        shape(step,['op','condition','yes','no']);const a=at(step.yes),b=at(step.no);value=at(step.condition)?a:b;break;
      }
      default:throw Error('invalid');
    }
    valid(int(value));results.push(value);
  }
  return results;
}
function verify(row){
  shape(row,['plan','revision','instance','status','results']);shape(row.plan,['run','version','steps']);
  const {plan,instance,results,status,revision}=row;
  valid(id(instance)&&id(plan.run)&&Number.isInteger(plan.version)&&plan.version>=1&&plan.version<=65535);
  const values=compute(plan.steps);
  valid(Array.isArray(results)&&results.length<=values.length&&results.every((n,i)=>n===values[i]));
  valid(revision===1+results.length+Number(status==='cancelled'));
  const next=plan.steps[results.length];
  valid(next?(status==='cancelled'||status===(next.op==='review'?'review':'paused')):status==='completed');
  return row;
}
let scope,zh=false,manual=false,busy=false,records,selected=0,status='ready';
const tr=k=>labels[k][Number(zh)];
function render(){
  document.documentElement.lang=zh?'zh-CN':'en';
  for(const n of document.querySelectorAll('[data-t]'))n.textContent=tr(n.dataset.t);
  $('list').disabled=busy||!scope;$('sample').disabled=$('plan').disabled=busy;
  $('create').disabled=busy||!records||records.length>=12||!$('plan').value.trim();
  $('status').textContent=tr(status);$('details').hidden=!records?.length||busy;
  $('runs').replaceChildren();$('steps').replaceChildren();$('actions').replaceChildren();
  if($('details').hidden)return;
  records.forEach((r,i)=>$('runs').add(new Option(`${tr(r.status)} · ${r.plan.run} · v${r.plan.version} #${r.revision}`,i)));
  $('runs').selectedIndex=selected;
  const current=records[selected],{plan,instance,results,revision}=current;
  const expected={run:plan.run,revision,instance};
  plan.steps.forEach((step,i)=>{
    const li=document.createElement('li');li.value=i;li.dataset.active=String(i===results.length);
    li.textContent=JSON.stringify(step)+(i<results.length?` → ${results[i]}`:'');$('steps').append(li);
  });
  function action(label,op,args,suffix=''){
    const b=document.createElement('button');b.textContent=tr(label)+suffix;b.id=label;
    b.onclick=e=>{if(e.isTrusted&&b.isConnected&&current===records?.[selected])send(op,args);};$('actions').append(b);
  }
  if(current.status==='paused'){
    action('single','advance',{...expected,single:true});action('advance','advance',{...expected,single:false});
  }
  if(current.status==='review'){
    const value=results[plan.steps[results.length].source];action('confirm','confirm',{expected,value},` · ${value}`);
  }
  if(['completed','cancelled'].includes(current.status))action('remove','remove',expected);
  else action('cancel','cancel',expected);
}
async function send(op,args){
  if(!scope||scope.signal.aborted||busy)return;
  const current=records?.[selected];busy=true;status='waiting';render();
  try {
    const reply=await scope.call(op,args);
    if(op==='list'){
      shape(reply,['runs']);valid(Array.isArray(reply.runs)&&reply.runs.length<=12);
      records=reply.runs.map(verify);valid(new Set(records.map(r=>r.plan.run)).size===records.length);selected=0;
    } else if(op==='remove'){
      shape(reply,['removed']);valid(reply.removed===true);records.splice(selected,1);selected=0;
    } else {
      const row=verify(reply),plan=op==='create'?args:current.plan;
      valid(row.plan.run===plan.run&&row.plan.version===plan.version&&plan.steps.length===row.plan.steps.length&&
        plan.steps.every((s,i)=>Object.keys(s).every(k=>s[k]===row.plan.steps[i][k])));
      if(op==='create'){
        valid(row.revision===1&&!records.some(r=>r.plan.run===plan.run));records.push(row);selected=records.length-1;
      }else{
        let end=current.results.length;
        if(op==='advance'){
          do {end++;}while(!args.single&&end<plan.steps.length&&plan.steps[end].op!=='review');
        }else if(op==='confirm')end++;
        valid(row.instance===current.instance&&row.results.length===end&&(row.status==='cancelled')===(op==='cancel'));
        records[selected]=row;
      }
    }
    status=records[selected]?.status??'empty';
  } catch {records=undefined;status='error';}
  finally {busy=false;if(!scope.signal.aborted)render();}
}
$('language').onclick=()=>{zh=!zh;manual=true;render();};$('sample').onclick=()=>{$('plan').value=JSON.stringify(sample,null,2);render();};
$('plan').oninput=render;$('runs').onchange=()=>{selected=$('runs').selectedIndex;status=records[selected].status;render();};
$('list').onclick=e=>{if(e.isTrusted)send('list',{});};
$('create').onclick=e=>{
  if(!e.isTrusted||$('create').disabled)return;
  try {const steps=JSON.parse($('plan').value);compute(steps);send('create',{steps,run:newRequestId().replaceAll('-',''),version:1});}
  catch {status='invalid';render();}
};
window.addEventListener('work-ready',({detail:client})=>{
  scope=client.scope();scope.effect(()=>client.theme.subscribe(theme=>{
    if(!manual&&theme.locale)zh=theme.locale==='zh-CN';
    if(theme.mode)document.documentElement.style.colorScheme=theme.mode;
    for(const [k,v] of Object.entries(theme.values))document.documentElement.style.setProperty(k,v);render();
  }));
  scope.effect(()=>()=>{records=undefined;$('plan').value='';busy=true;render();});
},{once:true});render();
