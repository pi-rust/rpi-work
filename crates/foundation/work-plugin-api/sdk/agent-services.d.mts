/// <reference path="./background.d.ts" />
/** Synchronous values with finite numbers and strings of at most 4096 UTF-16 units. */
export type AgentValue = string | number | boolean;
/** The registered service name is the capability identifier. */
export interface AgentShape {
  name:string;
  input:'string'|'number'|'boolean';
  output:'string'|'number'|'boolean';
}
/** Trusted local candidate. Versions use the host's semver requirement syntax. */
export interface AgentCandidate extends AgentShape { provider:string; versions:string; optional?:boolean }
/** Visible metadata only. Never a transferable binding. */
export type AgentDescriptor = Readonly<AgentShape & {provider:string; version:string}>;
/** Omit from for the shared root input. Otherwise name an earlier task. */
export interface AgentTask { id:string; name:string; provider?:string; from?:string }
/** Per-attempt receipt without payloads or host errors. */
export type AgentReceipt = Readonly<AgentDescriptor & {id:string; outcome:'completed'|'cancelled'|'failed'}>;
/** Single-use plan with no automatic execution or retries. */
export interface AgentRun {
  readonly status:'ready'|'running'|'completed'|'cancelled'|'failed';
  readonly receipts:readonly AgentReceipt[];
  /** Dispatch the next operation. Only a completed attempt returns a value. */
  step():Readonly<{receipt:AgentReceipt; value?:AgentValue}>;
  /** Drop pending inputs and suppress any late result. */
  cancel():void;
}
/** Snapshot scoped to the current worker and its negotiated registrations. */
export interface AgentDirectory {
  /** Match a substring of provider/name, ignoring ASCII case. */
  search(query?:string):readonly AgentDescriptor[];
  /** Exact lookup within this snapshot. */
  lookup(provider:string, name:string):AgentDescriptor|null;
  /** Validate a topologically ordered template and reserve one unit per call. */
  plan(template:readonly AgentTask[], input:AgentValue, budget:number):AgentRun;
  /** Bind a string-to-boolean service to the workflow reviewAgent effect. */
  review(provider:string, name:string):Readonly<{
    target:string; invoke:(text:string,signal:{readonly aborted:boolean})=>boolean;
  }>;
  /** Invalidate local plans and release handles. */
  close():void;
}
type AgentWorker = Pick<WorkBackground,'services'>;
/** Register a typed capability and return the host's withdrawal function. */
export function registerAgent<const S extends AgentShape>(worker:AgentWorker, spec:S & {version:string},
  handler:(input:WorkerValues[S['input']],caller:string)=>WorkerValues[S['output']]):()=>void;
/** Resolve 1–16 allowlisted pairs. Authorization failures reject the entire batch. */
export function resolveAgents(worker:AgentWorker, candidates:readonly AgentCandidate[]):AgentDirectory;
