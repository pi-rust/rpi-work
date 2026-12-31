#!/usr/bin/env node
import {parseArgs} from 'node:util';
import {spawnSync} from 'node:child_process';
import {writeFileSync, lstatSync} from 'node:fs';
import {resolve, dirname, sep} from 'node:path';
import {desktopVersion, directory, inspect, source} from './dev/archive.mjs';
import {scaffold} from './dev/scaffold.mjs';
import {screenshots} from './dev/screenshots.mjs';
import {simulate} from './dev/simulator.mjs';
import {serve} from './dev/server.mjs';
import {tr} from './dev/strings.mjs';

const usage = `node dev.mjs init DIR --id example.hello [--host VERSION]
node dev.mjs serve SOURCE [--port PORT] [--host VERSION]
node dev.mjs simulate SOURCE [--grant CAPABILITY]... [--remote] [--host VERSION]
node dev.mjs check|report SOURCE [--host VERSION] [--screenshots DIR]
node dev.mjs test SOURCE [--browser] [--host VERSION] [--screenshots DIR]
node dev.mjs pack DIR --out FILE.tar [--host VERSION] [--screenshots DIR]`;
const string = {type:'string'}, evidence = {screenshots:string};
const options = new Map(Object.entries({init:{id:string}, serve:{port:string},
  simulate:{grant:{...string,multiple:true}, remote:{type:'boolean'}},
  check:evidence, report:evidence, test:{...evidence,browser:{type:'boolean'}}, pack:{...evidence, out:string}}));

async function run([command, ...args]) {
  if (!command || command === '--help') return console.log(usage);
  if (!options.has(command)) throw new Error(usage);
  const {positionals:[path, ...extra], values} = parseArgs({args, allowPositionals:true,
    options:{host:string, ...options.get(command)}});
  if (!path || extra.length) throw new Error(usage);
  const host = values.host ?? desktopVersion();
  if (command === 'init') return scaffold(path, values.id, host);
  const load = source(path);
  if (command === 'serve') {
    const port = Number(values.port ?? 0);
    if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error(usage);
    const server = await serve(load, bytes => inspect(bytes, host), port);
    console.log(server.url);
    return;
  }
  const bytes = load(), report = inspect(bytes, host);
  report.panels = report.panels.map(({html, ...info}) => info);
  if (values.screenshots !== undefined) report.screenshots = screenshots(values.screenshots);
  if (command === 'test') {
    const sdk = new URL('./', import.meta.url);
    // Discover only top-level suites in this trusted SDK checkout. A package cannot contribute a Node test entry.
    const tests = ['*.test.mjs','dev.contract.mjs'];
    if (values.browser) tests.push('dev.browser.mjs');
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
  console.error(JSON.stringify({error:error.message}));
  process.exitCode = 1;
});
