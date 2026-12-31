// Run independently with the repository's offline Playwright installation.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {mkdtempSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {desktopVersion, directory, inspect, prepareInspector, source} from './dev/archive.mjs';
import {scaffold} from './dev/scaffold.mjs';
import {screenshots} from './dev/screenshots.mjs';
import {serve} from './dev/server.mjs';

const {chromium} = createRequire(new URL('../../../../tools/package.json', import.meta.url))('playwright');
const host = desktopVersion();

test('sandboxed SDK handshake, grant, revoke, reload, invalidation and recovery', async t => {
  const base = directory(mkdtempSync(join(tmpdir(), 'sdk-preview-')));
  t.after(() => rmSync(base, {recursive:true, force:true}));
  const path = join(base, 'plugin');
  scaffold(path, 'example.hello', host);
  const html = join(path, 'panels/index.html');
  const original = readFileSync(html, 'utf8');
  // The lightweight fixture supplies the compiled HTML seam only. In contract mode
  // the exact same browser interactions run against Archive::parse and the SDK CLI adapter.
  function fixture() {
    const sdk = readFileSync(join(path, 'panels/client/work.mjs'), 'utf8');
    const {actions} = JSON.parse(readFileSync(join(path, 'panels/component.json')));
    return {actions, panels:[{id:'hello',scope:'project',
      html:readFileSync(html, 'utf8') + `<script type="module">${sdk}</script>`}]};
  }
  if (process.env.WORK_SDK_CONTRACT === '1') prepareInspector();
  const server = await serve(source(path), process.env.WORK_SDK_CONTRACT === '1' ? bytes => inspect(bytes, host) : fixture);
  t.after(server.close);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({locale:'en-US', viewport:{width:390,height:760}, colorScheme:'dark'});
  const errors = [], external = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => {
    if (route.request().url().startsWith(server.url)) return route.continue();
    external.push(route.request().url());
    return route.abort();
  });
  page.setDefaultTimeout(8000);
  await page.goto(server.url);
  const panel = page.frameLocator('iframe');
  const button = panel.getByRole('button');
  await button.click();
  await panel.getByText('Unavailable').waitFor();
  assert.equal(await page.locator('iframe').getAttribute('sandbox'), 'allow-scripts');
  assert.deepEqual(await button.evaluate(async () => {
    let denied = false;
    try { void parent.document; } catch { denied = true; }
    return [self.origin, denied, await fetch('https://example.invalid/').then(() => true, () => false)];
  }), ['null', true, false]);
  const grant = page.locator('section input');
  await grant.check();
  await button.click();
  await panel.getByText('Shown').waitFor();
  await grant.uncheck();
  await button.click();
  await panel.getByText('Unavailable').waitFor();
  await grant.check();
  await button.click();
  await panel.getByText('Shown').waitFor();
  const old = page.frames()[1];
  writeFileSync(html, original + '<p>Updated panel</p>');
  await panel.getByText('Updated panel').waitFor();
  assert.equal(old.isDetached(), true);
  assert.equal(await grant.isChecked(), false);
  await button.click();
  await panel.getByText('Unavailable').waitFor();
  const last = page.frames()[1];
  renameSync(html, join(base,'saved.html'));
  await page.getByText(/Preview stopped/).waitFor();
  assert.equal(last.isDetached(), true);
  assert.equal(await page.locator('iframe').count(), 0);
  writeFileSync(html, original);
  await button.click();
  await panel.getByText('Unavailable').waitFor();
  const evidence = join(base,'evidence');
  mkdirSync(evidence);
  await page.screenshot({path:join(evidence,'preview.png')});
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  assert.equal(screenshots(evidence)[0].width, 390);
  const chinese = await browser.newPage({locale:'zh-CN',colorScheme:'light'});
  await chinese.goto(server.url);
  const translated = chinese.frameLocator('iframe');
  await translated.getByRole('button', {name:'发送通知'}).click({timeout:8000});
  await translated.getByText('不可用').waitFor({timeout:8000});
  assert.equal(await translated.locator('html').evaluate(el => el.style.colorScheme), 'light');
  await chinese.close();
  assert.deepEqual(errors, []);
  assert.deepEqual(external, []);
});
