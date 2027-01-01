// Protocol 1. Host value and argument ceilings come from scoped_data.rs.
/** Conservative limits for a mounted, non-sensitive project database. */
export const databaseLimits = Object.freeze({collections:8, fields:16, indexes:8, rows:128, text:256,
  valueBytes:8192, commitBytes:15360, history:12, bindings:32, minMs:1000, maxMs:60000, rounds:30});
const dl=databaseLimits;
function requireData(ok,code='invalid') { if(!ok) throw new Error(code); }
const dbName=k=>typeof k==='string' && /^[a-zA-Z0-9_-]{1,48}$/.test(k) &&
  !Object.hasOwn(Object.prototype,k) && k!=='prototype';
const dbInt=(n,min=0,max=Number.MAX_SAFE_INTEGER)=>Number.isSafeInteger(n)&&n>=min&&n<=max;
const dbText=s=>typeof s==='string'&&s.length<=dl.text&&!/[\p{Cc}\p{Cs}]/u.test(s);
const encodedSize=v=>new TextEncoder().encode(JSON.stringify(v)).length;
function dbObject(v,allowed) {
  requireData(v && typeof v==='object' && Object.getPrototypeOf(v)===Object.prototype);
  const keys=Reflect.ownKeys(v);
  for(const k of keys) {
    const d=Object.getOwnPropertyDescriptor(v,k);
    requireData(dbName(k)&&d.enumerable&&'value' in d&&(!allowed||allowed.includes(k)));
  }
  return keys;
}
function dbList(v,max,min=0) {
  requireData(Array.isArray(v)&&dbInt(v.length,min,max),'limit');
  return Array.from(v);
}
function dbColumns(keys,fields) {
  const list=dbList(keys,dl.fields,1);
  requireData(new Set(list).size===list.length&&list.every(k=>dbName(k)&&Object.hasOwn(fields,k)),'field');
  return list;
}
function dbSchema(schema) {
  const names=dbObject(schema).sort();
  requireData(dbInt(names.length,1,dl.collections)&&!names.includes('history'),'schema');
  const specs=new Map();
  for(const name of names) {
    const spec=schema[name];
    dbObject(spec,['fields','references','indexes']);
    const {fields,references={},indexes=[]}=spec;
    const columns=dbObject(fields).sort();
    requireData(dbInt(columns.length,1,dl.fields-1)&&!columns.includes('id')&&
      columns.every(k=>['string','integer','boolean'].includes(fields[k])),'schema');
    const refs=dbObject(references);
    requireData(refs.every(k=>fields[k]==='string'&&names.includes(references[k])),'reference');
    const types={id:'id',...fields};
    const indices=dbList(indexes,dl.indexes).map(index=>{
      dbObject(index,['fields','unique']);
      const {unique=false}=index;
      requireData(typeof unique==='boolean');
      return {unique,keys:dbColumns(index.fields,types)};
    });
    specs.set(name,{columns:['id',...columns],types,refs:{...references},indices});
  }
  return specs;
}
function dbValue(type,v) {
  requireData(type==='id'?dbName(v):type==='integer'?Number.isSafeInteger(v):
    type==='string'?dbText(v):type==='boolean'&&typeof v==='boolean','field');
  return v;
}
const dbTuple=(keys,row)=>JSON.stringify(keys.map(k=>row[k]));
// Validate the complete candidate, including references from unchanged collections.
function dbBuild(specs,input) {
  requireData(dbObject(input).length===specs.size,'schema');
  const tables={},lookup=new Map();
  for(const [name,{columns,types,indices}] of specs) {
    const ids=new Map(),indexes=indices.map(index=>({...index,buckets:new Map()}));
    lookup.set(name,{ids,indexes});
    const rows=dbList(input[name],dl.rows).map(source=>{
      requireData(dbObject(source,columns).length===columns.length,'schema');
      const row=Object.freeze(Object.fromEntries(columns.map(k=>[k,dbValue(types[k],source[k])])));
      requireData(!ids.has(row.id),'unique');ids.set(row.id,row);
      for(const {keys,unique,buckets} of indexes) {
        const key=dbTuple(keys,row);
        requireData(!unique||!buckets.has(key),'unique');
        if(!buckets.has(key)) buckets.set(key,[]);
        buckets.get(key).push(row);
      }
      return row;
    });
    requireData(encodedSize(rows)<=dl.valueBytes,'limit');
    tables[name]=Object.freeze(rows);
  }
  for(const [name,{refs}] of specs) for(const [field,target] of Object.entries(refs)) {
    requireData(tables[name].every(r=>lookup.get(target).ids.has(r[field])),'reference');
  }
  return {tables:Object.freeze(tables),lookup};
}
function dbHistory(input,names,generation,version) {
  let previous=0,last;
  const history=dbList(input,dl.history,1).map(entry=>{
    dbObject(entry,['version','generation','collections']);
    const keys=dbList(entry.collections,names.length,1);
    requireData(dbInt(entry.generation,1,generation),'generation');
    requireData(dbInt(entry.version,previous+1,version)&&
      (last===undefined||entry.generation===last||entry.generation===last+1)&&
      (last===undefined||last===entry.generation||keys.length===names.length)&&
      new Set(keys).size===keys.length&&keys.every(k=>names.includes(k)),'history');
    previous=entry.version;last=entry.generation;
    return Object.freeze({version:previous,generation:last,collections:Object.freeze(keys)});
  });
  requireData(last===generation,'generation');
  requireData(encodedSize(history)<=dl.valueBytes,'limit');
  return Object.freeze(history);
}
function dbMatch(spec,where) {
  const pairs=dbObject(where,spec.columns).map(k=>[k,dbValue(spec.types[k],where[k])]);
  return row=>pairs.every(([k,v])=>v===row[k]);
}
function dbQuery(spec,rows,{indexes,ids},options) {
  dbObject(options,['where','order','search','offset','limit','descending','sum','join','nearest']);
  const {where={},order=['id'],search='',offset=0,limit=dl.rows,descending=false,sum,nearest}=options;
  const match=dbMatch(spec,where),sort=dbColumns(order,spec.types);
  requireData(dbText(search)&&dbInt(offset,0,dl.rows)&&dbInt(limit,1,dl.rows)&&typeof descending==='boolean');
  const text=search.toLowerCase();
  const index=indexes.filter(i=>i.keys.every(k=>Object.hasOwn(where,k))).sort((a,b)=>b.keys.length-a.keys.length)[0];
  const candidates=Object.hasOwn(where,'id')?[ids.get(where.id)].filter(Boolean):
    index?index.buckets.get(dbTuple(index.keys,where))??[]:rows;
  const results=candidates.filter(r=>match(r)&&(!text||spec.columns.some(k=>
    spec.types[k]==='string'&&r[k].toLowerCase().includes(text))));
  const scores=new Map();
  if(nearest!==undefined) {
    const axes=dbObject(nearest,spec.columns);
    requireData(axes.length&&axes.every(k=>spec.types[k]==='integer'&&Number.isSafeInteger(nearest[k])));
    for(const row of results) scores.set(row,Math.hypot(...axes.map(k=>row[k]-nearest[k])));
  }
  results.sort((a,b)=>{
    if(scores.size&&scores.get(a)!==scores.get(b)) return scores.get(a)-scores.get(b);
    for(const k of sort) if(a[k]!==b[k]) return (a[k]<b[k]?-1:1)*(descending?-1:1);
    return a.id<b.id?-1:a.id>b.id?1:0;
  });
  let totalValue;
  if(sum!==undefined) {
    requireData(dbName(sum)&&spec.types[sum]==='integer');
    totalValue=results.reduce((n,r)=>{requireData(Number.isSafeInteger(n+r[sum]),'overflow');return n+r[sum];},0);
  }
  return {total:results.length,sum:totalValue,rows:Object.freeze(results.slice(offset,offset+limit))};
}

/** One database per mount. Adapters must use the same local binding for every key. */
export function createDatabase(parent,{name,schema,generation=1,read,write}) {
  requireData(dbName(name)&&dbInt(generation,1)&&typeof read==='function'&&typeof write==='function');
  const specs=dbSchema(schema),names=[...specs.keys()],keys=[...names,'history'];
  const key=k=>name+'.'+k;
  const scope=parent.child(),listeners=new Set();
  let data,lookup,revision=0,busy=false,watching=false;
  const live=()=>requireData(!scope.signal.aborted&&!parent.signal.aborted,'closed');
  scope.effect(()=>()=>{data=lookup=undefined;for(const stop of [...listeners])stop.dispose();});
  function publish(next,indices) {
    data=next;lookup=indices;
    for(const binding of [...listeners]) {
      if(!listeners.has(binding)) continue;
      try {binding.notify();} catch {binding.dispose();}
    }
  }
  function bind(owner,listener) {
    live();requireData(typeof listener==='function'&&listeners.size<dl.bindings,'limit');
    const binding={notify(){live();requireData(!owner.signal.aborted,'closed');listener(data);}};
    binding.dispose=owner.effect(()=>()=>listeners.delete(binding));
    listeners.add(binding);
    try {binding.notify();} catch(e) {binding.dispose();throw e;}
    return binding.dispose;
  }
  function bindView(owner,collection,view,listener) {
    live();dbObject(view,['where','fields']);
    const {where={},fields}=view;
    const spec=specs.get(collection);
    requireData(spec&&typeof listener==='function');
    const match=dbMatch(spec,where),columns=dbColumns(fields,spec.types);
    return bind(owner,s=>listener(s&&Object.freeze({version:s.version,rows:Object.freeze(
      s.tables[collection].filter(match).map(r=>Object.freeze(Object.fromEntries(columns.map(k=>[k,r[k]])))))})));
  }
  function query(collection,options={}) {
    live();requireData(data,'unloaded');const spec=specs.get(collection);requireData(spec,'schema');
    const result=dbQuery(spec,data.tables[collection],lookup.get(collection),options);
    if(options.join!==undefined) {
      const target=dbName(options.join)&&spec.refs[options.join];requireData(target,'reference');
      result.related=Object.freeze(result.rows.map(r=>lookup.get(target).ids.get(r[options.join])));
    }
    return Object.freeze(result);
  }
  function available() {live();requireData(!busy&&!watching,'busy');}
  // Abort detaches this observation, never the host operation. The late result
  // cannot invalidate a later manual reload, even if the adapter never settles.
  async function readKey(k,signal) {
    const args={key:key(k)};
    if(!signal)return read(args);
    let stop;
    const cancelled=new Promise((_,reject)=>{stop=()=>reject(new Error('stopped'));});
    signal.addEventListener('abort',stop);scope.signal.addEventListener('abort',stop);
    try {return await Promise.race([read(args),cancelled]);}
    finally {signal.removeEventListener('abort',stop);scope.signal.removeEventListener('abort',stop);}
  }
  async function load(signal) {
    const check=()=>{live();requireData(!signal?.aborted,'stopped');};
    const values={};let version,found;
    try {
      for(const k of keys) {
        check();const reply=await readKey(k,signal);check();
        dbObject(reply,['version','found','value']);
        requireData(dbInt(reply.version,revision)&&typeof reply.found==='boolean'&&
          (reply.found?reply.version>0&&Array.isArray(reply.value):reply.value===null),'response');
        requireData(version===undefined||(version===reply.version&&found===reply.found),'inconsistent');
        ({version,found}=reply);values[k]=reply.value??[];
      }
      const history=found?dbHistory(values.history,names,generation,version):Object.freeze([]);
      delete values.history;
      const {tables,lookup:indices}=dbBuild(specs,values);
      const next=Object.freeze({version,generation,tables,history});
      check();
      if(data?.version===version) requireData(JSON.stringify(next)===JSON.stringify(data),'inconsistent');
      else {revision=version;publish(next,indices);}
      live();return data;
    } catch(error) {
      live();publish(undefined);live();throw error;
    }
  }
  async function reload() {
    available();busy=true;
    try {return await load();} finally {busy=false;}
  }
  async function save(expected,changes,target) {
    available();requireData(data&&expected===data&&revision<Number.MAX_SAFE_INTEGER,'stale');
    const migrating=target!==null,model=migrating?dbSchema(target):specs;
    const updated=dbObject(changes,names);
    requireData(updated.length&&(!migrating||(updated.length===names.length&&model.size===names.length&&
      names.every(n=>model.has(n))&&data.history.length&&generation<Number.MAX_SAFE_INTEGER)),'schema');
    const {tables,lookup:indices}=dbBuild(model,{...expected.tables,...changes});
    const version=revision+1,nextGeneration=generation+Number(migrating);
    const collections=data.history.length?updated.sort():names;
    const history=dbHistory([...data.history,{version,generation:nextGeneration,collections}].slice(-dl.history),
      names,nextGeneration,version);
    const puts=collections.map(n=>({key:key(n),value:tables[n]}));
    puts.push({key:key('history'),value:history});
    const args={expectedVersion:revision,changes:puts};
    requireData(encodedSize(args)<=dl.commitBytes,'limit');
    available();busy=true;
    try {
      const receipt=await write(args);live();dbObject(receipt,['version']);
      requireData(receipt.version===version,'response');revision=version;
      if(migrating) {publish(undefined);live();scope.dispose();return version;}
      publish(Object.freeze({version,generation,tables,history}),indices);live();return data;
    } catch(error) {
      live();publish(undefined);live();throw error;
    } finally {busy=false;}
  }
  // One finite, read-only session. Do not overlap bridge requests or retry failures.
  async function watch({signal,intervalMs,rounds}) {
    available();requireData(data,'unloaded');
    requireData(signal instanceof AbortSignal&&!signal.aborted&&dbInt(intervalMs,dl.minMs,dl.maxMs)&&dbInt(rounds,1,dl.rounds));
    watching=true;
    try {
      for(let i=0;i<rounds&&!signal.aborted;i++) {
        live();
        await new Promise(resolve=>{
          const timer=setTimeout(done,intervalMs);
          function done() {
            clearTimeout(timer);
            signal.removeEventListener('abort',done);scope.signal.removeEventListener('abort',done);resolve();
          }
          signal.addEventListener('abort',done);scope.signal.addEventListener('abort',done);
        });
        live();if(!signal.aborted)await load(signal);
      }
    } finally {watching=false;}
  }
  // Data only. The host vault owns encryption and local binding. Restoring
  // creates a new history entry, never rolls the local version backwards.
  function backup(expected) {
    available();requireData(data && expected===data && data.history.length,'stale');
    const value=Object.freeze({format:1,name,generation,sourceVersion:data.version,tables:data.tables});
    requireData(encodedSize({expectedVersion:Number.MAX_SAFE_INTEGER,value})<=dl.commitBytes,'limit');
    return value;
  }
  function previewBackup(value) {
    available();
    dbObject(value,['format','name','generation','sourceVersion','tables']);
    requireData(data && value.format===1 && value.name===name && value.generation===generation &&
      dbInt(value.sourceVersion,1,data.version) && encodedSize(value)<=dl.commitBytes,'backup');
    const {tables}=dbBuild(specs,value.tables);
    return Object.freeze({target:data,tables,sourceVersion:value.sourceVersion});
  }
  return Object.freeze({reload,query,bind,bindView,watch,backup,previewBackup,dispose:scope.dispose,
    commit:(expected,changes)=>save(expected,changes,null),
    async migrate(expected,next,tables){requireData(next!=null);return save(expected,tables,next);}});
}
