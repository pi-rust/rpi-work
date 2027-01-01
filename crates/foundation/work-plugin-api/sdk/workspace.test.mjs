import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createClient} from './work.mjs';
import {createWorkspace,createCollection,workspaceLimits} from './workspace.mjs';
const root=()=>createClient({close(){},postMessage(){assert.fail()}}).scope();

test('navigation, tabs, restoration, branch truncation and stale page cleanup',()=>{
  const scope=root();let page,cleanups=0;
  const mount=p=>{page=p;return ()=>cleanups++;};
  const app=createWorkspace(scope,{'/home':mount,'/work/tasks/:id':mount,'/work/tasks/add':mount},'/home');
  const first=page;page.save({filter:'待办'});
  app.move('visit','/work/tasks/t1');assert.equal(page.id,'t1');assert.equal(cleanups,1);
  assert.throws(()=>first.save({filter:'stale'}),/stale/);
  app.move('back');assert.equal(page.state.filter,'待办');app.move('forward');
  app.move('open','/work/tasks/add');assert.equal(page.id,null);assert.equal(page.navigation.tabs.length,2);
  app.move('select',0);app.move('close',1);assert.equal(page.id,'t1');
  app.move('back');app.move('visit','/work/tasks/t2');assert.throws(()=>app.move('forward'),/boundary/);
  assert.throws(()=>app.move('close',0),/lastTab/);
  scope.dispose();assert(page.scope.signal.aborted);assert.throws(()=>app.move('back'),/closed/);
});

test('invalid paths, bounded state, history and failed setup never activate a foreign target',()=>{
  const scope=root();let page;
  const app=createWorkspace(scope,{'/home':p=>{page=p;},'/bad':()=>{throw Error('setup');}},'/home');
  for (const value of ['/unknown','https://example.org','/./home','/home#x','/home%2f','/home?','//home','/../','/constructor']) assert.throws(()=>app.move('visit',value));
  assert.throws(()=>page.save({obj:{}}));assert.throws(()=>page.save({s:'x'.repeat(257)}));
  for(let i=0;i<40;i++) app.move('visit','/home');
  for(let i=1;i<workspaceLimits.history;i++) app.move('back');
  assert.throws(()=>app.move('back'));
  for(let i=1;i<workspaceLimits.tabs;i++) app.move('open','/home');
  assert.throws(()=>app.move('open','/home'),/limit/);assert.throws(()=>app.move('select',99));
  assert.throws(()=>app.move('visit','/bad'),/setup/);assert.throws(()=>app.snapshot(),/closed/);assert(!scope.signal.aborted);
});
const schema={title:'string',done:'boolean',rank:'integer'};
const rows=[{id:'a',title:'测试 UX',done:false,rank:2},{id:'b',title:'ux',done:true,rank:1}];
const get=async()=>({found:true,value:rows,version:1});
const make=(scope,read=get,write=async()=>({version:2}))=>createCollection(scope,{schema,key:'tasks',read,write});
test('bindings share immutable data, sort, filter, count, page, update and detach by navigation',async()=>{
  const scope=root(),events=[],calls=[];
  const store=make(scope,async()=>({...await get(),version:calls.length?2:1,value:calls.length?[rows[1]]:rows}),async args=>{calls.push(args);return {version:2};});
  const app=createWorkspace(scope,{'/a':p=>store.bind(p.scope,s=>events.push(s?.version)),'/b':()=>{}},'/a');
  const first=await store.reload();assert.throws(()=>first.rows[0].rank++);
  assert.deepEqual(store.query({search:'Ux',order:'rank',limit:1}),{total:2,rows:[rows[1]]});
  assert.deepEqual(store.query({where:{done:false}}).rows,[rows[0]]);
  assert.equal(store.query({order:'rank',descending:true,offset:1}).rows[0].id,'b');
  for(const args of [{order:'missing'},{offset:-1},{limit:0},{where:{other:true}}]) assert.throws(()=>store.query(args));
  await assert.rejects(store.commit({...first},[]),/stale/);
  await store.commit(first,[rows[1]]);assert.deepEqual(events,[undefined,1,2]);
  assert.deepEqual(calls,[{expectedVersion:1,changes:[{key:'tasks',value:[rows[1]]}]}]);
  await assert.rejects(store.commit(first,[]),/stale/);
  app.move('visit','/b');await store.reload();assert.equal(events.length,3);
  app.move('back');assert.equal(events.length,4);scope.dispose();assert.throws(()=>store.query(),/closed/);
});
test('reject invalid schema, duplicate ids, unsafe sizes, missing records and malformed replies',async()=>{
  const scope=root();let writes=0;
  const store=make(scope,async()=>({version:0,found:false,value:null}),async()=>{writes++;});
  const base=await store.reload();assert.deepEqual(base.rows,[]);
  for(const attempt of [[...rows,rows[0]],[{}],[{...rows[0],extra:0}],[{...rows[0],rank:1.5}],[{...rows[0],done:'true'}],
    new Array(129),Array.from({length:40},(_,i)=>({...rows[0],id:String(i),title:'界'.repeat(128)}))]) {
    await assert.rejects(store.commit(base,attempt));
  }
  assert.equal(writes,0);
  for(const raw of [null,{version:1,value:null,found:true},{version:-1,value:rows,found:true},{version:1,value:rows,found:false}]) {
    await assert.rejects(make(scope,async()=>raw).reload());
  }
});
test('busy, conflict, uncertain receipt and revocation never retry or publish stale records',async()=>{
  for(const result of ['conflict','timeout',{version:9},'revoked']) {
    const scope=root(),events=[];let send=0,settle;
    const store=make(scope,get,()=>new Promise((resolve,reject)=>{send++;settle=()=>typeof result==='string'&&result!=='revoked'?reject(Error(result)):resolve({version:result.version??2});}));
    store.bind(scope,s=>events.push(s?.version));
    const first=await store.reload(),write=store.commit(first,[]);
    await assert.rejects(store.commit(first,[]),/busy/);await assert.rejects(store.reload(),/busy/);
    if(result==='revoked')scope.dispose();settle();await assert.rejects(write);
    assert.throws(()=>store.query());await assert.rejects(store.commit(first,[]));assert.equal(send,1);
    assert.deepEqual(events,result==='revoked'?[undefined,1]:[undefined,1,undefined]);
  }
});
test('lower versions invalidate the projection and listener faults are contained',async()=>{
  const scope=root(),updates=[];let version=3;
  const store=make(scope,async()=>({...await get(),version}));
  store.bind(scope,v=>{if(v)throw Error('bad observer');});
  store.bind(scope,v=>updates.push(v?.version));
  await store.reload();version=2;await assert.rejects(store.reload(),/stale/);
  assert.throws(()=>store.query(),/unloaded/);version=4;await store.reload();
  assert.deepEqual(updates,[undefined,3,undefined,4]);
});
