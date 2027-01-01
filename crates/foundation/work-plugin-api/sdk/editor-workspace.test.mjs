import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createClient} from './work.mjs';
import {createEditorWorkspace, editorLimits} from './editor-workspace.mjs';

function mount(t) {
  const sent = [];
  const client = createClient({close(){},postMessage(value){sent.push(value);}});
  const root = client.scope();
  t.after(() => {client.close();assert.deepEqual(sent,[]);});
  return {root,editor:createEditorWorkspace(root)};
}

test('only the exact live preview can be applied, once, as one undoable change',t => {
  const {editor:e} = mount(t);
  const original = e.edit(e.snapshot(),'a🌱中文\nb',1,5);
  const p = e.review(original,'绿');
  assert.deepEqual(p,{id:'1',version:1,start:1,end:5,before:'🌱中文',after:'绿'});
  assert.equal(e.snapshot(),original);
  assert.throws(() => p.after='other',TypeError);
  assert.throws(() => e.confirm(original,{...p}),/stale/);
  assert.throws(() => e.confirm({...original},p),/stale/);
  const v = e.confirm(original,p);
  assert.deepEqual([v.version,v.text,v.start,v.end],[2,'a绿\nb',1,2]);
  assert.throws(() => e.confirm(v,p),/stale/);
  const back = e.undo(v);
  assert.deepEqual(back,{...original,version:3,canRedo:true});
  assert.throws(() => e.confirm(back,p),/stale/);
  assert.deepEqual(e.redo(back),{...v,version:4});
  const deleted = e.confirm(e.snapshot(),e.review(e.snapshot(),''));
  assert.equal(deleted.text,'a\nb');
  assert.equal(e.confirm(deleted,e.review(deleted,'插入')).text,'a插入\nb');
});

test('selection, edits, replacement, cancellation and identical tab switches fence stale reviews',t => {
  const {editor:e} = mount(t);
  const text = 'aaa';
  let v = e.edit(e.snapshot(),text,0,1);
  const first = e.review(v,'x');
  v = e.select(e.select(v,1,2),0,1);
  assert.equal(v.version,1);
  assert.throws(() => e.confirm(v,first),/stale/);
  const superseded = e.review(v,'x');
  const canceled = e.review(v,'x');
  assert.throws(() => e.confirm(v,superseded),/stale/);
  e.cancel(v);
  assert.throws(() => e.confirm(v,canceled),/stale/);
  const invalidated = e.review(v,'x');
  assert.throws(() => e.review(v,'a'),/unchanged/);
  assert.throws(() => e.confirm(v,invalidated),/stale/);
  const stale = e.review(v,'x');
  const other = e.edit(e.open(v),text,0,1);
  assert.throws(() => e.confirm(other,stale),/stale/);
  assert.throws(() => e.activate(other,'0'),/unknown/);
  const restored = e.activate(other,v.id);
  assert.deepEqual(restored.tabs,['1','2']);
  assert.throws(() => e.edit(v,'late',0,0),/stale/);
  assert.throws(() => e.confirm(restored,stale),/stale/);
  const before = e.review(restored,'x');
  const changed = e.edit(restored,'abc',0,1);
  assert.throws(() => e.confirm(changed,before),/stale/);
  assert.equal(e.undo(changed).text,text);
  assert.equal(e.close(e.snapshot()).id,other.id);
  assert.equal(e.undo(e.snapshot()).text,'');
  assert.throws(() => e.close(e.snapshot()),/lastTab/);
});

test('input bounds and surrogate pair boundaries reject atomically',t => {
  const {editor:e} = mount(t);
  const v = e.edit(e.snapshot(),'🌱',0,0);
  for (const bad of ['\r','\0','\u202e','\u2066','\ud800','\udc00',null,42,'a'.repeat(editorLimits.units+1)]) {
    assert.throws(() => e.edit(v,bad,0,0),/text/);
    assert.throws(() => e.review(v,bad),/text/);
  }
  for (const span of [[1,1],[0,1],[2,0],[-1,0],[2,3],[0,NaN],[0,.5]]) {
    assert.throws(() => e.select(v,...span),/range/);
    assert.throws(() => e.edit(v,'🍎',...span),/range/);
  }
  assert.equal(e.snapshot(),v);
  assert.throws(() => e.review(v,'x'.repeat(editorLimits.units)),/limit/);
  const full = e.edit(v,'x'.repeat(editorLimits.units),0,editorLimits.units);
  assert.throws(() => e.references(full),/needle/);
  assert.equal(e.confirm(full,e.review(full,'')).text,'');
});

test('history and tab limits are bounded and discarded redo branches never return',t => {
  const {editor:e} = mount(t);
  let v = e.snapshot();
  for (let i=1;i<=editorLimits.history+1;i++) v=e.edit(v,String(i),0,0);
  for (let i=0;i<editorLimits.history;i++) v=e.undo(v);
  assert.equal(v.text,'1');
  assert.throws(() => e.undo(v),/boundary/);
  v=e.edit(v,'branch',0,0);
  assert.throws(() => e.redo(v),/boundary/);
  while (v.tabs.length<editorLimits.tabs) v=e.open(v);
  assert.throws(() => e.open(v),/limit/);
  assert.notEqual(e.open(e.close(v)).id,v.id);
});

test('literal references handle overlapping and multiline matches with a hard result cap',t => {
  const {editor:e} = mount(t);
  assert.throws(() => e.references(e.snapshot()),/needle/);
  const a = e.edit(e.snapshot(),'aaa',0,2);
  const b = e.edit(e.open(a),'🌱\naa',3,5);
  assert.deepEqual(e.references(b),{matches:[{id:'1',line:1,start:0,end:2},{id:'1',line:1,start:1,end:3},
    {id:'2',line:2,start:3,end:5}],truncated:false});
  const multi = e.edit(b,'\nx\nx',0,2);
  assert.deepEqual(e.references(multi).matches.map(hit=>hit.line),[1,2]);
  const many = e.edit(multi,'.'.repeat(editorLimits.matches+1),0,1);
  assert.equal(e.references(many).matches.length,editorLimits.matches);
  assert.equal(e.references(many).truncated,true);
});

test('instance identity and parent disposal invalidate pending edits without any transport',t => {
  const {root,editor:e} = mount(t);
  const other = createEditorWorkspace(root);
  const old = e.snapshot(), fresh = other.snapshot();
  const p = e.review(old,'x');
  assert.throws(() => other.confirm(old,p),/stale/);
  other.review(fresh,'x');
  assert.throws(() => other.confirm(fresh,p),/stale/);
  e.dispose();
  assert.throws(() => e.confirm(old,p),/closed/);
  assert.equal(other.snapshot(),fresh);
  root.dispose();
  assert.throws(() => other.edit(fresh,'late',0,0),/closed/);
  assert.throws(() => other.snapshot(),/closed/);
});
