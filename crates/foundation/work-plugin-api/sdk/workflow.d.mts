import type {HostEvent, ProjectEvent, PanelScope} from './work.mjs';

/** Inert projections. External producers must own the trusted activation and sequence. */
export type WorkflowEvent =
  | {kind:'manual',text:string} | {kind:'timer',tick:number}
  | Extract<ProjectEvent['value']['event'],{kind:'files'|'git'}>
  | {kind:'pr.status',status:'open'|'closed'|'merged'|'draft'}
  | {kind:'test.finished'|'build.finished',status:'passed'|'failed'|'cancelled'|'timeout'}
  | {kind:'session.opened'|'session.closed'|'workspace.idle'|'network.restored'}
  | {kind:'agent.settled',failed:boolean} | {kind:'tool.completed',name:string,failed:boolean|null}
  | {kind:'budget.exceeded',spent:number,budget:number} | {kind:'data.changed',key:string,value:string}
  | {kind:'service.failed',name:string};
/** Agent Graph's bounded executor operations. */
export type Operation = 'trim'|'upper'|'lower'|'sort'|'unique'|'count'|'json' |
  {op:'pick'|'wrap',key:string} | {op:'add',by:number} | {op:'replace',find:string,with:string};
/** Optional single-purpose capabilities supplied by trusted integration code. */
export type Effect = 'notify'|'saveReport'|'checkTool'|'reviewAgent'|'publishRecord';
/** Text node referencing only its immediate dependencies. */
export interface WorkflowTask {
  id:string; role:string; needs:readonly string[]; input:string;
  when?:{from:string,equals:string}; repeat?:number; until?:string;
  schema?:Record<string,'string'|'number'|'boolean'|'integer'|'array'|'object'|'null'>;
  contains?:string; review?:boolean; effect?:Effect; delayMs?:number; timeoutMs?:number; breakpoint?:boolean;
}
/** A plan is inert and contains no callbacks or endpoint identifiers. */
export type WorkflowPlan = ({trigger:'timer',intervalMs:number} | {trigger:Exclude<WorkflowEvent['kind'],'timer'>,intervalMs?:never}) & {
  parallel:number; vars:Record<string,string>; executors:Record<string,readonly Operation[]>;
  roles:Record<string,{executor:string,template:string}>; tasks:readonly WorkflowTask[]; rollback?:boolean;
};
type Frozen<T> = {readonly [K in keyof T]:Frozen<T[K]>};
/** Validated graph with topologically sorted visual layers. */
export type WorkflowGraph = Frozen<{plan:WorkflowPlan,layers:string[][]}>;
/** Identity-bound pause ticket. Keep the actual reference for resume. */
export type Pause = Readonly<{task:string}>;
/** Immutable per-node results for immediate visual rendering. */
export type WorkflowState = Frozen<{
  status:'stopped'|'ready'|'running'|'paused'|'completed'|'failed'|'cancelled';
  run:number; pause:Pause|null; error:string|null;
  nodes:{id:string,status:'pending'|'running'|'review'|'delivering'|'done'|'skipped'|'failed'|'cancelled'|'reverted',output?:string,rounds?:number}[];
}>;
/** Approve exactly this preview, once. Only boolean true is accepted. */
export type Review = Readonly<{run:number,task:string,effect:Effect|'review',target:string,text:string}>;
/** Bind a fixed target. Verify live authority and confirm actual completion in invoke. */
export type Binding = {target:string,invoke:(text:string,signal:AbortSignal)=>boolean|Promise<boolean>};
/** Trusted mount services. Abort on revocation, navigation, disposal or reconnect. */
export type WorkflowOptions = Partial<Record<Effect,Binding>> & {
  signal:AbortSignal; isCurrent:()=>boolean;
  approve?:(request:Review,signal:AbortSignal)=>boolean|Promise<boolean>;
  onChange?:(state:WorkflowState)=>void;
};
type Emit<K> = (seq:number,event:WorkflowEvent & {kind:Exclude<K,'timer'>})=>Promise<WorkflowState>;
/** Only one activation at a time. Sequence numbers belong to the trusted producer. */
export type Activation<K extends WorkflowEvent['kind']=WorkflowEvent['kind']> = Readonly<{
  trigger:K; signal:AbortSignal;
  emit:[K] extends ['timer'] ? undefined : 'timer' extends K ? Emit<K>|undefined : Emit<K>;
  cancel():void; resume(ticket:Pause,mode?:'step'|'continue'):void; stop():void;
}>;
/** Stop is reversible. Dispose permanently invalidates the mount. */
export interface Workflow<K extends WorkflowEvent['kind']=WorkflowEvent['kind']> {
  readonly graph:WorkflowGraph; start():Activation<K>; stop():void; dispose():void; getSnapshot():WorkflowState;
}
/** Validate a detached plan including all disconnected components. */
export function inspectWorkflow(source:WorkflowPlan|string):WorkflowGraph;
/** Create a stopped engine. Missing required approvals or bindings fail closed. */
export function createWorkflow<K extends WorkflowEvent['kind']>(source:WorkflowPlan & {trigger:K},options:WorkflowOptions):Workflow<K>;
export function createWorkflow(source:string,options:WorkflowOptions):Workflow;
/** Connect a project subscription to its exact activation and release even late receipts. */
export function watchProject(activation:Activation<'files'|'git'>,adapter:{
  onEvent:(listener:(event:HostEvent)=>void)=>()=>void;
  directory?:string; files?:(directory:string)=>Promise<{subscription:string}>; git?:()=>Promise<{subscription:string}>;
  unsubscribe:(subscription:string)=>Promise<{removed:boolean}>; onDrop?:()=>void;
}):Readonly<{ready:Promise<boolean>,closed:Promise<boolean>}>;
/** Use PanelScope's runs or tools subscription and release alias with a trusted current handle. */
export function watchSession(activation:Activation<'agent.settled'|'tool.completed'>,scope:PanelScope,handle:string):Promise<boolean>;
/** The owner must dedicate one adapter and one mount exclusively to this subscription. */
export function watchLifecycle<K extends 'session.opened'|'session.closed'|'workspace.idle'>(activation:Activation<K>,adapter:{
  onEvent:(listener:(frame:HostEvent)=>void)=>()=>void;
  observe:(subscribe:boolean)=>Promise<{subscribed:boolean}>;
}):Readonly<{ready:Promise<boolean>,closed:Promise<boolean>}>;
