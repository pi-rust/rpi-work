import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createOfflineConnectors, connectorCatalog, connectorPolicy} from './connectors.mjs';

const throws = (call, message) => assert.throws(call, {name:'Error', message});
const setup = () => createOfflineConnectors(1).bind('github', 'A');

test('catalog, runtime and declaration agree on all 31 adapters in both languages', () => {
  const types = readFileSync(new URL('connectors.d.mts', import.meta.url), 'utf8');
  const ids = [...types.split(';')[0].matchAll(/'([a-z-]+)'/g)].map(m => m[1]);
  assert.deepEqual(connectorCatalog.map(item => item.id), ids);
  assert.equal(new Set(ids).size,31);
  assert.deepEqual(['development','office','ai'].map(c => connectorCatalog.filter(d => d.category === c).length),[11,11,9]);
  assert.deepEqual(connectorPolicy,{accounts:['A','B'], scopes:['summary','breakdown'], lifetimesMs:[30000,300000], windowMs:60000,limit:3,history:8});
  const registry = createOfflineConnectors(1);
  for (const d of connectorCatalog) {
    for (const label of [d.name,d.total,d.subset]) {
      assert(label.en && label['zh-CN'] && Object.isFrozen(label));
    }
    const totals = new Set();
    for (const account of connectorPolicy.accounts) {
      const lease = registry.bind(d.id, account).grant('breakdown',30000);
      const ticket = lease.prepare('breakdown');
      assert.deepEqual(lease.receipt(ticket),{status:'awaitingReview', synthetic:true});
      const preview = lease.confirm(ticket);
      assert.equal(preview.status,'previewOnly');
      assert.equal(preview.synthetic,true);
      assert(preview.total > preview.subset && preview.subset > 0);
      assert.equal(lease.confirm(ticket),preview);
      assert.equal(lease.receipt(ticket),preview);
      totals.add(preview.total);
      const summary = lease.confirm(lease.prepare('summary'));
      assert.deepEqual(summary,{status:'previewOnly',synthetic:true,total:preview.total});
      assert(Object.isFrozen(summary) && Object.isFrozen(ticket));
    }
    assert.equal(totals.size,2);
  }
});

test('both guides map each service to the same two fields as the SDK', () => {
  for (const lang of ['en','zh-CN']) {
    const file = lang === 'en' ? 'CONNECTORS.md' : 'CONNECTORS.zh-CN.md';
    const guide = readFileSync(new URL(file,import.meta.url),'utf8');
    for (const {id,name,total,subset} of connectorCatalog) {
      assert(guide.includes(`| ${name[lang]} | \`${id}\` | ${total[lang]} | ${subset[lang]} |`), id);
    }
  }
});

test('deny unknown versions, URLs, arbitrary data, accessors and expanded scopes without reflecting input', () => {
  throws(() => createOfflineConnectors(2),'unsupportedVersion');
  const r = createOfflineConnectors(1), c = r.bind('email','A');
  assert.equal(c.state().status,'ungranted');
  const l = c.grant('summary',30000);
  for (const value of ['https://example.invalid/private','send','__proto__',null,NaN,Infinity,30001,
    {get token() {throw Error('unexpected read');}, toString() {throw Error('unexpected conversion');}}]) {
    throws(() => r.bind(value,'A'),'invalidBinding');
    throws(() => r.bind('github',value),'invalidBinding');
    throws(() => c.grant(value,30000),'invalidGrant');
    throws(() => c.grant('summary',value),'invalidGrant');
    throws(() => l.prepare(value),'scopeDenied');
    throws(() => l.confirm(value),'invalidTicket');
  }
  throws(() => l.prepare('breakdown'),'scopeDenied');
  assert.equal(c.state().remaining,3);
  assert.equal(c.state().audit.length,8);
  assert(c.state().audit.every(e => ['invalidGrant','scopeDenied','invalidTicket'].includes(e)));
  assert.throws(() => connectorPolicy.accounts.push('C'),TypeError);
  assert.throws(() => {connectorCatalog[0].id = 'send';},TypeError);
});

test('copied tickets and equal IDs from other accounts, services or instances never match', () => {
  const r = createOfflineConnectors(1), a = r.bind('github','A');
  assert.equal(r.bind('github','A'),a);
  const l = a.grant('summary',30000), t = l.prepare('summary');
  throws(() => l.confirm({...t}),'invalidTicket');
  for (const other of [r.bind('github','B'),r.bind('gitlab','A'),setup()]) {
    assert.equal(other.state().remaining,3);
    const m = other.grant('summary',30000), u = m.prepare('summary');
    assert.deepEqual(t,u);
    throws(() => l.receipt(u),'invalidTicket');
    throws(() => m.confirm(t),'invalidTicket');
    other.revoke();
    throws(() => m.receipt(u),'staleGrant');
  }
  assert.equal(l.confirm(t).total,12);
  assert.deepEqual(a.state().audit,['granted','awaitingReview','invalidTicket','invalidTicket','invalidTicket','invalidTicket','previewOnly']);
});

test('late confirmation, regrant, revoke, disconnect, reconnect and disposal fail closed', async () => {
  const r = createOfflineConnectors(1), c = r.bind('rag','A');
  const first = c.grant('breakdown',30000), t = first.prepare('breakdown');
  const late = Promise.resolve().then(() => first.confirm(t));
  const second = c.grant('summary',30000);
  await assert.rejects(late,{message:'staleGrant'});
  throws(() => second.confirm(t),'invalidTicket');
  const u = second.prepare('summary');
  second.confirm(u);
  c.revoke();
  throws(() => second.receipt(u),'staleGrant');
  assert.equal(c.state().status,'revoked');
  const third = c.grant('summary',30000);
  c.disconnect();
  c.revoke();
  throws(() => c.grant('summary',30000),'disconnected');
  c.reconnect();
  throws(() => c.reconnect(),'invalidState');
  assert.equal(c.state().status,'ungranted');
  throws(() => third.prepare('summary'),'staleGrant');
  const last = c.grant('summary',30000);
  r.close(); r.close();
  for (const call of [() => r.bind('rag','A'),c.state,c.reconnect,() => last.prepare('summary')]) throws(call,'closed');
});

test('rolling limit survives regrant and reconnect, expiry is exclusive, history stays bounded', t => {
  t.mock.timers.enable({apis:['Date'],now:1000});
  const c = setup(), l = c.grant('summary',30000), first = l.prepare('summary');
  t.mock.timers.tick(29999);
  l.confirm(first);
  t.mock.timers.tick(1);
  throws(() => l.receipt(first),'staleGrant');
  assert.equal(c.state().status,'expired');
  assert.equal(c.state().scope,null);
  const m = c.grant('summary',300000);
  m.prepare('summary'); m.prepare('summary');
  c.disconnect(); c.reconnect();
  const n = c.grant('summary',300000);
  assert.equal(c.state().refillAt,61000);
  t.mock.timers.tick(29999);
  throws(() => n.prepare('summary'),'rateLimited');
  t.mock.timers.tick(1);
  assert.equal(c.state().remaining,1);
  assert.equal(c.state().refillAt,91000);
  const ticket = n.prepare('summary');
  for (let i=1; i<8; i++) {
    if (i%3 === 1) t.mock.timers.tick(60000);
    n.prepare('summary');
  }
  throws(() => n.prepare('summary'),'historyFull');
  assert.equal(n.receipt(ticket).status,'awaitingReview');
  assert.equal(c.state().audit.length,8);
});

test('clock rollback permanently closes the whole registry', t => {
  t.mock.timers.enable({apis:['Date'],now:3000});
  const r = createOfflineConnectors(1), c = r.bind('github','A');
  const l = c.grant('summary',30000);
  t.mock.timers.setTime(2000);
  throws(() => l.prepare('summary'),'invalidClock');
  throws(() => r.bind('github','B'),'closed');
});
