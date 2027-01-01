import test from 'node:test';
import assert from 'node:assert/strict';
import {url} from 'node:inspector/promises';
import {profileFixture,memorySnapshot} from './local-profile.mjs';
import {mockHost,debugPanel} from './devtools.mjs';

function privateFixtureHandler() {
  const stop=performance.now()+80;
  let checksum=0;
  while (performance.now()<stop) checksum++;
  return {checksum,data:'fixture content'};
}

test('local CPU sampling covers an SDK call without exposing heap data, scripts, arguments or unapproved function names',async t=>{
  const cap='desktop.state.get';
  const host=mockHost({load:{capability:cap,localOnly:true}},{[cap]:privateFixtureHandler},{grants:[cap]});
  const debug=debugPanel(host.panel);
  t.after(()=>{debug.detach();host.close();});
  const result=await profileFixture(async()=>{
    assert.equal(url(),undefined);
    await assert.rejects(profileFixture(()=>assert.fail()));
    assert.ok((await debug.call('load')).checksum>0);
  });
  assert.equal(debug.profile()[0].count,1);
  assert.ok(result.samples>0);
  assert.match(result.svg,/^<svg .*<rect .*<\/svg>$/);
  assert.doesNotMatch(JSON.stringify(result),/privateFixtureHandler|fixture content|file:\/\/|desktop.state|<script|href=/);
  for (const snapshot of [memorySnapshot(),result.before,result.after]) {
    assert.ok(snapshot.rss>0 && snapshot.heapTotal>=snapshot.heapUsed && snapshot.heapUsed>0);
    assert.ok(snapshot.spaces.length>0);
    assert.ok(snapshot.spaces.every(s=>s.size>=0 && s.used>=0 && s.available>=0));
  }
});

test('invalid labels never start the fixture and a failed fixture releases the local profiler',async()=>{
  let runs=0;
  for (const labels of [['<svg>'],['a'.repeat(65)],Array(129).fill('test'),['x/y']]) {
    await assert.rejects(profileFixture(()=>runs++,{labels}),TypeError);
  }
  assert.equal(runs,0);
  await assert.rejects(profileFixture(()=>{throw new Error('fixture failed');}),/fixture failed/);
  // A fresh entry point avoids measuring an inlined copy of the earlier
  // handler. This sample must have its own explicitly approved frame.
  const result=await profileFixture(()=>new Promise(resolve=>{
    setImmediate(function privateFixtureHandler(){
      const stop=performance.now()+80;
      let work=0;
      while (performance.now()<stop) work++;
      resolve(work);
    });
  }),{labels:['privateFixtureHandler']});
  assert.match(result.svg,/privateFixtureHandler/);
  assert.equal(url(),undefined);
});
