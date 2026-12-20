import type {PanelClient,HostEvent} from './work.mjs';
export type TraceEntry = {id:number,name:string} & ({type:'event'} | {type:'call',ok:boolean,elapsedMs:number});
export function debugPanel(panel:PanelClient, options?:{capacity?:number,clock?:()=>number}):{
  call:PanelClient['call'];
  breakpoint(action:string,enabled?:boolean):void;
  paused():{id:number,action:string}[];
  resume(id:number,allow?:boolean):boolean;
  history():TraceEntry[];
  profile():{action:string,count:number,errors:number,totalMs:number,peakMs:number}[];
  detach():void;
};
export function mockHost(actions:Record<string,{capability:string,localOnly?:boolean}>,
  handlers:Record<string,(args:Record<string,unknown>,ctx:{action:string,signal:AbortSignal})=>unknown>,
  options?:{local?:boolean,grants?:string[]}):{
  panel:PanelClient;
  emit(event:HostEvent):void;
  revoke(capability:string):void;
  navigate():void;
  close():void;
};
