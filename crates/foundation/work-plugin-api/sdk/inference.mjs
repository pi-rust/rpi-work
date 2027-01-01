import {streamText} from './work.mjs';

// Desktop plugin_sessions/models.rs, panel_bridge.js and node probe/generation.rs.
/** Fixed protocol limits and the local lifetime of one review. */
export const inferenceLimits = Object.freeze({
  promptBytes:8192, reserve:256, output:8192, total:128000, costMicros:1000000000,
  reviewMs:30000, streamMs:150000, resultBytes:64 * 1024, argumentsBytes:16 * 1024,
  idBytes:192, catalogBytes:48000, rate:1000000
});
const enc = new TextEncoder();
const bytes = text => enc.encode(text).length;
const natural = n => Number.isSafeInteger(n) && n >= 0;
function ensure(condition) {
  if (!condition) throw new RangeError('invalidInference');
}
function identifier(value) {
  ensure(typeof value === 'string' && value && value.trim() === value &&
    bytes(value) <= inferenceLimits.idBytes && !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(value));
  return value;
}
function snapshot({models, revision, truncated}) {
  ensure(typeof revision === 'string' && /^[a-f0-9]{64}$/.test(revision) && typeof truncated === 'boolean');
  ensure(Array.isArray(models) && bytes(JSON.stringify(models)) <= inferenceLimits.catalogBytes + 1);
  const seen = new Set();
  const entries = models.map(({provider,id,text,reasoning,contextWindow,maxTokens}) => {
    const key = JSON.stringify([identifier(provider),identifier(id)]);
    ensure(!seen.has(key));
    seen.add(key);
    for (const flag of [text,reasoning]) ensure(flag === null || typeof flag === 'boolean');
    for (const limit of [contextWindow,maxTokens]) ensure(limit === null || natural(limit));
    return Object.freeze({provider,id,text,reasoning,contextWindow,maxTokens});
  });
  return Object.freeze({models:Object.freeze(entries),revision,truncated});
}
function checkTokens({maxOutputTokens:out,maxTotalTokens:total}) {
  ensure(natural(out) && out > 0 && out <= inferenceLimits.output && natural(total) &&
    total <= inferenceLimits.total && total > out + inferenceLimits.reserve);
}
/** Only return models explicitly covering the requested features and limits. */
export function eligibleModels(catalog, limits, reasoning = false) {
  checkTokens(limits);
  ensure(typeof reasoning === 'boolean');
  return catalog.models.filter(m => m.text === true && (!reasoning || m.reasoning === true) &&
    m.maxTokens >= limits.maxOutputTokens && m.contextWindow >= limits.maxTotalTokens);
}
// USD per million tokens, decimal strings with exact microdollar precision.
const million = 1000000n;
function rate(value) {
  ensure(typeof value === 'string' && /^\d{1,7}(?:\.\d{1,6})?$/.test(value));
  const [whole, fraction = ''] = value.split('.');
  const n = BigInt(whole) * million + BigInt(fraction.padEnd(6,'0'));
  ensure(n <= BigInt(inferenceLimits.rate) * million);
  return n;
}
/** Worst of all input and maximum output at the user's rates, rounded up in microdollars. */
export function estimateMicros(limits, {input,output}) {
  checkTokens(limits);
  const a = rate(input), b = rate(output);
  const cost = BigInt(limits.maxTotalTokens) * a + BigInt(limits.maxOutputTokens) * (b > a ? b-a : 0n);
  return Number((cost + million - 1n) / million);
}

function validateUsage(usage, request) {
  if (usage === null) return null;
  const {inputTokens,outputTokens,costMicros} = usage;
  ensure(natural(inputTokens) && natural(outputTokens) && outputTokens <= request.maxOutputTokens &&
    inputTokens + outputTokens <= request.maxTotalTokens &&
    (costMicros === null || (natural(costMicros) && costMicros <= request.maxCostMicros)));
  return Object.freeze({inputTokens,outputTokens,costMicros});
}

// Validate even empty reads before streamText polls again. Hooks can transform
// text, so the original node byte cursor is independent of displayed length.
async function collect(panel, actions, request, signal, checkDeadline) {
  let text = '', size = 0, usage = null, ended = false;
  const checked = {async call(action, args) {
    if (action === actions.cancel) return panel.call(action,args);
    checkDeadline();
    signal.throwIfAborted();
    const value = await panel.call(action,args);
    if (action === actions.stream) {
      // Pass a late open back to streamText so its finally can cancel it.
      ensure(typeof value.stream === 'string' && /^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/.test(value.stream) && /[1-9a-f]/.test(value.stream));
      return value;
    }
    checkDeadline();
    signal.throwIfAborted();
    const {delta,offset,done,error} = value;
    ensure(typeof delta === 'string' && typeof done === 'boolean' && error === null &&
      natural(offset) && offset >= args.offset && (!delta || offset > args.offset) &&
      offset <= inferenceLimits.resultBytes && !/\p{Cs}/u.test(delta));
    size += bytes(delta);
    ensure(size <= inferenceLimits.resultBytes);
    usage = validateUsage(value.usage,request);
    return value;
  }};
  for await (const frame of streamText(checked,actions,request,signal)) {
    text += frame.delta;
    ended = frame.done;
  }
  ensure(ended);
  return {status:'completed',text,usage};
}

/** Bind to one live panel. Only confirm() starts a stream, once per exact review object. */
export function createInference(panel, names) {
  const {catalog,stream,read,cancel} = names;
  const aliases = [catalog,stream,read,cancel];
  ensure(new Set(aliases).size === aliases.length && aliases.every(a => typeof a === 'string' &&
    /^[\w.-]{1,96}$/.test(a) && a !== '.' && a !== '..'));
  const scope = panel.scope();
  const actions = {stream,read,cancel};
  let current, review, pending, active;
  function invalidate() {
    current = review = pending = undefined;
    active?.('cancelled');
  }
  scope.signal.addEventListener('abort',invalidate,{once:true});
  async function load() {
    ensure(!scope.signal.aborted && !active && !pending);
    current = review = undefined;
    const token = pending = {};
    try {
      const result = await panel.call(catalog,{});
      ensure(pending === token);
      current = snapshot(result);
      return current;
    } catch {
      throw new Error('catalogUnavailable');
    } finally {
      if (pending === token) pending = undefined;
    }
  }
  function prepare({model,prompt,maxOutputTokens,maxTotalTokens,maxCostMicros,reasoning,rates}) {
    review = undefined;
    const limits = {maxOutputTokens,maxTotalTokens};
    ensure(current && eligibleModels(current,limits,reasoning).includes(model));
    ensure(typeof prompt === 'string' && prompt.trim() && !/[\p{Cs}\p{Bidi_Control}]/u.test(prompt) &&
      !/\p{Cc}/u.test(prompt.replace(/[\n\t]/g,'')) && bytes(prompt) <= inferenceLimits.promptBytes &&
      maxTotalTokens >= maxOutputTokens + bytes(prompt) + inferenceLimits.reserve);
    ensure(natural(maxCostMicros) && maxCostMicros <= inferenceLimits.costMicros);
    const estimate = rates === undefined ? null : estimateMicros(limits,rates);
    ensure(estimate === null || estimate <= maxCostMicros);
    const request = Object.freeze({model:Object.freeze({provider:model.provider,id:model.id}),
      revision:current.revision,prompt,maxOutputTokens,maxTotalTokens,maxCostMicros});
    ensure(bytes(JSON.stringify(request)) <= inferenceLimits.argumentsBytes);
    review = Object.freeze({request,estimate,expiresAt:Date.now()+inferenceLimits.reviewMs});
    return review;
  }
  async function confirm(ticket) {
    if (!review || ticket !== review || scope.signal.aborted) return {status:'stale'};
    current = review = undefined;
    if (Date.now() >= ticket.expiresAt) return {status:'expired'};
    const controller = new AbortController();
    const deadline = Date.now() + inferenceLimits.streamMs;
    return new Promise(resolve => {
      function finish(status, receipt = {status}) {
        if (active !== finish) return;
        active = undefined;
        clearTimeout(timer);
        controller.abort();
        resolve(receipt);
      }
      active = finish;
      const timer = setTimeout(() => finish('expired'),inferenceLimits.streamMs);
      function checkDeadline() {
        if (Date.now() >= deadline) finish('expired');
      }
      collect(panel,actions,ticket.request,controller.signal,checkDeadline).then(result => {
        checkDeadline();
        finish(result.status,result);
      }, () => finish('failed'));
    });
  }
  return Object.freeze({load,prepare,confirm,cancel:invalidate,dispose:scope.dispose});
}
