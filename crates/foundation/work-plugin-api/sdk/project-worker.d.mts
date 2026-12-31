/** Import these types only. The host provides the work object to background/project.js. */
import type {ProjectOperations,ProjectEvent,SessionEvent,ToolResultEvent,LifecycleEvent} from './work.mjs';
type Group = 'sessions'|'tools'|'models'|'state'|'checkpoints'|'config'|'files'|'git'|'network'|
  'jobs'|'workspaces'|'resources'|'secrets'|'events'|'tasks'|'agent';
type WorkerOperations = ProjectOperations & {
  'desktop.receiveUiAction': [{subscribe:boolean},{subscribed:boolean}];
};
/** A user click on this plugin's runWorker contribution. No panel data or submission fields. */
export type WorkerUiActionEvent = {type:'hostState',field:'uiAction',value:{action:string,slot:string,instance:string|null}};
export type HostAction = 'desktop.setUiItems'|'desktop.observeLifecycle'|'desktop.receiveUiAction' | Exclude<Extract<keyof ProjectOperations,`desktop.${Group}.${string}`>,'desktop.sessions.open'>;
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
  onEvent(handler:(event:ProjectEvent|SessionEvent|ToolResultEvent|LifecycleEvent|WorkerUiActionEvent)=>void|Promise<void>):()=>boolean;
} & {readonly [G in Group]:Commands<G>} & {
  readonly models:{streamText?:(args:Args<'desktop.models.stream'>)=>AsyncGenerator<Output<'desktop.models.read'>,void,void>};
};
export interface ProjectWorker {
  on(name:'activate'|'dispose',handler:(ctx:ProjectContext)=>void|Promise<void>):void;
}
