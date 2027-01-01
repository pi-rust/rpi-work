import type {PanelScope} from './work.mjs';
/** In-memory ceilings. Host limits and authorization still apply. */
export declare const workspaceLimits:Readonly<Record<'routes'|'tabs'|'history'|'path'|'fields'|'text'|'rows'|'listeners'|'bytes',number>>;
/** Safe integers, booleans and bounded single-line text. */
export type PageState=Readonly<Record<string,string|number|boolean>>;
/** Tab order and current history boundaries. */
export type Navigation=Readonly<{tabs:readonly string[],active:number,back:boolean,forward:boolean}>;
/** Setup is synchronous. Own effects through scope or return a cleanup function. */
export type MountPage=(page:Readonly<{scope:PanelScope,path:string,route:string,id:string|null,state:PageState,
  save(value:PageState):void,navigation:Navigation}>)=>void|(()=>void);
/** Routes are internal page addresses only. Closing the final tab is rejected. */
export interface Workspace {
  move(action:'visit'|'open',path:string):void;
  move(action:'select'|'close',index:number):void;
  move(action:'back'|'forward'):void;
  snapshot():Navigation;
  dispose():void;
}
/** Create a tabbed application in a child of the current panel scope. */
export declare function createWorkspace(parent:PanelScope,routes:Record<string,MountPage>,start:string):Workspace;
/** Required fields in addition to the unique string id. */
export type Columns=Readonly<Record<string,'string'|'integer'|'boolean'>>;
/** Immutable row with a closed scalar schema. */
export type CollectionRow<S extends Columns>=Readonly<{id:string}&{[K in keyof S]:{string:string,boolean:boolean,integer:number}[S[K]]}>;
/** Reference identity is checked before a versioned write. */
export type CollectionSnapshot<S extends Columns>=Readonly<{version:number,rows:readonly CollectionRow<S>[]}>;
/** A single bounded collection. Refresh explicitly after a failed or uncertain operation. */
export interface Collection<S extends Columns> {
  reload():Promise<CollectionSnapshot<S>>;
  commit(expected:CollectionSnapshot<S>,rows:readonly CollectionRow<S>[]):Promise<CollectionSnapshot<S>>;
  query(options?:{search?:string,where?:Partial<CollectionRow<S>>,order?:keyof CollectionRow<S>,descending?:boolean,limit?:number,offset?:number}):Readonly<{total:number,rows:readonly CollectionRow<S>[]}>;
  bind(owner:PanelScope,listener:(value:CollectionSnapshot<S>|undefined)=>void):()=>void;
  dispose():void;
}
/** Bind read and write only to declared desktop.data.get and desktop.data.commit aliases. */
export declare function createCollection<S extends Columns>(parent:PanelScope,options:{key:string,schema:S,
  read:(args:{key:string})=>Promise<unknown>,
  write:(args:{expectedVersion:number,changes:readonly {key:string,value:readonly CollectionRow<S>[]}[]})=>Promise<unknown>}):Collection<S>;
