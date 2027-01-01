import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {digest,MANIFEST_BYTES,source} from './dev/archive.mjs';
import {catalog} from './dev/catalog.mjs';
import {compileLayout,positions,simulateCard,bindingOptions,cardKinds,newCard,
  layoutArchive,layoutTag,MAX_CONTRIBUTIONS} from './dev/designer.mjs';
import {scaffold} from './dev/scaffold.mjs';
import {serve} from './dev/server.mjs';
import {studioOptions} from './dev/studio-server.mjs';

const host = '1.0.0', registry = catalog(), options = {registry,host,manifestBytes:MANIFEST_BYTES};
const design = {id:'example.cards',version:host,name:'测试',rows:[
  {id:'one',title:'Build',slot:'workspace.tasks.items',component:{kind:'progress',percent:0}},
  {id:'two',title:'Stage',slot:'conversation.goal.status',component:{kind:'badge',label:'Ready'}}
]};
const compile = d => compileLayout(d,options);
function scratch(t) {
  const dir = mkdtempSync(join(tmpdir(),'layout-'));
  t.after(() => rmSync(dir,{recursive:true,force:true}));
  return dir;
}

test('native slots, scopes and fixed bindings produce standalone ordered literals', () => {
  assert.equal(positions(registry).length,18);
  assert.deepEqual(positions([]),[]);
  assert.deepEqual(positions(registry,' PROVIDER.DETAILS.SECTIONS ').map(r => r.slot),['provider.detail.sections']);
  assert.deepEqual(positions(registry,'browser.toolbar.actions'),[]);
  for (const {kind} of cardKinds) {
    const {component} = newCard(kind,[],{plugin:design.id,host});
    for (const binding of bindingOptions(kind).choices) {
      for (const stage of [0,1,2,3]) {
        const rows = positions(registry).map(({slot},i) => ({slot,id:'card-'+i,title:'A',component:simulateCard(component,binding,stage)}));
        const {source,manifest} = compile({...design,rows});
        assert.doesNotMatch(source,/binding|script|build\.|permission|action|dependencies/);
        assert.deepEqual(manifest.contributions.map(c => [c.slot,c.scope,c.order]),positions(registry).map((p,i) => [p.slot,p.scope,i]));
      }
    }
  }
  const {component} = design.rows[0];
  assert.equal(simulateCard(component,'build.percent',2).percent,100);
  assert.equal(simulateCard(component,'',2).percent,0);
  for (const field of ['__proto__','constructor','build.state','session.id','a.b()']) assert.throws(() => simulateCard(component,field,0));
  for (const stage of [-1,4,0.5,'0']) assert.throws(() => simulateCard(component,'build.percent',stage));
});

test('compile rejects unsupported properties, scope injection and oversized data', () => {
  const only = changes => compile({...design,rows:[{...design.rows[0],...changes}]});
  for (const patch of [{id:'workrpi.host'},{id:'../malicious'},{version:'1.0.0+script'},{name:'\n'},
    {background:{}},{rows:[]},{rows:[design.rows[0],design.rows[0]]}]) assert.throws(() => compile({...design,...patch}));
  for (const patch of [{scope:'device'},{slot:'inspector.tabs'},{slot:'__proto__'},{action:{}},{title:'a\0'},
    {title:'中'.repeat(41)},{id:'a.'},{binding:'build.tasks'}]) assert.throws(() => only(patch));
  for (const component of [{kind:'progress',percent:101},{kind:'progress',percent:1.1},{kind:'metric',label:'A',value:3},
    {kind:'alert',level:'script',message:'a'},{kind:'badge',label:'x',html:'malicious'},{kind:'list',items:Array(25).fill('a')},
    {kind:'constructor'},JSON.parse('{"kind":"badge","label":"a","__proto__":{}}')]) assert.throws(() => only({component}));
  only({title:'中'.repeat(40),component:{kind:'progress',percent:100}});
  const rows = Array.from({length:MAX_CONTRIBUTIONS},(_,i)=>({...design.rows[0],id:'item-'+i}));
  compile({...design,rows});
  assert.throws(() => compile({...design,rows:[...rows,design.rows[1]]}));
  assert.throws(() => compile({...design,rows:rows.map(r => ({...r,component:{kind:'list',items:Array(24).fill('x'.repeat(160))}}))}));
});

test('deterministic single-file ustar matches SDK byte for byte including block boundaries', t => {
  const dir = scratch(t);
  for (const text of [compile(design).source,...[1,511,512,513,MANIFEST_BYTES].map(n => 'x'.repeat(n))]) {
    writeFileSync(join(dir,'plugin.json'),text);
    assert.deepEqual(Buffer.from(layoutArchive(text)),source(dir)());
  }
});

test('standalone validation keeps source private and enforces origin, revision, shape and inspector evidence', async t => {
  const base = scratch(t), dir = join(base,'panel');
  scaffold(dir,'example.secret',host);
  const raw = readFileSync(join(dir,'plugin.json'));
  const {request,source:text,manifest} = compile(design), tar = Buffer.from(layoutArchive(text));
  const original = source(dir)();
  let invalidHash = false, calls = 0;
  const inspect = (bytes,version) => {
    if (version !== host) throw new Error('private');
    const fresh = !bytes.equals(original);
    if (fresh) { calls++; assert.deepEqual(bytes,tar); }
    return {host,plugin:fresh ? design.id : 'example.secret',version:host,schemaVersion:2,requires:'>=1.0.0',
      slots:manifest.contributions,actions:{},dependencies:[],external:[],workerPermissions:null,nested:{},panels:[],
      sha256:invalidHash ? 'bad' : digest(bytes),archiveBytes:bytes.length};
  };
  const server = await serve(source(dir),bytes=>inspect(bytes,host),0,studioOptions([host,'0.9.0'],inspect));
  t.after(server.close);
  const headers = {Origin:new URL(server.url).origin,'Content-Type':'application/json','If-Match':'"1"'};
  const send = (body=request,extra) => fetch(server.url+'validate',{method:'POST',headers:{...headers,...extra},body});
  assert.equal((await fetch(server.url+'snapshot')).status,200);
  assert.equal((await send(request,{Origin:'null'})).status,403);
  assert.equal((await send(request,{'If-Match':'"0"'})).status,409);
  for (const body of [JSON.stringify([layoutTag,design,'extra']),JSON.stringify([layoutTag,{...design,script:'bad'}]),
    JSON.stringify([layoutTag,null]),request.slice(0,-2)]) {
    const response = await send(body);
    assert.equal(response.status,422);
    assert.equal(await response.text(),'');
  }
  assert.equal(calls,0);
  const result = await (await send()).json();
  assert.equal(result.sha256,digest(tar));
  assert.equal(result.layout,layoutTag);
  assert.deepEqual(result.hosts.map(h => h.accepted),[true,false]);
  assert.doesNotMatch(JSON.stringify(result),/secret|private|script|contributions|Ready|测试|plugin.json/);
  invalidHash = true;
  assert.equal((await send()).status,422);
  assert.equal(calls,2);
  assert.deepEqual(readFileSync(join(dir,'plugin.json')),raw);
  assert.deepEqual(source(dir)(),original);
});
