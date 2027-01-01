/** Import these types only. The host provides the work object to background/project.js. */
import type {ProjectOperations,ProjectEvent,SessionEvent,ToolResultEvent,LifecycleEvent} from './work.mjs';
type Group = 'sessions'|'tools'|'models'|'state'|'checkpoints'|'config'|'files'|'git'|'network'|
  'jobs'|'workspaces'|'resources'|'secrets'|'events'|'tasks'|'agent';
type WorkerOperations = ProjectOperations & {
  'desktop.schedules.summary': [Record<string,never>,{total:number,enabled:number,active:number,nextAt:string|null,latest:{at:string,status:string}|null}];
  'desktop.receiveUiAction': [{subscribe:boolean,track?:false}|{subscribe:true,track:true},{subscribed:boolean}];
  'desktop.reportUiAction': [WorkerUiActionReport,{accepted:true}];
};
/** A user click on this plugin's runWorker contribution. No panel data or submission fields. */
export type WorkerUiActionEvent = {type:'hostState',field:'uiAction',value:{action:string,slot:string,instance:string|null,invocationId?:string}};
/** Cooperative cancellation request. Confirm with cancelled only after stopping. */
export type WorkerUiActionCancelEvent = {type:'hostState',field:'uiActionCancel',value:{invocationId:string}};
/** Requires track:true and independent report permission. Progress is an increasing integer from 0 to 100. */
export type WorkerUiActionReport = {invocationId:string} & (
  {status:'progress',progress:number}|{status:'completed'|'failed'|'cancelled',progress?:never}
);
export type HostAction = 'desktop.getUiRevision'|'desktop.schedules.summary'|'desktop.setUiItems'|'desktop.patchUiItems'|'desktop.removeUiItems'|'desktop.clearUiItems'|'desktop.observeCorrelated'|'desktop.observeLifecycle'|'desktop.receiveUiAction'|'desktop.reportUiAction' | Exclude<Extract<keyof ProjectOperations,`desktop.${Group}.${string}`>,'desktop.sessions.open'|'desktop.models.capabilities'>;
type Args<A extends HostAction> = WorkerOperations[A][0];
type Output<A extends HostAction> = WorkerOperations[A][1];
type Method<A extends HostAction> = A extends 'desktop.tools.call' ?
  (name:string,args:Args<A>)=>Promise<Output<A>> : (args:Args<A>)=>Promise<Output<A>>;
type Commands<G extends Group> = {
  readonly [A in HostAction as A extends `desktop.${G}.${infer Name}` ? Name : never]?:Method<A>
};
export interface ProjectSignal {
  readonly aborted:boolean;
  throwIfAborted():void;
  addEventListener(type:'abort',listener:()=>void):void;
  removeEventListener(type:'abort',listener:()=>void):void;
}
export type ProjectContext = {
  readonly id:string;
  readonly capabilities:readonly HostAction[];
  readonly signal:ProjectSignal;
  call<A extends Exclude<HostAction,'desktop.tools.call'>>(action:A,args:Args<A>):Promise<Output<A>>;
  sleep(ms:number):Promise<void>;
  log(message:string):void;
  onEvent(handler:(event:ProjectEvent|SessionEvent|ToolResultEvent|LifecycleEvent|WorkerUiActionEvent|WorkerUiActionCancelEvent)=>void|Promise<void>):()=>boolean;
} & {readonly [G in Group]:Commands<G>} & {
  readonly models:{streamText?:(args:Args<'desktop.models.stream'>)=>AsyncGenerator<Output<'desktop.models.read'>,void,void>};
};
export interface ProjectWorker {
  on(name:'activate'|'dispose',handler:(ctx:ProjectContext)=>void|Promise<void>):void;
}
