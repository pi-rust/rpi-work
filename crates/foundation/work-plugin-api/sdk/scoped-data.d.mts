/** Non-sensitive JSON in the current local panel binding. */
export type DataJson = null | boolean | number | string | DataJson[] | { [key: string]: DataJson };
/** Only manifest toggle and choice fields participate. */
export type ConfigValue = boolean | string;
/** Version of the whole data or configuration partition, initially zero. */
export interface DataVersion { version: number }
/** Missing config returns its default. Missing data returns null. */
export interface DataRead<T = DataJson> extends DataVersion { found: boolean; value: T | null }
/** Exclusive key cursor, page size 1–64 (default 32). */
export interface DataList { after?: string; limit?: number }
export interface DataPage extends DataVersion { keys: string[]; next: string | null }
/** A JSON null is distinct from a deletion. */
export type DataChange<T = DataJson> =
  | { key: string; value: T; delete?: never }
  | { key: string; delete: true; value?: never };
/** Atomic compare-and-swap of 1–32 distinct keys. */
export interface DataCommit<T = DataJson> { expectedVersion: number; changes: readonly DataChange<T>[] }
/** Opaque binding to one local archive and scope. Contains no grants. */
export interface ConfigBackup {
  format: 1;
  binding: string;
  values: readonly { key: string; value: ConfigValue }[];
}
/** Each operation requires its own host grant. Export and import also require user confirmation. */
export interface ScopedDataApi {
  /** User-confirmed access to one local, encrypted document per scope. */
  'desktop.vault.get': { input: Record<string,never>; output: DataRead<Record<string,DataJson>> };
  'desktop.vault.set': { input: {expectedVersion:number; value:Record<string,DataJson>}; output:DataVersion };
  'desktop.vault.clear': { input: {expectedVersion:number}; output:DataVersion };
  'desktop.data.list': { input: DataList; output: DataPage };
  'desktop.data.get': { input: { key: string }; output: DataRead };
  'desktop.data.commit': { input: DataCommit; output: DataVersion };
  'desktop.scopedConfig.get': { input: { key: string }; output: DataRead<ConfigValue> };
  'desktop.scopedConfig.commit': { input: DataCommit<ConfigValue>; output: DataVersion };
  'desktop.scopedConfig.export': { input: { keys: readonly string[] }; output: DataVersion & { backup: ConfigBackup } };
  'desktop.scopedConfig.import': {
    input: { keys: readonly string[]; expectedVersion: number; backup: ConfigBackup };
    output: DataVersion;
  };
}
/** Tuple form for the SDK's ProjectOperations map. */
export type ScopedDataOperations = {
  [K in keyof ScopedDataApi]: [ScopedDataApi[K]['input'], ScopedDataApi[K]['output']]
};
