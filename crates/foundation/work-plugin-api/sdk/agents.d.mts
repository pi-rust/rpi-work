/** Fixed protocol 1 ceilings for local validation and UI controls. */
export declare const agentLimits:Readonly<{
  tasks:number; roles:number; agents:number; steps:number; fields:number; parallel:number;
  text:number; note:number; units:number; priority:number; score:number;
}>;
/** Protocol 1 supports closed, non-empty records with required scalar fields. */
export type AgentSchema = Readonly<Record<string, 'string' | 'integer' | 'boolean'>>;
/** Frozen input or output matching a schema. Integers must be safe integers. */
export type AgentData<S extends AgentSchema> = {
  readonly [K in keyof S]: {string:string, integer:number, boolean:boolean}[S[K]]
};
/** Binding tokens, including unique connection and authorization generations. */
export type AgentBinding = Readonly<{
  node:string; project:string; session:string; plugin:string; instance:string; connection:string; grant:string;
}>;
/** Exact major.minor.patch, role, bounds and per-step approval policy. */
export interface AgentDefinition<I extends AgentSchema = AgentSchema, O extends AgentSchema = AgentSchema> {
  readonly protocol:1;
  readonly id:string;
  readonly version:string;
  readonly role:string;
  readonly description:string;
  readonly units:number;
  readonly approval:boolean;
  readonly input:I;
  readonly output:O;
}
declare const registration:unique symbol;
/** Identity checked by the issuing registry. A copied description is not executable. */
export type RegisteredAgent<I extends AgentSchema = AgentSchema, O extends AgentSchema = AgentSchema> =
  AgentDefinition<I,O> & {readonly [registration]:true};
/** Pure local callable. No host, dynamic dispatcher or credentials are provided. */
export type AgentExecutor<I extends AgentSchema, O extends AgentSchema> = (
  input:AgentData<I>, context:Readonly<{
    agent:RegisteredAgent<I,O>;
    signal:AbortSignal;
    /** One bounded scratch string per role and job. Access expires on settlement. */
    memory:{read():string | undefined; write(value:string):void};
  }>
) => AgentData<O> | Promise<AgentData<O>>;
/** Synchronous, fail-closed decisions. The owner remains responsible for host permissions. */
export interface AgentQueueOptions {
  readonly binding:AgentBinding;
  readonly parallel:number;
  /** A child shares its parent's concurrency cap, never permissions or memory. */
  readonly roles:Readonly<Record<string, number | Readonly<{limit:number; parent:string}>>>;
  readonly budget:number;
  readonly isCurrent:(binding:AgentBinding) => boolean;
  readonly allow:(binding:AgentBinding, agent:RegisteredAgent,
    action:'discover'|'execute'|'approve'|'takeOver'|'rate') => boolean;
  /** Coalesced notification. Read a new snapshot without triggering another update. */
  readonly changed?:() => void;
}
/** The output of the last step is the result of a successful plan. */
type Last<S extends readonly AgentSchema[]> = S extends readonly [...unknown[], infer O extends AgentSchema] ? O : never;
type Replacement<S extends readonly AgentSchema[], N extends unknown[] = []> =
  S extends readonly [infer H extends AgentSchema, ...infer T extends AgentSchema[]]
    ? [step:N['length'], output:AgentData<H>] | Replacement<T,[...N,unknown]> : never;
/** Events use zero-based step indices. 'passed' marks an intermediate handoff. */
export type AgentState = 'approval'|'queued'|'running'|'manual'|'completed'|'cancelled'|'failed'|'revoked';
/** Immutable snapshot. Only approval and manual steps expose their pending input. */
export interface AgentSnapshot<O extends AgentSchema> {
  readonly id:number;
  readonly priority:number;
  readonly step:number;
  readonly agent:RegisteredAgent;
  readonly state:AgentState;
  readonly spent:number;
  readonly reserved:number;
  readonly error:'executor'|'output'|'binding'|'registration'|'denied'|'released'|undefined;
  readonly score:number|undefined;
  readonly events:readonly Readonly<{
    step:number; agentId:string; version:string; role:string; state:AgentState|'passed'; charged:number; spent:number;
  }>[];
  readonly input:AgentData<AgentSchema>|undefined;
  readonly result:AgentData<O>|undefined;
}
/** Owner's job handle. Old step indices cannot approve or replace a later step. */
export interface AgentJob<S extends readonly AgentSchema[]> {
  /** Recheck the binding and read current state. */
  read():AgentSnapshot<Last<S>>;
  /** Authorize this specific waiting step. */
  approve(step:number):void;
  /** Replace a queued or running step after approval. */
  takeOver(step:number):void;
  /** Supply checked manual output for the same step. */
  supply(...args:Replacement<S>):void;
  /** Rate a completed job once with an integer from 0 to 100. */
  rate(score:number):void;
  /** Cancel unfinished work, including a pending approval. */
  cancel():boolean;
  /** Drop a terminal job, clear its result and reclaim capacity. */
  release():boolean;
}
/** Ordered composition with exact adjacent schemas and no repeated agent IDs. */
export interface AgentPlan<I extends AgentSchema, S extends readonly AgentSchema[]> {
  /** Append one registration. The returned plan leaves the original unchanged. */
  pipe<N extends AgentSchema,O extends AgentSchema>(next:RegisteredAgent<N,O> &
    ([N, Last<S>] extends [Last<S>, N] ? unknown : never)):AgentPlan<I,[...S,O]>;
  /** Reserve all steps atomically. Higher integer priority runs first. */
  enqueue(input:AgentData<I>, options:Readonly<{priority:number; budget:number}>):AgentJob<S>;
}
/** Bounded scheduler and explicit registry owned by one plugin instance. */
export interface AgentQueue {
  /** Register one trusted function. Duplicate id/version pairs fail. */
  register<const I extends AgentSchema,const O extends AgentSchema>(
    definition:AgentDefinition<I,O>, execute:AgentExecutor<I,O>):RegisteredAgent<I,O>;
  /** Invalidate this exact registration and its dependent jobs. */
  unregister(agent:RegisteredAgent):boolean;
  /** List authorized descriptors without executor functions. */
  discover():readonly RegisteredAgent[];
  /** Resolve an exact version, checking both expected schemas. */
  lookup<const I extends AgentSchema,const O extends AgentSchema>(
    id:string, version:string, input:I, output:O):RegisteredAgent<I,O>;
  /** Begin a typed plan with a registration from this registry. */
  plan<I extends AgentSchema,O extends AgentSchema>(agent:RegisteredAgent<I,O>):AgentPlan<I,[O]>;
  /** Stop new dispatches. In-flight work may finish. */
  pause():void;
  /** Resume dispatch in this same binding. */
  resume():void;
  /** Revalidate waiting jobs and return aggregate accounting. */
  status():Readonly<{closed:boolean; paused:boolean; spent:number; reserved:number; running:number; retained:number}>;
  /** Permanently revoke all jobs and registrations. */
  close():void;
}
/** Create a protocol 1 queue. Never share its owner handle with untrusted code. */
export declare function createAgentQueue(options:AgentQueueOptions):AgentQueue;
