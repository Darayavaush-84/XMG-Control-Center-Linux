// Fault injection at the IPC boundary. Nothing here can send a native command.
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
    const page = await browser.newPage({ viewport: { width: 1216, height: 800 }, locale: 'it-IT' });
    page.setDefaultTimeout(5000);
    page.on('pageerror', (e) => errors.push(String(e)));
    await attach(page);
    const ready = () =>
      page.waitForFunction(
        () =>
          !!app.controls &&
          !app.busy &&
          !app.recovering &&
          !app.refreshing &&
          !app.controlsPending &&
          !screenWrites.job,
      );
    await ready();
    await page.evaluate(() => {
      const invoke = native.invoke.bind(native);
      window.inject = {};
      native.invoke = async (name, args) => {
        const h = window.inject[name];
        return h ? h(() => invoke(name, args), args) : invoke(name, args);
      };
      window.setupDisplay = (n, drag) => {
        app.draft.display = n;
        queueDisplay(n, drag);
      };
    });
    const text = async (selector) => page.locator(selector).textContent();

    // J01 + J02 + unknown supply. Only the decision sample explains the
    // cause; the overview temperature/load can already be quite different.
    const fault = await page.evaluate(() => {
      const a = app.controls.automatic;
      Object.assign(a, { enabled: false, persisted: true, saveError: true, status: 'error' });
      const save = automaticSwitching();
      Object.assign(a, {
        enabled: true,
        saveError: false,
        status: 'running',
        decision: { load: { cpu: 36 }, reason: 'cpu' },
      });
      app.live.cpu.util = 4;
      const before = automaticStatus(a, true);
      app.live.cpu.util = 99;
      const after = automaticStatus(a, true);
      app.live.ac = null;
      const unknown = automaticStatus(a, true);
      app.live.ac = true;
      const keyboard = keyboardTimerRow('error');
      return { save, before, after, unknown, keyboard };
    });
    assert.ok(fault.save.includes(catalogs.it.messages.auto_unsaved));
    assert.ok(fault.save.includes(catalogs.it.messages.save_failed));
    assert.equal(fault.before, fault.after);
    assert.ok(fault.before.includes('36%'));
    assert.equal(fault.unknown, catalogs.it.messages.auto_supply);
    assert.doesNotMatch(fault.keyboard, /checked/);
    assert.ok(fault.keyboard.includes('stopKeepawake'));
    console.log('J01 J02 J06 independent save error, decision source, unknown AC and timer error');

    // J03. A stale response is deliberately delivered last.
    await page.evaluate(() => {
      window.delayRead = true;
      readControls(true);
    });
    await page.waitForFunction(() => typeof window.finishRead === 'function');
    await page.evaluate(() => {
      hardware.apply({
        kind: 'toggleAutomatic',
        enabled: true,
        revision: hardware.controls().automatic.revision,
      });
      window.dispatchEvent(new Event('xmg-update'));
    });
    await page.waitForFunction(
      () => app.controls.automatic.enabled === true && app.controls.automatic.revision === 'a1',
    );
    await page.evaluate(() => window.finishRead());
    await ready();
    assert.equal(await page.evaluate(() => app.controls.automatic.enabled), true);

    // Interrupted samples invalidate green status and information, but a
    // valid update must recover without another tray event or page change.
    await page.evaluate(async () => {
      inject.sample = async () => {
        throw Error('interrupted');
      };
      await sample(true);
    });
    assert.equal(await page.locator('.liveLabel i').count(), 0);
    assert.ok((await text('article')).includes(catalogs.it.messages.ui_stale));
    await page.evaluate(async () => {
      inject.sample = async (next) => ({ ...(await next()), gpu: { asleep: true, state: 'asleep' } });
      await sample(true);
    });
    assert.equal(await page.locator('.liveLabel i').count(), 1);
    assert.ok(
      (await page.locator('.metric.gpu').getAttribute('aria-label')).includes(catalogs.it.messages.ui_asleep),
    );
    assert.doesNotMatch(await text('.metric.gpu'), /\d+\s*(W|°C)|NaN/);
    await page.evaluate(async () => {
      delete inject.sample;
      await sample(true);
    });
    console.log('J03 stale controls, stale readings, GPU sleep and recovery');

    // J04. A settings draft is older than a tray change.
    await page.evaluate(() => {
      navigate('performance');
      doAction('autoDetails');
    });
    const control = (key) => page.locator('[data-field="' + key + '"]');
    const action = (key) => page.locator('[data-do="' + key + '"]');
    await control('rules.high').selectOption('75');
    const rev = await page.evaluate(() => app.draft.ruleRevision);
    await page.evaluate(() => {
      hardware.apply({
        kind: 'toggleAutomatic',
        enabled: false,
        revision: hardware.controls().automatic.revision,
      });
      window.dispatchEvent(new Event('xmg-update'));
    });
    await ready();
    assert.equal(await control('autoSwitch').isChecked(), false);
    assert.equal(await action('saveRules').isDisabled(), true);
    assert.equal(await control('rules.high').inputValue(), '75');
    assert.notEqual(await page.evaluate(() => app.controls.automatic.revision), rev);
    await action('reloadRules').click();
    assert.equal(await control('rules.high').inputValue(), '65');
    assert.equal(await control('autoSwitch').isChecked(), false);
    await control('rules.rise').selectOption('10');
    assert.equal(await control('rules.boostFromMiddle').locator('option[value="13"]').isDisabled(), true);
    assert.equal(await control('rules.boost').locator('option[value="8"]').isDisabled(), true);
    assert.equal(await control('rules.release').locator('option[value="36"]').isDisabled(), false);
    await action('saveRules').click();
    await ready();
    assert.equal(await page.evaluate(() => hardware.controls().automatic.enabled), false);
    assert.equal(await page.evaluate(() => Object.hasOwn(changes.at(-1), 'enabled')), false);
    console.log('J04 stale rules cannot restore a disabled switch');

    // J07. A previously selected item has been deleted and its index reused.
    await page.evaluate(async () => {
      hardware.apply({
        kind: 'editPreset',
        id: null,
        revision: 'p0',
        value: { ...currentPreset(), name: 'Original' },
      });
      await readControls(true);
      navigate('profiles');
      selectPreset(1);
      render();
    });
    await control('preset.name').fill('In lavorazione');
    await page.evaluate(() => {
      hardware.apply({ kind: 'editPreset', id: 1, revision: 'p1', value: null });
      hardware.apply({
        kind: 'editPreset',
        id: null,
        revision: 'p2',
        value: { ...currentPreset(), name: 'Secondo' },
      });
      window.dispatchEvent(new Event('xmg-update'));
    });
    await ready();
    assert.equal(await control('preset.name').inputValue(), 'In lavorazione');
    for (const key of ['savePreset', 'deletePreset', 'applyPreset'])
      assert.ok(await action(key).isDisabled(), key);
    await page.evaluate(() => doAction('savePreset'));
    assert.equal(await page.evaluate(() => hardware.controls().custom[0].preset.name), 'Secondo');
    await action('clonePreset').click();
    await control('preset.name').fill('Nuovo');
    await action('savePreset').click();
    await ready();
    assert.deepEqual(await page.evaluate(() => app.controls.custom.map((x) => [x.id, x.preset.name])), [
      [2, 'Secondo'],
      [3, 'Nuovo'],
    ]);
    console.log('J07 stable identity and preserved draft after concurrent replacement');

    // J05. The default RGB in the editor is not confirmation from the ITE.
    const rgb = await page.evaluate(() => {
      app.lastRgb = null;
      const k = {
        mode: 51,
        level: 0,
        on: false,
        canDim: true,
        canPower: true,
        max: 50,
        savedRgb: null,
        lastLevel: 36,
      };
      const draft = keyboardDraft(k);
      const off = savedKeyboard({
        options: { enabled: true, keyboard: true },
        keyboard_off: true,
        keyboard: { Uniform: [[16, 64, 96], 36] },
      });
      return { draft, off };
    });
    assert.equal(rgb.off.level, 0);
    assert.equal(rgb.draft.level, 36);

    // J08 + J09. Vary the completion of the first write and the reason
    // the drag ended. No mouse release is required when the window hides.
    for (const fail of [true, false]) {
      for (const end of ['release', 'blur', 'navigate', 'hide']) {
        const result = await page.evaluate(
          async ({ fail, end }) => {
            navigate('overview');
            const start = window.changes.length;
            hardware.apply({
              kind: 'login',
              options: { ...hardware.controls().login.options, enabled: true },
            });
            await readControls(true);
            let release, entered;
            const ready = new Promise((r) => {
              entered = r;
            });
            const pending = new Promise((r) => {
              release = r;
            });
            inject.apply = async (next, { change }) => {
              if (change.kind === 'display' && change.percent === 25) {
                entered();
                await pending;
                if (fail) {
                  changes.push(change);
                  throw Error('intermediate refused');
                }
              }
              return next();
            };
            setupDisplay(25, true);
            await ready;
            setupDisplay(61, true);
            setupDisplay(72, true);
            if (end === 'release') finishDisplay();
            if (end === 'navigate') navigate('energy');
            if (end === 'blur') window.dispatchEvent(new Event('blur'));
            if (end === 'hide') window.dispatchEvent(new Event('xmg-hide'));
            release();
            await screenWrites.job;
            if (end === 'hide') window.dispatchEvent(new Event('xmg-show'));
            delete inject.apply;
            return {
              sent: changes.slice(start),
              saved: hardware.controls().login.screen,
              actual: hardware.controls().panel,
              draft: app.draft.display,
            };
          },
          { fail, end },
        );
        assert.deepEqual(
          result.sent,
          [
            { kind: 'display', percent: 25, adjusting: true },
            { kind: 'display', percent: 72, adjusting: false },
          ],
          JSON.stringify({ fail, end, result }),
        );
        assert.equal(result.saved, 72);
        assert.equal(result.actual, 72);
        assert.equal(result.draft, undefined);
        await ready();
      }
    }
    const final = await page.evaluate(async () => {
      navigate('overview');
      inject.apply = async (next, { change }) => {
        if (change.kind === 'display' && !change.adjusting) throw Error('final refused');
        return next();
      };
      setupDisplay(46, true);
      await screenWrites.job;
      setupDisplay(83, false);
      await screenWrites.job;
      delete inject.apply;
      return [app.controls.panel, app.controls.login.screen, app.draft.display ?? null];
    });
    assert.deepEqual(final, [46, 72, null]);
    assert.match(await text('#toast'), /final refused/);
    console.log('J05 J08 J09 release at 72%, blur/navigation/tray, rejected intermediate and final writes');

    const priority = await page.evaluate(async () => {
      let unblock;
      const pending = new Promise((r) => {
        unblock = r;
      });
      let entered;
      const started = new Promise((r) => {
        entered = r;
      });
      hardware.apply({ kind: 'testCurve', curve: initialCurve() });
      await sample(true);
      const calls = [];
      inject.apply = async (next, { change }) => {
        calls.push(change.kind);
        if (change.kind === 'display') {
          entered();
          await pending;
        }
        return next();
      };
      setupDisplay(45, true);
      await started;
      const normal = send({ kind: 'sync', enabled: true });
      const stop = send({ kind: 'stopCurve' });
      const duplicate = send({ kind: 'stopCurve' });
      await Promise.resolve();
      const before = calls.slice();
      unblock();
      await Promise.all([normal, stop, duplicate]);
      delete inject.apply;
      return { before, calls, trial: hardware.sample().controller.trial.status };
    });
    assert.deepEqual(priority.before, ['display', 'stopCurve']);
    assert.equal(priority.calls.filter((kind) => kind === 'stopCurve').length, 1);
    assert.equal(priority.trial, 'idle');
    console.log('One emergency restore while the screen and an ordinary command are blocked');

    const updateCalls = await page.evaluate(async () => {
      navigate('settings');
      const calls = [];
      const actions = (action) => document.querySelector('[data-do="update:' + action + '"]');
      let finish;
      inject.update = (_, {action}) => {
        calls.push(action);
        if (action === 'check') return new Promise(resolve => { finish = resolve; });
        if (action === 'disable') return {enabled: false};
        return {status: 'available', version: '0.7.0', error: 'invalid'};
      };
      app.config.updateAuto = true;
      render();
      document.querySelector('[data-field=updateAuto]').click();
      await new Promise(resolve => setTimeout(resolve, 0));
      if (app.config.updateAuto) throw Error('Update preference failed');
      const first = manageUpdate('check');
      await manageUpdate('check');
      if (!actions('check').disabled || app.busy) throw Error('Update busy state');
      finish({status: 'available', version: '0.7.0'});
      await first;
      if (!actions('arch') || !document.querySelector('.hasUpdate')) throw Error('Offer missing');
      await manageUpdate('arch');
      if (!document.querySelector('main').textContent.includes(t('ui_update_invalid')))
        throw Error('Integrity failure missing');
      app.updates = {status: 'available', version: '0.7.0', native: true};
      render();
      if (actions('arch') || !actions('install')) throw Error('Wrong native update action');
      actions('install').click();
      if (!byId('confirm').open) throw Error('No update confirmation');
      byId('confirm').querySelector('[data-do="cancel"]').click();
      if (calls.includes('install')) throw Error('Cancel started an update');
      inject.update = (_, {action}) => {
        calls.push(action);
        return new Promise(resolve => { finish = resolve; });
      };
      actions('install').click();
      byId('confirm').querySelector('[data-do="confirm"]').click();
      if (!actions('install').disabled) throw Error('Duplicate update allowed');
      await manageUpdate('install');
      finish({status: 'installed', version: '0.7.0'});
      await new Promise(resolve => setTimeout(resolve, 0));
      if (actions('install') || !document.querySelector('main').textContent.includes(t('ui_update_installed')))
        throw Error('Update result missing');
      app.updates = {status: 'available', version: '0.7.0', native: true};
      render();
      delete inject.update;
      return calls;
    });
    assert.equal(updateCalls.filter(a => a === 'check').length, 1);
    assert.equal(updateCalls.filter(a => a === 'arch').length, 1);
    assert.ok(updateCalls.includes('disable'));
    assert.equal(updateCalls.filter(a => a === 'install').length, 1);
    console.log('Update preference, single check, signed offer and blocked download OK');

    // Theme/scale boundaries and keyboard actionability, including all
    // languages at both edges of the old hidden-check CSS selectors.
    const widths = [740, 846, 847, 975, 976, 1040, 1041, 1216];
    for (const width of widths) {
      await page.setViewportSize({ width, height: 620 });
      const defects = await page.evaluate((langs) => {
        const errors = [];
        for (const theme of ['dark', 'light'])
          for (const lang of langs) {
            app.language = lang;
            document.documentElement.dataset.theme = theme;
            navigate('settings');
            for (const node of document.querySelectorAll('main, .updateActions, .updateActions button, .hasUpdate')) {
              if (node.scrollWidth > node.clientWidth + 2) errors.push([theme, lang, 'updates', node.className]);
            }
            app.draft.autoDetails = true;
            navigate('performance');
            const mark = document.querySelector('[aria-pressed=true].profileCard .inline .icon:last-child');
            if (!mark?.getBoundingClientRect().width) errors.push([theme, lang, 'check']);
            for (const node of document.querySelectorAll(
              '.policyRules .select, .profileCard .inline, .ruleLine, .ruleGpu',
            )) {
              if (node.scrollWidth > node.clientWidth + 1)
                errors.push([theme, lang, node.className, node.scrollWidth - node.clientWidth]);
            }
            if (/undefined|NaN|\b(?:auto|ui)_\w+|\{\w+\}/.test(document.querySelector('main').textContent))
              errors.push([theme, lang, 'missing label']);
          }
        return errors;
      }, Object.keys(catalogs));
      assert.deepEqual(defects, [], String(width) + ' px ' + JSON.stringify(defects));
    }
    const more = action('autoDetails');
    await more.focus();
    await page.keyboard.press('Enter');
    assert.equal(await more.getAttribute('aria-expanded'), 'false');
    await page.keyboard.press('Space');
    assert.equal(await more.getAttribute('aria-expanded'), 'true');
    await page.keyboard.press('Tab');
    assert.equal(await page.evaluate(() => document.activeElement.dataset.field), 'autoSwitch');
    assert.deepEqual(errors, []);
    console.log('128 theme/language/breakpoint combinations, keyboard focus and no uncaught errors');
  } finally {
    await browser.close();
  }
}
run().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
