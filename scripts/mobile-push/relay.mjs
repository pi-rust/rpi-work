// Node 22+, built-ins only. No outbound endpoints or notification text from clients.
import { createPrivateKey, sign, timingSafeEqual } from 'node:crypto';
import { connect } from 'node:http2';
import { createServer } from 'node:https';
import { pathToFileURL } from 'node:url';

const TIMEOUT_MS = 6000;
const MAX_BYTES = 8192;
const MAX_ACTIVE = 32;
const REPLAY_WINDOW_MS = 5 * 60_000;
const MAX_RECENT = 4096;
const GOOGLE_TOKEN = 'https://oauth2.googleapis.com/token';
const labels = {
  en: { completed: 'Task completed', failed: 'Task failed', approval: 'Approval required', question: 'Answer required' },
  'zh-CN': { completed: '任务已完成', failed: '任务失败', approval: '等待审批', question: '等待回答' },
};

function valid(p) {
  return p && Object.keys(p).length === 6 && typeof p.kind === 'string' && typeof p.language === 'string'
    && Object.hasOwn(labels, p.language) && Object.hasOwn(labels[p.language], p.kind)
    && typeof p.sound === 'boolean' && typeof p.eventId === 'string' && /^[a-f0-9]{64}$/.test(p.eventId)
    && typeof p.token === 'string' && (p.provider === 'apns' ? /^(?:[a-f0-9]{2}){16,256}$/.test(p.token)
      : p.provider === 'fcm' && /^[a-zA-Z0-9_.:-]{32,4096}$/.test(p.token));
}

export function payload(p) {
  const body = labels[p.language][p.kind];
  const data = { kind: p.kind, eventId: p.eventId };
  if (p.provider === 'apns') {
    return { aps: { alert: { title: 'WorkrPi', body }, ...(p.sound && { sound: 'default' }) }, ...data };
  }
  return { message: { token: p.token, data, notification: { title: 'WorkrPi', body },
    android: { priority: 'HIGH', ttl: '60s', notification: { tag: p.eventId, default_sound: p.sound } } } };
}

const encode = value => Buffer.from(JSON.stringify(value)).toString('base64url');
const seconds = () => Math.floor(Date.now() / 1000);
export function jwt(header, claims, key) {
  const content = `${encode(header)}.${encode(claims)}`;
  const signature = sign('sha256', Buffer.from(content), { key, dsaEncoding: 'ieee-p1363' });
  return `${content}.${signature.toString('base64url')}`;
}

function apple(env) {
  const { APNS_TEAM_ID: iss, APNS_KEY_ID: kid, APNS_TOPIC: topic, APNS_ENV: mode } = env;
  if (![iss, kid].every(x => /^[A-Z0-9]{10}$/.test(x)) || !topic || !/^[\w.-]+$/.test(topic)
      || !['sandbox', 'production'].includes(mode)) throw Error('invalid APNs configuration');
  const key = createPrivateKey(Buffer.from(env.APNS_P8_BASE64, 'base64'));
  if (key.asymmetricKeyDetails?.namedCurve !== 'prime256v1') throw Error('invalid APNs key');
  const origin = mode === 'sandbox' ? 'https://api.sandbox.push.apple.com' : 'https://api.push.apple.com';
  let issued = 0, bearer;
  return async (p, signal) => {
    const now = seconds();
    if (!bearer || now - issued >= 50 * 60) {
      bearer = jwt({ alg: 'ES256', kid }, { iss, iat: now }, key);
      issued = now;
    }
    return new Promise((resolve, reject) => {
      const client = connect(origin);
      const fail = () => { client.destroy(); reject(Error('APNs unavailable')); };
      client.on('error', fail);
      signal.addEventListener('abort', fail, { once: true });
      client.on('close', () => signal.removeEventListener('abort', fail));
      const req = client.request({ ':method': 'POST', ':path': `/3/device/${p.token}`,
        authorization: `bearer ${bearer}`, 'apns-topic': topic, 'apns-push-type': 'alert',
        'apns-collapse-id': p.eventId, 'apns-expiration': String(now + 60) });
      req.on('error', fail);
      req.on('response', headers => {
        const status = headers[':status'];
        resolve(status === 200 ? 204 : status === 410 ? 410 : 502);
        client.close();
      });
      req.resume();
      req.end(JSON.stringify(payload(p)));
    });
  };
}

function google(env) {
  const account = JSON.parse(Buffer.from(env.FCM_SERVICE_ACCOUNT_BASE64, 'base64').toString());
  const { project_id: project, client_email: iss, private_key } = account;
  if (!project || !/^[a-z0-9-]+$/.test(project) || !iss) throw Error('invalid FCM configuration');
  const key = createPrivateKey(private_key);
  if (key.asymmetricKeyType !== 'rsa') throw Error('invalid FCM key');
  let bearer, expires = 0;
  return async (p, signal) => {
    const now = seconds();
    if (!bearer || expires <= now) {
      const assertion = jwt({ alg: 'RS256', typ: 'JWT' }, { iss, aud: GOOGLE_TOKEN, iat: now, exp: now + 3600,
        scope: 'https://www.googleapis.com/auth/firebase.messaging' }, key);
      const result = await fetch(GOOGLE_TOKEN, { method: 'POST', signal, redirect: 'error',
        body: new URLSearchParams({ grant_type: 'urn:ietf:params:oauth:grant-type:jwt-bearer', assertion }) });
      if (!result.ok) return 502;
      const token = await result.json();
      if (!token.access_token || !Number.isFinite(token.expires_in)) return 502;
      bearer = token.access_token;
      expires = now + token.expires_in - 60;
    }
    const result = await fetch(`https://fcm.googleapis.com/v1/projects/${project}/messages:send`, {
      method: 'POST', signal, redirect: 'error', headers: { authorization: `Bearer ${bearer}`, 'content-type': 'application/json' },
      body: JSON.stringify(payload(p)),
    });
    const reply = await result.json();
    if (result.ok && reply.name) return 204;
    return reply.error?.details?.some(d => d.errorCode === 'UNREGISTERED') ? 410 : 502;
  };
}

export function handler(secret, providers) {
  if (!/^[0-9a-fA-F]{64}$/.test(secret)) throw Error('invalid relay secret');
  const expected = Buffer.from(`Bearer ${secret}`);
  const recent = new Map();
  let active = 0;
  return async (req, res) => {
    const end = status => res.writeHead(status, { connection: 'close', 'cache-control': 'no-store' }).end();
    if (req.method !== 'POST' || req.url !== '/v1/push') return end(404);
    const auth = Buffer.from(req.headers.authorization ?? '');
    if (auth.length !== expected.length || !timingSafeEqual(auth, expected)) return end(401);
    if (active >= MAX_ACTIVE) return end(429);
    if (req.headers['content-type'] !== 'application/json') return end(415);
    const size = Number(req.headers['content-length']);
    if (!Number.isInteger(size) || size < 1 || size > MAX_BYTES) return end(413);
    active++;
    try {
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const packet = JSON.parse(Buffer.concat(chunks).toString());
      if (!valid(packet)) return end(400);
      const send = providers[packet.provider];
      if (!send) return end(503);
      const now = Date.now();
      for (const [id, expiry] of recent) {
        if (expiry > now) break;
        recent.delete(id);
      }
      if (recent.has(packet.eventId)) return end(409);
      if (recent.size >= MAX_RECENT) return end(429);
      recent.set(packet.eventId, now + REPLAY_WINDOW_MS);
      const status = await send(packet, AbortSignal.timeout(TIMEOUT_MS)).catch(() => 502);
      return end(status);
    } catch { return end(400); }
    finally { active--; }
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const env = process.env;
    const providers = {};
    if (env.APNS_P8_BASE64) providers.apns = apple(env);
    if (env.FCM_SERVICE_ACCOUNT_BASE64) providers.fcm = google(env);
    if (!providers.apns && !providers.fcm) throw Error('missing provider');
    const server = createServer({ minVersion: 'TLSv1.3', requestTimeout: TIMEOUT_MS, headersTimeout: TIMEOUT_MS,
      key: Buffer.from(env.PUSH_TLS_KEY_BASE64, 'base64'), cert: Buffer.from(env.PUSH_TLS_CERT_BASE64, 'base64') },
      handler(env.RPI_WORK_PUSH_SECRET, providers));
    server.on('error', () => { console.error('push.bindFailed'); process.exitCode = 1; });
    server.listen(Number(env.PUSH_PORT ?? 9443), env.PUSH_BIND ?? '127.0.0.1');
  } catch { console.error('push.invalidConfig'); process.exitCode = 1; }
}
