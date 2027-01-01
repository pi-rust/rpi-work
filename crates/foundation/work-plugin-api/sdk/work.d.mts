export function newRequestId():string;
/** Desktop locales. Older protocol 1 hosts can omit locale. */
export type PanelLocale = 'en'|'zh-CN';
/** The safe subset of the desktop palette delivered to panels. */
export type ThemeColor = '--bg'|'--card'|'--fg'|'--muted'|'--line'|'--accent'|'--red'|'--green'|'--gold';
/** Missing metadata is null, including before the first theme message. */
export type ThemeSnapshot = Readonly<{id:string|null,mode:'dark'|'light'|null,locale:PanelLocale|null,
  values:Readonly<Partial<Record<ThemeColor,string>>>}>;
/** Snapshots are immutable. Subscribe delivers the current snapshot immediately. */
export interface PanelTheme {
  getSnapshot():ThemeSnapshot;
  subscribe(listener:(snapshot:ThemeSnapshot)=>void):()=>void;
}
/** Use tr results as plain text, never markup. */
export interface PanelTranslations {
  readonly locale:PanelLocale;
  tr(key:string,args?:Record<string,string|number>):string;
}
/** Timings are measured locally, from submission to settlement. */
export type ClientMetrics = {calls:number,errors:number,totalMs:number,peakMs:number};
/** Versioned, content-free JSON returned by exportDiagnostics. */
export type ClientDiagnostics = ClientMetrics & {schema:1,recent:Array<{sequence:number,elapsedMs:number,
  outcome:'success'|'rejected'|'timeout'|'busy'|'transport'}>};
export type HostEvent = {type:'theme', id:string, mode:'dark'|'light', locale?:PanelLocale, values:Record<string,string>} |
  {type:'hostState', field:string, value:unknown};
export interface PanelClient {
  /** Live palette and locale, scoped to this port. */
  readonly theme:PanelTheme;
  /** Look up the current locale, fallback (default en), then the key. */
  i18n(catalog:Partial<Record<PanelLocale,Record<string,string>>>,fallback?:PanelLocale):PanelTranslations;
  /** Settlement totals since opening or clearing the panel. */
  metrics():ClientMetrics;
  /** Serialize ClientDiagnostics locally. Does not read host logs, upload or write files. */
  exportDiagnostics():string;
  /** Forget this panel's timings and bounded history. */
  clearDiagnostics():void;
  call<T=unknown>(action:string, args?:object, timeoutMs?:number):Promise<T>;
  onEvent(listener:(event:HostEvent)=>void):()=>void;
  scope():PanelScope;
  close():void;
}
export function createClient(port:MessagePort):PanelClient;
declare global {interface WindowEventMap {'work-ready':CustomEvent<PanelClient>}}

export type TextPage = {content:string, sha256:string, nextOffset:number|null};
export type Model = {provider:string, id:string};
export type PluginSetting = {label:string} & ({type:'toggle',default:boolean}|{type:'choice',options:string[],default:string}|{type:'text',maxBytes:number,default:string}|{type:'integer',min:number,max:number,default:number}|{type:'secret',alias:string,url:string});
export type JobTask = {kind:'suite',suite:'git'|'cargo'|'npm'|'python'}|{kind:'worker',input:unknown};
export type JobReceipt = {id:string,requestId:string,status:'running'|'interrupted'|'cancelled'|'completed'|'failed'|'timeout'|'paused',attempt:number,steps:number,archived:boolean};
export type StateValue = {revision:number,found:boolean,value:unknown};
export type TaskState = {status:'idle'} | {status:'running'|'interrupted', id:string} |
  {status:'passed'|'failed'|'timeout'|'error', id:string, code:number|null, log:string};
export type SessionMetadata = {title:string|null,activity:SessionState['activity'],updatedAt:number,archived:boolean,pendingResume:boolean};
export type SessionHandle = {handle:string};
export type SessionState = {activity:'inactive'|'running'|'awaitingApproval'|'unknown'|null,cursor:number,runId:string|null};
export type ResourceDependency = {kind:'package'|'skill'|'extension',name:string,version:string,sha256?:string};
export type InstalledResource = Required<ResourceDependency> & {scope:'global'|'project'};
export type SessionResources = {
  readiness:'legacy'|'verified'|'closed'|'applying'|'blocked'|'unknown',executable:boolean|null,
  tools:string[]|null,skills:string[]|null,extensions:string[]|null,truncated:boolean
};
export type SessionUpdate = {kind:'reset'} | ({cursor:number,runId:string|null} & (
  {kind:'agent_start'|'agent_end'|'agent_settled'|'turn_start',failed?:true} |
  {kind:'compaction_progress',active:boolean} |
  {kind:'text_delta',messageId:string|null,contentIndex:number|null,text:string,truncated:boolean} |
  {kind:'turn_end',pendingMessages:number|null} |
  {kind:'tool_execution_start',name:string,toolCallId:string|null} |
  {kind:'tool_execution_end',name:string,toolCallId:string|null,isError:boolean|null}
));
export type ProjectEvent = {type:'hostState',field:'projectEvent',value:{subscription:string,event:
  {kind:'reset'} | {kind:'job',job:JobReceipt} | {kind:'files',change:'create'|'modify'|'remove'|'change',paths:string[]} |
  {kind:'git',head:string|null,branch:string|null,dirty:boolean,revision:string}}};
export type SessionEvent = {type:'hostState',field:'sessionEvent',value:SessionHandle & {
  subscription:string,event:SessionUpdate
}};
export type SubscribeArgs = SessionHandle & {after?:number};
export type Subscription = {subscription:string,cursor:number};
export type ResourceFrame<T> = {ok:true,value:T}|{ok:false,failure:unknown};
export type ResourceState<T> = {status:'none'|'loading'}|{status:'live',value:T}|
  {status:'failed',value:T|undefined,failure:unknown};
export interface ResourceSource<T> {
  getSnapshot():Readonly<ResourceState<T>>;
  subscribe(listener:(value:Readonly<ResourceState<T>>)=>void):()=>void;
}
export interface PanelResources {
  register<T>(provider:{protocol:string,open(address:string,context:{signal:AbortSignal}):AsyncIterable<ResourceFrame<T>>}):()=>void;
  source<T=unknown>(address:string):ResourceSource<T>;
  pin(address:string,signal:AbortSignal):void;
}
export type SlotMode = 'list'|'single'|'keyed'|'chain'|'hoc';
export interface PanelSlots {
  declare(name:string,mode:SlotMode):()=>void;
  inject(name:string,setup:(child:PanelScope)=>void|(()=>void)):()=>void;
  register<P,R,M=unknown>(name:string,entry:{id?:string,key?:string,priority?:number,order?:number,
    select?:(props:P)=>M|null,render:(props:P,context:{matched?:M,children?:()=>R})=>R}):()=>void;
  render<P,R=unknown>(name:string,props:P,options?:{entryKey?:string,only?:string,fallback?:R}):R|R[]|undefined;
}
export interface PanelModules {
  define<C=unknown>(module:{name:string,version:string,requires?:readonly string[],
    setup:(scope:PanelScope,config:C)=>void|(()=>void)}):()=>void;
  activate(name:string,version:string,config?:unknown):()=>void;
  list():{name:string,versions:string[],active:string|null,running:boolean}[];
}
export interface PanelScope extends Pick<PanelClient,'call'|'onEvent'> {
  readonly signal:AbortSignal;
  effect(setup:(signal:AbortSignal)=>()=>void):()=>void;
  child(options?:{isolated?:boolean}):PanelScope;
  provide<T>(name:string,value:T):()=>void;
  get<T=unknown>(name:string):T|undefined;
  inject(names:readonly string[],setup:(child:PanelScope)=>void|(()=>void)):()=>void;
  on<A extends unknown[]>(name:string,handler:(...args:A)=>unknown):()=>void;
  emit(name:string,...args:unknown[]):void;
  bail<T=unknown>(name:string,...args:unknown[]):T|undefined;
  serial<T=unknown>(name:string,...args:unknown[]):Promise<T|undefined>;
  waterfall<I,O>(name:string,input:I,last:(input:I)=>O|Promise<O>):Promise<O>;
  readonly resources:PanelResources;
  readonly slots:PanelSlots;
  readonly modules:PanelModules;
  subscribe(action:string,unsubscribe:string,args:SubscribeArgs,listener:(event:SessionUpdate)=>void):Promise<Subscription & {dispose():void}>;
  dispose():void;
}
export type SessionTool = {name:string,description:string,parameters:object,schemaId:string};
export type ToolCatalog = {supported:false,tools:[],truncated:false} |
  {supported:true,generation:string,tools:SessionTool[],truncated:boolean};
export type ToolResult = {callId:string} & (
  {cancelled:true} | {unknown:true} | {isError:boolean,text:string,truncated:boolean}
);
export type ToolResultEvent = {type:'hostState',field:'toolResult',value:SessionHandle & {result:ToolResult}};
export type ToolInvocation = SessionHandle & {
  generation:string,schemaId:string,arguments:Record<string,unknown>,requestId?:string
};
export type ToolStatus = {state:'notFound'} | {state:'pending',callId:string} |
  {state:'completed'|'failed'|'unknown'|'cancelled',callId:string,result:ToolResult};
export type ToolLookup = SessionHandle & ({callId:string,requestId?:never}|{requestId:string,callId?:never});
export type PanelCapabilities = {
  protocol:1,version:string,actions:Record<string,{capability:string,localOnly?:boolean}>,
  session:null|{send:boolean,stop:boolean,queue:boolean},limits:{handles:number,subscriptions:number,pendingTools:number}
};
export type RunInput = SessionHandle & {runId:string,text:string};
export type QueueReceipt<K extends 'steer'|'followUp'> = {queued:true,runId:string,entryId:string,queue:K};
export type NoArgs = Record<string,never>;
export type Observe<F extends string,T> = [{subscribe:boolean},{field:F,subscribed:boolean,value:T}];
export type BrowserRequest<A extends string> = {action:`browser.${A}`,arguments?:Record<string,unknown> & {id?:never,path?:never,paths?:never}};
export type UsageRange = {startMs:number,endMs:number};
export type UsageMetrics = {input?:number,output?:number,cacheRead?:number,cacheWrite?:number,totalTokens?:number,cost?:number};
export type UsageFlags = {incompleteSessions:number,skippedRecords:number,truncated:boolean};
export type UsageKey = {sessionId:string,entryId:string};
export type UsageRow = UsageMetrics & {sessionId:string,provider?:string,model?:string};
export type TraceCursor = {beforeId:string,leafId:string};
export type LangfuseCursor = {token:string,beforeMs:number};
/** Only the selected command and the explicitly submitted single-line arguments. */
export type SlashInvocation = {command:string, args:string};
/** One explicit invocation for this panel. Inspect kind before reading slot-specific fields. */
export type UiAttachmentReference = {reference?:string,size?:number};
export type UiVisibility =
  {kind:'sessionRunning'|'sessionPinned'|'hasDraft'|'hasSelection'|'toolFailed'} |
  {kind:'model',id:string} | {kind:'fileExtension',extension:string} |
  {kind:'and'|'or',rules:UiVisibility[]} | {kind:'not',rule:UiVisibility};
/** In-process workflow, protocol 1. References are zero-based earlier step indices. */
export type NumericStep = {op:'value',value:number}|{op:'review',source:number}|
  {op:'add'|'multiply'|'greater',left:number,right:number}|{op:'choose',condition:number,yes:number,no:number};
/** Non-secret plan with a fresh 32-digit lowercase hexadecimal run key. */
export type NumericPlan = {run:string,version:number,steps:NumericStep[]};
/** Use the exact instance and revision from the latest accepted receipt. */
export type WorkflowExpected = {run:string,instance:string,revision:number};
/** A checkpoint contains only committed results. A review never executes a tool. */
export type WorkflowReceipt = {plan:NumericPlan,instance:string,revision:number,status:'paused'|'review'|'completed'|'cancelled',results:number[]};

export type UiControl = {kind:'input',id:string,label:string,placeholder?:string} |
  {kind:'checkbox',id:string,label:string} | {kind:'select',id:string,label:string,options:string[]};
export type LiveComponent =
  {kind:'metric',label:string,value:string} | {kind:'sparkline',values:number[]} |
  {kind:'chart',style:'bar'|'line',label:string,values:number[]} |
  {kind:'timeline',items:{label:string,body:string}[]} | {kind:'empty',message:string} |
  {kind:'alert',level:'info'|'success'|'warning'|'error',message:string} |
  {kind:'badge',label:string} | {kind:'progress',percent:number} |
  {kind:'list',items:string[]} | {kind:'tree',items:{depth:number,label:string}[]} |
  /** Local scratch cells in workspace.tasks.items or plugin.detail.sections. No submission. */
  {kind:'tablePreview',columns:string[],rows:string[][]} |
  {kind:'table',columns:string[],rows:string[][]} | {kind:'disclosure',summary:string,body:string};
export type UiComponent = LiveComponent |
  /** Static count groups with local filtering and paging. */
  {kind:'pivotTable',columns:string[],rows:string[][]} | UiControl | {kind:'form',fields:UiControl[]} |
  {kind:'tabs'|'segmented',items:{label:string,body:string}[]} | {kind:'buttons',items:{label:string,target:string}[]};
export type LifecycleKind = 'session.opened'|'session.closed'|'session.archived'|'session.modelChanged'|
  'project.opened'|'turn.started'|'turn.completed'|'turn.failed'|'turn.stopped'|'tool.started'|
  'tool.completed'|'context.compacted'|'file.saved'|'git.changed'|'workspace.idle';
export type LifecycleEvent = {type:'hostState',field:'lifecycle',value:{events:Array<{seq:number,kind:LifecycleKind,turnId?:string,toolId?:string,subagentId?:string}|{seq:number,kind:'job.status',jobId:string,status:'running'|'completed'|'failed'|'cancelled'|'timeout'|'paused'|'interrupted'}>,dropped:number}};
export type UiActionTarget =
  {kind:'toolSnapshot',path:string,text:string,truncated:boolean} |
  {kind:'form',fields:Record<string,string|boolean>} | {kind:'outlet',instance:string|null} |
  {kind:'draftAttachment',name:string,index:number} | {kind:'queueItem'} |
  {kind:'session',id:string} | {kind:'composer'} | {kind:'draftSelection',start:number,end:number,text:string,revision:number} |
  {kind:'tool',callId:string,name:string,status:string} | {kind:'turn',row:string,calls:number,failed:number,files:number} |
  {kind:'search',id:string} |
  {kind:'file',path:string,directory:boolean} | {kind:'editor'|'markdown',path:string} |
  {kind:'editorSelection',path:string,start:number,end:number,text:string} |
  {kind:'git'} | {kind:'diff',path:string,staged:boolean,hunk:number|null} |
  {kind:'message',role:'user'|'assistant'|'goal',row:string} | {kind:'selection',row:string,text:string} |
  {kind:'code',row:string,index:number,language:string,text:string} |
  {kind:'activity',calls:number,thoughts:number,running:number,failed:number} |
  (UiAttachmentReference & ({kind:'attachment',name:string,index:number,mime:string} |
    {kind:'image',name:string,index:number,width:number,height:number}));
/** Only a fresh local editor click with a separate offer grant can include editorReference. */
export type UiActionInvocation = {action:string,slot:string,context:UiActionTarget,editorReference?:string,cardReference?:string};
/** Half-open UTF-8 byte offsets into the original document, never JS string indexes. */
export type EditorSpan = {start:number,end:number};
/** Omit path for the bound document. expected must match the original range exactly. */
export type EditorEdit = {path?:string,range:EditorSpan,expected:string,text:string};
/** Language identifiers accepted by the host for plain-text editor suggestions. */
export type EditorLanguage = 'rust'|'python'|'javascript'|'typescript'|'json'|'markdown'|'text';
/** An inert alternative. Navigation and changes always require a separate host interaction. */
export type EditorItem = {title:string,detail?:string,range?:EditorSpan,text?:string,language?:EditorLanguage} & (
  {kind:'formatting'|'completion'|'inlineCompletion'|'quickFix'|'rename',edits:EditorEdit[],path?:never,style?:never} |
  {edits?:never} & (
    {kind:'hover'|'inlayHint'|'codeLens'|'fold',range:EditorSpan,path?:never,style?:never} |
    {kind:'diagnostic',range:EditorSpan,path?:never,style?:'error'|'warning'|'info'} |
    {kind:'semanticToken',range:EditorSpan,path?:never,style?:'keyword'|'string'|'comment'|'number'|'type'|'function'} |
    {kind:'definition'|'references'|'documentSymbol'|'workspaceSymbol'|'documentLink',range:EditorSpan,path?:string,style?:never} |
    {kind:'diff'|'virtualDocument',text:string,path?:string,style?:never} |
    {kind:'fileIcon',path:string,style:'file'|'code'|'book'|'test'|'image'|'config'} |
    {kind:'language',language:EditorLanguage,path?:string,style?:'spaces2'|'spaces4'|'tabs'}
  )
);
/** Single-use reference and 1–32 suggestions, up to 64 KiB of JSON in total. */
export type EditorOffer = {reference:string,items:EditorItem[]};
export type UiPresentation = {id:string,instance?:string,label?:string,visible?:boolean,component?:LiveComponent,icon?:'clock'|'workflow'|'chartColumn',results?:Array<{id:string,title:string,detail?:string,category?:string,icon?:'clock'|'workflow'|'chartColumn'}>};
export type UiChangeReceipt = {count:number,revision:number};
/** Host controls only. Independent workspaces have no panel RPC client. */
export type NativeWorkspaceGrants = {
  'desktop.workspace.launch': never;
  'desktop.workspace.terminal': never;
  'desktop.workspace.follow': never;
  'desktop.workspace.review': never;
  'desktop.workspace.context': never;
  'desktop.workspace.recovery': never;
};
export type ProjectOperations = import('./scoped-data.mjs').ScopedDataOperations & {
  /** Requires its own grant. Returns null when no invocation is pending. */
  'desktop.takeUiAction': [NoArgs,UiActionInvocation|null];
  /** One gesture, one declared card kind, a bounded sequence of transient revisions. */
  'desktop.publishMessageCard': [{reference:string,id:string,expectedRevision:number,component:Extract<LiveComponent,{kind:'table'|'list'|'tree'|'chart'|'timeline'}>},{revision:number}];
  /** Local project panels only. The count acknowledges presentation, never application. */
  'desktop.offerEditorServices': [EditorOffer,{offered:number}];
  /** Atomically replace this panel's own presentation overrides and local search results. */
  'desktop.setUiItems': [{items:UiPresentation[]},{count:number}];
  /** Incremental updates are local to this mount or project script. Start at revision zero. */
  'desktop.patchUiItems': [{expectedRevision:number,items:UiPresentation[]},UiChangeReceipt];
  'desktop.removeUiItems': [{expectedRevision:number,items:Array<{id:string,instance?:string}>},UiChangeReceipt];
  'desktop.clearUiItems': [{expectedRevision:number},UiChangeReceipt];
  'desktop.listUiGroups': [NoArgs,{nodeId:string,groups:Array<{id:string,sessionIds:string[]}>,sessionIds:string[],truncated:boolean}];
  /** Only the caller's own publication, with no item contents. */
  'desktop.getUiRevision': [NoArgs,UiChangeReceipt];
  /** Acknowledges presentation of a native prompt. No execution or navigation guarantee. */
  'desktop.locateSearchResult': [{reference:string},{accepted:true}];
  /** The host appends only after an explicit user preview and confirmation. */
  'desktop.offerContext': [{items:Array<{id:string,title:string,text:string,tokens?:number}>},{offered:number}];
  'desktop.takeSearchResult': [{reference:string},{kind:'session'|'project'|'command'|'plugin'}|null];
  'desktop.observeCorrelated': [{subscribe:boolean},{subscribed:boolean}];
  /** A separate grant. The reference expires with the invocation or when the panel closes. */
  'desktop.readUiAttachment': [{reference:string,offset:number},{base64:string,next:number,done:boolean}];
  'desktop.takeSlashCommand': [NoArgs,SlashInvocation|null];
  'desktop.insertDraft': [{text:string},{inserted:true}];
  'desktop.setUiControls': [{expected?:string,items:{id:string,label:string}[]},{count:number,registration:string}];
  'desktop.setComposerCompletions': [{items:{token:string,description?:string}[]},{count:number}];
  'desktop.setProjectEntries': [{items:{id:string,title:string}[]},{count:number}];
  'desktop.listProjectModels': [NoArgs,{models:Model[],truncated:boolean}];
  'desktop.openProjectSession': [{key:string,title:string,tools:'none'|'read'|'edit',model?:Model,draft?:string,onlyIfEmpty?:boolean},{opened:true,inserted:boolean}];
  'desktop.runtime.metrics': [NoArgs,{calls:number,errors:number,totalUs:number,peakUs:number,recent:{sequence:number,operation:string,elapsedUs:number,success:boolean}[]}];
  'desktop.runtime.status': [NoArgs,{running:boolean,stopped:boolean,failures:number,services:Record<string,string>}];
  'desktop.runtime.bindProject': [NoArgs,{bound:true}];
  'desktop.runtime.unbindProject': [NoArgs,{released:boolean}];
  'desktop.runtime.projectStatus': [NoArgs,{bound:boolean,logs:string[]}];
  'desktop.runtime.start': [NoArgs,null];
  'desktop.runtime.stop': [NoArgs,null];
  'desktop.runtime.reload': [NoArgs,null];
  'desktop.runtime.logs': [NoArgs,string[]];
  'desktop.runtime.message': [{input:unknown},unknown];
  'desktop.readToolDefinitionUsage': [NoArgs,{sessionId:string,count:number|null,estimatedTokens:number|null}];
  'desktop.readExtensionHistory': [{extension:string,watch?:boolean,startMs?:number,endMs?:number,after?:number,sinceMs?:number,cursor?:{at:number,id:number,revision:number}},{collection:{history:boolean,context:boolean}|null,available:boolean,revision:number,rows:{id:number,timestamp:number,sessionId:string,value:unknown}[],nextCursor:{at:number,id:number,revision:number}|null}];
  'desktop.setExtensionCollection': [{extension:string,history:boolean,context:boolean},{stored:true}];
  'desktop.readExtensionSnapshot': [{extension:string},{sessionId:string,value:unknown|null}];
  'desktop.storage.get': [{scope?:'panel',key:string},{found:true,value:unknown}|{found:false,value:null}];
  'desktop.storage.set': [{scope?:'panel',key:string,value:unknown},{stored:true}];
  'desktop.storage.delete': [{scope?:'panel',key:string},{deleted:boolean}];
  /** Local, content-free events from this mount only. */
  'desktop.observeLifecycle': [{subscribe:boolean},{subscribed:boolean}];
  'desktop.observeContext': Observe<'context',null|{sessionId:string,local:boolean,tokens:number|null,window:number|null,percent:number|null,threshold:number|null,estimated:boolean}>;
  'desktop.observeSession': Observe<'session',null|{id:string,projectId:string|null,title:string,activity:SessionState['activity'],archived:boolean}>;
  'desktop.observeWorkspace': Observe<'workspace',{connected:boolean,local?:boolean,nodeId:string|null,project:null|{id:string,name:string},projectAction?:string|null,projectEntry?:null|{id:string,sequence:number}}>;
  'desktop.observeChat': Observe<'chat',null|{messages:{id:string,role:'user'|'assistant',text:string}[]}>;
  'desktop.observeInput': Observe<'input',{text:string,truncated:boolean}>;
  'desktop.observeTheme': Observe<'theme',Omit<Extract<HostEvent,{type:'theme'}>,'type'>>;
  'desktop.usageNodes': [NoArgs,{id:string,name:string}[]];
  'desktop.queryUsage': [UsageRange & {nodeId:string,ranges?:UsageRange[]},UsageFlags & {
    sessions:(UsageRow & {projectId:string,requests:number})[],buckets?:(UsageRange & UsageMetrics & {requests:number})[]
  }];
  'desktop.queryUsageEntries': [UsageRange & {nodeId:string,cursor?:string|null,limit?:number},UsageFlags & {
    nodeId:string,entries:(UsageRow & UsageKey & {timestamp:number})[],removed:UsageKey[],nextCursor:string,hasMore:boolean,reset:boolean
  }];
  'desktop.readSessionTrace': [{cursor?:TraceCursor},{messages:unknown[],nextCursor:TraceCursor|null,olderUnavailable:boolean}];
  'desktop.readLangfuseTrace': [{type:'traces',cursor?:LangfuseCursor}|{type:'observations',traceId:string,cursor?:LangfuseCursor}|{type:'detail',traceId:string,observationId:string},{rows:unknown[],nextCursor:LangfuseCursor|null}];
  'desktop.browser.observe': [BrowserRequest<'info'>,Record<string,unknown>];
  /** Requires a fresh browser.selection.actions click and a separate local grant. */
  'desktop.browser.selection': [NoArgs,{status:'text',id:number,text:string,truncated:boolean}];
  'desktop.browser.read': [BrowserRequest<'read_text'|'elements'|'wait_for'>,Record<string,unknown>];
  'desktop.browser.interact': [BrowserRequest<'focus'|'fill'|'select_option'|'set_checked'|'click'|'click_element'|'scroll'|'scroll_into_view'|'submit'|'press'|'hover'|'drag'>,Record<string,unknown>];
  'desktop.browser.navigate': [BrowserRequest<'navigate'|'reload'>,Record<string,unknown>];
  'desktop.browser.capture': [BrowserRequest<'screenshot'>,{width:number,height:number,previewWidth:number,previewHeight:number,image:{data:string}}];
  'desktop.browser.upload': [BrowserRequest<'upload_file'|'upload_image'|'upload_status'>,Record<string,unknown>];
  'desktop.browser.download': [BrowserRequest<'download'|'download_status'>,Record<string,unknown>];
  'desktop.capabilities.get': [Partial<SessionHandle>,PanelCapabilities];
  'desktop.tools.list': [SessionHandle,ToolCatalog];
  'desktop.tools.call': [ToolInvocation,{callId:string}];
  'desktop.tools.status': [ToolLookup,ToolStatus];
  'desktop.tools.cancel': [SessionHandle & {callId:string},{requested:boolean}];
  /** Local, separately granted saved model information. Missing settings remain null. */
  'desktop.models.capabilities': [NoArgs,{models:(Model & {text:boolean|null,reasoning:boolean|null,contextWindow:number|null,maxTokens:number|null})[],revision:string,truncated:boolean}];
  'desktop.models.list': [NoArgs,{models:Model[],revision:string,truncated:boolean}];
  'desktop.models.stream': [{revision:string,model:Model,prompt:string,maxOutputTokens:number,maxTotalTokens:number,maxCostMicros?:number},{stream:string}];
  'desktop.models.read': [{stream:string,offset:number},{delta:string,offset:number,done:boolean,error:string|null,usage:null|{inputTokens:number,outputTokens:number,costMicros:number|null}}];
  'desktop.models.cancel': [{stream:string},{cancelled:true}];
  'desktop.secrets.request': [{alias:string,url:string},{stored:true}];
  'desktop.secrets.use': [{alias:string,url:string},{status:number}];
  'desktop.secrets.revoke': [{alias:string,url:string},{revoked:true}];
  'desktop.config.schema': [NoArgs,{fields:Record<string,PluginSetting>}];
  'desktop.config.get': [NoArgs,{values:Record<string,boolean|number|string|{alias:string,url:string}>,revision:number}];
  'desktop.config.set': [{revision:number,values:Record<string,boolean|number|string>},{revision:number}];
  'desktop.config.reset': [{revision:number},{revision:number}];
  'desktop.state.get': [{key:string},StateValue];
  'desktop.state.set': [{revision:number,key:string,value:unknown},{revision:number}];
  'desktop.state.transaction': [{revision:number,values:Record<string,unknown>,remove?:string[]},{revision:number}];
  'desktop.checkpoints.save': [{revision:number,key:string,value:unknown},{revision:number}];
  'desktop.checkpoints.restore': [{key:string},StateValue];
  'desktop.jobs.pause': [{id:string},{requested:true}];
  'desktop.jobs.progress': [{id:string},JobReceipt];
  'desktop.jobs.archive': [{id:string},JobReceipt];
  'desktop.jobs.delete': [{id:string},{deleted:true}];
  'desktop.jobs.prune': [{keep:number},{removed:number}];
  'desktop.jobs.subscribe': [{id:string},{subscription:string}];
  /** Separate local project grants. Every mutation also requires native confirmation. */
  'desktop.workflow.list': [NoArgs,{runs:WorkflowReceipt[]}];
  'desktop.workflow.create': [NumericPlan,WorkflowReceipt];
  'desktop.workflow.advance': [WorkflowExpected & {single:boolean},WorkflowReceipt];
  'desktop.workflow.confirm': [{expected:WorkflowExpected,value:number},WorkflowReceipt];
  'desktop.workflow.cancel': [WorkflowExpected,WorkflowReceipt];
  'desktop.workflow.remove': [WorkflowExpected,{removed:true}];
  'desktop.jobs.create': [{requestId:string,task:JobTask},JobReceipt];
  'desktop.jobs.get': [{id:string},JobReceipt & {task:JobTask,checkpoint:unknown,result:unknown}];
  'desktop.jobs.list': [NoArgs,{jobs:JobReceipt[]}];
  'desktop.jobs.cancel': [{id:string},{requested:boolean}];
  'desktop.jobs.retry': [{id:string,attempt:number,task:JobTask},JobReceipt];
  'desktop.jobs.resume': [{id:string,attempt:number,task:JobTask},JobReceipt];
  'desktop.workspaces.create': [{base?:string},{workspace:string,base:string,branch:string}];
  'desktop.workspaces.list': [NoArgs,{workspaces:{workspace:string,present:boolean}[]}];
  'desktop.workspaces.inspect': [{workspace:string},{base:string,head:string,projectHead:string,clean:boolean,bound:boolean,canFastForward:boolean}];
  'desktop.workspaces.diff': [{workspace:string,offset?:number},TextPage & {projectHead:string}];
  'desktop.workspaces.apply': [{workspace:string,expectedHead:string,sha256:string},{applied:true,sha256:string}];
  'desktop.workspaces.merge': [{workspace:string,expectedHead:string,commit:string},{merged:true,head:string}];
  'desktop.workspaces.session': [{workspace:string,tools:'none'|'read'|'edit'},SessionHandle];
  'desktop.workspaces.remove': [{workspace:string},{removed:true,branch:string}];
  'desktop.sessions.list': [{offset?:number},{sessions:(SessionMetadata & {reference:string})[],nextOffset:number|null}];
  'desktop.sessions.get': [SessionHandle,SessionMetadata];
  'desktop.sessions.attach': [{reference:string},SessionHandle];
  'desktop.sessions.resume': [{reference:string},SessionHandle];
  'desktop.sessions.fork': [SessionHandle & {title:string},SessionHandle];
  'desktop.sessions.history': [SessionHandle & {limit:number},{messages:{role:'user'|'assistant',text:string}[],truncated:boolean}];
  'desktop.sessions.configure': [SessionHandle & {model:Model},{model:Model}];
  'desktop.sessions.archive': [SessionHandle,{archived:true}];
  'desktop.sessions.acquire': [SessionHandle & {seconds:number},{acquired:true,seconds:number}];
  'desktop.sessions.releaseControl': [SessionHandle,{released:boolean}];
  'desktop.sessions.create': [{tools:'none'|'read'|'edit'},SessionHandle];
  'desktop.sessions.release': [SessionHandle,{released:boolean}];
  'desktop.sessions.open': [Record<string,never>,SessionHandle];
  'desktop.sessions.observe': [SessionHandle,SessionState];
  'desktop.resources.list': [SessionHandle,{resources:{resource:InstalledResource,active:boolean}[],revision:number|null,readiness:SessionResources['readiness'],truncated:boolean}];
  'desktop.resources.resolve': [SessionHandle & {dependencies:ResourceDependency[]},{resources:InstalledResource[]}];
  'desktop.resources.apply': [SessionHandle & {expectedRevision:number,resources:InstalledResource[]},{revision:number,applied:true}];
  'desktop.sessions.resources': [SessionHandle,SessionResources];
  'desktop.sessions.send': [SessionHandle & {text:string},{accepted:true,runId:string|null}];
  'desktop.sessions.steer': [RunInput,QueueReceipt<'steer'>];
  'desktop.sessions.followUp': [RunInput,QueueReceipt<'followUp'>];
  'desktop.sessions.stop': [SessionHandle & {runId:string},{requested:true,runId:string}];
  'desktop.events.subscribe': [SubscribeArgs,Subscription];
  'desktop.events.tools': [SubscribeArgs,Subscription];
  'desktop.events.assistant': [SubscribeArgs,Subscription];
  'desktop.events.compaction': [SubscribeArgs,Subscription];
  'desktop.events.files': [{directory:string},{subscription:string}];
  'desktop.events.git': [NoArgs,{subscription:string}];
  'desktop.events.turns': [SubscribeArgs,Subscription];
  'desktop.events.unsubscribe': [{subscription:string},{removed:boolean}];
  'desktop.files.list': [{path:string,cursor?:string}, {path:string,entries:{name:string,path:string,kind:string,size:number}[],pagination?:{complete:boolean,nextCursor?:string}}];
  'desktop.files.read': [{path:string,offset?:number},TextPage];
  'desktop.files.search': [{mode:'fileName'|'text',directory:string,query:string},{hits:{path:string,line:number|null,preview:string}[],truncated:boolean}];
  'desktop.files.save': [{path:string,expectedSha256:string,content:string},{saved:true,sha256:string}];
  'desktop.git.status': [{offset?:number},{isRepository:boolean,branch:string|null,files:{path:string,originalPath:string|null,status:string,staged:boolean,unstaged:boolean}[],nextOffset:number|null}];
  'desktop.git.diff': [{path:string,staged:boolean,offset?:number},TextPage];
  'desktop.git.history': [{path:string},{entries:{path:string,previousPath:string|null,commit:{id:string,subject:string,author:string,date:string}}[],truncated:boolean}];
  'desktop.tasks.run': [{suite:'git'|'cargo'|'npm'|'python'},{id:string,status:'running'}];
  'desktop.tasks.status': [Record<string,never>,TaskState];
  'desktop.agent.run': [{model:Model,prompt:string},{text:string,truncated:boolean}];
  'desktop.network.get': [{url:string},{status:number,text:string}];
  'desktop.notify': [{text:string},{shown:boolean}];
  'desktop.observeTools': [{subscribe:boolean},{field:'tools',subscribed:boolean,value:null|{tools:{name:string,id:string,status:string}[]}}];
};
// Retain the capability map for helpers without adding a runtime property.
declare const projectActions:unique symbol;
/** Supply the action IDs and capability names declared in your component.json. */
export type ProjectClient<A extends Record<string,keyof ProjectOperations>> = Omit<PanelClient,'call'> & {
  readonly [projectActions]?:A;
  call<K extends keyof A & string>(action:K,args:ProjectOperations[A[K]][0],timeoutMs?:number):Promise<ProjectOperations[A[K]][1]>;
};
export function streamText(panel:PanelClient,actions:{stream:string,read:string,cancel:string},input:ProjectOperations['desktop.models.stream'][0],signal?:AbortSignal):AsyncGenerator<ProjectOperations['desktop.models.read'][1],void,void>;

/** Replace this mounted panel's desktop automation buttons. The returned function withdraws only this registration. */
export function registerUiButtons(client:Pick<PanelClient,'call'|'onEvent'>, action:string,
  buttons:ReadonlyArray<{id:string,label:string,onClick:()=>void}>): Promise<()=>Promise<void>>;

/** Plain JSON shared by migration state and device service payloads. */
export type ClientJson = null|boolean|number|string|ClientJson[]|{[key:string]:ClientJson};
/** Each step mutates only the listed keys, advancing from its zero-based index. */
export type StateMigration = {
  keys:readonly string[],versionKey:string,
  steps:ReadonlyArray<(draft:Record<string,ClientJson>)=>void|Promise<void>>,
  verify?:(saved:Readonly<Record<string,ClientJson>>)=>boolean|Promise<boolean>
};
/** Migrate only imported data in the current namespace. Check failures before retrying. */
export function migrateState<G extends string,T extends string>(panel:NoInfer<{
  readonly [projectActions]?:Record<G,'desktop.state.get'> & Record<T,'desktop.state.transaction'>;
  call(action:G,args:ProjectOperations['desktop.state.get'][0]):Promise<StateValue>;
  call(action:T,args:ProjectOperations['desktop.state.transaction'][0]):Promise<{revision:number}>;
}>, actions:{get:G,transaction:T}, migration:StateMigration):Promise<{changed:boolean,version:number,revision:number}>;
/** Host errors are intentionally opaque. Neither failure nor mismatch is retried. */
export type DiscoveryFailure = {ok:false,code:'unsupported'|'invalidRequest'|'discoveryFailed'|'invalidCatalog'};
/** Device-worker helpers always rediscover before calling an exact version. */
export interface ServiceClient {
  discover(provider:string):DiscoveryFailure|{ok:true,services:Readonly<Record<string,string>>};
  call(provider:string,name:string,version:string,input:ClientJson):DiscoveryFailure|
    {ok:false,code:'versionMismatch',available:string}|{ok:false,code:'missingService'|'callFailed'}|{ok:true,value:ClientJson};
}
/** Supply the device worker's work object. No panel or project capability is added. */
export function createServiceClient(worker:{readonly services?:{
  discover(provider:string):Record<string,string>;
  call(provider:string,name:string,version:string,input:ClientJson):ClientJson;
}}):ServiceClient;
