// Optional protocol 1 helpers for a single mounted application. No URL handling.
export const workspaceLimits = Object.freeze({routes:32, tabs:8, history:32, path:160,
  fields:16, text:256, rows:128, listeners:32, bytes:8192}); // desktop.data value ceiling
const wl = workspaceLimits;
const token = /^[A-Za-z0-9_-]{1,48}$/;
function ensure(ok, code='invalid') { if (!ok) throw new Error(code); }
function plain(v) { return v && typeof v==='object' && Object.getPrototypeOf(v)===Object.prototype; }
function label(k) { return typeof k==='string' && token.test(k) && !Object.hasOwn(Object.prototype,k) && k!=='prototype'; }
function scalar(v) {
  return typeof v==='boolean' || Number.isSafeInteger(v) ||
    (typeof v==='string' && v.length<=wl.text && !/[\x00-\x1f\x7f]/.test(v));
}
function fields(v) {
  ensure(plain(v) && Object.keys(v).length<=wl.fields && Object.entries(v).every(([k,x])=>label(k)&&scalar(x)));
  return Object.freeze({...v});
}

/** Mount exact routes or a final /:id parameter. Page callbacks expire on every transition. */
export function createWorkspace(parent, routes, start) {
  const views = new Map(Object.entries(routes));
  ensure(views.size && views.size<=wl.routes);
  function segments(path) {
    ensure(typeof path==='string' && path.length<=wl.path && path.startsWith('/'));
    return path.slice(1).split('/');
  }
  for (const [path,setup] of views) {
    const parts=segments(path);
    ensure(parts.length && typeof setup==='function' && parts.every((s,i)=>label(s)||(i===parts.length-1&&s===':id')));
  }
  function page(path) {
    const parts=segments(path);
    ensure(parts.every(label));
    const id=parts.pop(), exact=views.has(path);
    const route=exact ? path : '/'+[...parts,':id'].join('/');
    ensure(views.has(route),'unknownRoute');
    return {path,route,id:exact?null:id,state:fields({})};
  }
  let tabs=[{entries:[page(start)],index:0}], active=0, current, changing=false;
  const app=parent.child({isolated:true});
  app.effect(()=>()=>{tabs=[];current=undefined;views.clear();});
  function check() { ensure(!app.signal.aborted,'closed'); }
  function snapshot() {
    check();
    const tab=tabs[active];
    return Object.freeze({tabs:Object.freeze(tabs.map(t=>t.entries[t.index].path)),active,
      back:tab.index>0,forward:tab.index+1<tab.entries.length});
  }
  function mount() {
    const tab=tabs[active], entry=tab.entries[tab.index];
    changing=true;
    try {
      current?.dispose();
      const scope=current=app.child();
      const save=value=>{
        ensure(!scope.signal.aborted && current===scope,'stale');
        entry.state=fields(value);
      };
      const cleanup=views.get(entry.route)(Object.freeze({...entry,save,scope,navigation:snapshot()}));
      if (cleanup!==undefined) {
        ensure(typeof cleanup==='function');
        scope.effect(()=>cleanup);
      }
      check();
    } catch (e) {app.dispose();throw e;}
    finally {changing=false;}
  }
  function select(index) {
    ensure(Number.isInteger(index)&&index>=0&&index<tabs.length);
    return index;
  }
  function move(action,value) {
    check(); ensure(!changing,'transition');
    const tab=tabs[active];
    switch(action) {
      case 'open':
        ensure(tabs.length<wl.tabs,'limit');
        tabs.push({entries:[page(value)],index:0}); active=tabs.length-1; break;
      case 'visit': {
        const next=page(value);
        tab.entries.splice(tab.index+1,Infinity,next);
        if(tab.entries.length>wl.history) tab.entries.shift();
        tab.index=tab.entries.length-1; break;
      }
      case 'select': active=select(value); break;
      case 'close':
        ensure(tabs.length>1,'lastTab'); tabs.splice(select(value),1);
        active=Math.min(active-Number(value<active),tabs.length-1);break;
      case 'back':ensure(snapshot().back,'boundary');tab.index--;break;
      case 'forward':ensure(snapshot().forward,'boundary');tab.index++;break;
      default:throw new Error('invalid');
    }
    mount();
  }
  mount();
  return Object.freeze({move,snapshot,dispose:app.dispose});
}

/** A closed scalar schema and bounded, immutable query snapshots for one project partition key. */
export function createCollection(parent,{key,schema,read,write}) {
  ensure(label(key) && plain(schema) && typeof read==='function' && typeof write==='function');
  const columns=Object.entries(schema);
  ensure(columns.length && columns.length<wl.fields && columns.every(([k,t])=>label(k)&&k!=='id'&&['string','boolean','integer'].includes(t)));
  const scope=parent.child(), listeners=new Set();
  let data, revision=0, busy=false, publishing=false;
  scope.effect(()=>()=>{listeners.clear();data=undefined;});
  function live(){ensure(!scope.signal.aborted,'closed');}
  function decode(rows) {
    ensure(Array.isArray(rows) && rows.length<=wl.rows,'limit');
    const ids=new Set();
    const copy=Array.from(rows,raw=>{
      const row=fields(raw);
      ensure(label(row.id) && !ids.has(row.id) && Object.keys(row).length===columns.length+1,'schema');
      ids.add(row.id);
      for(const [k,t] of columns) ensure(Object.hasOwn(row,k)&&(t==='integer'?Number.isSafeInteger(row[k]):typeof row[k]===t),'schema');
      return row;
    });
    ensure(new TextEncoder().encode(JSON.stringify(copy)).length<=wl.bytes,'limit');
    return Object.freeze(copy);
  }
  function publish(next) {
    data=next;publishing=true;
    try {
      for (const handle of [...listeners]) {
        if(listeners.has(handle)) try { handle(next); } catch { listeners.delete(handle); }
      }
    } finally {publishing=false;}
  }
  async function perform(operation) {
    live();ensure(!busy&&!publishing,'busy');busy=true;
    try {
      const next=await operation(); live();
      ensure(next.version>=revision,'stale');revision=next.version;
      publish(Object.freeze(next));live();return data;
    } catch(e) {
      if (!scope.signal.aborted) publish(undefined);
      throw e;
    } finally {busy=false;}
  }
  function reload() {
    return perform(async()=>{
      const raw=await read({key});live();
      ensure(plain(raw) && Number.isSafeInteger(raw.version) && raw.version>=0 &&
        (raw.found===true || (raw.found===false && raw.value===null)),'response');
      return {version:raw.version,rows:decode(raw.found?raw.value:[])};
    });
  }
  // Use the exact snapshot the human reviewed. Never queue or retry an uncertain write.
  async function commit(expected,rows) {
    live();ensure(expected && expected===data && data.version<Number.MAX_SAFE_INTEGER,'stale');
    const value=decode(rows);
    return perform(async()=>{
      const result=await write({expectedVersion:expected.version,changes:[{key,value}]});live();
      ensure(plain(result)&&result.version===expected.version+1,'response');
      return {version:result.version,rows:value};
    });
  }
  function query({search='',where={},order='id',descending=false,limit=wl.rows,offset=0}={}) {
    live(); ensure(data,'unloaded');
    const known=k=>k==='id'||columns.some(([name])=>name===k);
    ensure(typeof search==='string'&&scalar(search)&&known(order)&&typeof descending==='boolean'&&
      Number.isInteger(limit)&&limit>0&&limit<=wl.rows&&Number.isInteger(offset)&&offset>=0&&offset<=wl.rows);
    const predicates=Object.entries(fields(where));ensure(predicates.every(([k])=>known(k)));
    const text=search.toLowerCase();
    const rows=data.rows.filter(row=>predicates.every(([k,v])=>row[k]===v)&&
      (!text||Object.values(row).some(v=>String(v).toLowerCase().includes(text))));
    rows.sort((a,b)=>(a[order]<b[order]?-1:a[order]>b[order]?1:0)*(descending?-1:1));
    return Object.freeze({total:rows.length,rows:Object.freeze(rows.slice(offset,offset+limit))});
  }
  function bind(owner,listener) {
    live();ensure(typeof listener==='function'&&listeners.size<wl.listeners,'limit');
    const callback=value=>listener(value);
    return owner.effect(signal=>{
      ensure(!signal.aborted,'closed'); listeners.add(callback);
      try {callback(data);} catch(e) {listeners.delete(callback);throw e;}
      return ()=>listeners.delete(callback);
    });
  }
  return Object.freeze({reload,commit,query,bind,dispose:scope.dispose});
}
