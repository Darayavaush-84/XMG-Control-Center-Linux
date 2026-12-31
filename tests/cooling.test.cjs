'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const read = (file) => fs.readFileSync(path.resolve(__dirname, file), 'utf8');
const catalogs = Object.fromEntries(fs.readdirSync(path.resolve(__dirname, '../locales'))
  .filter((name) => name.endsWith('.json'))
  .map((name) => [name.slice(0, -5), JSON.parse(read('../locales/' + name))]));
function view() {
  const scope = vm.createContext({ structuredClone, catalogs });
  for (const file of ['tables.js', '../ui/icons.js', '../ui/core.js', '../ui/cooling.js', '../ui/curves.js', '../ui/overview.js']) {
    vm.runInContext(read(file), scope, { filename: file });
  }
  const api = vm.runInContext(`({
    app, t, curveInputs, curveEditor, coolingView, trialBanner, curveResult, driverStats, rejectedLighting,
    curveReason, curveAvailability, curveWarning, record, curveConfirmation, curvePoints, editCurve, initialCurve,
    factoryComparison, curveValues, demand, historyPlot, historyLabel, tables: fixtureTables
  })`, scope);
  Object.assign(api.app, {
    config: { catalogs },
    language: 'it',
    page: 'editor',
    tables: api.tables,
    live: {
      uptime: 1000, cpu: { temp: 51 }, fans: [2124, 0], ac: true,
      controller: { mode: 'Balanced', fan: 'auto', canTest: true, trial: { status: 'idle' } },
    },
    controls: { advanced: true },
  });
  return api;
}

test('only rejected ITE reports show diagnostics, with read and confirmation distinguished', () => {
  const { app, t, rejectedLighting } = view();
  assert.equal(rejectedLighting(null), '');
  assert.equal(rejectedLighting(undefined), '');
  for (const language of Object.keys(catalogs)) {
    app.language = language;
    for (const after_write of [false, true]) {
      const html = rejectedLighting({ after_write, bytes: [136, 240, 5, 5, 0, 8, 1, 0] });
      assert.ok(html.includes(t(after_write ? 'ui_ite_rejected_ack' : 'ui_ite_rejected_read')));
      assert.match(html, /88 F0 05 05 00 08 01 00/);
      assert.doesNotMatch(html, /ui_ite_|undefined|NaN|<button/);
    }
  }
});

test('passive WMI counters are optional and distinguish wait from wire time', () => {
  const {app, driverStats, t} = view();
  assert.equal(driverStats(null), '');
  const stats = {reads: 52, writes: 4, errors: 2, wire_ms: [1.5, 3], wait_ms: null, retries: 5, recoveries: 1};
  for (const language of Object.keys(catalogs)) {
    app.language = language;
    const html = driverStats(stats);
    assert.ok(html.includes(t('ui_wmi_wait')) && !html.includes('ui_wmi_'));
    assert.match(html, /52 \/ 4/);
    assert.match(html, /1[.,]500 ms \/ 3[.,]000 ms/);
    assert.match(html, /<dd>—<\/dd>/);
  }
});

test('the preview leaves the firmware in control and never applies on its own', () => {
  const { app, t, curveEditor, curvePoints, trialBanner, curveWarning, curveConfirmation } = view();
  const before = structuredClone([app.live, app.controls]);
  const html = curveEditor();
  assert.ok(html.includes(t('ui_fans_auto')));
  assert.match(html, /data-do="preset:Enhanced" aria-pressed="true"/);
  assert.ok(html.includes(t('ui_preview')));
  assert.equal((html.match(/<output /g) || []).length, 5);
  assert.equal((html.match(/scope="col"/g) || []).length, 6);
  assert.equal((html.match(/data-do="step:/g) || []).length, 10);
  assert.doesNotMatch(html, /NaN|undefined/);
  const points = curvePoints(app.draft.curve);
  assert.deepEqual([...points], [35, 40, 50, 60, 65]);
  assert.equal(curveWarning(points), '');
  assert.match(curveConfirmation(app.draft.curve), /35 \/ 40 \/ 50 \/ 60 \/ 65/);
  assert.deepEqual([app.live, app.controls], before);
  assert.equal(trialBanner(), '');
});

test('factory comparison checks every level of both thermal paths before confirmation', () => {
  const { tables, t, initialCurve, curvePoints, curveInputs, curveConfirmation, factoryComparison } = view();
  for (const family of Object.values(tables.families)) {
    for (const [sensor, table] of family.Balanced.entries()) {
      const profile = factoryComparison(tables.presets.Enhanced)[sensor];
      assert.deepEqual([...profile.values], [...table.levels.slice(1, 6)].map((v) => v / 2));
    }
  }
  for (const [preset, cpu, gpu] of [
    ['Silent', [3, 4], [2, 3, 4, 5]],
    ['Balanced', [], [2, 3, 4, 5]],
    ['Fast', [], [2, 3, 4, 5]],
    ['Enhanced', [], []],
  ]) {
    const curve = { ...initialCurve(), preset };
    const rows = factoryComparison(curvePoints(curve));
    for (const [i, expected] of [cpu, gpu].entries()) {
      assert.deepEqual([...rows[i].lower].flatMap((b, n) => b ? [n + 1] : []), expected);
    }
    assert.equal((curveInputs(curve).match(/class="warn"/g) || []).length, cpu.length + gpu.length);
    const confirmation = curveConfirmation(curve);
    assert.equal(confirmation.includes(t('ui_curve_lower')), !!(cpu.length + gpu.length));
    if (gpu.length) assert.match(confirmation, /GPU T2, T3, T4, T5/);
  }
});

test('both directions of the firmware grid reproduce reductions that a CPU-only check misses', () => {
  const { tables, demand } = view();
  const [tc, tg] = tables.families['5B9F'].Balanced;
  for (const [preset, expected] of [
    ['Silent', [1230, 1866, 0]],
    ['Balanced', [764, 2332, 0]],
    ['Fast', [764, 1466, 866]],
    ['Enhanced', [0, 1516, 1580]],
  ]) {
    const points = tables.presets[preset];
    const counts = [0, 0, 0];
    for (const up of [true, false]) {
      for (let cpu = 32; cpu < tc.stop; cpu++) {
        for (let gpu = 32; gpu < tg.stop; gpu++) {
          const original = Math.max(demand(tc, cpu, up), demand(tg, gpu, up));
          const modified = Math.max(demand(tc, cpu, up, points), demand(tg, gpu, up, points));
          counts[1 + Math.sign(modified - original)]++;
        }
      }
    }
    assert.deepEqual(counts, expected);
  }
});

test('chart text exposes actual values and cuts the overlay off at the protection threshold', () => {
  const { tables, curveValues, t } = view();
  const [cpu, gpu] = tables.families['5B9F'].Balanced;
  const points = tables.presets.Fast;
  assert.match(curveValues(cpu, 60, points), /T2 · 60.*\n.*T2 · 66/);
  assert.match(curveValues(gpu, 60, points), /T3 · 100.*\n.*T3 · 88/);
  for (const sensor of [cpu, gpu]) {
    assert.ok(!curveValues(sensor, sensor.stop - 1, points).includes(t('ui_stop')));
    assert.ok(curveValues(sensor, sensor.stop, points).includes(t('ui_stop')));
    assert.ok(!curveValues(sensor, 65, null).includes(t('ui_edited_curve')));
  }
});

test('bad pointer readings and out-of-range indices cannot corrupt or replace a draft', () => {
  const { editCurve, initialCurve, curvePoints } = view();
  const curve = initialCurve();
  for (const [idx, value] of [[-1, 57], [5, 37], [1.5, 37], [2, NaN], [1, Infinity], [4, -Infinity]]) {
    editCurve(curve, idx, value);
    assert.deepEqual(curve, initialCurve());
  }
  editCurve(curve, 2, 64);
  assert.deepEqual([...curvePoints(curve)], [35, 40, 60, 60, 65]);
  curve.preset = 'Silent';
  assert.deepEqual([...curvePoints(curve)], [30, 30, 36, 45, 60]);
  curve.preset = 'Custom';
  assert.deepEqual([...curvePoints(curve)], [35, 40, 60, 60, 65]);
});

test('stale samples must not claim success or display a live countdown, stop stays available', () => {
  const { app, trialBanner, curveResult, historyPlot, historyLabel, t } = view();
  const hw = app.live.controller;
  hw.curveEvent = { reason: 'expired', at: 995, attempts: 1, pending: false };
  assert.ok(curveResult().includes(t('ui_curve_stopped')));
  app.errors.live = 'stale';
  assert.equal(curveResult(), '');
  assert.doesNotMatch(historyLabel(), /In tempo reale/);
  assert.match(historyPlot('fan1'), /emptyPlot/);
  hw.fan = 'curve';
  hw.trial = { status: 'active', seconds: 18, points: [35, 40, 50, 60, 65] };
  app.busy = true;
  const html = trialBanner();
  assert.match(html, /data-do="stopTrial"/);
  assert.doesNotMatch(html, /disabled|18 s/);
  delete app.errors.live;
  assert.match(trialBanner(), /18 s/);
  hw.trial = null;
  assert.match(trialBanner(), /data-do="stopTrial"/);
  for (const key of ['recovering', 'capture']) {
    app[key] = true;
    assert.match(trialBanner(), /data-do="stopTrial"\s+disabled/);
    app[key] = false;
  }
  app.controls.advanced = false;
  assert.match(trialBanner(), /data-do="stopTrial"\s+disabled/);
});

test('a pending rollback is visible even on an earlier idle sample and blocks a new curve', () => {
  const { app, curveEditor, curveResult, trialBanner, t } = view();
  const hw = app.live.controller;
  assert.equal(curveResult(), '');
  hw.curveEvent = { reason: 'cpu', at: 997, attempts: 3, pending: true };
  assert.ok(curveResult().includes(t('ui_curve_threshold')));
  assert.ok(curveResult().includes(t('trial_recovering')));
  assert.ok(!curveResult().includes(t('ui_curve_stopped')));
  assert.ok(trialBanner().includes(t('ui_cooling_recovery')));
  assert.match(curveEditor(), /data-do="testCurve"\s+disabled/);
  hw.curveEvent.pending = false;
  hw.trial = { status: 'recovering' };
  assert.equal(curveResult(), '');
  hw.trial = { status: 'idle' };
  assert.ok(curveResult().includes(t('ui_curve_stopped')));
  assert.equal(trialBanner(), '');
  hw.curveEvent.reason = 'unrecognized';
  assert.equal(curveResult(), '');
});

test('cooling offers no timed fan boost in any profile, including with obsolete capabilities', () => {
  const { app, coolingView, t } = view();
  const hw = app.live.controller;
  for (const [code, catalog] of Object.entries(catalogs)) {
    app.language = code;
    for (const mode of ['Balanced', 'Enthusiast', 'Overboost']) {
      for (const fan of ['auto', 'external', 'boost', null]) {
        Object.assign(hw, { mode, fan, auto: false, boost: true });
        const html = coolingView();
        assert.doesNotMatch(html, /data-do="(?:boost|automatic)"|undefined|NaN/);
        if (fan === 'auto') assert.ok(html.includes(t('ui_fans_auto')));
        if (fan === 'external') assert.ok(html.includes(t('ui_fans_external')));
      }
    }
    for (const key of ['boost_button', 'ui_boost_for_15_s', 'ui_boost_requirements'])
      assert.equal(Object.hasOwn(catalog.messages, key), false);
  }
});

test('boost cancellation is available during regular polling but cannot be sent twice', () => {
  const { app, coolingView } = view();
  Object.assign(app.live.controller, { fan: 'boost', auto: true, mode: 'Enthusiast' });
  app.busy = true;
  assert.match(coolingView(), /data-do="automatic"/);
  assert.doesNotMatch(coolingView(), /data-do="boost"/);
  assert.doesNotMatch(coolingView(), /data-do="automatic"\s+disabled/);
  app.recovering = true;
  assert.match(coolingView(), /data-do="automatic"\s+disabled/);
});

test('all causes are localized across installed catalogs and unsupported drivers show no synthetic event', () => {
  const { app, curveResult, curveReason, curveEditor, trialBanner } = view();
  for (const code of Object.keys(catalogs)) {
    app.language = code;
    assert.equal(curveResult(), '');
    assert.equal(trialBanner(), '');
    assert.doesNotMatch(curveEditor(), /ui_\w+|NaN|undefined/);
    for (const reason of [
      'manual', 'expired', 'cpu', 'gpu', 'profile', 'timeout', 'limits', 'sensor', 'guard',
      'table', 'power', 'comm', 'suspend', 'exit', 'start',
    ]) {
      assert.ok(curveReason(reason));
      assert.doesNotMatch(curveReason(reason), /ui_[a-z_]+/);
    }
  }
});

test('a failed manual preflight overrides an optimistic sample, regardless of the label', () => {
  const { app, t, curveEditor, curveAvailability } = view();
  const hw = app.live.controller;
  const check = { time: Date.now(), value: { ready: false, label: t('fan_ready') } };
  app.inspected.check = check;
  assert.match(curveEditor(), /data-do="testCurve"\s+disabled/);
  assert.equal(curveAvailability(hw, check).ready, false);
  check.value = {ready: true, label: 'OK'};
  assert.equal(curveAvailability(hw, check).ready, true);
  check.error = 'EC';
  assert.equal(curveAvailability(hw, check).ready, false);
  delete check.error;
  check.pending = true;
  assert.equal(curveAvailability(hw, check).ready, false);
  check.pending = false;
  hw.mode = 'Overboost';
  assert.equal(curveAvailability(hw, check).ready, false);
  hw.mode = 'Balanced';
  app.live.ac = null;
  assert.equal(curveAvailability(hw, check).ready, false);
  app.live.ac = false;
  assert.equal(curveAvailability(hw, check).ready, false);
  app.live.ac = true;
  app.controls.advanced = false;
  assert.equal(curveAvailability(hw, check).ready, false);
});

test('both thermal averages and localized fan units survive empty and rolling history', () => {
  const { app, t, record, historyPlot } = view();
  assert.match(historyPlot('gpuAverage'), /emptyPlot/);
  const sample = { ...app.live, gpu: { temp: 62, average5s: 49 }, memory: {total: 0} };
  record(sample, 1000);
  record(sample, 3000);
  assert.match(historyPlot('gpuAverage'), /49,0 °C/);
  assert.doesNotMatch(historyPlot('gpuAverage'), /62,0 °C/);
  assert.match(historyPlot('gpu'), /62,0 °C/);
  for (const language of Object.keys(catalogs)) {
    app.language = language;
    assert.ok(historyPlot('fan1').includes(t('rpm')));
    assert.ok(historyPlot('fan2').includes(t('rpm')));
  }
  record({...sample, gpu: null}, 5000);
  assert.match(historyPlot('gpuAverage'), /emptyPlot/);
  app.history = [];
  for (const key of ['cpu', 'cpuAverage', 'gpu', 'gpuAverage', 'fan1', 'fan2']) {
    assert.match(historyPlot(key), /emptyPlot/);
  }
});

test('a saved fan preset reloads as five editable values, never as an active trial', () => {
  const { app, t, curveEditor, editCurve, curvePoints, initialCurve } = view();
  const points = [35, 40, 49, 56, 64];
  app.controls.fanPreset = { revision: 'first', points: [...points] };
  const expected = structuredClone(app.live);
  assert.match(curveEditor(), /data-do="preset:Custom" aria-pressed="true"/);
  assert.match(curveEditor(), /data-do="storeFanPreset"\s+disabled/);
  editCurve(app.draft.curve, 2, 53);
  assert.deepEqual(app.controls.fanPreset.points, points);
  assert.doesNotMatch(curveEditor(), /data-do="storeFanPreset"\s+disabled/);
  assert.deepEqual([...curvePoints(initialCurve())], points);
  app.controls.fanPreset = { revision: 'second', points: [31, 39, 50, 59, 65] };
  assert.ok(curveEditor().includes(t('ui_settings_changed')));
  assert.match(curveEditor(), /data-do="storeFanPreset"\s+disabled/);
  assert.equal(curvePoints(app.draft.curve)[2], 53);
  app.controls.fanPreset = null;
  assert.ok(curveEditor().includes(t('ui_fan_profile_invalid')));
  assert.match(curveEditor(), /data-do="storeFanPreset"\s+disabled/);
  assert.deepEqual(app.live, expected);
});
