#!/usr/bin/env node
import {parseArgs} from 'node:util';
import {spawnSync} from 'node:child_process';
import {writeFileSync, lstatSync} from 'node:fs';
import {resolve, dirname, sep} from 'node:path';
import {desktopVersion, directory, inspect, prepareInspector, source} from './dev/archive.mjs';
import {generator} from './dev/generators.mjs';
import {sbom} from './dev/sbom.mjs';
import {scaffold} from './dev/scaffold.mjs';
import {screenshots} from './dev/screenshots.mjs';
import {simulate, faults} from './dev/simulator.mjs';
import {serve} from './dev/server.mjs';
import {tr} from './dev/strings.mjs';
import {catalog, operations} from './dev/catalog.mjs';
import {complete, types, reference, migration, releaseNotes, listing} from './dev/authoring.mjs';
import {audit} from './dev/audit.mjs';
import {scan} from './dev/scan.mjs';
import {studioOptions} from './dev/studio-server.mjs';
import {targets, matrix, metadata, pluginTests, releaseReview} from './dev/checks.mjs';

const usage = `node dev.mjs init DIR --id example.hello [--host VERSION] [--template panel|card|prompt|settings]
node dev.mjs init DIR --id example.hello --language rust|typescript|python [--host VERSION]
node dev.mjs slots [FILTER]
node dev.mjs api [FILTER]
node dev.mjs complete SOURCE [--filter TEXT] [--host VERSION]
node dev.mjs types|docs|scan|listing|sbom SOURCE [--host VERSION]
node dev.mjs migrate SOURCE --previous SOURCE [--previous-host VERSION] [--host VERSION]
node dev.mjs release-notes SOURCE [--previous SOURCE [--previous-host VERSION]] [--host VERSION]
node dev.mjs studio SOURCE [--port PORT] [--host VERSION] [--against VERSION]...
node dev.mjs compat SOURCE [--host VERSION] [--against VERSION]...
node dev.mjs plugin-test SOURCE [--host VERSION]
node dev.mjs audit SOURCE [--previous SOURCE [--previous-host VERSION]] [--host VERSION] [--against VERSION]... [--screenshots DIR]
node dev.mjs release-check SOURCE [--host VERSION] [--against VERSION]... [--screenshots DIR]
node dev.mjs serve SOURCE [--port PORT] [--host VERSION]
node dev.mjs simulate SOURCE [--grant CAPABILITY]... [--remote] [--fault ${faults.join('|')}] [--host VERSION]
node dev.mjs check|report SOURCE [--host VERSION] [--screenshots DIR]
node dev.mjs test SOURCE [--browser] [--host VERSION] [--screenshots DIR]
node dev.mjs pack DIR --out FILE.tar [--host VERSION] [--screenshots DIR]`;
const string = {type:'string'}, evidence = {screenshots:string};
const compare = {against:{...string,multiple:true}};
const baseline = {previous:string,'previous-host':string};
const authorCommands = new Set(['sbom','audit','listing','complete','types','docs','scan','migrate','release-notes']);
const options = new Map(Object.entries({sbom:{},init:{id:string, template:string, language:string}, serve:{port:string},
  slots:{}, api:{}, complete:{filter:string}, types:{}, listing:{}, audit:{...baseline,...compare,...evidence}, docs:{}, scan:{}, migrate:baseline, 'release-notes':baseline,
  studio:{port:string,...compare}, compat:compare, 'plugin-test':{}, 'release-check':{...compare,...evidence},
  simulate:{grant:{...string,multiple:true}, remote:{type:'boolean'},fault:string},
  check:evidence, report:evidence, test:{...evidence,browser:{type:'boolean'}}, pack:{...evidence, out:string}}));

// Keep dependency digests local to the CLI comparison. Studio exposes pin presence only.
function comparisonInfo(report) {
  const info = metadata(report);
  info.dependencies.forEach((dep,i) => {
    const {sha256,bundle} = report.dependencies[i];
    Object.assign(dep,{sha256,bundle});
  });
  return info;
}

async function run([command, ...args]) {
  if (!command || command === '--help') return console.log(usage);
  if (!options.has(command)) throw new Error(usage);
  const schema = command === 'api' ? {} : {host:string, ...options.get(command)};
  const {positionals:[path, ...extra], values, tokens} = parseArgs({args, allowPositionals:true, tokens:true, options:schema});
  const seen = new Set();
  for (const {kind,name} of tokens) if (kind === 'option' && !schema[name].multiple) {
    if (seen.has(name)) throw new Error(usage);
    seen.add(name);
  }
  if (command === 'api' && !extra.length) return console.log(JSON.stringify(complete(operations(),path), null, 2));
  if (command === 'slots' && !extra.length) {
    const filter = (path ?? '').toLowerCase();
    return console.log(JSON.stringify(catalog().filter(row => Object.values(row).some(s => s?.includes(filter))), null, 2));
  }
  if (!path || extra.length) throw new Error(usage);
  const host = values.host ?? desktopVersion();
  if (command === 'init' && values.language !== undefined) {
    if (values.template !== undefined) throw new Error(usage);
    return generator(path,values.id,host,values.language);
  }
  if (command === 'init') return scaffold(path, values.id, host, values.template);
  if (authorCommands.has(command) || command === 'simulate') {
    targets(host);
    if (values['previous-host'] !== undefined) targets(values['previous-host']);
    if ((command === 'migrate' || values['previous-host'] !== undefined || values.previous !== undefined) && !values.previous ||
        values.fault !== undefined && !faults.includes(values.fault)) throw new Error(usage);
    if (values.filter !== undefined) complete([], values.filter);
  }
  const load = source(path);
  const versions = ['studio','compat','release-check','audit'].includes(command) ? targets(host, values.against) : undefined;
  if (command === 'serve' || command === 'studio') {
    const port = Number(values.port ?? 0);
    if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error(usage);
    prepareInspector();
    const server = await serve(load, bytes => inspect(bytes, host), port,
      command === 'studio' ? studioOptions(versions, inspect) : undefined);
    console.log(server.url);
    return;
  }
  const bytes = load();
  if (command === 'compat') {
    const hosts = matrix(bytes, versions, inspect);
    if (hosts.some(row => !row.accepted)) process.exitCode = 1;
    return console.log(JSON.stringify({hosts}, null, 2));
  }
  const report = inspect(bytes, host);
  if (authorCommands.has(command)) {
    const api = operations(), info = comparisonInfo(report);
    if (command === 'sbom') return console.log(JSON.stringify(sbom(info),null,2));
    if (command === 'listing') return console.log(listing(info,api));
    if (command === 'types') return console.log(types(info,api));
    if (command === 'docs') return console.log(reference(info,api));
    if (command === 'complete') return console.log(JSON.stringify(complete(api,values.filter,info),null,2));
    const previous = values.previous && comparisonInfo(inspect(source(values.previous)(), values['previous-host'] ?? host));
    if (command === 'audit') {
      const evidence = values.screenshots === undefined ? undefined : screenshots(values.screenshots);
      const result = await audit({bytes,report,info,api,versions,inspect,evidence,previous});
      if (!result.passed) process.exitCode = 1;
      return console.log(JSON.stringify(result,null,2));
    }
    if (command === 'release-notes') return console.log(releaseNotes(info,api,previous));
    const result = command === 'scan' ? scan(report,api) : migration(previous,info,api);
    if (!result.passed) process.exitCode = 1;
    return console.log(JSON.stringify(result,null,2));
  }
  if (command === 'plugin-test' || command === 'release-check') {
    const info = metadata(report), tests = await pluginTests(info);
    const hosts = matrix(bytes, versions ?? [host], inspect, report);
    const evidence = values.screenshots === undefined ? undefined : screenshots(values.screenshots);
    const {passed, advice} = releaseReview(info, hosts, tests, evidence);
    if (!passed) process.exitCode = 1;
    const result = command === 'plugin-test' ? {plugin:info.plugin, tests, passed}
      : {...info, hosts, tests, screenshots:evidence?.map(({bytes,width,height}) => ({bytes,width,height})), passed, advice};
    return console.log(JSON.stringify(result, null, 2));
  }
  report.panels = report.panels.map(({html, ...info}) => info);
  if (values.screenshots !== undefined) report.screenshots = screenshots(values.screenshots);
  if (command === 'test') {
    const sdk = new URL('./', import.meta.url);
    // Discover only top-level suites in this trusted SDK checkout. A package cannot contribute a Node test entry.
    const tests = ['*.test.mjs','dev.contract.mjs','dev/studio.contract.mjs'];
    if (values.browser) tests.push('dev.browser.mjs','dev/studio.browser.mjs');
    const result = spawnSync(process.execPath, ['--test', '--test-concurrency=1', ...tests], {
      cwd:sdk, stdio:['ignore', 2, 2], env:{...process.env, WORK_SDK_CONTRACT:'1'}
    });
    if (result.status !== 0) throw new Error(tr('SDK tests failed', 'SDK 测试失败'));
    const denied = await simulate(report, [], true);
    if (denied.some(row => row.allowed)) throw new Error(tr('Unexpected grant', '出现意外授权'));
    report.defaultDenied = denied.length;
  }
  if (command === 'simulate') {
    report.probes = await simulate(report, values.grant ?? [], !values.remote, values.fault);
    if (values.fault) return console.log(JSON.stringify({...metadata(report), probes:report.probes}, null, 2));
  }
  if (command === 'pack') {
    if (!values.out || !lstatSync(path).isDirectory()) throw new Error(usage);
    const base = directory(path), parent = directory(dirname(resolve(values.out)));
    if (parent === base || parent.startsWith(base + sep)) throw new Error(tr('Place output outside the input', '请将归档放在输入目录之外'));
    writeFileSync(values.out, bytes, {flag:'wx', mode:0o600});
  }
  console.log(JSON.stringify(report, null, 2));
}
run(process.argv.slice(2)).catch(error => {
  const privateReport = authorCommands.has(process.argv[2]) || ['api','simulate','studio','compat','release-check','plugin-test'].includes(process.argv[2]);
  console.error(JSON.stringify({error:privateReport
    ? tr('Check input, host versions and inspector availability', '请检查输入、宿主版本及检查器可用性') : error.message}));
  process.exitCode = 1;
});
