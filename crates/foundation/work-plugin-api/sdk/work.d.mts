export type HostEvent = {type:'theme', id:string, mode:'dark'|'light', values:Record<string,string>} |
  {type:'hostState', field:string, value:unknown};
export interface PanelClient {
  call<T=unknown>(action:string, args?:object, timeoutMs?:number):Promise<T>;
  onEvent(listener:(event:HostEvent)=>void):()=>void;
  close():void;
}
export function createClient(port:MessagePort):PanelClient;
declare global {interface WindowEventMap {'work-ready':CustomEvent<PanelClient>}}

export type TextPage = {content:string, sha256:string, nextOffset:number|null};
export type Model = {provider:string, id:string};
export type TaskState = {status:'idle'} | {status:'running'|'interrupted', id:string} |
  {status:'passed'|'failed'|'timeout'|'error', id:string, code:number|null, log:string};
export type SessionHandle = {handle:string};
export type SessionState = {activity:'inactive'|'running'|'awaitingApproval'|'unknown'|null,cursor:number,runId:string|null};
export type SessionResources = {
  readiness:'legacy'|'verified'|'closed'|'applying'|'blocked'|'unknown',executable:boolean|null,
  tools:string[]|null,skills:string[]|null,extensions:string[]|null,truncated:boolean
};
export type SessionEvent = {type:'hostState',field:'sessionEvent',value:SessionHandle & {
  subscription:string,
  event:{kind:'agent_start'|'agent_end'|'agent_settled',cursor:number,runId:string|null}|{kind:'reset'}
}};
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
  session:null|{send:boolean,stop:boolean},limits:{handles:number,subscriptions:number,pendingTools:number}
};
export type ProjectOperations = {
  'desktop.capabilities.get': [Partial<SessionHandle>,PanelCapabilities];
  'desktop.tools.list': [SessionHandle,ToolCatalog];
  'desktop.tools.call': [ToolInvocation,{callId:string}];
  'desktop.tools.status': [ToolLookup,ToolStatus];
  'desktop.tools.cancel': [SessionHandle & {callId:string},{requested:boolean}];
  'desktop.sessions.create': [{tools:'none'|'read'|'edit'},SessionHandle];
  'desktop.sessions.open': [Record<string,never>,SessionHandle];
  'desktop.sessions.observe': [SessionHandle,SessionState];
  'desktop.sessions.resources': [SessionHandle,SessionResources];
  'desktop.sessions.send': [SessionHandle & {text:string},{accepted:true,runId:string|null}];
  'desktop.sessions.stop': [SessionHandle & {runId:string},{requested:true,runId:string}];
  'desktop.events.subscribe': [SessionHandle & {after?:number},{subscription:string,cursor:number}];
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
/** Supply the action IDs and capability names declared in your component.json. */
export type ProjectClient<A extends Record<string,keyof ProjectOperations>> = Omit<PanelClient,'call'> & {
  call<K extends keyof A & string>(action:K,args:ProjectOperations[A[K]][0],timeoutMs?:number):Promise<ProjectOperations[A[K]][1]>;
};
