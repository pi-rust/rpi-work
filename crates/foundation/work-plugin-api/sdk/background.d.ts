/** Ambient API for background/main.js only. Bundle this code separately from panel modules. */
type WorkerJson = null | boolean | number | string | WorkerJson[] | {[key:string]: WorkerJson};
type WorkerKind = 'json' | 'null' | 'number' | 'boolean' | 'string' | 'array' | 'object';
type WorkerSignature = {output?:WorkerKind} & ({input?:WorkerKind,fields?:never}|{input:'object',fields:Record<string,WorkerKind>});
type WorkerHook = 'session.created'|'session.changed'|'agent.beforeStart'|'agent.error'|
  'model.beforeRequest'|'model.afterResponse'|'tool.beforeExecute'|'tool.afterExecute'|
  'tool.result'|'turn.beforeFinish'|'context.beforeCompact'|'context.afterCompact';
interface WorkBackground {
  readonly id: string;
  on(event: 'activate'|'deactivate'|'dispose', handler: () => void): void;
  on(event:'job', handler:(step:{id:string,attempt:number,step:number,input:WorkerJson,checkpoint:WorkerJson})=>{result:WorkerJson}|{checkpoint:WorkerJson}):void;
  on(event: 'message', handler: (input:WorkerJson) => WorkerJson): void;
  log(message:string): void;
  after(ms:number, handler:()=>void): number;
  cancel(timer:number): void;
  readonly hooks: {
    on(name:WorkerHook, handler:(value:WorkerJson,context:Record<string,WorkerJson>)=>WorkerJson|void,
       options?:{mode?:'observe'|'intercept'|'transform', priority?:number}):()=>boolean;
  };
  readonly tools: {
    register(descriptor:{name:string,version:string,description:string,signature:{input:'object',fields:Record<string,WorkerKind>,output?:WorkerKind}},handler:(input:Record<string,WorkerJson>)=>WorkerJson):()=>void;
  };
  readonly services: {
    register(name:string, version:string, handler:(input:WorkerJson, caller:string)=>WorkerJson, signature?:WorkerSignature): ()=>void;
    discover(provider:string): Record<string,string>;
    call(provider:string, name:string, version:string, input:WorkerJson): WorkerJson;
  };
  readonly events: {
    publish(name:string, input:WorkerJson): number;
    subscribe(provider:string, name:string, handler:(input:WorkerJson, publisher:string)=>void): ()=>void;
  };
}
declare const work: WorkBackground;
