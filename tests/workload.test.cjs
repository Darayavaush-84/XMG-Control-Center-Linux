'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const read = (p) => fs.readFileSync(path.resolve(__dirname, '..', p), 'utf8');
const catalogs = Object.fromEntries(
  fs
    .readdirSync(path.resolve(__dirname, '../locales'))
    .filter((n) => n.endsWith('.json'))
    .map((n) => [n.slice(0, -5), JSON.parse(read('locales/' + n))]),
);
const defaults = {
  medium: 20,
  high: 65,
  low: 12,
  release: 35,
  gpu: 65,
  rise: 6,
  boost: 12,
  boostFromMiddle: 8,
  fall: 40,
  idle: 60,
};
function create() {
  const cx = vm.createContext({ catalogs, structuredClone, show: () => {} });
  for (const file of [
    'core',
    'icons',
    'cooling',
    'curves',
    'overview',
    'automatic',
    'profiles',
    'lighting',
    'views',
  ]) {
    vm.runInContext(read('ui/' + file + '.js'), cx, { filename: file + '.js' });
  }
  const api = vm.runInContext(
    '({app,t,validRules,ruleBounds,automaticRules,automaticStatus,automaticState,profileEditor,currentPreset,selectPreset,reconcilePreset,throttleTime,gpuDiagnostics,profileSummary})',
    cx,
  );
  const automatic = {
    owner: true,
    enabled: false,
    persisted: false,
    rules: defaults,
    defaults,
    revision: 'initial',
    status: '',
  };
  api.app.config = { catalogs };
  api.app.language = 'it';
  api.app.controls = {
    custom: [],
    customRevision: 'p0',
    keyboard: { level: 36, on: false, canDim: false },
    bar: { on: false },
    active: 'balanced',
    turbo: 4500,
    panel: 42,
    automatic,
  };
  api.app.tables = { turbo: [4500] };
  api.app.live = { ac: true, controller: { mode: 'Balanced', status: 'ready' } };
  return api;
}

test('a later manual switch or reactivation wins over an older UI response', () => {
  const {app, automaticState, automaticStatus, t} = create();
  const on = { ...app.controls.automatic, enabled: true, persisted: true, generation: 1 };
  const off = { ...app.controls.automatic, generation: 2, revision: 'off', status: 'external' };
  const resumed = { ...on, generation: 3, revision: 'on', status: 'wait' };
  for (const [earlier, later] of [[on, off], [off, resumed]]) {
    for (const [controls, live] of [[earlier, later], [later, earlier]]) {
      app.controls.automatic = controls;
      app.live.automatic = live;
      assert.equal(automaticState(), later);
    }
  }
  assert.ok(automaticStatus(off).includes(t('osd_manual_change')));
  assert.equal(automaticStatus({...off, persisted: true, saveError: true}), t('auto_unsaved'));
});

test('reconciliation after a successful save requires the same stable ID and payload', () => {
  for (const [id, level, fresh, success] of [
    [5, 66, true, true],
    [5, 65, true, false],
    [6, 66, true, false],
    [5, 66, false, false],
  ]) {
    const api = create(),
      c = api.app.controls;
    const value = { ...api.currentPreset(), name: 'Studio', screen: 66 };
    c.custom = [{ id: 5, preset: { ...value, screen: 60 } }];
    api.selectPreset(5);
    api.app.draft.preset.screen = 66;
    c.custom = [{ id, preset: { ...value, screen: level } }];
    c.customRevision = 'p1';
    api.reconcilePreset({ id: 5, value, revision: 'p0' }, new Set([5]), fresh);
    assert.equal(api.app.draft.presetConflict, !success);
    assert.equal(api.app.draft.preset.screen, 66);
    assert.equal(api.app.draft.presetId, 5);
    assert.equal(api.app.draft.presetRevision, success ? 'p1' : 'p0');
    assert.equal(/data-do="applyPreset"\s+disabled/.test(api.profileEditor()), !success);
  }
});
test('a new preset cannot bind to a reused name and an unconfirmed delete keeps the draft', () => {
  const api = create(),
    c = api.app.controls;
  const value = { ...api.currentPreset(), name: 'Studio' };
  c.custom = [{ id: 6, preset: value }];
  api.selectPreset(null);
  api.app.draft.preset = { ...value };
  c.customRevision = 'p1';
  api.reconcilePreset({ id: null, value, revision: 'p0' }, new Set([6]), true);
  assert.equal(api.app.draft.presetConflict, true);
  assert.equal(api.app.draft.presetId, null);
  api.selectPreset(6);
  api.reconcilePreset({ id: 6, value: null, revision: 'p1' }, new Set([6]), false);
  assert.equal(api.app.draft.presetConflict, true);
  assert.equal(api.app.draft.presetId, 6);
});
test('capture distinguishes ITE power, previous brightness and an absent device', () => {
  const api = create();
  assert.equal(api.currentPreset().keyboard, 0);
  api.app.controls.keyboard.on = true;
  assert.equal(api.currentPreset().keyboard, 36);
  api.app.controls.keyboard.level = null;
  assert.equal(api.currentPreset().keyboard, null);
  api.app.live.controller.status = 'absent';
  assert.equal(api.currentPreset().xmg, null);
});
test('off after a failed restore is distinguishable from a successful deactivation', () => {
  const api = create();
  for (const language of Object.keys(catalogs)) {
    api.app.language = language;
    const a = api.app.controls.automatic;
    a.status = 'unrestored';
    assert.equal(api.automaticStatus(a), api.t('auto_unrestored'));
    assert.ok(api.profileSummary().includes(api.t('auto_unrestored')));
    a.status = 'off';
    assert.notEqual(api.automaticStatus(a), api.t('auto_unrestored'));
    assert.equal(api.automaticStatus({ ...a, enabled: true, persisted: null }), api.t('invalid_settings'));
  }
});
test('all rule boundaries and ordering constraints are enforced without integer coercion', () => {
  const { ruleBounds, validRules } = create();
  assert.ok(validRules(defaults));
  for (const [name, [min, max]] of Object.entries(ruleBounds)) {
    for (const entry of [-1, 0, min - 1, max + 1, 254, 1.1, null, NaN, Infinity, '22', false]) {
      assert.equal(validRules({ ...defaults, [name]: entry }), false, JSON.stringify([name, entry]));
    }
  }
  for (const medium of [15, 16, 20, 25, 30, 40]) {
    for (let low = 5; low <= 25; low++)
      for (let release = 25; release <= 55; release++)
        for (const high of [50, 65, 95]) {
          assert.equal(
            validRules({ ...defaults, medium, low, release, high }),
            low + 5 <= medium && medium <= release && release + 10 <= high,
          );
        }
  }
});
test('no process identities in the active workload path or the UI', () => {
  for (const file of [
    'src/app/automatic.rs',
    'src/app/policy.rs',
    'src/metrics.rs',
    'ui/automatic.js',
    'ui/app.js',
    'ui/profiles.js',
    'packaging/PKGBUILD.in',
  ]) {
    assert.doesNotMatch(
      read(file),
      /game_running|SteamLaunch|GameMode|\/proc\/\{[^}]+\}\/cmdline|read_dir\("\/proc"\)|saveGames|game_apps|gamemode/i,
      file,
    );
  }
  for (const locale of Object.values(catalogs)) {
    assert.doesNotMatch(JSON.stringify(locale.messages), /gamemode|steamlaunch|game_apps|game_detected/i);
  }
});
test('no thermal duration or driver success invented for missing evidence', () => {
  const api = create();
  assert.equal(api.throttleTime({ windowMs: 60000, throttleMs: null }), api.t('ui_unavailable'));
  assert.equal(api.throttleTime({ windowMs: 60000, throttleMs: 0 }), '0 ms / 60 s');
  assert.equal(api.gpuDiagnostics({}), '');
});

test('NVIDIA capabilities stay neutral even with a cached powerd failure', () => {
  const { app, t, gpuDiagnostics } = create();
  app.inspected.gpu = { value: { powerdFailed: true } };
  assert.equal(gpuDiagnostics(null), '');
  for (const language of Object.keys(catalogs)) {
    app.language = language;
    for (const supported of [true, false]) {
      const html = gpuDiagnostics({ rtd3: 'disabled', dynamicBoostSupported: supported });
      assert.match(html, /Runtime D3/);
      assert.ok(html.includes(t('ui_dynamic_support')));
      assert.ok(html.includes(t(supported ? 'ui_yes' : 'ui_no')));
      assert.ok(!html.includes(t('ui_dynamic_error')));
      assert.doesNotMatch(html, /nvidia-powerd|warning/);
    }
  }
});

test('expanded rules explain both CPU routes and the high-power GPU threshold in all languages', () => {
  const {app, automaticRules} = create();
  for (const language of Object.keys(catalogs)) {
    app.language=language;
    const a=app.controls.automatic;
    for (const [high,release,gpu,fast] of [[65,35,65,52],[50,40,90,45],[93,50,51,75]]) {
      const html=automaticRules({...a,rules:{...a.rules,high,release,gpu}});
      assert.ok(html.includes('Enthusiast → Overboost') && html.includes('Balanced → Overboost'));
      assert.ok(html.includes('CPU ≥ '+high+'%'));
      assert.ok(html.includes(catalogs[language].messages.auto_gpu_path.replace('{gpu}',gpu-15)));
      assert.ok(html.includes(catalogs[language].messages.auto_high.replace('{cpu}',fast)));
      assert.doesNotMatch(html,/\{(cpu|gpu)\}|NaN|undefined/);
    }
  }
});
