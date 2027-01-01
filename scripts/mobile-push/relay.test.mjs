import test from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, verify } from 'node:crypto';
import { Readable } from 'node:stream';
import { handler, jwt, payload } from './relay.mjs';

const secret = 'f'.repeat(64);
const packet = { provider: 'apns', token: 'a'.repeat(64), kind: 'approval', eventId: 'b'.repeat(64), language: 'zh-CN', sound: true };

async function request(mock, data = packet, auth = secret) {
  const body = Buffer.from(JSON.stringify(data));
  const req = Object.assign(Readable.from([body]), { url: '/v1/push', method: 'POST',
    headers: { 'content-type': 'application/json', 'content-length': String(body.length), authorization: `Bearer ${auth}` } });
  return mock(req, { writeHead: status => ({ end: () => status }) });
}

test('authorization, schema, replay and provider expiry', async () => {
  let sends = 0;
  const mock = handler(secret, { apns: async () => { sends++; return 410; } });
  assert.equal(await request(mock, packet, 'e'.repeat(64)), 401);
  assert.equal(await request(mock, { ...packet, message: 'private' }), 400);
  assert.equal(await request(mock, { ...packet, token: '../outside' }), 400);
  assert.equal(await request(mock, { ...packet, kind: 'constructor' }), 400);
  assert.equal(await request(mock, { ...packet, provider: 'fcm' }), 503);
  assert.equal(sends, 0);
  assert.equal(await request(mock), 410);
  assert.equal(await request(mock), 409);
  assert.equal(sends, 1);
});

test('only generic localized alerts and random references reach the OS', () => {
  assert.deepEqual(payload(packet), { aps: { alert: { title: 'WorkrPi', body: '等待审批' }, sound: 'default' },
    kind: 'approval', eventId: packet.eventId });
  const android = payload({ ...packet, provider: 'fcm', language: 'en', kind: 'failed', sound: false }).message;
  assert.deepEqual(android.notification, { title: 'WorkrPi', body: 'Task failed' });
  assert.deepEqual(android.data, { kind: 'failed', eventId: packet.eventId });
  assert.equal(android.android.notification.default_sound, false);
});

for (const [alg, type, options] of [['ES256', 'ec', { namedCurve: 'P-256' }], ['RS256', 'rsa', { modulusLength: 2048 }]]) {
  test(`verify offline ${alg} JWT signatures using ephemeral keys`, () => {
    const { privateKey, publicKey } = generateKeyPairSync(type, options);
    const [a, b, signature] = jwt({ alg }, { iat: 1 }, privateKey).split('.');
    assert.ok(verify('sha256', Buffer.from(`${a}.${b}`), { key: publicKey, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url')));
  });
}
