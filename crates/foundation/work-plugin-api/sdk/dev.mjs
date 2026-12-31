#!/usr/bin/env node
import {parseArgs} from 'node:util';
import {spawnSync} from 'node:child_process';
import {writeFileSync, lstatSync} from 'node:fs';
import {resolve, dirname, sep} from 'node:path';
import {desktopVersion, directory, inspect, prepareInspector, source} from './dev/archive.mjs';
import {scaffold} from './dev/scaffold.mjs';
import {screenshots} from './dev/screenshots.mjs';
import {simulate} from './dev/simulator.mjs';
import {serve} from './dev/server.mjs';
import {tr} from './dev/strings.mjs';
import {catalog} from './dev/catalog.mjs';
import {studioOptions} from './dev/studio-server.mjs';
import {targets, matrix, metadata, pluginTests, releaseReview} from './dev/checks.mjs';

const usage = `node dev.mjs init DIR --id example.hello [--host VERSION] [--template panel|card|prompt|settings]
node dev.mjs slots [FILTER]
node dev.mjs studio SOURCE [--port PORT] [--host VERSION] [--against VERSION]...
node dev.mjs compat SOURCE [--host VERSION] [--against VERSION]...
node dev.mjs plugin-test SOURCE [--host VERSION]
node dev.mjs release-check SOURCE [--host VERSION] [--against VERSION]... [--screenshots DIR]
node dev.mjs serve SOURCE [--port PORT] [--host VERSION]
node dev.mjs simulate SOURCE [--grant CAPABILITY]... [--remote] [--host VERSION]
node dev.mjs check|report SOURCE [--host VERSION] [--screenshots DIR]
node dev.mjs test SOURCE [--browser] [--host VERSION] [--screenshots DIR]
node dev.mjs pack DIR --out FILE.tar [--host VERSION] [--screenshots DIR]`;
const string = {type:'string'}, evidence = {screenshots:string};
const compare = {against:{...string,multiple:true}};
const options = new Map(Object.entries({init:{id:string, template:string}, serve:{port:string},
  slots:{}, studio:{port:string,...compare}, compat:compare, 'plugin-test':{}, 'release-check':{...compare,...evidence},
  simulate:{grant:{...string,multiple:true}, remote:{type:'boolean'}},
  check:evidence, report:evidence, test:{...evidence,browser:{type:'boolean'}}, pack:{...evidence, out:string}}));

async function run([command, ...args]) {
  if (!command || command === '--help') return console.log(usage);
  if (!options.has(command)) throw new Error(usage);
  const {positionals:[path, ...extra], values} = parseArgs({args, allowPositionals:true,
    options:{host:string, ...options.get(command)}});
  if (command === 'slots' && !extra.length) {
    const filter = (path ?? '').toLowerCase();
    return console.log(JSON.stringify(catalog().filter(row => Object.values(row).some(s => s?.includes(filter))), null, 2));
  }
  if (!path || extra.length) throw new Error(usage);
  const host = values.host ?? desktopVersion();
  if (command === 'init') return scaffold(path, values.id, host, values.template);
  const load = source(path);
  const versions = ['studio','compat','release-check'].includes(command) ? targets(host, values.against) : undefined;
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
  if (command === 'simulate') report.probes = await simulate(report, values.grant ?? [], !values.remote);
  if (command === 'pack') {
    if (!values.out || !lstatSync(path).isDirectory()) throw new Error(usage);
    const base = directory(path), parent = directory(dirname(resolve(values.out)));
    if (parent === base || parent.startsWith(base + sep)) throw new Error(tr('Place output outside the input', '请将归档放在输入目录之外'));
    writeFileSync(values.out, bytes, {flag:'wx', mode:0o600});
  }
  console.log(JSON.stringify(report, null, 2));
}
run(process.argv.slice(2)).catch(error => {
  const privateReport = ['studio','compat','release-check','plugin-test'].includes(process.argv[2]);
  console.error(JSON.stringify({error:privateReport
    ? tr('Check input, host versions and inspector availability', '请检查输入、宿主版本及检查器可用性') : error.message}));
  process.exitCode = 1;
});
