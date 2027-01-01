// Optional browser regression tests. Run with Playwright available in NODE_PATH.
// Only this process supplies the in-memory IPC adapter. No native app is started.
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');

const { catalogs, attach } = require('./browser-harness.cjs');
(async () => {
  const browser = await chromium.launch({
    ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}),
    headless: true,
    args: ['--disable-gpu', '--no-default-browser-check', '--no-first-run'],
  });
  const errors = [];
  try {
    const page = await browser.newPage({ viewport: { width: 1216, height: 800 }, locale: 'it-IT' });
    page.setDefaultTimeout(4000);
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (m) => {
      if (m.type() === 'error') errors.push(m.text());
    });
    await attach(page);
    const el = (sel) => page.locator(sel);
    const control = (field) => el(`[data-field="${field}"]`);
    const action = (name) => el(`button[data-do="${name}"]`);
    const invoke = (name) => action(name).click();
    const goto = async (key) => {
      const button = el(`#rail button[data-page="${key}"],.tabs button[data-page="${key}"]`);
      await button.first().click();
      await page.waitForSelector('article.' + key);
    };
    const last = () => page.evaluate(() => changes.at(-1));
    const ready = () =>
      page.waitForFunction(() => !!app.controls && !app.busy && !app.recovering && !app.controlsPending);
    const check = async (expected) => {
      await ready();
      const change = await last();
      for (const [k, v] of Object.entries(expected)) assert.deepEqual(change[k], v);
    };
    await ready();
    assert.equal(await el('#top h1').textContent(), 'Panoramica');
    assert.equal(await el('.metric.cpu .metricValue').textContent(), '47°C');
    assert.match(await el('.metric.cpu .metricName').textContent(), /Media 5 s/);
    assert.equal(await el('.metric.cpu .plot.cpuAverage').count(), 1);
    await page.waitForFunction(() => window.sampleTimes.length >= 3, null, { timeout: 7500 });
    const interval = await page.evaluate(() => sampleTimes[2] - sampleTimes[1]);
    assert.ok(interval >= 1800 && interval < 2600, 'Overview interval ' + interval);
    console.log('Overview CPU 5 s average, interval', Math.round(interval), 'ms');
    assert.equal(await el('.notebook').count(), 1);
    await page.evaluate(() => notebookRenderer.ready);
    const lights = () =>
      page.evaluate(() => {
        const holder = document.querySelector('.deviceArt');
        const style = getComputedStyle(holder);
        return {
          keys: style.getPropertyValue('--keys').trim(),
          strip: style.getPropertyValue('--strip').trim(),
          keyEffect: getComputedStyle(holder.querySelector('.neoKeys')).animationName,
          barEffect: getComputedStyle(holder.querySelector('.neoFront')).animationName,
        };
      });
    const chassis = el('.neoChassis');
    // A detached canvas can still have the correct size while rendering blank in WebKit.
    const checkPhoto = async (resolution = 384) => {
      assert.equal(await chassis.count(), 1);
      assert.equal(await el('.neoLights').count(), 1);
      assert.equal(
        await chassis.evaluate(async (image) => {
          if (!(image instanceof HTMLImageElement)) return 0;
          await image.decode();
          return image.naturalWidth;
        }),
        resolution,
      );
      // Check the rendered screen logo, above both animated lighting layers.
      const frame = await el('.notebook').screenshot();
      const logo = await page.evaluate(async (png) => {
        const image = new Image();
        image.src = 'data:image/png;base64,' + png;
        await image.decode();
        const canvas = document.createElement('canvas');
        canvas.width = image.naturalWidth;
        canvas.height = Math.floor(image.naturalHeight / 2);
        const ctx = canvas.getContext('2d');
        ctx.drawImage(image, 0, 0);
        const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
        let pixels = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (data[i] >= 95 && data[i + 1] >= 170 && data[i + 2] <= 110) pixels++;
        }
        return pixels;
      }, frame.toString('base64'));
      assert.ok(logo > 100, 'Missing XMG logo in rendered preview');
    };
    await checkPhoto();
    const shot = async (label) => {
      if (process.env.XMG_SCREENSHOTS)
        await page.screenshot({
          path: path.join(process.env.XMG_SCREENSHOTS, label + '.png'),
          animations: 'disabled',
        });
    };
    await shot('panoramica');
    const first = await chassis.elementHandle();
    for (const view of ['lighting', 'bar', 'lighting', 'overview']) {
      await goto(view);
      await checkPhoto();
      assert.equal(await first.evaluate((image) => image.isConnected), false);
    }
    await first.dispose();
    console.log('E20 image and lighting overlay survive page changes OK');
    const beforeHide = await page.evaluate(() => {
      window.dispatchEvent(new Event('xmg-hide'));
      return [window.samples, window.reads];
    });
    await page.waitForTimeout(2200);
    assert.deepEqual(await page.evaluate(() => [window.samples, window.reads]), beforeHide);
    await page.evaluate(() => window.dispatchEvent(new Event('xmg-show')));
    await page.waitForFunction(([s, r]) => window.samples > s && window.reads > r, beforeHide);
    await ready();
    console.log('Tray pauses monitoring and reopens with fresh readings OK');
    assert.equal((await lights()).keyEffect, 'none');
    assert.equal(await page.evaluate(() => changes.length), 0);
    const screenDone = () => page.waitForFunction(() => !screenWrites.job && app.draft.display == null);
    const screen = control('display');
    assert.equal(await action('display').count(), 0);
    await screen.focus();
    await page.keyboard.press('ArrowLeft');
    await screenDone();
    await check({ kind: 'display', percent: 74, adjusting: false });
    await page.evaluate(() => refresh());
    assert.equal(await screen.inputValue(), '74');
    assert.equal(await page.evaluate(() => document.activeElement.dataset.field), 'display');
    assert.equal(await el('#toast').textContent(), '');
    assert.equal(await page.evaluate(() => hardware.controls().login.screen), undefined);

    // Check the physical input lifecycle, including before button release.
    await page.evaluate(async () => {
      const options = hardware.controls().login.options;
      hardware.apply({ kind: 'login', options: { ...options, enabled: true } });
      await readControls();
    });
    const sliderBox = await screen.boundingBox();
    assert.ok(sliderBox.width > 145);
    const point = (fraction) =>
      page.mouse.move(sliderBox.x + sliderBox.width * fraction, sliderBox.y + sliderBox.height / 2);
    await point(0.31);
    await page.mouse.down();
    await page.waitForFunction(() => hardware.controls().panel < 45 && screenWrites.adjusting);
    await point(0.56);
    await page.waitForFunction(() => hardware.controls().panel > 50 && screenWrites.adjusting);
    assert.equal(await page.evaluate(() => hardware.controls().login.screen), 74);
    assert.equal(await screen.isEnabled(), true);
    assert.equal(await el('.working').count(), 0);
    const released = Number(await screen.inputValue());
    await page.mouse.up();
    await screenDone();
    await check({ kind: 'display', percent: released, adjusting: false });
    assert.equal(await page.evaluate(() => hardware.controls().login.screen), released);

    // A slow write and an older display read must not undo the last position.
    const writesBefore = await page.evaluate(() => {
      window.delayRead = true;
      window.delayDisplay = true;
      readControls();
      return changes.length;
    });
    await page.waitForFunction(() => !!window.finishRead);
    await point(0.16);
    await page.mouse.down();
    await page.waitForFunction(() => !!window.finishDisplayWrite);
    for (const fraction of [0.26, 0.36, 0.56, 0.42, 0.89]) await point(fraction);
    const latest = Number(await screen.inputValue());
    assert.ok(latest > 82);
    assert.equal(await screen.getAttribute('aria-valuetext'), latest + '%');
    await page.mouse.up();
    assert.equal(await page.evaluate(() => changes.length), writesBefore + 1);
    await page.evaluate(() => finishDisplayWrite());
    await screenDone();
    assert.equal(await page.evaluate(() => changes.length), writesBefore + 2);
    await page.evaluate(() => {
      finishRead();
      window.finishRead = null;
    });
    await check({ kind: 'display', percent: latest, adjusting: false });
    assert.equal(Number(await screen.inputValue()), latest);
    assert.equal(await page.evaluate(() => app.controls.login.screen), latest);
    assert.equal(await page.evaluate(() => hardware.controls().login.screen), latest);
    assert.equal(await el('#toast').textContent(), '');

    // Refused commands restore the actual position and leave login untouched.
    await page.evaluate(() => {
      window.failChange = true;
    });
    await screen.focus();
    await page.keyboard.press('ArrowLeft');
    await screenDone();
    await ready();
    assert.match(await el('#toast').textContent(), /Denied/);
    assert.equal(Number(await screen.inputValue()), latest);
    assert.equal(await page.evaluate(() => hardware.controls().login.screen), latest);
    await page.evaluate(async () => {
      window.failChange = false;
      const options = hardware.controls().login.options;
      hardware.apply({ kind: 'login', options: { ...options, enabled: false } });
      await readControls();
    });
    console.log('Live screen drag, keyboard, login, denied change and delayed PowerDevil response OK');

    assert.equal(
      await el('article.overview [data-do^="profile:"],article.overview [data-field="autoSwitch"]').count(),
      0,
    );
    assert.equal(await el('.currentProfile strong').textContent(), 'Balanced');
    await goto('performance');
    assert.equal(await el('.metric.cpu .plot.cpu').count(), 1);
    assert.equal(
      await el('.metric.cpu .metricValue').textContent(),
      await page.evaluate(() => app.live.cpu.temp + '°C'),
    );
    assert.equal(await el('.tabs [data-page="gaming"]').count(), 0);
    assert.equal(await el('.profileCard').count(), 3);
    assert.equal(await control('autoSwitch').count(), 1);
    // A read already in flight cannot undo the result of a command.
    await page.evaluate(() => {
      window.delayRead = true;
      readControls();
    });
    await page.waitForFunction(() => !!window.finishRead);
    await invoke('profile:Enthusiast');
    await check({ kind: 'profile', previous: 'Balanced', target: 'Enthusiast' });
    await page.evaluate(() => finishRead());
    assert.equal(await action('profile:Enthusiast').getAttribute('aria-pressed'), 'true');
    await goto('cooling');
    assert.equal(await action('boost').count(), 0);
    assert.equal(await action('automatic').count(), 0);
    await page.evaluate(async () => {
      window.hardware.simulateDriverBoost();
      await sample(true);
    });
    await invoke('automatic');
    await check({ kind: 'automatic' });
    assert.equal(await action('automatic').count(), 0);
    assert.equal(await action('boost').count(), 0);
    assert.equal(await page.evaluate(() => changes.some((change) => change.kind === 'boost')), false);
    await goto('performance');
    await invoke('profile:Balanced');
    await check({ target: 'Balanced' });
    assert.equal(await control('games').count(), 0);
    assert.equal(await control('autoSwitch').isChecked(), false);
    await control('autoSwitch').click({ force: true });
    await check({ kind: 'toggleAutomatic', enabled: true, revision: 'a0' });
    await invoke('autoDetails');
    assert.equal(await action('autoDetails').getAttribute('aria-expanded'), 'true');
    assert.equal(await control('games').count(), 0);
    assert.equal(await control('rules.high').inputValue(), '65');
    await shot('prestazioni');
    await el('#autoRules').evaluate((e) => e.scrollIntoView({ block: 'center' }));
    await shot('cambio-automatico');
    await control('rules.high').selectOption('75');
    await control('rules.boost').selectOption('14');
    await control('rules.boostFromMiddle').selectOption('9');
    await invoke('saveRules');
    await check({ kind: 'automaticRules', revision: 'a1' });
    assert.equal((await last()).rules.high, 75);
    assert.equal((await last()).rules.boost, 14);
    assert.equal((await last()).rules.boostFromMiddle, 9);
    assert.equal((await last()).enabled, undefined);
    assert.equal(await control('autoSwitch').isChecked(), true);
    await control('autoSwitch').click({ force: true });
    await check({ kind: 'toggleAutomatic', enabled: false, revision: 'a2' });
    assert.equal(await control('autoBattery').isChecked(), false);
    await control('autoBattery').click({ force: true });
    await check({ kind: 'automaticBattery', enabled: true, revision: 'a3' });
    assert.equal(await control('autoSwitch').isChecked(), false);
    assert.equal(await control('autoBattery').isChecked(), true);
    await control('autoBattery').click({ force: true });
    await check({ kind: 'automaticBattery', enabled: false, revision: 'a4' });
    await page.evaluate(async () => { hardware.supply(false, false); await sample(true); });
    assert.ok(await control('autoBattery').isDisabled());
    assert.ok(await action('profile:Overboost').isDisabled());
    await page.evaluate(async () => { hardware.supply(false); await sample(true); });
    assert.ok(await control('autoBattery').isEnabled());
    assert.ok(await action('profile:Overboost').isEnabled());
    assert.doesNotMatch(await el('.profileCards').innerText(), /120|35 \/ 60/);
    await invoke('profile:Overboost');
    await check({ target: 'Overboost', previous: 'Balanced' });
    await invoke('profile:Balanced');
    await check({ target: 'Balanced', previous: 'Overboost' });
    await page.evaluate(async () => { hardware.supply(true); await sample(true); });
    await goto('profiles');
    await control('preset.name').fill('Gioco & studio');
    await control('preset.xmg').selectOption('Overboost');
    await control('preset.keyboard').selectOption('0');
    await control('preset.bar').selectOption('false');
    await control('preset.turbo').selectOption('');
    await invoke('savePreset');
    await check({ kind: 'editPreset', id: null });
    assert.deepEqual((await last()).value.turbo, null);
    assert.deepEqual((await last()).value.bar, false);
    assert.deepEqual((await last()).value.keyboard, 0);
    await invoke('applyPreset');
    await check({ kind: 'preset', id: 1, revision: 'p1' });
    assert.equal(await page.evaluate(() => app.live.controller.mode), 'Overboost');
    await invoke('clonePreset');
    await control('preset.name').fill('Nuovo');
    await invoke('savePreset');
    await check({ kind: 'editPreset', id: null });
    assert.equal(await page.evaluate(() => app.controls.custom.length), 2);
    await invoke('deletePreset');
    await invoke('confirm');
    await page.waitForFunction(() => app.controls.custom.length === 1);
    await goto('performance');
    await invoke('profile:Balanced');
    await ready();
    await page.evaluate(async () => {
      hardware.apply({ kind: 'brightness', level: 36 });
      hardware.apply({ kind: 'barPower', on: true });
      await readControls(true);
    });
    await goto('turbo');
    await invoke('turbo:4700');
    await invoke('applyTurbo');
    await check({ kind: 'turbo', target: 4700, previous: 4500 });

    await goto('cooling');
    await goto('editor');
    await shot('ventole');
    const before = await page.evaluate(() => changes.length);
    await invoke('preset:Silent');
    const dot = el('[data-point="2"]');
    const bounds = await dot.boundingBox();
    await page.mouse.move(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
    await page.mouse.down();
    await page.mouse.move(bounds.x + bounds.width / 2, bounds.y - 12, { steps: 10 });
    await page.mouse.up();
    assert.equal(await action('preset:Custom').getAttribute('aria-pressed'), 'true');
    const points = await page.evaluate(() => curvePoints(app.draft.curve));
    assert.ok(points[2] > 36 && points[2] <= 45);
    await el('[data-page="compare"]').click();
    assert.equal(await control('compare').isChecked(), true);
    await control('family').selectOption('5BAF');
    await el('svg[data-sensor="CPU"]').hover();
    assert.match(await el('.curvePlot output').first().textContent(), /°C/);
    await goto('editor');
    await invoke('testCurve');
    await invoke('cancel');
    assert.equal(await page.evaluate(() => changes.length), before);
    await invoke('storeFanPreset');
    await check({ kind: 'storeFanPreset', revision: 'f0', curve: { preset: 'Custom', custom: points } });
    assert.equal(await el('.trialBanner').count(), 0);
    assert.equal(await action('storeFanPreset').isDisabled(), true);
    await invoke('preset:Enhanced');
    assert.equal(await action('storeFanPreset').isDisabled(), false);
    await invoke('reloadCurve');
    assert.deepEqual(await page.evaluate(() => curvePoints(app.draft.curve)), points);
    assert.equal(await page.evaluate(() => changes.length), before + 1);
    await invoke('testCurve');
    await invoke('confirm');
    await page.waitForSelector('.trialBanner');
    await check({ kind: 'testCurve', curve: { preset: 'Custom', custom: points } });
    await goto('overview');
    await invoke('stopTrial');
    await check({ kind: 'stopCurve' });
    assert.equal(await el('.trialBanner').count(), 0);
    console.log('Profiles, Turbo, deferred polling, fan editor and restore OK');

    await goto('lighting');
    await shot('tastiera');
    const timer = control('keyboardKeepawake');
    const onBattery = control('keyboardBattery');
    assert.equal(await onBattery.isChecked(), false);
    await onBattery.click();
    await check({ kind: 'keyboardBattery', enabled: true });
    assert.equal(await onBattery.isChecked(), true);
    assert.equal(await timer.isChecked(), false);
    await timer.click();
    await check({ kind: 'keyboardKeepawake', enabled: true });
    assert.equal(await timer.isChecked(), true);
    await timer.click();
    await check({ kind: 'keyboardKeepawake', enabled: false });
    assert.equal(await timer.isChecked(), false);
    assert.equal(await onBattery.isChecked(), true);
    await onBattery.click();
    await check({ kind: 'keyboardBattery', enabled: false });
    assert.equal(await timer.isChecked(), false);
    const beforePreview = await page.evaluate(() => changes.length);
    assert.equal((await lights()).keyEffect, 'neo-spectrum');
    await page.emulateMedia({ reducedMotion: 'reduce' });
    assert.equal((await lights()).keyEffect, 'none');
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await control('keyboard.mode').selectOption('51');
    await invoke('swatch:0');
    const red = await lights();
    assert.equal(red.keys, '#ff0000');
    const redFrame = await el('.notebook').screenshot();
    await invoke('swatch:4');
    const blue = await lights();
    assert.equal(blue.keys, '#0000ff');
    assert.equal(blue.strip, red.strip);
    assert.equal(blue.keyEffect, 'none');
    assert.ok(!redFrame.equals(await el('.notebook').screenshot()));
    assert.equal(await page.evaluate(() => changes.length), beforePreview);
    await invoke('applyKeys');
    await check({ kind: 'color', level: 36, rgb: [0, 0, 255] });
    for (const mode of [2, 3, 5, 6, 9, 10, 4, 14, 17]) {
      await control('keyboard.mode').selectOption(String(mode));
      if (mode === 3) await control('keyboard.direction').selectOption('2');
      await invoke('applyKeys');
      await check({ kind: 'effect', mode, direction: mode === 3 ? 2 : 0 });
    }
    await invoke('off');
    await check({ kind: 'keyboardPower', on: false });
    assert.equal(await control('keyboard.level').inputValue(), '36');
    assert.equal(await action('applyLevel').count(), 1);
    await invoke('applyLevel');
    await check({ kind: 'brightness', level: 36 });
    await goto('bar');
    const fixed = await lights();
    await invoke('style:rainbow');
    const rainbow = await lights();
    assert.equal(rainbow.keys, fixed.keys);
    assert.notEqual(rainbow.strip, fixed.strip);
    assert.equal(rainbow.barEffect, 'neo-spectrum');
    assert.equal(rainbow.keyEffect, 'none');
    await invoke('applyBar');
    await check({ kind: 'barStyle', bar: { rainbow: true, rgb: [0, 20, 36] } });
    await control('barPower').click();
    await check({ kind: 'barPower', on: false });
    await goto('energy');
    await invoke('linux:performance');
    await check({ kind: 'linux', profile: 'performance' });
    await control('sync').click();
    await check({ kind: 'sync', enabled: true });
    await control('supply.enabled').click();
    await control('supply.plugged').selectOption('performance');
    await invoke('saveSupply');
    await check({ kind: 'supply', plugged: 'performance', enabled: true });
    await goto('battery');
    assert.ok((await el('dd').count()) >= 8);
    await goto('diagnostics');
    assert.match(await el('article').textContent(), /CYCN/);
    await goto('system');
    assert.equal(await page.evaluate(() => Object.hasOwn(app.inspected, 'gpu')), false);
    assert.match(await el('article').textContent(), /Runtime D3/);
    assert.doesNotMatch(await el('article').textContent(), /nvidia-powerd/);
    const beforeBios = await page.evaluate(() => changes.length);
    await invoke('bios');
    await invoke('cancel');
    assert.equal(await page.evaluate(() => changes.length), beforeBios);
    await invoke('bios');
    await invoke('confirm');
    await check({ kind: 'bios', confirmed: true });
    await goto('ec');
    assert.match(await el('article').textContent(), /5B9F/);
    console.log('Keyboard, light bar, power, battery and EC OK');

    await goto('settings');
    await goto('startup');
    await control('boot.limit').selectOption('4200');
    await invoke('saveBoot');
    await invoke('confirm');
    await page.waitForFunction(() => app.controls.boot.limit === 4200);
    await check({ kind: 'boot', limit: 4200, previous: { limit: null, profile: null } });
    await control('login.enabled').click();
    assert.equal(await control('login.turbo').isDisabled(), true);
    await control('login.screen').click();
    await invoke('saveLogin');
    await check({ kind: 'login' });
    assert.equal((await last()).options.screen, false);
    assert.match(await el('.checkGrid').textContent(), /4,2 GHz/);
    assert.match(await el('.checkGrid').textContent(), /In base all’alimentazione/);
    assert.match(await el('.checkGrid').textContent(), /36\/50/);
    await goto('settings');
    await invoke('theme:light');
    await ready();
    assert.equal(await el('html').getAttribute('data-theme'), 'light');
    await goto('language');
    for (const code of [...Object.keys(catalogs), 'system', 'en']) {
      const selected = code === 'system' ? 'it' : code;
      await invoke('language:' + code);
      await ready();
      assert.equal(await el('html').getAttribute('lang'), selected);
      assert.equal(await el('html').getAttribute('data-theme'), 'light');
      assert.equal(await action('language:' + code).getAttribute('aria-pressed'), 'true');
      assert.equal(await el('#top h1').textContent(), catalogs[selected].messages.ui_settings);
      assert.equal(await el('.languageList .languageFlag').count(), Object.keys(catalogs).length);
      assert.equal(
        await el('.languageList img').evaluateAll((imgs) =>
          imgs.every((x) => x.complete && x.naturalWidth > 0),
        ),
        true,
      );
    }
    await check({ kind: 'appearance', value: { theme: 'light', language: 'en' } });
    await ready();
    assert.equal(await el('#top h1').textContent(), 'Settings');
    await goto('overview');
    assert.equal(await el('.currentProfile strong').textContent(), 'Balanced');
    assert.equal(await el('article.overview [data-do^="profile:"]').count(), 0);
    await goto('performance');
    await page.evaluate(() => {
      window.failChange = true;
    });
    await invoke('profile:Enthusiast');
    await ready();
    assert.match(await el('#toast').textContent(), /Denied/);
    assert.equal(await action('profile:Balanced').getAttribute('aria-pressed'), 'true');
    await page.evaluate(async () => {
      window.failChange = false;
      window.failRead = true;
      await readControls();
    });
    assert.equal(await action('profile:Enthusiast').isDisabled(), true);
    await page.evaluate(async () => {
      window.failRead = false;
      await readControls();
    });
    assert.equal(await action('profile:Enthusiast').isDisabled(), false);
    console.log('Startup, login, language, theme, errors and recovery OK');

    const failures = [];
    for (const [width, height] of [
      [740, 540],
      [846, 620],
      [847, 620],
      [850, 660],
      [975, 680],
      [976, 680],
      [1040, 700],
      [1041, 700],
      [980, 700],
      [1100, 720],
      [1216, 800],
      [1600, 940],
    ]) {
      await page.setViewportSize({ width, height });
      for (const language of Object.keys(catalogs)) {
        const results = await page.evaluate((lang) => {
          app.language = lang;
          const issues = [];
          for (const key of Object.keys(renderPage)) {
            navigate(key);
            const root = document.querySelector('main');
            if (key === 'performance') {
              const check = root.querySelector('.profileCard[aria-pressed=true] .icon:last-child');
              if (!check || !check.getBoundingClientRect().width)
                issues.push('hidden selected profile check');
            }
            if (['overview', 'lighting', 'bar'].includes(key)) {
              const photo = document.querySelector('.neoChassis');
              const overlay = document.querySelector('.neoLights');
              if (
                !photo ||
                !overlay ||
                !photo.clientWidth ||
                JSON.stringify(photo.getBoundingClientRect()) !==
                  JSON.stringify(overlay.getBoundingClientRect())
              ) {
                issues.push(key + ': photo and lights are misaligned');
              }
            }
            if (root.scrollWidth > root.clientWidth + 1) issues.push(key + ': horizontal overflow');
            if (/undefined|NaN|\[object Object\]|\bui_\w+|\{(?:n|rise|fall)\}/.test(root.textContent))
              issues.push(key + ': invalid value');
            for (const e of document.querySelectorAll(
              'button,.panel,.row,.segments,.rowText,select,header',
            )) {
              if (e.scrollWidth > e.clientWidth + 2 && e.clientWidth)
                issues.push([
                  key,
                  e.className,
                  e.textContent.trim().slice(0, 24),
                  e.scrollWidth - e.clientWidth,
                ]);
            }
          }
          return issues;
        }, language);
        if (results.length) failures.push({ width, language, results });
      }
    }
    assert.deepEqual(failures, []);
    console.log(
      await page.evaluate(() => Object.keys(renderPage).length),
      'pages at 12 sizes in every language OK',
    );

    await page.addInitScript(() => {
      HTMLCanvasElement.prototype.toDataURL = () => {
        throw new DOMException('Canvas export unavailable', 'SecurityError');
      };
    });
    await page.reload();
    await ready();
    await page.evaluate(() => notebookRenderer.ready);
    await checkPhoto(1536);
    await goto('lighting');
    await checkPhoto(1536);
    assert.deepEqual(errors, []);
    console.log('Bundled E20 image survives unavailable canvas export OK');
  } finally {
    if (errors.length) console.error(errors);
    await browser.close();
  }
})().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
