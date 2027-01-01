import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {stripTypeScriptTypes} from 'node:module';
import {fileURLToPath} from 'node:url';
import {readFileSync} from 'node:fs';
import {operations} from './dev/catalog.mjs';
import {complete, types, migration, reference, releaseNotes, listing} from './dev/authoring.mjs';
import {audit} from './dev/audit.mjs';
import {scan} from './dev/scan.mjs';
import {metadata} from './dev/checks.mjs';
import {arrange, MAX_CONTRIBUTIONS} from './dev/designer.mjs';
import {template} from './dev/templates.mjs';
import {MANIFEST_BYTES} from './dev/archive.mjs';
import {simulate, faults, simulator} from './dev/simulator.mjs';

const cli = fileURLToPath(new URL('./dev.mjs',import.meta.url));
const api = operations(), host = '1.0.0', plugin = 'example.studio';
const panel = {id:'demo',slot:'inspector.tabs',scope:'project'};
const notify = {capability:'desktop.notify',localOnly:true};
const report = {host,plugin,version:host,schemaVersion:2,requires:'>=1.0.0',target:'fixture',sha256:'a'.repeat(64),
  actions:{'show-now':notify, list:{capability:'desktop.data.list'}, take:{capability:'desktop.takeUiAction'}},
  slots:[panel],panels:[{...panel,html:'<script>throw Error("private fixture")</script>'}],
  nested:{contributions:[{id:'extra',key:'private nested key',target:{owner:'demo',slot:'tasks'}}]},
  dependencies:[],external:[],workerPermissions:null};
const info = metadata(report);

test('CLI API lookup uses both actual SDK maps including multiline types and rejects malformed options before inspection', () => {
  const run = (...args) => spawnSync(process.execPath,[cli,...args],{encoding:'utf8'});
  const names = ['work.d.mts','scoped-data.d.mts'].flatMap(file =>
    [...readFileSync(new URL(file,import.meta.url),'utf8').matchAll(/^\s*'(desktop\.[\w.]+)'\s*:/gm)].map(m => m[1]));
  assert.deepEqual(api.map(r => r.capability).sort(),names.sort());
  assert.deepEqual(JSON.parse(run('api','NOTIFY').stdout),complete(api,'notify'));
  assert.match(complete(api,'desktop.scopedConfig.import')[0].signature,/backup: ConfigBackup.*output: DataVersion/);
  assert.match(complete(api,'desktop.queryUsage')[0].signature,/buckets/);
  for (const args of [['api','bad/private'],['api','x'.repeat(97)],['api','--host',host],['migrate','private'],['audit','private','--previous-host',host],['listing','private','--host','invalid'],
    ['release-notes','private','--previous-host',host],['simulate','private','--fault','unknown'],
    ['complete','private','--filter','a','--filter','b']]) {
    const child = run(...args);
    assert.equal(child.status,1);
    assert.doesNotMatch(child.stderr,/private/);
  }
});

test('completion, project types and Markdown use actual action IDs and sanitized metadata', () => {
  const [suggestion] = complete(api,'notify',info);
  assert.equal(suggestion.insertText,'await work.call("show-now", args)');
  assert.deepEqual(suggestion.restrictions,['localOnly']);
  assert.equal(complete(api,'take',info)[0].insertText,'await work.call("take", {})');
  assert.equal(complete(api,'files',info).length,0);
  const output = types(info,api);
  assert.equal(stripTypeScriptTypes(output).trim(),'');
  assert.match(output,/"show-now": "desktop.notify";/);
  assert.match(output,/"list": "desktop.data.list";/);
  assert.match(output,/ProjectClient<Actions>/);
  assert.match(output,/ProjectOperations\[Actions\[K\]\]\[1\]/);
  assert.doesNotMatch(output,/private|desktop.files/);
  const unknown = {...info,actions:{a:{capability:'desktop.unknown'}}};
  assert.equal(complete(api,'',unknown)[0].insertText,null);
  assert.throws(() => types(unknown,api));
  for (const actions of [[],{'bad"':notify},{a:{...notify,localOnly:'true'}},Object.fromEntries(Array.from({length:33},(_,i) => [i,notify]))]) {
    assert.throws(() => types({actions},api));
  }
  const docs = reference(info,api);
  assert.match(docs,/show-now.*desktop.notify.*text:string/);
  assert.doesNotMatch(docs+releaseNotes(info,api),/private|<script>/);
  const locale = process.env.LC_ALL;
  try {
    process.env.LC_ALL = 'zh_CN';
    assert.match(reference(info,api),/面板操作/);
    assert.match(releaseNotes(info,api),/初始清单/);
  } finally { if (locale === undefined) delete process.env.LC_ALL; else process.env.LC_ALL = locale; }
});

test('version comparison detects permission changes, retargeting, reused versions and dependency changes', () => {
  assert.equal(migration(info,info,api).passed,true);
  const next = {...info,version:'1.1.0',actions:{list:{capability:'desktop.data.get'}},workerPermissions:['background.run'],
    slots:[{...panel,scope:'device'}],dependencies:[{kind:'skill',name:'example',external:true,version:'^1'}]};
  const result = migration(info,next,api);
  assert.equal(result.passed,false);
  assert.deepEqual(result.changes.map(c => c.key),['action/list','action/show-now','action/take','dependency/skill/example','ui/demo','worker/background.run']);
  assert.match(releaseNotes(next,api,info),/desktop.data.list.*desktop.data.get/);
  assert.doesNotMatch(releaseNotes(next,api,info),/private/);
  assert.equal(migration(info,{...info,limited:true},api).passed,false);
  assert.equal(migration(info,{...info,version:'1.0.0+2',sha256:'b'},api).reusedVersion,true);
  for (const [from,to] of [['1.10.0','1.9.0'],['1.0.0','1.0.0-alpha'],['1.0.0-rc.10','1.0.0-rc.2']]) {
    assert.equal(migration({...info,version:from},{...info,version:to},api).downgrade,true);
  }
  assert.throws(() => migration(info,{...info,plugin:'other'},api));
  assert.throws(() => migration(info,{...info,target:'other'},api));
});

test('offline scan reports inert findings without disclosing panel bodies, URLs or code', () => {
  assert.equal(scan(report,api).passed,true);
  const html = '<script>throw Error("private"); eval(input); fetch("private"); node.innerHTML = document.cookie</script>';
  const result = scan({...report,panels:[{...panel,html}],external:[{kind:'skill',name:'demo'}]},api);
  assert.equal(result.passed,false);
  assert.deepEqual(result.findings.map(f => f.rule),['dynamicCode','htmlSink','network','persistentStorage','unpinnedExternal']);
  assert.doesNotMatch(JSON.stringify(result),/private|eval|fetch|cookie/);
  assert.equal(scan({...report,panels:[panel]},api).passed,false);
});

test('fault injection respects scope, empty arguments, grants and real SDK timeouts', async () => {
  const mock = {...report, actions:{a:notify,b:{...notify,deniedEmptyArgs:true}}};
  for (const fault of faults) {
    for (const [grants,local] of [[[],true],[[notify.capability],false]]) {
      const rows = await simulate(mock,grants,local,fault);
      assert.ok(rows.every(row => !row.allowed && !row.injected && row.outcome === 'rejected'));
    }
    const [a,b] = await simulate(mock,[notify.capability],true,fault);
    assert.equal(a.injected,true);
    assert.equal(a.allowed,false);
    assert.equal(a.outcome,fault === 'timeout' ? 'timeout' : 'rejected');
    assert.equal(b.injected,false);
    assert.equal(b.allowed,false);
  }
  assert.throws(() => simulator(mock,panel,[],true,false,'revoke'));
  await assert.rejects(simulate(mock,[notify.capability,notify.capability],true));
  await assert.rejects(simulate(mock,[],true,'invalid'));
  const injected = simulator(mock,panel,[notify.capability],true,true,'revoke');
  try {
    await assert.rejects(injected.panel.call('a'),/revoked/);
    await assert.rejects(injected.panel.call('a'),/denied/);
    assert.equal(injected.panel.metrics().errors,2);
  } finally { injected.close(); }
});

test('drag model preserves unrelated declarations and refuses foreign, oversized and legacy edits', () => {
  const original = template('card',plugin,host), config = {host,plugin,manifestBytes:MANIFEST_BYTES};
  const edit = (value,from,to) => JSON.parse(arrange(value,from,to,config));
  const two = edit(original,'badge',0), three = edit(two,'badge',2);
  assert.deepEqual(three.contributions.map(c => c.id),['badge-1','build','badge-2']);
  assert.deepEqual(edit(two,0,1).contributions[0],original.contributions[0]);
  assert.deepEqual(edit(two,0,null),original);
  for (const source of ['progress','badge','empty','alert','list','metric']) {
    assert.equal(edit(original,source,0).contributions[0].component.kind,source);
  }
  for (const source of ['__proto__','<script>',-1,1,1.2,null]) assert.throws(() => edit(original,source,0));
  assert.throws(() => edit(original,'badge',2));
  assert.throws(() => edit({...original,schemaVersion:1},'badge',0));
  assert.throws(() => edit({...original,contributions:Array(MAX_CONTRIBUTIONS).fill(original.contributions[0])},'badge',0));
  assert.throws(() => arrange(original,'badge',0,{...config,manifestBytes:5}));
});

test('listing uses identifiers and avoids private panel, nested and dependency content',()=>{
  const text=listing({...info,dependencies:[{kind:'skill',name:'alpha',version:'1',bundle:'private path'}]},api);
  for(const value of [info.plugin,info.sha256,'desktop.notify','inspector.tabs','alpha'])assert(text.includes(value));
  assert.doesNotMatch(text,/private|<script>|throw Error/);
});

test('audit separates automated errors, manual review and a clean declaration',async()=>{
  const clean={...report,actions:{},panels:[],slots:[]};
  const run=(r,extra={})=>audit({report:r,api,versions:[host],info:metadata(r),...extra});
  const checked=await run(clean);
  assert.equal(checked.passed,true);assert.equal(checked.status,'checked');assert.equal(checked.tests[0].count,0);
  const review=await run({...report,workerPermissions:[]},{evidence:[{bytes:20,width:2,height:3,name:'private.png'}]});
  assert.equal(review.status,'review');assert.equal(review.passed,false);
  assert.ok(review.manual.includes('screenshotPrivacy'));assert.ok(review.manual.includes('worker'));
  const blocked=await run(report,{previous:{...info,version:'2.0.0'},versions:[host,'0.1.1'],inspect(){throw Error('private');}});
  assert.deepEqual(blocked.errors,['host','downgrade']);assert.equal(blocked.status,'blocked');
  assert.doesNotMatch(JSON.stringify([review,blocked]),/private fixture|private nested|private.png|<script>/);
  await assert.rejects(run(report,{previous:{...info,plugin:'other'}}));
});

test('native workspace grants have no JavaScript bridge, even for draft and storage', async () => {
  const names = ['launch','terminal','follow','review','context','recovery'].map(key => `desktop.workspace.${key}`);
  const grants = [...names,'desktop.insertDraft','desktop.storage.get','desktop.storage.set'];
  const actions = Object.fromEntries(grants.map((capability,i) => [`control-${i}`,{capability,localOnly:true}]));
  const native = {...report,actions};
  const rows = complete(api,'',native);
  assert.equal(rows.length,9);
  assert.ok(rows.every(r => r.signature === 'never' && !r.insertText && r.restrictions.includes('nativeOnly')));
  const output = types(native,api);
  assert.match(output,/export type WorkspaceGrants/);
  assert.doesNotMatch(output,/ProjectClient|ProjectOperations|work\.call/);
  assert.equal(stripTypeScriptTypes(output).trim(),'');
  for (const local of [true,false]) {
    const probes = await simulate(native,grants,local);
    assert.equal(probes.length,9);
    assert.ok(probes.every(r => !r.allowed));
  }
  const result = await audit({report:native,api,versions:[host],info:metadata(native),previous:metadata(native)});
  assert.equal(result.status,'review');
  assert.deepEqual(result.errors,[]);
  assert.deepEqual(result.findings,[{rule:'nativeWorkspace',target:'control-0',severity:'review'}]);
  assert.ok(result.tests.every(row => row.count===9 && row.failed===0));
  assert.ok(!result.manual.includes('migration'));
  for (const bad of [{capability:'desktop.workspace.unknown',localOnly:true},notify,
                     {capability:'desktop.workspace.review',localOnly:false}]) {
    const invalid = {...native,actions:{...actions,bad}};
    assert.throws(()=>types(invalid,api));
    assert.equal(scan(invalid,api).passed,false);
  }
  const panelDraft = {...report,actions:{draft:{capability:'desktop.insertDraft',localOnly:true}}};
  assert.match(complete(api,'',panelDraft)[0].insertText,/work\.call/);
});
