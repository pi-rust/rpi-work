/** Closed version 1 service identifiers. None is an endpoint. */
export type ConnectorId =
  | 'github' | 'gitlab' | 'gitea' | 'jenkins' | 'github-actions' | 'docker' | 'kubernetes'
  | 'database' | 'api-debug' | 'logs' | 'remote-dev'
  | 'feishu' | 'wecom' | 'dingtalk' | 'slack' | 'notion' | 'jira' | 'linear' | 'trello'
  | 'email' | 'calendar' | 'knowledge'
  | 'local-model' | 'model-gateway' | 'langfuse' | 'vector-db' | 'rag' | 'ocr' | 'speech'
  | 'image' | 'multimodal';
/** Labels for a synthetic population and one subset. */
export type ConnectorDescriptor = Readonly<{
  id:ConnectorId;
  category:'development'|'office'|'ai';
  name:Label;
  total:Label;
  subset:Label;
}>;
type Label = Readonly<Record<'en'|'zh-CN',string>>;
/** Read-only descriptors, with no call handles. */
export declare const connectorCatalog:readonly ConnectorDescriptor[];
/** Fixed local sample policy. Times are in milliseconds. */
export declare const connectorPolicy:Readonly<{
  accounts:readonly ['A','B']; scopes:readonly ['summary','breakdown'];
  lifetimesMs:readonly [30000,300000]; windowMs:60000; limit:3; history:8;
}>;
/** Breakdown includes permission to request the smaller summary. */
export type ConnectorView = typeof connectorPolicy.scopes[number];
/** Synthetic identities only. */
export type ConnectorAccount = typeof connectorPolicy.accounts[number];
/** Millisecond durations accepted by grant. */
export type ConnectorLifetime = typeof connectorPolicy.lifetimesMs[number];
type Status = 'ungranted'|'granted'|'expired'|'revoked'|'disconnected';
/** Stable error messages. The SDK never echoes a parameter. */
export type ConnectorError = 'invalidGrant'|'disconnected'|'staleGrant'|'scopeDenied'|'rateLimited'|
  'historyFull'|'invalidTicket'|'invalidState'|'unsupportedVersion'|'invalidBinding'|'closed'|'invalidClock';
/** Snapshot for a single binding. Absolute timestamps use Unix milliseconds. */
export type ConnectorState = Readonly<{
  status:Status; scope:ConnectorView|null; expiresAt:number|null; remaining:number; refillAt:number|null;
  audit:readonly (Status|ConnectorError|'awaitingReview'|'previewOnly')[];
}>;
declare const token:unique symbol;
/** Retain by identity within a single lease. IDs are for display only. */
export type ConnectorTicket<V extends ConnectorView = ConnectorView> = Readonly<{id:number; view:V; [token]:true}>;
/** A local preview can never signal delivery or remote completion. */
export type ConnectorPreview<V extends ConnectorView = ConnectorView> =
  Readonly<{status:'previewOnly'; synthetic:true; total:number} & (V extends 'breakdown' ? {subset:number} : {})>;
/** No metrics before explicit confirmation. */
export type ConnectorReceipt<V extends ConnectorView = ConnectorView> =
  Readonly<{status:'awaitingReview'; synthetic:true}> | ConnectorPreview<V>;
/** Replaced on every grant, invalidated on disconnect, expiry, revoke or close. */
export interface ConnectorLease<S extends ConnectorView> {
  /** Reserve one rate unit and create a pending local ticket. */
  prepare<V extends S>(view:V):ConnectorTicket<V>;
  /** Explicitly reveal the fixture. Repeated review returns the same preview. */
  confirm<V extends S>(ticket:ConnectorTicket<V>):ConnectorPreview<V>;
  /** Read without confirming or consuming another unit. */
  receipt<V extends S>(ticket:ConnectorTicket<V>):ConnectorReceipt<V>;
}
/** One simulated connection per service and account in this instance. */
export interface OfflineConnection {
  /** Check expiration and inspect redacted audit events. */
  state():ConnectorState;
  /** Explicitly replace the local grant and clear all earlier tickets. */
  grant<S extends ConnectorView>(scope:S, lifetimeMs:ConnectorLifetime):ConnectorLease<S extends 'summary' ? 'summary' : ConnectorView>;
  /** Invalidate the grant without resetting the rate window. */
  revoke():void;
  /** Block grants and discard tickets. */
  disconnect():void;
  /** Require a new grant. Only valid while disconnected. */
  reconnect():void;
}
/** One in-memory registry for the lifetime of a panel. */
export interface OfflineConnectors {
  /** Select a fixed fixture pair. Rebinding returns the same connection. */
  bind(service:ConnectorId, account:ConnectorAccount):OfflineConnection;
  /** Invalidate every connection, lease and ticket. Idempotent. */
  close():void;
}
/** Version mismatch throws unsupportedVersion. No network or host capability. */
export declare function createOfflineConnectors(version:1):OfflineConnectors;
