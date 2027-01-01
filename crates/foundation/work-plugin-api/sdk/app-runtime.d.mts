import type {PanelScope} from './work.mjs';
import type {DataCommit} from './scoped-data.mjs';

/** Fields and query parameters contain only enumerated local identifiers. */
export type AppFields = Readonly<Record<string,string>>;
/** Each visible group owns one page scope. Remounting expires earlier callbacks. */
export interface AppPage {
  readonly scope: PanelScope;
  readonly instance: string;
  readonly group: number;
  readonly path: string;
  readonly params: AppFields;
  readonly state: AppFields;
  /** Replace this tab's in-memory fields without remounting. */
  update(state: AppFields): void;
}
/** All declared parameters are required. Declared page fields are optional. */
export interface AppRoute {
  params?: Record<string,readonly string[]>;
  fields?: Record<string,readonly string[]>;
  /** Set up a page synchronously and optionally return its cleanup. */
  mount(page: AppPage): void | (() => void);
}
/** A tab group with a zero-based selection. */
export type AppGroup = Readonly<{active:number,tabs:readonly Readonly<{link:string,state:AppFields}>[]}>;
/** Versioned JSON value stored for one instance. */
export type AppLayout = Readonly<{
  format:1,instance:string,layout:'columns'|'rows',active:number,groups:readonly AppGroup[],
  pinned:readonly string[],recent:readonly string[]
}>;
/** Immutable review object. A null version requires restore. `found` reports the last read, or null before a read or after a write. */
export type AppSnapshot = Readonly<{value:AppLayout,version:number|null,found:boolean|null,busy:boolean,canSave:boolean}>;
/** Local navigation and explicit project data operations for one foreground instance. */
export interface AppRuntime {
  /** Resume or create an instance. A launch link is accepted only on creation. */
  activate(instance:string, launch?:string): AppSnapshot;
  /** Forget the active instance in memory and leave its saved layout intact. */
  close(): void;
  /** Inspect the foreground instance. */
  snapshot(): AppSnapshot;
  /** Open another tab or replace the selected one. */
  move(action:'open'|'visit',link:string): AppSnapshot;
  /** Select a group and tab by zero-based indices. */
  move(action:'select',group:number,index:number): AppSnapshot;
  /** Change the split orientation. */
  move(action:'layout',layout:'columns'|'rows'): AppSnapshot;
  /** Close the current tab, duplicate into a second group, merge groups or toggle a pin. */
  move(action:'close'|'split'|'merge'|'pin'): AppSnapshot;
  /** Read once from a user gesture. An absent record keeps the local layout. */
  restore(slot?:'main'|'backup'): Promise<AppSnapshot>;
  /** Commit once from a user gesture with the exact reviewed snapshot. */
  save(reviewed:AppSnapshot,slot?:'main'|'backup'): Promise<AppSnapshot>;
  /** Canonical public ASCII JSON. Requires an explicit portable profile. */
  exportLayout(): string;
  /** Validate without mounting. Show the proposed groups before accepting. */
  reviewLayout(text:string): AppLayoutReview;
  /** Consume the reviewed object once and update this instance in memory. */
  applyLayout(review:AppLayoutReview): AppSnapshot;
  /** End every instance and expire pending callbacks. */
  dispose(): void;
}
/** Proposed in-memory replacement bound to one snapshot and runtime. */
export type AppLayoutReview = Readonly<{target:AppSnapshot,value:AppLayout}>;
/** Supply fixed local desktop.data.get and desktop.data.commit adapters for this panel. */
export declare function createAppRuntime(parent:PanelScope,options:{
  routes:Record<string,AppRoute>,start:string,
  /** Opt in only for public routes and fields with side-effect-free mounts. */
  portable?:string,
  read:(args:{key:string})=>Promise<unknown>,
  write:(args:DataCommit<AppLayout>)=>Promise<unknown>
}):AppRuntime;
