import {createWorkspace, workspaceLimits} from './workspace.mjs';

// Two visible groups share the workspace tab budget. The host caps each JSON value.
const limits = workspaceLimits;
const GROUPS = 2;
const MAX_INSTANCES = limits.tabs; // Keep the in-memory instance pool as small as one tab strip.
const FORMAT = 1;
const layouts = ['columns', 'rows'];
const freeze = Object.freeze;
function checkApp(ok, reason = 'invalid') {
  if (!ok) throw new Error(reason);
}
function record(value) {
  return value !== null && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype;
}
function shape(value, keys) {
  checkApp(record(value) && Object.keys(value).length === keys.length && keys.every(k => Object.hasOwn(value,k)));
}
function nameOf(value) {
  checkApp(typeof value === 'string' && /^[A-Za-z0-9_-]{1,48}$/.test(value) &&
    value !== 'prototype' && !Object.hasOwn(Object.prototype,value));
  return value;
}
function boundedList(list, max, min = 0) {
  checkApp(Array.isArray(list) && list.length >= min && list.length <= max, 'limit');
  return Array.from(list);
}
function position(index, items) {
  checkApp(Number.isInteger(index) && index >= 0 && index < items.length);
  return index;
}
function choices(spec = {}) {
  checkApp(record(spec) && Object.keys(spec).length <= limits.fields);
  return new Map(Object.entries(spec).map(([k,v]) => [nameOf(k),new Set(boundedList(v,limits.rows,1).map(nameOf))]));
}

// Never interpret a link as a URL. Both query names and values come from closed lists.
function declarePages(routes) {
  checkApp(record(routes) && Object.keys(routes).length > 0 && Object.keys(routes).length <= limits.routes);
  const pages = new Map();
  for (const [path,route] of Object.entries(routes)) {
    checkApp(path.startsWith('/') && path.length <= limits.path && record(route) && typeof route.mount === 'function');
    path.slice(1).split('/').forEach(nameOf);
    pages.set(path,{mount:route.mount,params:choices(route.params),fields:choices(route.fields)});
  }
  return function parse(link) {
    checkApp(typeof link === 'string' && link.length <= limits.path);
    const [path,query,...rest] = link.split('?');
    checkApp(!rest.length && pages.has(path),'unknownRoute');
    const page = pages.get(path), params = {};
    if (query !== undefined) {
      for (const part of query.split('&')) {
        const [k,v,...extra] = part.split('=');
        checkApp(!extra.length && !Object.hasOwn(params,k) && page.params.get(k)?.has(v));
        params[k] = v;
      }
    }
    checkApp(Object.keys(params).length === page.params.size);
    const suffix = [...page.params.keys()].map(k => `${k}=${params[k]}`).join('&');
    return {...page,path,params:freeze(params),link:suffix ? `${path}?${suffix}` : path};
  };
}

/** Create a local panel runtime. Only restore and save invoke the supplied versioned adapters. */
export function createAppRuntime(parent, {routes,start,read,write,portable}) {
  if (portable !== undefined) nameOf(portable);
  const parse = declarePages(routes);
  const home = parse(start).link;
  checkApp(typeof read === 'function' && typeof write === 'function');
  const owner = parent.child({isolated:true}), instances = new Map();
  let current, pendingLayout, floor = 0, changing = false;
  owner.effect(() => () => { current = pendingLayout = undefined; instances.clear(); });

  function tab(link, state = {}) {
    const page = parse(link);
    checkApp(record(state) && Object.entries(state).every(([k,v]) => page.fields.get(k)?.has(v)));
    return freeze({link:page.link,state:freeze({...state})});
  }
  function links(list) {
    const result = boundedList(list,limits.tabs).map(link => parse(link).link);
    checkApp(new Set(result).size === result.length);
    return freeze(result);
  }
  function decode(raw, instance) {
    shape(raw,['format','instance','layout','active','groups','recent','pinned']);
    checkApp(raw.format === FORMAT && raw.instance === instance && layouts.includes(raw.layout));
    let count = 0;
    const groups = boundedList(raw.groups,GROUPS,1).map(group => {
      shape(group,['tabs','active']);
      const tabs = boundedList(group.tabs,limits.tabs,1).map(t => {
        shape(t,['link','state']);
        return tab(t.link,t.state);
      });
      count += tabs.length;
      return freeze({tabs:freeze(tabs),active:position(group.active,tabs)});
    });
    checkApp(count <= limits.tabs,'limit');
    const value = freeze({format:FORMAT,instance,layout:raw.layout,active:position(raw.active,groups),
      groups:freeze(groups),recent:links(raw.recent),pinned:links(raw.pinned)});
    checkApp(new TextEncoder().encode(JSON.stringify(value)).length <= limits.bytes,'limit');
    return value;
  }
  function initial(instance, link = home) {
    return decode({format:FORMAT,instance,layout:layouts[0],active:0,
      groups:[{tabs:[tab(link)],active:0}],recent:[link],pinned:[]},instance);
  }
  function live() {
    checkApp(!owner.signal.aborted,'closed');
    checkApp(!changing,'transition');
  }
  function active() {
    live();
    checkApp(current,'inactive');
    return current;
  }
  function idle() {
    const app = active();
    checkApp(!app.pending,'busy');
    return app;
  }
  function snapshot() {
    const app = active();
    return app.snapshot ??= freeze({value:app.value,version:app.version,found:app.found ?? null,busy:!!app.pending,
      canSave:!app.pending && app.version === floor && floor < Number.MAX_SAFE_INTEGER});
  }
  function unmount(app) {
    if (!app) return;
    pendingLayout = undefined;
    app.snapshot = undefined;
    if (app.pending) {
      app.pending = undefined;
      app.version = null;
      app.value = initial(app.id);
    }
    app.view?.dispose();
    app.view = undefined;
  }
  // Replacing a view expires both panes together, including callbacks retained by old DOM nodes.
  function display(app) {
    changing = true;
    try {
      unmount(current);
      current = app;
      if (!app) return;
      app.snapshot = undefined;
      app.view = app.scope.child();
      app.value.groups.forEach(({tabs,active:index},group) => {
        const entry = tabs[index], page = parse(entry.link);
        createWorkspace(app.view,{[page.path]:({scope}) => page.mount(freeze({
          scope,group,instance:app.id,path:page.path,params:page.params,state:entry.state,
          update(state) {
            checkApp(!scope.signal.aborted && current === app,'stale');
            idle();
            const groups = copyGroups(app.value);
            groups[group].tabs[index] = tab(entry.link,state);
            app.value = decode({...app.value,groups},app.id);
            app.snapshot = undefined;
          }
        }))},page.path);
      });
    } catch (error) {
      owner.dispose();
      throw error;
    } finally { changing = false; }
  }
  function activate(id, launch) {
    live();
    nameOf(id);
    let app = instances.get(id);
    if (!app) {
      checkApp(instances.size < MAX_INSTANCES,'limit');
      const value = initial(id,launch);
      app = {id,value,version:null,scope:owner.child({isolated:true})};
      instances.set(id,app);
    } else checkApp(launch === undefined,'exists');
    if (current !== app) display(app);
    return snapshot();
  }
  function close() {
    const app = active();
    display(undefined);
    instances.delete(app.id);
    app.scope.dispose();
  }
  function copyGroups(value) {
    return value.groups.map(({tabs,active}) => ({tabs:[...tabs],active}));
  }
  function move(action, arg, index) {
    const app = idle(), value = app.value, groups = copyGroups(value);
    let {active,layout,pinned} = value;
    const group = groups[active], selected = group.tabs[group.active];
    switch (action) {
      case 'open': group.active = group.tabs.push(tab(arg)) - 1; break;
      case 'visit': group.tabs[group.active] = tab(arg); break;
      case 'select':
        active = position(arg,groups);
        groups[active].active = position(index,groups[active].tabs);
        break;
      case 'close':
        group.tabs.splice(group.active,1);
        if (!group.tabs.length) {
          checkApp(groups.length > 1,'lastTab');
          groups.splice(active,1);
          active = 0;
        } else group.active = Math.min(group.active,group.tabs.length - 1);
        break;
      case 'split':
        checkApp(groups.length < GROUPS,'limit');
        groups.push({tabs:[selected],active:0});
        active = groups.length - 1;
        break;
      case 'merge': {
        checkApp(groups.length === GROUPS);
        const offset = active ? groups[0].tabs.length : 0;
        groups[0] = {tabs:groups.flatMap(g => g.tabs),active:offset + group.active};
        groups.pop(); active = 0;
        break;
      }
      case 'pin': pinned = pinned.includes(selected.link) ? pinned.filter(x => x !== selected.link) : [...pinned,selected.link]; break;
      case 'layout': layout = arg; break;
      default: throw new Error('invalid');
    }
    const next = groups[active].tabs[groups[active].active].link;
    const recent = [next,...value.recent.filter(x => x !== next)].slice(0,limits.tabs);
    app.value = decode({...value,groups,active,layout,pinned,recent},app.id);
    display(app);
    return snapshot();
  }
  async function transfer(save, reviewed, slot) {
    checkApp(slot === 'main' || slot === 'backup');
    const app = idle(), {value,version} = app;
    if (save) checkApp(snapshot().canSave && reviewed === snapshot(),'stale');
    app.snapshot = undefined;
    app.found = null;
    const key = slot === 'backup' ? `app-backup.${app.id}` : `app.${app.id}`;
    const ticket = app.pending = {};
    function valid() {
      checkApp(!owner.signal.aborted && current === app && app.pending === ticket,'stale');
    }
    try {
      const reply = await (save ? write({expectedVersion:version,changes:[{key,value}]}) : read({key}));
      valid();
      shape(reply,save ? ['version'] : ['version','found','value']);
      checkApp(Number.isSafeInteger(reply.version) && reply.version >= floor,'stale');
      if (save) checkApp(reply.version === version + 1,'receipt');
      else {
        checkApp((reply.found === true && reply.version > 0) || (reply.found === false && reply.value === null));
        if (reply.found) app.value = decode(reply.value,app.id);
        app.found = reply.found;
      }
      floor = app.version = reply.version;
    } catch (error) {
      valid();
      app.version = null;
      app.value = initial(app.id);
      throw error;
    } finally {
      if (current === app && app.pending === ticket) {
        app.pending = undefined;
        display(app);
      }
    }
    return snapshot();
  }
  // Public, manually transferred views only. The receiver owns its local
  // instance, history, pins, storage key and version. No implicit storage I/O.
  function encode({layout,active,groups}) {
    checkApp(portable !== undefined,'disabled');
    const text = JSON.stringify({format:FORMAT,profile:portable,layout,active,groups});
    checkApp(text.length <= limits.bytes,'limit'); // All accepted fields are ASCII.
    return text;
  }
  function reviewLayout(text) {
    pendingLayout = undefined;
    const app = idle();
    checkApp(portable !== undefined && typeof text === 'string' && text.length <= limits.bytes);
    const input = JSON.parse(text);
    shape(input,['format','profile','layout','active','groups']);
    const {layout,active,groups} = input;
    const value = decode({...app.value,layout,active,groups},app.id);
    checkApp(encode(value) === text); // Reject duplicate keys, alternate spellings and foreign profiles.
    const review = freeze({target:snapshot(),value});
    pendingLayout = review;
    return review;
  }
  function applyLayout(review) {
    const app = idle();
    checkApp(review && pendingLayout === review && review.target === snapshot(),'stale');
    pendingLayout = undefined;
    app.value = review.value;
    display(app);
    return snapshot();
  }
  return freeze({activate,close,snapshot,move,exportLayout:()=>encode(idle().value),reviewLayout,applyLayout,
    restore:(slot='main') => transfer(false,undefined,slot),
    save:(reviewed,slot='main') => transfer(true,reviewed,slot),
    dispose:owner.dispose});
}
