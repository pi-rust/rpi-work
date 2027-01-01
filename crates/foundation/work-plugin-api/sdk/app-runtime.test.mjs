import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createClient} from './work.mjs';
import {workspaceLimits} from './workspace.mjs';
import {createAppRuntime} from './app-runtime.mjs';

const link = '/book?topic=trees&level=two';
const missing = {version:0,found:false,value:null};
function setup(overrides={}) {
  const root = createClient({postMessage(){assert.fail();},close(){}}).scope();
  const pages = new Map(), calls = [], ended = [];
  const mount = page => {
    pages.set(page.group,page);
    return () => {ended.push(page);pages.delete(page.group);};
  };
  const routes = {'/home':{mount},'/book':{mount,params:{topic:['trees','sky'],level:['one','two']},fields:{done:['yes','no']}}};
  const app = createAppRuntime(root,{routes,start:'/home',
    read:async args=>{calls.push(args);return missing;},
    write:async args=>{calls.push(args);return {version:args.expectedVersion+1};},...overrides});
  return {root,app,pages,calls,ended};
}

test('isolated launches and page lifetimes, canonical links and no automatic I/O',()=>{
  const {app,pages,ended,calls,root} = setup();
  app.activate('one','/book?level=two&topic=trees');
  const old = pages.get(0);
  assert.deepEqual(old.params,{topic:'trees',level:'two'});
  assert.throws(()=>old.update({done:'unknown'}));
  old.update({done:'yes'});
  app.move('pin');app.move('split');
  assert(old.scope.signal.aborted);
  assert.throws(()=>old.update({}),/stale/);
  pages.get(1).update({done:'no'});
  app.move('layout','rows');app.move('select',0,0);
  assert.equal(pages.get(0).state.done,'yes');assert.equal(pages.get(1).state.done,'no');
  const first = app.snapshot();
  assert.throws(()=>first.value.groups[0].tabs.push({}));
  assert.deepEqual(first.value.pinned,[link]);assert.deepEqual(first.value.recent,[link]);
  app.activate('two');assert.equal(pages.size,1);assert.deepEqual(app.snapshot().value.pinned,[]);
  assert.throws(()=>app.activate('one',link),/exists/);
  assert.deepEqual(app.activate('one').value,first.value);
  app.move('select',1,0);app.move('merge');assert.equal(app.snapshot().value.groups[0].active,1);
  app.move('close');assert.throws(()=>app.move('close'),/lastTab/);
  app.close();assert.throws(()=>app.snapshot(),/inactive/);
  app.activate('one');assert.equal(pages.get(0).path,'/home');
  root.dispose();assert.equal(pages.size,0);assert(ended.every(p=>p.scope.signal.aborted));
  assert.throws(()=>app.activate('two'),/closed/);assert.deepEqual(calls,[]);
});

test('only declared links, field values and bounded tabs are accepted',()=>{
  const {app} = setup();
  for(const id of ['..','a/b','__proto__','constructor','x'.repeat(49)])assert.throws(()=>app.activate(id));
  const start = app.activate('one');
  for(const path of ['/other','/home?','/home#top','//home','/../home','https://invalid','/home\\..','/home%00',
    '/book','/book?topic=trees','/book?topic=sky&level=other',link+'&x=1',link+'&topic=sky',link+'=',link+'?',link+'\n',link+'%2f']) {
    assert.throws(()=>app.move('visit',path));assert.equal(app.snapshot(),start);
  }
  for(let i=1;i<workspaceLimits.tabs;i++) app.move('open',link);
  assert.throws(()=>app.move('split'),/limit/);assert.throws(()=>app.move('open',link),/limit/);
  assert.throws(()=>app.move('select',1,0));assert.throws(()=>app.move('select',0,1.1));
  assert.throws(()=>app.move('layout','hidden'));assert.throws(()=>app.move('unknown'));
});

test('one reviewed commit, cold restore, separate keys and partition-wide version',async()=>{
  const {app,calls,pages} = setup();app.activate('one');
  await assert.rejects(app.save(app.snapshot()),/stale/);assert.deepEqual(calls,[]);
  const old = await app.restore();assert.deepEqual(calls,[{key:'app.one'}]);
  app.move('open',link);app.move('pin');app.move('split');app.move('visit','/home');app.move('layout','rows');
  const previous = app.snapshot();pages.get(0).update({done:'yes'});
  for(const review of [old,previous,{...app.snapshot()}])await assert.rejects(app.save(review),/stale/);
  const review = app.snapshot();app.activate('two');await app.restore();assert.deepEqual(calls[1],{key:'app.two'});
  app.activate('one');await assert.rejects(app.save(review),/stale/);
  const saved = await app.save(app.snapshot());assert.equal(saved.version,1);
  assert.deepEqual(calls[2],{expectedVersion:0,changes:[{key:'app.one',value:review.value}]});
  assert(!app.activate('two').canSave);await assert.rejects(app.restore(),/stale/);
  const cold = setup({read:async()=>({version:1,found:true,value:structuredClone(saved.value)})});
  cold.app.activate('one');assert.deepEqual((await cold.app.restore()).value,saved.value);
  assert.equal(cold.pages.get(0).state.done,'yes');assert.equal(cold.pages.get(1).path,'/home');
});

test('malformed or foreign records clear the old view before any new page mounts',async()=>{
  const seed = setup().app.activate('one',link).value;
  for(const mutate of [v=>v.format++,v=>v.instance='two',v=>v.extra='x',v=>v.groups=[],v=>v.groups[0].active=1,
    v=>v.groups[0].tabs[0].state={done:1},v=>v.groups[0].tabs[0].link='/book',v=>v.pinned=['/home','/home'],
    v=>v.recent=['//home'],v=>v.active=-1,v=>v.layout='fixed',v=>v.groups.push(v.groups[0],v.groups[0])]) {
    const value = structuredClone(seed);mutate(value);
    const {app,pages,calls} = setup({read:async()=>({version:3,found:true,value})});
    app.activate('one',link);app.move('pin');await assert.rejects(app.restore());
    assert.equal(pages.get(0).path,'/home');assert.deepEqual(app.snapshot().value.pinned,[]);
    assert.equal(app.snapshot().version,null);await assert.rejects(app.save(app.snapshot()));assert.deepEqual(calls,[]);
  }
});

test('rejected reads and uncertain commits never retry or authorize another save',async()=>{
  for(const reply of [null,{version:-1,found:false,value:null},{...missing,value:{}},{...missing,version:2**53},
    {...missing,found:0},new Error('revoked')]) {
    const {app} = setup({read:async()=>{if(reply instanceof Error)throw reply;return reply;}});
    app.activate('one',link);await assert.rejects(app.restore());assert.equal(app.snapshot().version,null);
  }
  for(const reply of [null,{version:2},{version:0},new Error('conflict'),new Error('revoked'),new Error('timeout')]) {
    let count = 0;
    const {app} = setup({write:async()=>{count++;if(reply instanceof Error)throw reply;return reply;}});
    app.activate('one',link);await app.restore();await assert.rejects(app.save(app.snapshot()));
    assert.equal(app.snapshot().version,null);await assert.rejects(app.save(app.snapshot()));assert.equal(count,1);
  }
});

test('pending work blocks edits, late success and rejection expire across switches, close and shutdown',async()=>{
  for(const end of ['switch','close','dispose']) for(const save of [true,false]) for(const reject of [true,false]) {
    let finish;
    const wait = ()=>new Promise((resolve,fail)=>{finish=()=>reject?fail(Error('old')):resolve(save?{version:1}:missing);});
    const {app,pages,root} = setup(save?{write:wait}:{read:wait});
    app.activate('one',link);if(save)await app.restore();
    const pending = save?app.save(app.snapshot()):app.restore();
    assert(app.snapshot().busy);assert.throws(()=>app.move('pin'),/busy/);
    assert.throws(()=>pages.get(0).update({}),/busy/);await assert.rejects(app.restore(),/busy/);
    if(end==='dispose')root.dispose();
    else {if(end==='close')app.close();app.activate('two');app.activate('one');app.move('pin');}
    finish();await assert.rejects(pending,/stale/);
    if(end==='dispose')assert.equal(pages.size,0);
    else {assert.deepEqual(app.snapshot().value.pinned,['/home']);assert.equal(app.snapshot().version,null);}
  }
});

test('backup is a separately reviewed local key, restoring it does not overwrite the main record',async()=>{
  const records = new Map();let version = 0, writes = 0;
  const {app} = setup({
    read:async({key})=>({version,found:records.has(key),value:records.get(key)??null}),
    write:async({changes,expectedVersion})=>{
      assert.equal(expectedVersion,version);assert.equal(changes.length,1);writes++;
      records.set(changes[0].key,changes[0].value);return {version:++version};
    }
  });
  app.activate('one');await app.restore();await app.save(app.snapshot());
  app.move('open',link);const reviewed = app.snapshot();
  await assert.rejects(app.save(reviewed,'../foreign'));await assert.rejects(app.restore('other'));
  await app.save(reviewed,'backup');assert.deepEqual([...records.keys()],['app.one','app-backup.one']);
  await assert.rejects(app.save(reviewed,'backup'),/stale/);
  assert.equal((await app.restore()).value.groups[0].tabs.length,1);
  assert.deepEqual((await app.restore('backup')).value,reviewed.value);assert.equal(writes,2);
  assert.equal(records.get('app.one').groups[0].tabs.length,1);
});

test('oversized values, exhausted versions and invalid setup fail closed',async()=>{
  const fields = Object.fromEntries(Array.from({length:workspaceLimits.fields},(_,i)=>['longFieldName'+i,['v'.repeat(48)]]));
  const state = Object.fromEntries(Object.entries(fields).map(([key,[value]])=>[key,value]));
  const {app,calls} = setup({routes:{'/home':{fields,mount(){}}},read:async()=>({version:1,found:true,value})});
  const value = structuredClone(app.activate('one').value);
  value.groups[0].tabs=Array.from({length:workspaceLimits.tabs},()=>({link:'/home',state}));
  assert(Buffer.byteLength(JSON.stringify(value))>workspaceLimits.bytes);
  await assert.rejects(app.restore(),/limit/);assert(!app.snapshot().canSave);assert.deepEqual(calls,[]);
  const exhausted = setup({read:async()=>({...missing,version:Number.MAX_SAFE_INTEGER})}).app;
  exhausted.activate('one');await exhausted.restore();await assert.rejects(exhausted.save(exhausted.snapshot()),/stale/);
  const broken = setup({routes:{'/home':{mount(){throw Error('setup');}}}});
  assert.throws(()=>broken.app.activate('one'),/setup/);assert.throws(()=>broken.app.snapshot(),/closed/);
  assert(!broken.root.signal.aborted);
});

test('portable layouts are explicit, local, previewed and bound to the target snapshot',async()=>{
  const legacy=setup();legacy.app.activate('one');assert.throws(()=>legacy.app.exportLayout(),/disabled/);
  const portable='guide-v1', source=setup({portable}), target=setup({portable});
  source.app.activate('source',link);source.pages.get(0).update({done:'yes'});source.app.move('pin');source.app.move('split');
  const code=source.app.exportLayout();
  assert.deepEqual(Object.keys(JSON.parse(code)),['format','profile','layout','active','groups']);
  assert(!code.includes('source'));
  const {app,pages,calls}=target;app.activate('receiver');app.move('pin');await app.restore();calls.length=0;
  const before=app.snapshot(),page=pages.get(0),preview=app.reviewLayout(code);
  assert.equal(app.snapshot(),before);assert.equal(pages.get(0),page);
  assert.throws(()=>app.applyLayout({...preview}),/stale/);
  const after=app.applyLayout(preview);
  assert.equal(after.value.instance,'receiver');assert.equal(after.version,before.version);
  assert.deepEqual(after.value.pinned,before.value.pinned);assert.deepEqual(after.value.recent,before.value.recent);
  assert.deepEqual(after.value.groups,source.app.snapshot().value.groups);assert(page.scope.signal.aborted);
  assert.throws(()=>app.applyLayout(preview),/stale/);
  const old=app.reviewLayout(code);pages.get(0).update({});assert.throws(()=>app.applyLayout(old),/stale/);
  const switched=app.reviewLayout(code);app.activate('other');app.activate('receiver');assert.throws(()=>app.applyLayout(switched),/stale/);
  for(const bad of [code.replace('guide-v1','other'),code.replace('"format":1','"format":2,"format":1'),code.replace('/book','https://host'),code.replace('yes','script'),code.replace('"active":1','"active":9')+' ',code.slice(0,-1)+',"version":8}',code.repeat(100)]){
    const previous=app.reviewLayout(code);assert.throws(()=>app.reviewLayout(bad));assert.throws(()=>app.applyLayout(previous),/stale/);
  }
  assert.deepEqual(calls,[]);assert.deepEqual(source.calls,[]);
  const ticket=app.reviewLayout(code);target.root.dispose();assert.throws(()=>app.applyLayout(ticket),/closed/);
});
