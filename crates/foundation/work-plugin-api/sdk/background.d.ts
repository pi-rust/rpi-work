/** Ambient API for background/main.js only. Bundle this code separately from panel modules. */
type WorkerJson = null | boolean | number | string | WorkerJson[] | {[key:string]: WorkerJson};
type WorkerReply<T> = T | Promise<T>;
type WorkerKind = 'json' | 'null' | 'number' | 'boolean' | 'string' | 'array' | 'object';
type WorkerSignature = {output?:WorkerKind} & ({input?:WorkerKind,fields?:never}|{input:'object',fields:Record<string,WorkerKind>});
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
