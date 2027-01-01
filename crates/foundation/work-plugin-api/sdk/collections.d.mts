import type {PanelScope} from './work.mjs';
import type {Columns,CollectionRow} from './workspace.mjs';
import type {DataCommit} from './scoped-data.mjs';

/** SDK ceilings. Host authorization, partition and payload limits also apply. */
export declare const databaseLimits:Readonly<Record<'collections'|'fields'|'indexes'|'rows'|'text'|
  'valueBytes'|'commitBytes'|'history'|'bindings'|'minMs'|'maxMs'|'rounds',number>>;

/** Closed collections. References map string fields to a target collection's id. */
export type DatabaseSchema=Readonly<Record<string,{
  readonly fields:Columns;
  readonly references?:Readonly<Record<string,string>>;
  readonly indexes?:readonly {readonly fields:readonly string[],readonly unique?:boolean}[];
}>>;
type Row<S extends DatabaseSchema,K extends keyof S>=CollectionRow<S[K]['fields']>;
type Field<S extends DatabaseSchema,K extends keyof S>=keyof Row<S,K> & string;
type Numeric<S extends DatabaseSchema,K extends keyof S>={
  [F in Field<S,K>]:Row<S,K>[F] extends number?F:never
}[Field<S,K>];
type Reference<S extends DatabaseSchema,K extends keyof S>=keyof NonNullable<S[K]['references']> & Field<S,K>;
type Target<S extends DatabaseSchema,K extends keyof S,J extends Reference<S,K>>=
  NonNullable<S[K]['references']>[J] & keyof S;
/** Whole-collection replacements. Unspecified collections stay unchanged in a commit. */
export type DatabaseTables<S extends DatabaseSchema>={readonly [K in keyof S]:readonly Row<S,K>[]};
/** Metadata only, in ascending version order. History does not contain prior rows. */
export type DatabaseHistory=Readonly<{version:number,generation:number,collections:readonly string[]}>;
/** A reviewed snapshot belongs to the exact database instance that published it. */
export type DatabaseSnapshot<S extends DatabaseSchema>=Readonly<{
  version:number,generation:number,tables:DatabaseTables<S>,history:readonly DatabaseHistory[]
}>;
/** Exact equality, literal text search and optional integer-coordinate Euclidean distance. */
export type DatabaseQuery<S extends DatabaseSchema,K extends keyof S,J extends Reference<S,K>=Reference<S,K>>={
  where?:Partial<Row<S,K>>;
  search?:string;
  order?:readonly Field<S,K>[];
  descending?:boolean;
  offset?:number;
  limit?:number;
  sum?:Numeric<S,K>;
  nearest?:Partial<Record<Numeric<S,K>,number>>;
  join?:J;
};
/** All operations and observers belong to this one mount. No automatic IO or retries. */
export interface Database<S extends DatabaseSchema> {
  /** Read every key sequentially and publish only a complete, single-version snapshot. */
  reload():Promise<DatabaseSnapshot<S>>;
  /** Compute total and sum before pagination. Related rows align by output position. */
  query<K extends keyof S & string,J extends Reference<S,K>=Reference<S,K>>(
    collection:K,options?:DatabaseQuery<S,K,J>
  ):Readonly<{total:number,sum:number|undefined,rows:readonly Row<S,K>[],related?:readonly Row<S,Target<S,K,J>>[]}>;
  /** Call from a confirmation gesture. A conflict or uncertain receipt requires a reload. */
  commit(expected:DatabaseSnapshot<S>,changes:Partial<DatabaseTables<S>>):Promise<DatabaseSnapshot<S>>;
  /** Confirm one generation change, replacing all collections with the same names. Retires this instance. */
  migrate<N extends DatabaseSchema>(expected:DatabaseSnapshot<S>,next:N,tables:DatabaseTables<N>):Promise<number>;
  /** Synchronously deliver current state and changes. Undefined means unavailable. Returns a disposer. */
  bind(owner:PanelScope,listener:(value:DatabaseSnapshot<S>|undefined)=>void):()=>void;
  /** Deliver just matching rows and selected fields to a trusted local renderer. */
  bindView<K extends keyof S & string,F extends Field<S,K>>(
    owner:PanelScope,collection:K,view:{where?:Partial<Row<S,K>>,fields:readonly F[]},
    listener:(value:Readonly<{version:number,rows:readonly Pick<Row<S,K>,F>[]}>|undefined)=>void
  ):()=>void;
  /** Explicit bounded read-only refresh after reload. Abort to stop. No overlapping operations. */
  watch(options:{signal:AbortSignal,intervalMs:number,rounds:number}):Promise<void>;
  /** Public records for the dedicated local vault. The returned data is plaintext. */
  backup(expected:DatabaseSnapshot<S>):Readonly<{format:1,name:string,generation:number,sourceVersion:number,tables:DatabaseTables<S>}>;
  /** Validate a decrypted backup before review. Confirm with commit(target,tables). */
  previewBackup(value:unknown):Readonly<{target:DatabaseSnapshot<S>,tables:DatabaseTables<S>,sourceVersion:number}>;
  /** Clear internal data and listeners, stopping timers and dropping late replies. */
  dispose():void;
}
/** Bind adapters to declared local desktop.data.get and desktop.data.commit aliases on this panel. */
export declare function createDatabase<S extends DatabaseSchema>(parent:PanelScope,options:{
  name:string,schema:S,generation?:number,
  read:(args:{key:string})=>Promise<unknown>,write:(args:DataCommit)=>Promise<unknown>
}):Database<S>;
