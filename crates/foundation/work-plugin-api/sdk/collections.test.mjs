import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createClient} from './work.mjs';
import {createDatabase,databaseLimits as limits} from './collections.mjs';

const mount=()=>createClient({close(){},postMessage(){assert.fail();}}).scope();
const schema={
  bins:{fields:{name:'string'},indexes:[{fields:['name'],unique:true}]},
  parts:{fields:{bin:'string',label:'string',ready:'boolean',x:'integer',y:'integer'},references:{bin:'bins'},
    indexes:[{fields:['bin','ready']},{fields:['bin','label'],unique:true}]}
};
const bins=[{id:'b',name:'East'},{id:'a',name:'West'}];
const parts=[{id:'p1',label:'工具 Blue',bin:'b',ready:true,x:3,y:4},
  {id:'p2',label:'Blue',bin:'b',ready:true,x:1,y:0},{id:'p3',label:'Blue',bin:'a',ready:false,x:3,y:1}];
function fixture() {
  const stored=new Map(),writes=[],reads=[];
  let version=0;
  const read=async({key})=>{
    reads.push(key);
    return {version,found:stored.has(key),value:structuredClone(stored.get(key)??null)};
  };
  const write=async args=>{
    writes.push(args);
    if(args.expectedVersion!==version) throw Error('conflict');
    for(const {key,value} of args.changes) stored.set(key,structuredClone(value));
    return {version:++version};
  };
  const open=(options={},parent=mount())=>createDatabase(parent,{name:'depot',schema,read,write,...options});
  const db=open();
  const seed=async()=>db.commit(await db.reload(),{bins,parts});
  return {db,open,seed,read,stored,writes,reads};
}

test('no implicit IO, atomic initialization, immutable joins and compound filtering before pagination',async()=>{
  const {db,seed,reads,writes,open}=fixture();
  assert.deepEqual(reads,[]);assert.throws(()=>db.query('parts'),/unloaded/);
  const s=await seed();
  assert.deepEqual(reads,['depot.bins','depot.parts','depot.history']);
  assert.deepEqual(writes,[{expectedVersion:0,changes:[{key:'depot.bins',value:bins},{key:'depot.parts',value:parts},
    {key:'depot.history',value:[{version:1,generation:1,collections:['bins','parts']}]}]}]);
  assert.deepEqual(await open().reload(),s);assert.equal(await db.reload(),s);
  assert.throws(()=>s.tables.parts[0].x++);assert.throws(()=>s.history[0].collections.pop());
  const page=db.query('parts',{where:{bin:'b',ready:true},join:'bin',sum:'x',order:['x','label'],search:'bLuE',limit:1,offset:1});
  assert.deepEqual(page,{total:2,sum:4,rows:[parts[0]],related:[bins[0]]});
  assert.throws(()=>page.related[0].name='x');
  assert.deepEqual(db.query('parts',{nearest:{x:3,y:0}}).rows,[parts[2],parts[1],parts[0]]);
  assert.deepEqual(db.query('parts',{where:{id:'p1'},search:'工具'}).rows,[parts[0]]);
  assert.deepEqual(db.query('parts',{order:['x','y'],descending:true}).rows,[parts[0],parts[2],parts[1]]);
  for(const bad of [{unknown:true},{sum:'bin'},{nearest:{bin:1}},{where:{id:1}},{order:['no']},{order:['id','id']},
    {limit:0},{join:'label'},{where:{ready:'true'}},{where:{missing:true}},{search:'\n'},{offset:-1}]) assert.throws(()=>db.query('parts',bad));
});

test('closed schema, foreign keys, uniqueness, UTF-8 value and entire request limits reject before dispatch',async()=>{
  const {db,seed,open,writes}=fixture();
  for(const bad of [null,{}, {history:schema.bins},{parts:schema.parts}, {bins:{fields:{id:'string'}}},
    {bins:{fields:{k:'string'},indexes:[{fields:['constructor']}]}},JSON.parse('{"__proto__":{}}')])
    assert.throws(()=>open({schema:bad}));
  const s=await seed();
  const invalid=[{}, {other:[]},{bins:[]},{bins:[...bins,{id:'x',name:'East'}]},
    {bins:[...bins,bins[0]]},{parts:[...parts,{...parts[0],id:'z'}]}, {parts:new Array(129)},
    {bins:Array.from({length:12},(_,i)=>({id:String(i),name:'测'.repeat(250)+i}))}];
  for(const change of [{bin:'none'},{id:'__proto__'},{label:'\udfff'},{x:0.5},{x:Infinity},{extra:true},{ready:0}])
    invalid.push({parts:[{...parts[0],...change}]});
  for(const changes of invalid) await assert.rejects(db.commit(s,changes));
  const large=open({name:'big',schema:{a:schema.bins,b:schema.bins}});
  const rows=Array.from({length:30},(_,i)=>({id:String(i),name:'x'.repeat(238)+i}));
  await assert.rejects(large.commit(await large.reload(),{a:rows,b:rows}),/limit/);
  assert.equal(writes.length,1);
  await db.commit(s,{bins:[],parts:[]});assert.equal(writes.length,2);
});

test('reviewed identity, concurrent writers and ambiguous receipts fail closed without retry',async()=>{
  const {db,seed,open,writes}=fixture();const a=await seed(),other=open(),b=await other.reload();
  await assert.rejects(db.commit(b,{parts:[]}),/stale/);
  const pending=db.commit(a,{parts:[]});await assert.rejects(db.reload(),/busy/);await pending;
  assert.deepEqual(writes.at(-1).changes.map(c=>c.key),['depot.parts','depot.history']);
  await assert.rejects(other.commit(b,{bins}),/conflict/);assert.throws(()=>other.query('bins'),/unloaded/);
  await assert.rejects(other.commit(b,{bins}),/stale/);assert.equal(writes.length,3);
  for(const reply of [null,{version:2},{version:4},{version:3,extra:1}]) {
    const bad=open({write:async()=>reply});const base=await bad.reload();
    await assert.rejects(bad.commit(base,{bins}));assert.throws(()=>bad.query('bins'),/unloaded/);
  }
});

test('no publication of partial, malformed, rolled back or contradictory snapshots',async()=>{
  const {open,read,seed,stored}=fixture();await seed();
  let fault;
  const db=open({read:async args=>{
    const value=await read(args);return fault&&args.key==='depot.parts'?fault:value;
  }});
  const events=[];db.bind(mount(),s=>events.push(s?.version));await db.reload();
  for(const bad of [{version:1,found:true,value:[]},{version:2,found:true,value:parts},{version:0,found:false,value:null},
    {version:1,found:false,value:null},{version:1,found:true,value:null},{version:1,found:1,value:parts}]) {
    fault=bad;await assert.rejects(db.reload());assert.equal(events.at(-1),undefined);
  }
  assert.deepEqual(events.filter(Boolean),[1]);
  stored.set('depot.history',[{version:2,generation:1,collections:['parts'] }]);await assert.rejects(open().reload(),/history/);
  stored.delete('depot.history');await assert.rejects(open().reload(),/inconsistent/);
});

test('view bindings limit records and fields, detach with owner, invalidate on denial',async()=>{
  const {open,seed,read}=fixture();await seed();let revoked=false;
  const db=open({read:args=>{if(revoked) throw Error('denied');return read(args);}});
  const owner=mount(),events=[],view={fields:['label'],where:{bin:'b'}};
  db.bindView(owner,'parts',view,value=>events.push(value));
  view.fields.push('bin');view.where.bin='a';
  const s=await db.reload();assert.deepEqual(events,[undefined,{version:1,rows:[{label:parts[0].label},{label:'Blue'}]}]);
  await db.commit(s,{parts:[parts[2]]});assert.deepEqual(events.at(-1),{version:2,rows:[]});
  revoked=true;await assert.rejects(db.reload(),/denied/);assert.equal(events.at(-1),undefined);
  owner.dispose();revoked=false;await db.reload();assert.equal(events.length,4);
  assert.throws(()=>db.bind(owner,()=>{}));assert.throws(()=>db.bindView(mount(),'bins',{fields:['id'],where:{bad:1}},()=>{}));
});

test('late successes and denials after parent disposal cannot reach a new mount',async()=>{
  for(const op of ['read','write']) for(const fail of [true,false]) {
    const {open,seed,reads}=fixture();await seed();const parent=mount(),events=[];
    const pending=Promise.withResolvers();const db=open({[op]:()=>pending.promise},parent);
    db.bind(parent,v=>events.push(v?.version));
    const work=op==='write'?db.commit(await db.reload(),{parts:[]}):db.reload();
    parent.dispose();const fresh=open();await fresh.reload();const count=reads.length;
    if(fail)pending.reject(Error('denied'));else pending.resolve({version:2});
    await assert.rejects(work,/closed/);assert.equal(reads.length,count);
    assert.deepEqual(events,op==='write'?[undefined,1]:[undefined]);assert.equal(fresh.query('parts').total,3);
    assert.throws(()=>db.query('parts'),/closed/);
  }
});

test('explicit finite refresh updates another window, stops on denial or abort, never writes',async t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  const {db,open,seed,read,reads,writes}=fixture(),s=await seed();let revoked=false;
  const peer=open({read:args=>{if(revoked)throw Error('denied');return read(args);}});
  const events=[];peer.bind(mount(),v=>events.push(v?.version));const base=await peer.reload();
  const controller=new AbortController(),options={signal:controller.signal,intervalMs:limits.minMs,rounds:2};
  for(const bad of [{rounds:0},{rounds:31},{intervalMs:1},{signal:null}])await assert.rejects(peer.watch({...options,...bad}));
  const watch=peer.watch(options);await assert.rejects(peer.commit(base,{bins}),/busy/);
  await db.commit(s,{parts:[]});assert.deepEqual(events,[undefined,1]);
  const tick=async()=>{t.mock.timers.tick(limits.minMs);await new Promise(resolve=>setImmediate(resolve));};
  await tick();await tick();await watch;const count=reads.length;await tick();assert.equal(reads.length,count);
  assert.deepEqual(events,[undefined,1,2]);assert.equal(writes.length,2);
  const stopped=peer.watch(options);controller.abort();await stopped;await tick();assert.equal(reads.length,count);
  revoked=true;const denial=assert.rejects(peer.watch({...options,signal:new AbortController().signal}),/denied/);
  await tick();await denial;assert.equal(events.at(-1),undefined);
});

test('history bounded and migration explicit, atomic, validated, retiring the old mount',async()=>{
  const {db,open,seed,writes}=fixture();let base=await seed();
  for(let i=0;i<limits.history;i++)base=await db.commit(base,{bins});
  assert.equal(base.history.length,limits.history);assert.equal(base.history[0].version,2);
  const next={...schema,bins:{fields:{title:'string'}}};
  await assert.rejects(db.migrate(base,next,{bins,parts}));await assert.rejects(db.migrate(base,next,{parts}));
  const tables={bins:bins.map(({id,name})=>({id,title:name})),parts};
  const version=await db.migrate(base,next,tables);assert.equal(writes.at(-1).changes.length,3);
  await assert.rejects(db.reload(),/closed/);await assert.rejects(open().reload(),/generation/);
  const migrated=await open({schema:next,generation:2}).reload();assert.equal(migrated.version,version);
  assert.deepEqual(migrated.tables,tables);assert.equal(migrated.history.at(-1).generation,2);
});

test('aborted in-flight refresh drops its late reply after a new manual reload',async t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  const {open,seed,read,reads}=fixture();await seed();
  const deferred=Promise.withResolvers(),events=[];let paused=false;
  const db=open({read:args=>paused?deferred.promise:read(args)});
  db.bind(mount(),s=>events.push(s?.version));await db.reload();paused=true;
  const controller=new AbortController();
  const result=assert.rejects(db.watch({signal:controller.signal,intervalMs:limits.minMs,rounds:3}),/stopped/);
  t.mock.timers.tick(limits.minMs);await new Promise(resolve=>setImmediate(resolve));
  controller.abort();await result;assert.throws(()=>db.query('bins'),/unloaded/);
  paused=false;await db.reload();const count=reads.length;
  deferred.resolve({version:99,found:false,value:null});t.mock.timers.tick(limits.maxMs);
  await new Promise(resolve=>setImmediate(resolve));assert.equal(reads.length,count);
  assert.deepEqual(events,[undefined,1,undefined,1]);assert.equal(db.query('bins').total,2);
});

test('schema changes cannot overwrite a concurrent update or skip complete validation',async()=>{
  const {open,seed,db,writes}=fixture(),base=await seed(),other=open(),before=await other.reload();
  await assert.rejects(other.migrate(before,schema,{parts:[]}),/schema/);
  await db.commit(base,{parts:[]});
  await assert.rejects(other.migrate(before,schema,{bins,parts}),/conflict/);
  assert.throws(()=>other.query('parts'),/unloaded/);assert.equal(writes.length,3);
  assert.deepEqual((await other.reload()).tables.parts,[]);
});

test('listeners are bounded, isolated on failure and released with the child scope',async()=>{
  const {db}=fixture(),owner=mount();let calls=0;
  db.bind(owner,s=>{if(s)throw Error('local failure');});
  const detach=Array.from({length:limits.bindings-1},()=>db.bind(owner,s=>{if(s)calls++;}));
  assert.throws(()=>db.bind(owner,()=>{}),/limit/);const s=await db.reload();assert.equal(calls,limits.bindings-1);
  db.bind(owner,()=>{});detach.forEach(f=>f());await db.commit(s,{bins});assert.equal(calls,limits.bindings-1);
  db.dispose();assert(!owner.signal.aborted);owner.dispose();
});

test('vault backup validates all relations, preserves local history and rejects stale restores',async()=>{
  const {db,seed,writes,open}=fixture();
  const empty=await db.reload();assert.throws(()=>db.backup(empty));
  const first=await seed(),copy=structuredClone(db.backup(first));
  const second=await db.commit(first,{parts:[]});assert.throws(()=>db.backup(first));
  for(const patch of [{name:'another'},{generation:2},{sourceVersion:3},{grants:[]},{tables:{bins}},
    {tables:{bins:[],parts}},{tables:{bins:[...bins,...bins],parts}},{tables:{bins,parts:[],unexpected:[]}}]){
    assert.throws(()=>db.previewBackup({...copy,...patch}));
  }
  const checked=db.previewBackup(copy);assert.equal(checked.target,second);
  copy.tables.parts[0].label='changed';assert.equal(checked.tables.parts[0].label,parts[0].label);
  assert.equal(writes.length,2);
  const restored=await db.commit(checked.target,checked.tables);
  assert.deepEqual(restored.tables,first.tables);assert.equal(restored.history.length,3);
  await assert.rejects(db.commit(checked.target,checked.tables),/stale/);
  const race=db.previewBackup(db.backup(restored)),other=open();
  await other.commit(await other.reload(),{parts:[]});
  await assert.rejects(db.commit(race.target,race.tables),/conflict/);
  assert.throws(()=>db.previewBackup(copy));assert.equal((await db.reload()).tables.parts.length,0);
  db.dispose();assert.throws(()=>db.previewBackup(copy),/closed/);
});
