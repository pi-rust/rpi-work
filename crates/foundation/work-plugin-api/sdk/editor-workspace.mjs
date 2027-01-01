import {createWorkspace, workspaceLimits} from './workspace.mjs';

/** Per-panel bounds. Text and selections use textarea UTF-16 code units. */
export const editorLimits = Object.freeze({
  tabs:workspaceLimits.tabs, history:workspaceLimits.history, units:16 * 1024,
  needle:workspaceLimits.text, matches:workspaceLimits.rows
});

function editorCheck(valid, code) {
  if (!valid) throw new Error(code);
}

// Textarea values use LF. Reject lone surrogates and invisible direction overrides
// so that a reviewed span is unambiguous and round-trips through the control.
function checkText(text) {
  editorCheck(typeof text === 'string' && text.length <= editorLimits.units &&
    !/[\x00-\x08\x0b-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/u.test(text),'text');
}

function position(text,start,end) {
  const boundary = n => Number.isInteger(n) && n >= 0 && n <= text.length &&
    !(text.charCodeAt(n) >= 0xdc00 && text.charCodeAt(n) <= 0xdfff);
  editorCheck(boundary(start) && boundary(end) && start <= end,'range');
  return {text,start,end};
}

/** Create an isolated in-memory editor with one empty tab owned by the panel. */
export function createEditorWorkspace(parent) {
  const owner = parent.child({isolated:true});
  const documents = new Map();
  let serial = 1, current, view, pending, tabs;
  owner.effect(() => () => {
    documents.clear();
    current = view = pending = tabs = undefined;
  });
  function refresh() {
    pending = undefined;
    const {id,version,value,past,future} = current;
    view = Object.freeze({id,version,...value,tabs,canUndo:!!past.length,canRedo:!!future.length});
    return view;
  }
  function mount({id,navigation}) {
    if (!documents.has(id)) documents.set(id,{id,version:0,value:position('',0,0),past:[],future:[]});
    current = documents.get(id);
    tabs = Object.freeze(navigation.tabs.map(path => path.split('/').at(-1)));
    refresh();
  }
  const app = createWorkspace(owner,{'/doc/:id':mount},'/doc/1');
  function snapshot() {
    editorCheck(!owner.signal.aborted,'closed');
    return view;
  }
  function check(expected) {
    editorCheck(snapshot() === expected,'stale');
  }
  function open(expected) {
    check(expected);
    editorCheck(tabs.length < editorLimits.tabs,'limit');
    app.move('open','/doc/'+(++serial));
    return view;
  }
  function activate(expected,id) {
    check(expected);
    editorCheck(documents.has(id),'unknown');
    if (id !== view.id) app.move('select',tabs.indexOf(id));
    return view;
  }
  function close(expected) {
    check(expected);
    app.move('close',tabs.indexOf(view.id));
    documents.delete(expected.id);
    return view;
  }
  function select(expected,start,end) {
    check(expected);
    const next = position(view.text,start,end);
    if (start === view.start && end === view.end) return view;
    current.value = next;
    return refresh();
  }
  function change(next,destination) {
    destination.push(current.value);
    if (destination.length > editorLimits.history) destination.shift();
    current.value = next;
    current.version++;
    return refresh();
  }
  function edit(expected,text,start,end) {
    check(expected);
    if (view.text === text) return select(expected,start,end);
    checkText(text);
    const next = position(text,start,end);
    current.future.length = 0;
    return change(next,current.past);
  }
  function history(expected,redo) {
    check(expected);
    const {past,future} = current;
    const source = redo ? future : past;
    editorCheck(source.length,'boundary');
    return change(source.pop(),redo ? past : future);
  }
  function review(expected,after) {
    check(expected);
    pending = undefined;
    checkText(after);
    const {id,version,text,start,end} = view;
    const before = text.slice(start,end);
    editorCheck(before !== after,'unchanged');
    editorCheck(text.length - before.length + after.length <= editorLimits.units,'limit');
    pending = Object.freeze({id,version,start,end,before,after});
    return pending;
  }
  function cancel(expected) {
    check(expected);
    pending = undefined;
  }
  function confirm(expected,proposal) {
    check(expected);
    editorCheck(pending && pending === proposal,'stale');
    const {text,start,end} = view;
    pending = undefined;
    const next = text.slice(0,start) + proposal.after + text.slice(end);
    return edit(expected,next,start,start + proposal.after.length);
  }
  function references(expected) {
    check(expected);
    const needle = view.text.slice(view.start,view.end);
    editorCheck(needle.length && needle.length <= editorLimits.needle,'needle');
    const matches = [];
    for (const {id,value:{text}} of documents.values()) {
      let from = 0, line = 1, start;
      while ((start = text.indexOf(needle,from)) !== -1) {
        if (matches.length === editorLimits.matches) return {matches,truncated:true};
        for (; from < start; from++) if (text[from] === '\n') line++;
        matches.push({id,line,start,end:start + needle.length});
        // Count embedded line breaks too. Allow overlapping literal matches.
        if (text[from++] === '\n') line++;
      }
    }
    return {matches,truncated:false};
  }
  return Object.freeze({snapshot,open,activate,close,select,edit,review,cancel,confirm,references,
    undo:expected => history(expected,false),redo:expected => history(expected,true),dispose:owner.dispose});
}
