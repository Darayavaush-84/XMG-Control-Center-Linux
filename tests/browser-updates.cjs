// Exercise the update dialog with a local IPC stand-in. No downloads or package transactions.
'use strict';
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const { attach, catalogs } = require('./browser-harness.cjs');

async function run() {
  const browser = await chromium.launch({
    ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}),
    headless: true,
    args: ['--disable-gpu', '--no-default-browser-check', '--no-first-run'],
  });
  const errors = [];
  try {
    const page = await browser.newPage({ viewport: { width: 740, height: 540 } });
    page.setDefaultTimeout(5000);
    page.on('pageerror', (e) => errors.push(String(e)));
    await attach(page);
    await page.waitForFunction(() => app.controls && !app.refreshing);
    await page.evaluate(async () => {
      navigate('settings');
      await document.fonts.ready;
      const invoke = native.invoke.bind(native);
      window.installs = 0;
      native.invoke = (name, args) => {
        if (name !== 'update') return invoke(name, args);
        if (args.action !== 'install') throw Error('Unexpected request');
        window.installs++;
        window.channel = args.progress;
        return new Promise((resolve, reject) => {
          window.finish = resolve;
          window.fail = reject;
        });
      };
      window.offer = () => {
        app.updates = {status: 'available', version: '0.7.5', native: true};
        render();
        document.querySelector('[data-do="update:install"]').click();
      };
    });
    const modal = page.locator('#updateProgress');
    const spinner = modal.locator('.spinner');
    const action = (name) => page.locator('#confirm [data-do="' + name + '"]').click();
    await page.evaluate(() => offer());
    await action('cancel');
    assert.equal(await modal.isVisible(), false);
    assert.equal(await page.evaluate(() => installs), 0);
    await page.evaluate(() => offer());
    await action('confirm');
    assert.equal(await modal.isVisible(), true);
    assert.equal(await modal.locator('h2').textContent(), 'XMG Control Center 0.7.5');
    await page.keyboard.press('Escape');
    assert.equal(await modal.evaluate((d) => d.matches(':modal')), true);
    await page.evaluate(() => manageUpdate('install'));
    assert.equal(await page.evaluate(() => installs), 1);
    const before = await spinner.evaluate((s) => getComputedStyle(s).transform);
    await page.waitForFunction((initial) =>
      getComputedStyle(document.querySelector('#updateProgress .spinner')).transform !== initial, before);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    assert.equal(await spinner.evaluate((s) => getComputedStyle(s).animationName), 'none');
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    const stages = ['prepare', 'download', 'verify', 'authorize', 'application', 'packages', 'driver', 'boot', 'validate'];
    let checks = 0;
    for (const [width, height] of [[740, 540], [1216, 800]]) {
      await page.setViewportSize({width, height});
      for (const theme of ['dark', 'light']) {
        for (const lang of Object.keys(catalogs)) {
          await page.evaluate(({theme, lang, stages}) => {
            app.config.appearance = {theme, language: lang};
            appearance();
            const dialog = byId('updateProgress');
            const stage = byId('updateStage');
            for (const name of stages) {
              channel.onmessage(name);
              render();
              const wanted = app.config.catalogs[lang].messages['ui_update_stage_' + name];
              if (!wanted || stage.textContent !== wanted || !dialog.open) throw Error(lang + '/' + name);
              const box = dialog.getBoundingClientRect();
              if (box.left < 0 || box.top < 0 || box.right > innerWidth || box.bottom > innerHeight ||
                  box.width > 420 || box.height > 180) throw Error('Dialog bounds ' + lang + '/' + name);
              for (const node of [dialog, stage, byId('updateTitle')]) {
                if (node.scrollWidth > node.clientWidth + 1 || node.scrollHeight > node.clientHeight + 1)
                  throw Error('Overflow ' + lang + '/' + name);
              }
            }
          }, {theme, lang, stages});
          checks += stages.length;
        }
      }
    }
    await page.evaluate(() => {
      app.config.appearance = {theme: 'dark', language: 'it'};
      appearance();
      window.previousChannel = channel;
      finish({...app.updates, error: 'cancelled'});
    });
    await modal.waitFor({state: 'hidden'});
    assert.equal(await page.locator('#toast').textContent(), catalogs.it.messages.auth_cancelled);
    for (const result of ['failed', 'reject', 'dkms', 'installed', 'app_installed']) {
      await page.evaluate(() => offer());
      await action('confirm');
      await page.evaluate(() => previousChannel.onmessage('boot'));
      assert.equal(await modal.locator('p').textContent(), catalogs.it.messages.ui_update_stage_prepare);
      await page.evaluate((result) => {
        if (result === 'reject') fail('IPC failure');
        else if (result === 'failed') finish({...app.updates, error: result});
        else finish({status: result, version: '0.7.5'});
      }, result);
      await modal.waitFor({state: 'hidden'});
      const expected = result === 'reject' ? 'IPC failure' : catalogs.it.messages['ui_update_' + result];
      assert.equal(await page.locator('#toast').textContent(), expected);
      assert.equal(await page.locator('[data-do="update:install"]').isVisible(), ['failed', 'reject'].includes(result));
    }
    assert.deepEqual(errors, []);
    console.log(checks + ' localized stage checks, animation, reduced motion, cancellation, retry and completion OK');
  } finally {
    await browser.close();
  }
}
run().catch((error) => { console.error(error); process.exitCode = 1; });
