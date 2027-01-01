/** All sizes in bytes. Only RSS covers every thread in the process. */
export interface MemorySnapshot {
  rss:number;
  heapTotal:number;
  heapUsed:number;
  external:number;
  arrayBuffers:number;
  spaces:{name:string,size:number,used:number,available:number}[];
}
/** Snapshot the current offline Node test isolate without copying heap contents. */
export function memorySnapshot():MemorySnapshot;
/** Run a trusted local fixture once and return a self-contained CPU flame graph. */
export function profileFixture(run:()=>unknown, options?:{labels?:readonly string[]}):Promise<{
  before:MemorySnapshot;
  after:MemorySnapshot;
  samples:number;
  truncated:boolean;
  svg:string;
}>;
