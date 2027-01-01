import type {PanelClient, ProjectOperations} from './work.mjs';

/** Immutable local project snapshot returned by desktop.models.capabilities. */
export type InferenceModel = Readonly<ProjectOperations['desktop.models.capabilities'][1]['models'][number]>;
export type InferenceCatalog = Readonly<{models:readonly InferenceModel[],revision:string,truncated:boolean}>;
/** Explicit per-call token ceilings. */
export type TokenLimits = {maxTotalTokens:number,maxOutputTokens:number};
/** Local USD per million tokens, decimal strings with at most six fractional digits. */
export type InferenceRates = {input:string,output:string};
/** Model must be an entry from the latest load on this instance. */
export type InferenceDraft = TokenLimits & {
  model:InferenceModel,prompt:string,maxCostMicros:number,reasoning?:boolean,rates?:InferenceRates
};
/** Pass this exact object to confirm after showing the full request. */
export type InferenceReview = Readonly<{
  request:Readonly<TokenLimits & {revision:string,model:Readonly<Pick<InferenceModel,'provider'|'id'>>,prompt:string,maxCostMicros:number}>,
  estimate:number|null,expiresAt:number
}>;
/** Only a completed receipt includes text. Local cancellation cannot certify upstream billing. */
export type InferenceReceipt =
  | {status:'completed',text:string,usage:Readonly<ProjectOperations['desktop.models.read'][1]['usage']>}
  | {status:'failed'|'expired'|'stale'|'cancelled'};
/** Protocol bounds in bytes, tokens, microdollars and milliseconds. */
export const inferenceLimits:Readonly<Record<'promptBytes'|'reserve'|'output'|'total'|'costMicros'|'reviewMs'|'streamMs'|'resultBytes'|'argumentsBytes'|'idBytes'|'catalogBytes'|'rate',number>>;
/** Require known text support, matching limits and optionally reasoning. */
export function eligibleModels(catalog:InferenceCatalog,limits:TokenLimits,reasoning?:boolean):InferenceModel[];
/** Local worst-case estimate rounded up to microdollars. */
export function estimateMicros(limits:TokenLimits,rates:InferenceRates):number;
/** Bind the four local action aliases of one panel. No automatic host calls. */
export function createInference(panel:Pick<PanelClient,'call'|'scope'>,
  names:Readonly<Record<'catalog'|'stream'|'read'|'cancel',string>>):Readonly<{
    /** Read a new snapshot on demand. Rejects unavailable or invalid catalogs. */
    load():Promise<InferenceCatalog>;
    /** Validate locally and invalidate the previous ticket. Throws on invalid input. */
    prepare(draft:InferenceDraft):InferenceReview;
    /** Submit once for independent host review. Consumes the snapshot and ticket. */
    confirm(ticket:InferenceReview):Promise<InferenceReceipt>;
    /** Forget pending work and request cancellation of an opened stream. */
    cancel():void;
    /** Permanently detach this instance. */
    dispose():void;
  }>;
