import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {runInNewContext} from 'node:vm';
import {mockHost} from './devtools.mjs';
import {source} from './dev/archive.mjs';

const dir = new URL('../../../../examples/work-plugin-editor-services/',import.meta.url);
const read = path => readFileSync(new URL(path,dir),'utf8');
const plugin = JSON.parse(read('plugin.json'));
const {actions,panels} = JSON.parse(read('panels/component.json'));
const html = read('panels/'+panels[0].entry);
const [bootstrap,controller] = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(match=>match[1]);
const take = 'desktop.takeUiAction', offer = 'desktop.offerEditorServices';
const tick = () => new Promise(resolve=>setImmediate(resolve));
const text = '🌱 fn 变量() {  \n  变量();\n}\n变';
const start = 27;
const context = {kind:'editorSelection',path:'src/hello.rs',text,start,end:start+Buffer.byteLength(text)};
const invocation = {action:'suggest',slot:'editor.selection.actions',context,editorReference:'local-1'};

function mount(standalone = false) {
  const elements = Object.fromEntries([...html.matchAll(/id="(\w+)"/g)].map(([,id])=>[id,{value:''}]));
  const document = {getElementById:id=>elements[id],documentElement:{style:{}}};
  const handlers = new Map();
  const window = {
    addEventListener:(name,fn)=>handlers.set(name,fn),
    removeEventListener:name=>handlers.delete(name),
    dispatchEvent:event=>handlers.get(event.type)?.(event)
  };
  const messages = [];
  const parent = {postMessage:data=>messages.push(structuredClone(data))};
  const globals = {document,window,parent,TextEncoder,MessageChannel,setTimeout,clearTimeout,CustomEvent};
  if (standalone) runInNewContext(bootstrap,globals);
  runInNewContext(controller,globals);
  return {elements,handlers,parent,messages};
}

async function open(t,{action=invocation,local=true,grants=[take,offer],send}={}) {
  const calls = [], requests = [];
  const host = mockHost(actions,{
    [take]:args=>{ calls.push('take'); assert.deepEqual(args,{}); return action; },
    [offer]:(args,{signal})=>{
      calls.push('offer'); requests.push(args);
      return send ? send(args,signal) : {offered:args.items.length};
    }
  },{local,grants});
  t.after(()=>host.close());
  const {elements,handlers} = mount();
  await handlers.get('work-ready')({detail:host.panel});
  return {host,ui:elements,calls,requests};
}

test('the distributable example has one local project panel and a one-shot protocol 1 handshake', async () => {
  const bytes = source(fileURLToPath(dir))();
  assert.ok(bytes.includes(Buffer.from(html)));
  assert.equal(bytes.includes(Buffer.from('node:test')),false);
  assert.deepEqual(actions,{take:{capability:take,localOnly:true},offer:{capability:offer,localOnly:true}});
  const [panel,button] = plugin.contributions;
  assert.equal(panel.scope,'project');
  assert.equal(button.scope,'project');
  assert.equal(panel.slot,'workspace.bottom.panels');
  assert.equal(panel.id,panels[0].id);
  assert.equal(button.id,invocation.action);
  assert.equal(button.slot,invocation.slot);
  assert.deepEqual(button.action,{type:'runAction',target:panel.id});
  const {handlers,parent,messages,elements} = mount(true);
  assert.deepEqual(messages,[{type:'rpi-component-ready',protocol:1}]);
  let closed = false;
  const port = {postMessage:data=>messages.push(structuredClone(data)),close(){closed=true;}};
  const init = {source:parent,data:{type:'rpi-component-init',protocol:1},ports:[port]};
  handlers.get('message')({...init,source:{}});
  handlers.get('message')({...init,ports:[]});
  assert.equal(port.onmessage,undefined);
  handlers.get('message')(init);
  assert.equal(handlers.has('message'),false);
  assert.deepEqual(messages.at(-1),{type:'call',id:'1',action:'take',arguments:{}});
  port.onmessage({data:{type:'theme',locale:'zh-CN',mode:'dark'}});
  port.onmessage({data:{type:'result',id:'1',value:invocation}});
  await tick();
  assert.equal(elements.inspect.textContent,'查看选区分析');
  assert.equal(messages.length,2);
  const done = elements.inspect.onclick();
  const request = messages.at(-1);
  assert.equal(request.action,'offer');
  assert.equal(request.arguments.reference,invocation.editorReference);
  port.onmessage({data:{type:'result',id:'1',value:{offered:1}}});
  assert.match(elements.status.textContent,/正在提交/);
  port.onmessage({data:{type:'result',id:'2',value:{offered:request.arguments.items.length}}});
  await done;
  assert.match(elements.status.textContent,/已提交/);
  handlers.get('pagehide')();
  assert.equal(closed,true);
});

test('inspection offers fifteen inert kinds with absolute UTF-8 offsets and plain diff text', async t => {
  const {ui,requests,calls} = await open(t);
  assert.deepEqual(calls,['take']);
  await ui.inspect.onclick();
  const [{reference,items}] = requests;
  assert.equal(reference,invocation.editorReference);
  assert.deepEqual(items.map(item=>item.kind).sort(),['codeLens','definition','diagnostic','diff','documentLink','documentSymbol','fileIcon','fold','hover','inlayHint','language','references','semanticToken','virtualDocument','workspaceSymbol']);
  assert.ok(items.every(item=>!('edits' in item)));
  const item = kind=>items.find(row=>row.kind===kind);
  assert.deepEqual(item('definition').range,{start:35,end:41});
  assert.equal(item('workspaceSymbol').path,context.path);
  assert.equal(item('language').language,'rust');
  assert.equal(item('diff').text,'-🌱 fn 变量() {  \n+🌱 fn 变量() {');
  assert.equal(item('virtualDocument').text,text);
  await ui.format.onclick();
  assert.deepEqual(calls,['take','offer']);
});

test('only the chosen edits are proposed and each expected value matches original bytes', async t => {
  for (const [id,kinds] of [['format',['formatting']],['fix',['quickFix']],['complete',['completion','inlineCompletion']],['rename',['rename']]]) {
    const {ui,calls,requests} = await open(t);
    assert.equal(ui.rename.disabled,true);
    ui.name.value = 'wrong name'; ui.name.oninput();
    assert.equal(ui.rename.disabled,true);
    ui.name.value = '新名称'; ui.name.oninput();
    assert.equal(ui.rename.disabled,false);
    assert.deepEqual(calls,['take']);
    await Promise.all([ui[id].onclick(),ui[id].onclick()]);
    assert.deepEqual(calls,['take','offer']);
    const {items} = requests[0];
    assert.deepEqual(items.map(item=>item.kind),kinds);
    for (const item of items) {
      let result = Buffer.from(text);
      for (const {range,expected,text:replacement} of item.edits.toReversed()) {
        const a = range.start-start, b = range.end-start;
        assert.equal(result.subarray(a,b).toString(),expected);
        result = Buffer.concat([result.subarray(0,a),Buffer.from(replacement),result.subarray(b)]);
      }
      assert.equal(result.toString(),id==='rename'?text.replaceAll('变量','新名称'):id==='complete'?text+'量':text.replace('{  ','{'));
    }
    assert.equal(ui.name.value,'');
  }
});

test('missing reference, older host, remote project, wrong action and malformed selection fail closed',async t=>{
  for (const options of [{local:false},{grants:[offer]},{action:null},{action:{...invocation,editorReference:undefined}},
    {action:{...invocation,slot:'conversation.selection.actions'}},{action:{...invocation,action:'other'}},
    {action:{...invocation,context:{...context,end:start+text.length}}}]) {
    const {ui,requests} = await open(t,options);
    assert.equal(ui.inspect.disabled,true);
    await ui.inspect.onclick();
    assert.equal(requests.length,0);
  }
  const {ui,requests} = await open(t,{grants:[take]});
  await ui.format.onclick();
  assert.equal(requests.length,0);
  assert.match(ui.status.textContent,/Could not confirm/);
});

test('revocation and remount fence late offers and never replay an old reference',async t=>{
  for (const mode of ['revoke','navigate','close']) {
    let settle;
    const {host,ui,calls} = await open(t,{send:()=>new Promise(resolve=>{settle=resolve;})});
    const pending = ui.format.onclick();
    await tick();
    host[mode](offer);
    await pending;
    const fresh = await open(t,{action:{...invocation,editorReference:'local-2'}});
    settle({offered:1});
    await tick();
    assert.match(ui.status.textContent,/Could not confirm/);
    assert.equal(ui.inspect.disabled,true);
    assert.deepEqual(calls,['take','offer']);
    assert.deepEqual(fresh.calls,['take']);
    await fresh.ui.fix.onclick();
    assert.equal(fresh.requests[0].reference,'local-2');
  }
});

test('oversized rename and malformed receipts cannot report success or trigger retries', async t=>{
  // This fits the 64 KiB service envelope, but exceeds the protocol 1 bridge limit.
  const repeated = 'a '.repeat(300);
  const {ui,calls} = await open(t,{action:{...invocation,context:{...context,text:repeated,end:start+repeated.length}}});
  ui.name.value='b'; ui.name.oninput();
  await ui.rename.onclick();
  assert.deepEqual(calls,['take']);
  assert.match(ui.status.textContent,/smaller/);
  const other = await open(t,{send:()=>({offered:0})});
  await other.ui.inspect.onclick();
  await other.ui.inspect.onclick();
  assert.deepEqual(other.calls,['take','offer']);
  assert.match(other.ui.status.textContent,/Could not confirm/);
});


test('panel teardown drops a late selection and cannot re-enable a retired panel', async () => {
  const {handlers,parent,elements} = mount(true);
  const calls = [];
  const port = {postMessage:message=>calls.push(message.action),close(){}};
  handlers.get('message')({source:parent,data:{type:'rpi-component-init',protocol:1},ports:[port]});
  handlers.get('pagehide')();
  port.onmessage({data:{type:'result',id:'1',value:invocation}});
  await tick();
  await elements.inspect.onclick();
  assert.equal(elements.inspect.disabled,true);
  assert.deepEqual(calls,['take']);
});

function languageAction(text,path='sample.rs') {
  return {...invocation,context:{...context,path,text,end:start+Buffer.byteLength(text)}};
}

test('explicit local LSP diagnostics convert UTF-16 through CRLF to absolute UTF-8 edits',async t=>{
  const source = '🌻 中文  \r\nHashMap::new()\t';
  const {ui,calls,requests}=await open(t,{action:languageAction(source)});
  assert.deepEqual(calls,['take']);
  await ui.lsp.onclick();
  assert.deepEqual(calls,['take','offer']);
  assert.equal(requests.length,1);
  const {items,reference}=requests[0];
  assert.equal(reference,invocation.editorReference);
  const spans=['🌻 中文','🌻 中文  \r\nHashMap::new()'].map((prefix,i)=>{
    const pos = start+Buffer.byteLength(prefix);
    return {start:pos,end:pos+(i?1:2)};
  });
  assert.deepEqual(items.map(i=>i.kind),['diagnostic','diagnostic','formatting','quickFix']);
  assert.deepEqual(items.slice(0,2).map(i=>i.range),spans);
  assert.deepEqual(items[2].edits.map(i=>i.range),spans);
  assert.deepEqual(items[2].edits.map(i=>i.expected),['  ','\t']);
  assert.deepEqual(items[3].edits,[{range:{start,end:start},text:'use std::collections::HashMap;\n',expected:''}]);
  await ui.lsp.onclick();
  assert.equal(requests.length,1);
});

test('local language actions are file-specific, inert and absent for unsupported suffixes',async t=>{
  for (const [file,selection,expected] of [['main.rs','fn','fn example()'],['src.py','def','def example():'],['a.js','function','function example()'],['a.py','Path("a")','from pathlib import Path']]) {
    const {ui,requests}=await open(t,{action:languageAction(selection,file)});
    await ui.lsp.onclick();
    const [item]=requests[0].items;
    assert.equal(item.kind,'quickFix');
    assert.equal(item.edits[0].text.startsWith(expected),true);
  }
  for (const [file,selection,disabled] of [['a.txt','fn',false],['a.unknown','fn',true],['a.py','from pathlib import Path\nPath("x")',false],['a.rs','a  \n'.repeat(33),false]]) {
    const {ui,requests}=await open(t,{action:languageAction(selection,file)});
    assert.equal(ui.lsp.disabled,disabled);
    await ui.lsp.onclick();
    assert.equal(requests.length,0);
  }
});

test('LSP client rejects unsolicited server requests, bad positions, stale IDs, commands and edits outside the virtual selection',async()=>{
  const listeners=new Map();
  const window={addEventListener:(name,f)=>listeners.set(name,f),removeEventListener:name=>listeners.delete(name)};
  const client=runInNewContext(controller+'\nselectionLsp',{window,TextEncoder,setTimeout,clearTimeout});
  const source=languageAction('🌱').context;
  const pos=character=>({line:0,character});
  const edit={range:{start:pos(0),end:pos(2)},newText:'x'};
  for (const reason of ['closed','stale','encoding','request','surrogate','past','remote','command','mixed','size','valid']) {
    const {port1,port2}=new MessageChannel();
    const methods=[];
    port2.onmessage=({data:{method,params,id}})=>{
      methods.push(method);
      if (method==='textDocument/didOpen') {
        assert.deepEqual(params.textDocument,{uri:'untitled:selection',languageId:'rust',text:source.text,version:1});
      }
      if (id===undefined) return;
      if (reason==='closed') return listeners.get('pagehide')();
      const reply=result=>port2.postMessage({jsonrpc:'2.0',id:reason==='stale'?id+1:id,result});
      if (reason==='request') return port2.postMessage({jsonrpc:'2.0',id,method:'workspace/applyEdit',params:{}});
      if (method==='initialize') return reply({capabilities:{positionEncoding:reason==='encoding'?'utf-8':'utf-16',textDocumentSync:1,codeActionProvider:true}});
      if (method==='shutdown') return reply(null);
      const uri=reason==='remote'?'file:///outside':'untitled:selection';
      const change=structuredClone(edit);
      if (reason==='surrogate') change.range.start=pos(1);
      if (reason==='past') change.range.end=pos(3);
      if (reason==='size') change.newText='x'.repeat(65536);
      const fix={kind:'quickfix',title:'fix',edit:{changes:{[uri]:[change]}}};
      if (reason==='command') fix.command={command:'notAllowed'};
      if (reason==='mixed') fix.edit.documentChanges=[];
      reply([fix]);
    };
    try {
      const attempt=client(port1,source,'rust',{});
      if (reason!=='valid') await assert.rejects(attempt,/invalidLspResponse|lspSessionClosed/);
      else {
        assert.equal((await attempt)[0].edits[0].expected,source.text);
        assert.deepEqual(methods,['initialize','initialized','textDocument/didOpen','textDocument/codeAction','textDocument/didClose','shutdown']);
      }
      assert.equal(listeners.has('pagehide'),false);
    } finally {port2.close();}
  }
});
