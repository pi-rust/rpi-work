/// <reference path="./background.d.ts" />
// Compile with tsc --strict --noEmit --module nodenext --target es2022.
import type {PanelClient, ProjectClient, ToolLookup} from './work.mjs';
import {newRequestId} from './work.mjs';
// @ts-expect-error A native workspace grant is never an RPC operation.
type InvalidWorkspaceClient = ProjectClient<{launch:'desktop.workspace.launch'}>;

export async function usePanel(client: PanelClient) {
  const panel = client as ProjectClient<{
    modelInfo:'desktop.models.capabilities',authorize:'desktop.secrets.request', useSecret:'desktop.secrets.use',
    pause:'desktop.jobs.pause',progress:'desktop.jobs.progress',watchJob:'desktop.jobs.subscribe',retry:'desktop.jobs.retry',prune:'desktop.jobs.prune',
    job:'desktop.jobs.create', resumeJob:'desktop.jobs.resume', state:'desktop.state.get', setState:'desktop.state.set',
    make:'desktop.workspaces.create', bindTree:'desktop.workspaces.session', applyTree:'desktop.workspaces.apply',
    directory:'desktop.sessions.list', attach:'desktop.sessions.attach', acquire:'desktop.sessions.acquire',
    patch:'desktop.patchUiItems',remove:'desktop.removeUiItems',clear:'desktop.clearUiItems',lookup:'desktop.takeSearchResult',groups:'desktop.listUiGroups',
    events:'desktop.observeLifecycle', takeAction:'desktop.takeUiAction', publish:'desktop.setUiItems',
    runtime:'desktop.runtime.status', message:'desktop.runtime.message',
    tools:'desktop.tools.list', read:'desktop.tools.call', receipt:'desktop.tools.status',
    steer:'desktop.sessions.steer', inspect:'desktop.capabilities.get', browser:'desktop.browser.read'
  }>;
  const saved = await panel.call('modelInfo',{});
  for (const model of saved.models) {
    const fields:[boolean|null,boolean|null,number|null,number|null]=[model.text,model.reasoning,model.contextWindow,model.maxTokens];
    void fields;
    // @ts-expect-error The saved provider endpoint never crosses the panel boundary.
    void model.baseUrl;
  }
  // @ts-expect-error A model query cannot select another project.
  await panel.call('modelInfo',{project:'other'});
  await panel.call('publish',{items:[{id:'hint',label:'Ready',visible:true}, {id:'search',results:[{id:'one',title:'First'}]}]});
  // @ts-expect-error Published results cannot replace the manifest action.
  await panel.call('publish',{items:[{id:'search',action:'send'}]});
  await panel.call('events',{subscribe:true});
  await panel.call('publish',{items:[{id:'job',component:{kind:'progress',percent:50}}]});
  // @ts-expect-error Buttons must be declared and checked during installation.
  await panel.call('publish',{items:[{id:'job',component:{kind:'buttons',items:[]}}]});
  await panel.call('publish',{items:[{id:'cost',instance:'row-1',component:{kind:'metric',label:'Tokens',value:'120'}},
    {id:'search',results:[{id:'audit',title:'Audit',category:'Tools',icon:'clock'}]}]});
  // @ts-expect-error Untrusted publications cannot introduce form controls.
  await panel.call('publish',{items:[{id:'job',component:{kind:'input',id:'value',label:'Name'}}]});
  const {revision:uiRevision} = await panel.call('patch',{expectedRevision:0,items:[{id:'cost',instance:'one',label:'Ready'}]});
  await panel.call('remove',{expectedRevision:uiRevision,items:[{id:'cost',instance:'one'}]});
  // @ts-expect-error Explicit expected revisions prevent lost updates.
  await panel.call('clear',{});
  const invocation = await panel.call('takeAction',{});
  if (invocation) {
    const fields:string[] = [invocation.action,invocation.slot,invocation.context.kind];
    void fields;
  }
  // @ts-expect-error The host selects the pending action for this panel.
  await panel.call('takeAction',{target:'other'});
  if ((await panel.call('runtime',{})).running) await panel.call('message',{input:'latest'});
  // @ts-expect-error Runtime commands cannot redirect to a different plugin.
  await panel.call('message',{input:1,plugin:'other'});
  const {sessions} = await panel.call('directory',{});
  const selected = await panel.call('attach',{reference:sessions[0].reference});
  await panel.call('acquire',{...selected,seconds:30});
  // @ts-expect-error Attachment accepts only panel-issued references.
  await panel.call('attach',{sessionId:'unbound'});
  const {workspace} = await panel.call('make',{});
  await panel.call('bindTree',{workspace,tools:'read'});
  // @ts-expect-error Application requires the reviewed digest and expected project head.
  await panel.call('applyTree',{workspace,patch:'arbitrary'});
  const handle = 'fixture';
  const endpoint = {alias:'demo',url:'https://api.example.org/ping'};
  await panel.call('authorize',endpoint);
  const response = await panel.call('useSecret',endpoint);
  // @ts-expect-error A credential never crosses the bridge.
  void response.token;
  // @ts-expect-error Only the user can choose a credential file.
  await panel.call('authorize',{...endpoint,file:'not-allowed'});
  const requestId = newRequestId();
  const task = {kind:'worker' as const,input:[1,2,3]};
  const job = await panel.call('job',{requestId,task});
  if (job.status === 'interrupted') await panel.call('resumeJob',{id:job.id,attempt:job.attempt,task});
  const progress = await panel.call('progress',{id:job.id});
  if (progress.status === 'running') await panel.call('pause',{id:job.id});
  if (progress.status === 'failed') await panel.call('retry',{id:job.id,attempt:progress.attempt,task});
  await panel.call('watchJob',{id:job.id});
  // @ts-expect-error Retention never accepts arbitrary file paths.
  await panel.call('prune',{path:'other'});
  const {revision} = await panel.call('state',{key:'last'});
  await panel.call('setState',{key:'last',value:job.id,revision});
  // @ts-expect-error Writes require the version observed by the caller.
  await panel.call('setState',{key:'last',value:job.id});
  const capabilities = await panel.call('inspect',{handle});
  const catalog = await panel.call('tools',{handle});
  if (!catalog.supported) return;
  const read = catalog.tools.find(tool=>tool.name==='read');
  if (!read) return;
  const input = {handle,requestId,arguments:{path:'README.md'},generation:catalog.generation,schemaId:read.schemaId};
  const {callId} = await panel.call('read',input);
  const status = await panel.call('receipt',{handle,callId});
  if ('result' in status && 'text' in status.result) status.result.text.toUpperCase();
  if (capabilities.session?.queue) {
    const result = await panel.call('steer',{handle,runId:'run',text:'hello'});
    const queue: 'steer' = result.queue;
    void queue;
  }
  // @ts-expect-error A query takes exactly one selector.
  const invalid: ToolLookup = {handle,callId,requestId};
  void invalid;
  // @ts-expect-error An action ID outside the panel contract cannot be called.
  await panel.call('write',input);
  // @ts-expect-error Browser permission does not authorize arbitrary navigation.
  await panel.call('browser',{action:'browser.navigate'});
  // @ts-expect-error Steering requires the exact target run.
  await panel.call('steer',{handle,text:'hello'});
  const scope = client.scope();
  scope.resources.register<string>({protocol:'note', async *open() { yield {ok:true,value:'text'}; }});
  scope.resources.source<string>('workrpi-resource://note/item').subscribe(frame=>{
    if (frame.status==='live') frame.value.toUpperCase();
  });
  scope.modules.define({name:'panel',version:'1',requires:['theme'],setup(ctx) {
    ctx.slots.declare('item','single');
    ctx.slots.register('item',{render:(value:string)=>value});
  }});
  scope.dispose();
}

import type {ProjectWorker} from './project-worker.mjs';
export function checkWorker(worker:ProjectWorker) {
  worker.on('activate', async ctx=>{
    await ctx.call('desktop.setUiItems',{items:[{id:'usage',label:'7'}]});
    // @ts-expect-error Workers cannot claim panel gestures.
    await ctx.call('desktop.takeUiAction',{});
    await ctx.call('desktop.receiveUiAction',{subscribe:true});
    await ctx.call('desktop.observeLifecycle',{subscribe:true});
    ctx.onEvent(e=>{if (e.field==='uiAction') void e.value.action;});
    const state = await ctx.call('desktop.state.get',{key:'offset'});
    if (ctx.state.set) await ctx.state.set({key:'offset',revision:state.revision,value:1});
    if (ctx.models.streamText) {
      for await (const frame of ctx.models.streamText({model:{id:'test',provider:'local'},revision:'abc',prompt:'hi',maxTotalTokens:512,maxOutputTokens:16})) {
        ctx.log(frame.delta);
      }
    }
    // @ts-expect-error Desktop actions on a WebView are unavailable in background scripts.
    await ctx.call('desktop.browser.read',{});
    // @ts-expect-error Only the host chooses the local project.
    await ctx.call('desktop.sessions.create',{projectId:'elsewhere',tools:'read'});
    // @ts-expect-error Read from a handle, never a host ID.
    await ctx.sessions.observe?.({sessionId:'other'});
  });
}

import {migrateState,createServiceClient} from './work.mjs';
import type {ClientJson,PanelLocale} from './work.mjs';
export async function checkClient(client: PanelClient) {
  const tr = client.i18n({en:{welcome:'Hello {name}'},'zh-CN':{welcome:'你好，{name}'}});
  const off = client.theme.subscribe(theme=>{
    const current:PanelLocale = theme.locale ?? tr.locale;
    void current;
    void theme.values['--accent'];
    // @ts-expect-error Snapshots cannot be modified by subscribers.
    theme.values['--fg'] = '#000000';
  });
  off();
  tr.tr('welcome',{name:'demo'});
  // @ts-expect-error Fallback must be a desktop locale.
  client.i18n({},'de');
  const ms:number = client.metrics().peakMs;
  const local:string = client.exportDiagnostics();
  void [ms,local];
  // @ts-expect-error No upload or destinations are available.
  client.exportDiagnostics({url:'test'});
  client.clearDiagnostics();
  const panel = client as ProjectClient<{read:'desktop.state.get',commit:'desktop.state.transaction'}>;
  const actions = {get:'read',transaction:'commit'} as const;
  const options = {keys:['data'],versionKey:'schema',steps:[(data:Record<string,ClientJson>)=>{ data.data = 1; }]};
  await migrateState(panel,actions,options);
  await migrateState(client.scope(),actions,options);
  // @ts-expect-error The get and transaction capabilities cannot swap roles.
  await migrateState(panel,{get:'commit',transaction:'read'},options);
  // @ts-expect-error A migration needs a versioned transaction action.
  await migrateState(panel,{get:'read'},options);
}
export function checkDevice(worker:WorkBackground) {
  const services = createServiceClient(worker);
  const result = services.call('example.peer','count','1.0.0',{list:[]});
  if (result.ok) return result.value;
  if (result.code === 'versionMismatch') return result.available;
  // @ts-expect-error No service payload on failure.
  return result.value;
}

export async function localRecords(panel: ProjectClient<{
  list:'desktop.data.list', get:'desktop.data.get', commit:'desktop.data.commit',
  option:'desktop.scopedConfig.get', set:'desktop.scopedConfig.commit',
  backup:'desktop.scopedConfig.export', restore:'desktop.scopedConfig.import'
}>) {
  const {keys, version} = await panel.call('list', {limit:1});
  if (keys.length) await panel.call('get', {key:keys[0]});
  await panel.call('commit', {expectedVersion:version, changes:[{key:'item',value:{labels:['alpha']}}]});
  const mode = await panel.call('option', {key:'mode'});
  const {backup} = await panel.call('backup', {keys:['mode']});
  const updated = await panel.call('set', {expectedVersion:mode.version, changes:[{key:'mode',value:'compact'}]});
  await panel.call('restore', {expectedVersion:updated.version, keys:['mode'], backup});
  // @ts-expect-error The host chooses the scope.
  await panel.call('get', {key:'item',session:'other'});
  // @ts-expect-error Deletion and replacement are mutually exclusive.
  await panel.call('commit', {expectedVersion:version,changes:[{key:'item',value:null,delete:true}]});
  // @ts-expect-error Configuration only supports toggles and choices.
  await panel.call('set', {expectedVersion:updated.version,changes:[{key:'mode',value:123}]});
  // @ts-expect-error A restore requires a reviewed target version.
  await panel.call('restore', {keys:['mode'],backup});
}

export function negotiatedRpc(worker: WorkBackground) {
  const [sum, optional] = worker.services.resolve([
    {provider:'reports', name:'sum', versions:'^1.2',
     signature:{input:'object', fields:{count:'number', unit:'string'}, output:'number'}},
    {provider:'reports', name:'label', versions:'^1', optional:true,
     signature:{input:'number',output:'string'}}
  ]);
  const total:number = sum.call({count:3,unit:'ms'});
  const label:string | undefined = optional?.call(total);
  // @ts-expect-error The negotiated input requires a numeric count.
  sum.call({count:'3',unit:'ms'});
  // @ts-expect-error Missing required input field.
  sum.call({count:3});
  // @ts-expect-error A service with no matching optional contract yields null.
  optional.call(total);
  // @ts-expect-error The response type follows the declared signature.
  const invalid:string = sum.call({count:1,unit:'ms'});
  return label;
}

export async function encryptedNotes(client:ProjectClient<{
  load:'desktop.vault.get', save:'desktop.vault.set', clear:'desktop.vault.clear'
}>) {
  const data = await client.call('load', {});
  const saved = await client.call('save', {expectedVersion:data.version, value:{items:['demo']}});
  await client.call('clear', {expectedVersion:saved.version});
  // @ts-expect-error Scope always comes from the native panel.
  await client.call('load', {project:'other'});
  // @ts-expect-error Clearing requires a current version.
  await client.call('clear', {});
  // @ts-expect-error Only an object can be saved.
  await client.call('save', {expectedVersion:data.version, value:null});
}

import {profileFixture,memorySnapshot,type MemorySnapshot} from './local-profile.mjs';
export async function measureLocalFixture(run:()=>Promise<void>) {
  const initial:MemorySnapshot=memorySnapshot();
  const {svg,samples,after}=await profileFixture(run,{labels:['fixtureCall']});
  return {svg,samples,delta:after.heapUsed-initial.heapUsed};
}

export async function useMessageCard(panel:ProjectClient<{claim:'desktop.takeUiAction', update:'desktop.publishMessageCard'}>) {
  const reference=(await panel.call('claim',{}))?.cardReference;
  if (!reference) return;
  const input={reference,id:'input',expectedRevision:0};
  const {revision}=await panel.call('update',{...input,component:{kind:'list',items:['One']}});
  // @ts-expect-error Native submit controls cannot be published in a message.
  await panel.call('update',{...input,component:{kind:'input',id:'q',label:'Query'}});
  return revision;
}
