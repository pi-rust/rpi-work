/** Ambient API for background/main.js only. Bundle this code separately from panel modules. */
type WorkerJson = null | boolean | number | string | WorkerJson[] | {[key:string]: WorkerJson};
type WorkerReply<T> = T | Promise<T>;
type WorkerKind = 'json' | 'null' | 'number' | 'boolean' | 'string' | 'array' | 'object';
type WorkerSignature = {output?:WorkerKind} & ({input?:WorkerKind,fields?:never}|{input:'object',fields:Record<string,WorkerKind>});
/** Resolve a version range against one explicitly connected provider. */
type WorkerDependency = {
  provider: string; name: string; versions: string; optional?: boolean;
  signature: WorkerSignature & {input:WorkerKind; output:WorkerKind};
};
type WorkerValues = {
  json:WorkerJson; null:null; number:number; boolean:boolean; string:string;
  array:WorkerJson[]; object:Record<string,WorkerJson>;
};
type WorkerRequest<S extends WorkerDependency['signature']> =
  S extends {fields:infer F extends Record<string,WorkerKind>}
    ? {-readonly [K in keyof F]: WorkerValues[F[K]]} : WorkerValues[S['input']];
/** Process-local, exact registration. A revoked binding cannot be rebound implicitly. */
type WorkerBinding<S extends WorkerDependency['signature']> = {
  readonly version:string;
  call(input:WorkerRequest<S>):WorkerValues[S['output']];
};
type WorkerBindings<D extends readonly WorkerDependency[]> = {
  readonly [K in keyof D]: WorkerBinding<D[K]['signature']> | ('optional' extends keyof D[K] ? true extends D[K]['optional'] ? null : never : never)
};
type WorkerHook = 'session.created'|'session.changed'|'agent.beforeStart'|'agent.error'|
  'model.beforeRequest'|'model.afterResponse'|'tool.beforeExecute'|'tool.afterExecute'|
  'tool.result'|'turn.beforeFinish'|'context.beforeCompact'|'context.afterCompact';
interface WorkBackground {
  readonly id: string;
  on(event: 'activate'|'deactivate'|'dispose', handler: () => WorkerReply<void>): void;
  on(event:'job', handler:(step:{id:string,attempt:number,step:number,input:WorkerJson,checkpoint:WorkerJson})=>WorkerReply<{result:WorkerJson}|{checkpoint:WorkerJson}>):void;
  on(event: 'message', handler: (input:WorkerJson) => WorkerReply<WorkerJson>): void;
  log(message:string): void;
  after(ms:number, handler:()=>WorkerReply<void>): number;
  cancel(timer:number): void;
  readonly hooks: {
    on(name:WorkerHook, handler:(value:WorkerJson,context:Record<string,WorkerJson>)=>WorkerReply<WorkerJson|void>,
       options?:{mode?:'observe'|'intercept'|'transform', priority?:number}):()=>boolean;
  };
  readonly tools: {
    register(descriptor:{name:string,version:string,description:string,signature:{input:'object',fields:Record<string,WorkerKind>,output?:WorkerKind}},handler:(input:Record<string,WorkerJson>)=>WorkerReply<WorkerJson>):()=>void;
  };
  readonly services: {
    register(name:string, version:string, handler:(input:WorkerJson, caller:string)=>WorkerReply<WorkerJson>, signature?:WorkerSignature): ()=>void;
    /** Resolve 1–16 unique provider/name pairs before executing any service call. */
    resolve<const D extends readonly WorkerDependency[]>(dependencies:D):WorkerBindings<D>;
    discover(provider:string): Record<string,string>;
    call(provider:string, name:string, version:string, input:WorkerJson): WorkerJson;
  };
  readonly events: {
    enqueue(peer:string,name:string,input:WorkerJson):{id:string};
    receive(peer:string,name:string):null|{id:string,input:WorkerJson,provider:string,name:string};
    ack(peer:string,name:string,id:string):boolean;
    publish(name:string, input:WorkerJson): number;
    subscribe(provider:string, name:string, handler:(input:WorkerJson, publisher:string)=>WorkerReply<void>): ()=>void;
  };
}
declare const work: WorkBackground;
