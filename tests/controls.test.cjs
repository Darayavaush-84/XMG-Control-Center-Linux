// Node built-ins only. These tests run without a display or access to the notebook.
'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

function read(file) {
  return fs.readFileSync(path.resolve(__dirname, file), 'utf8');
}
const catalogs = Object.fromEntries(
  fs
    .readdirSync(path.resolve(__dirname, '../locales'))
    .filter((file) => file.endsWith('.json'))
    .map((file) => [file.slice(0, -5), JSON.parse(read('../locales/' + file))]),
);
const context = vm.createContext({ structuredClone, catalogs });
for (const file of [
  'tables.js',
  '../ui/core.js',
  '../ui/icons.js',
  '../ui/notebook.js',
  '../ui/cooling.js',
  '../ui/curves.js',
  '../ui/lighting.js',
  '../ui/automatic.js',
  '../ui/overview.js',
  '../ui/profiles.js',
  '../ui/views.js',
]) {
  vm.runInContext(read(file), context, { filename: file });
}
const api = vm.runInContext(
  `app.tables=fixtureTables; app.config={catalogs};app.language='it';
({app,editCurve,initialCurve,curvePoints,demand,keyboardChange,keyboardDraft,barDraft,sameStyle,escapeHTML,
  record,historyPlot,profileWarning,historyLabel,ghz,modes,effects,nav,pages,loginValue,notebook,deviceArt})`,
  context,
);

test('the production webview does not contain test fixtures or saved experiments', () => {
  const files = fs.readdirSync(path.resolve(__dirname, '../ui')).sort();
  assert.deepEqual(files, [
    'app.js',
    'automatic.js',
    'cooling.css',
    'cooling.js',
    'core.js',
    'curves.js',
    'flags',
    'fonts',
    'icons.js',
    'index.html',
    'lighting.js',
    'neo-15-e20.png',
    'notebook.js',
    'overview.js',
    'profiles.js',
    'requests.js',
    'styles.css',
    'views.js',
  ]);
  for (const name of files.filter((f) => f.endsWith('.js') || f.endsWith('.html'))) {
    assert.doesNotMatch(
      read('../ui/' + name),
      /fixtureTables|app\.demo|demo\.js|bar-preview\.json|fan-preview\.json|saveCurve|saveBar|localStorage|sessionStorage/,
    );
  }
  assert.equal(Object.keys(api.nav).length, 7);
});
test('keyboard timeout is opt-in and hidden with old or read-only drivers', () => {
  const view = vm.runInContext('keyboardTimerRow', context);
  for (const status of [undefined, null, 'readonly', 'invalid']) assert.equal(view(status), '');
  assert.match(view('on'), /data-field="keyboardKeepawake" checked/);
  assert.doesNotMatch(view('off'), /checked/);
  assert.match(view('error'), /sospeso|suspended/i);
});

test('the transparent E20 matches the viewport used to position its lights', () => {
  const png = fs.readFileSync(path.resolve(__dirname, '../ui/neo-15-e20.png'));
  assert.equal(png.toString('ascii', 1, 4), 'PNG');
  assert.equal(png[25], 6); // RGBA
  const size = [png.readUInt32BE(16), png.readUInt32BE(20)];
  assert.deepEqual(size, [1536, 1024]);
  assert.match(api.notebook, /<img class="neoChassis" src="neo-15-e20\.png"/);
  assert.ok(api.notebook.includes('viewBox="0 0 ' + size.join(' ') + '"'));
  assert.doesNotMatch(api.notebook, /NaN|undefined|https?:/);
  const dots = api.notebook.match(/<path id="neo-dots" d="([^"]+)"/)[1];
  assert.equal(dots.split('M').length - 1, 31);
});
test('screen, keyboard and light bar previews keep separate state', () => {
  const previous = { ...api.app };
  try {
    api.app.controls = {
      keyboard: { on: false, mode: 51, level: 0, savedRgb: [255, 255, 255] },
      bar: { on: true, effect: 'Fixed', rgb: [36, 0, 0] },
    };
    api.app.draft = {};
    assert.match(api.deviceArt(false), /--keyLight:0;--strip:#ff0000;--stripLight:1/);
    api.app.page = 'lighting';
    api.app.draft.keyboard = { mode: 51, level: 50, rgb: [0, 255, 0], speed: 5 };
    assert.match(api.deviceArt(true), /--keys:#00ff00;--keyLight:1;--strip:#ff0000;--stripLight:1/);
    api.app.page = 'bar';
    api.app.draft.style = { rainbow: true, rgb: [36, 0, 0] };
    assert.match(api.deviceArt(true), /--keyLight:0;--strip:url\(#neo-front\);--stripLight:1/);
    api.app.controls.bar.on = false;
    assert.match(api.deviceArt(false), /--stripLight:0/);
    api.app.controls.keyboard = { on: true, mode: 51, level: 50, savedRgb: [255, 255, 255] };
    assert.match(api.deviceArt(false), /--keys:#ffffff;--keyLight:1;--strip:#ff0000;--stripLight:0/);
    assert.doesNotMatch(api.deviceArt(false), /NaN|undefined/);
  } finally {
    Object.assign(api.app, previous);
  }
});
test('editing one point respects its neighbours and absolute limits', () => {
  for (const preset of ['Balanced', 'Fast', 'Enhanced', 'Silent', 'Custom']) {
    for (let i = 0; i < 5; i++) {
      for (let input = -1; input <= 101; input++) {
        const c = api.initialCurve();
        c.preset = preset;
        const before = [...api.curvePoints(c)];
        api.editCurve(c, i, input);
        const points = api.curvePoints(c);
        points.forEach((v, j) => {
          if (i !== j) assert.equal(v, before[j]);
          assert.ok(v >= api.app.tables.presets.Silent[j] && v <= 65);
          if (j) assert.ok(v >= points[j - 1]);
        });
      }
    }
  }
  assert.deepEqual([...api.app.tables.presets.Balanced], [30, 30, 40, 50, 60]);
});
test('firmware charts preserve distinct rising and falling boundaries', () => {
  for (const family of Object.values(api.app.tables.families)) {
    for (const mode of api.modes) {
      for (const table of family[mode]) {
        table.up.forEach((v, i) => {
          assert.equal(api.demand(table, v, true), table.levels[i]);
          assert.equal(api.demand(table, v + 1, true), table.levels[i + 1]);
          assert.equal(api.demand(table, table.down[i], false), table.levels[i + 1]);
          assert.equal(api.demand(table, table.down[i] - 1, false), table.levels[i]);
        });
      }
    }
  }
  const [cpu, gpu] = api.app.tables.families['5B9F'].Balanced;
  assert.equal(api.demand(cpu, 57, true, [30, 33, 44, 55, 60]), 66);
  assert.equal(api.demand(gpu, 54, true, [30, 33, 44, 55, 60]), 60);
  assert.equal(api.demand(cpu, 100, true, [30, 33, 44, 55, 60]), 130);
  assert.equal(cpu.stop, 75);
  assert.equal(gpu.stop, 68);
});
test('all ten keyboard modes send only supported fields', () => {
  assert.equal(api.effects.length, 10);
  for (const [mode] of api.effects) {
    const k = api.keyboardDraft({ mode, level: 36, max: 50, effect: [6, 5, 4] });
    const action = api.keyboardChange(k);
    if (mode === 51) {
      assert.equal(action.kind, 'color');
      assert.equal(action.rgb.length, 3);
      continue;
    }
    assert.equal(action.kind, 'effect');
    assert.equal(action.level, 36);
    assert.equal(action.direction, mode === 3 ? 4 : 0);
    assert.equal(action.speed, mode === 5 ? 0 : 6);
    assert.equal(action.color, [3, 5, 9].includes(mode) ? 0 : 5);
  }
});
test('a dark keyboard proposes the last live or saved positive brightness without changing login settings', () => {
  const login = {
    options: { enabled: true, keyboard: true },
    keyboard: { Uniform: [[255, 255, 255], 36] },
  };
  const off = { level: 0, on: false, mode: 51, max: 50 };
  api.app.controls = { login };
  const before = JSON.stringify(login);
  assert.equal(api.keyboardDraft(off).level, 36);
  api.app.lastKeyLevel = 42;
  assert.equal(api.keyboardDraft(off).level, 42);
  assert.equal(api.keyboardDraft({ ...off, on: true, level: 12 }).level, 12);
  assert.equal(api.keyboardDraft({ ...off, max: 15 }).level, 15);
  assert.equal(JSON.stringify(login), before);
  delete api.app.lastKeyLevel;
  login.options.enabled = false;
  assert.equal(api.keyboardDraft(off).level, 25);
  api.app.controls = null;
});
test('login values separate saved settings, disabled tasks and supply rules', () => {
  const c = {
    login: {
      options: {
        enabled: true,
        keyboard: true,
        linux: true,
        screen: true,
        bar: true,
        xmg: true,
        turbo: true,
      },
      keyboard: { Uniform: [[5, 100, 255], 36] },
      linux: 'balanced',
      screen: 77,
      bar: false,
      xmg: 'Balanced',
      turbo: 4500,
    },
    supply: { enabled: false },
  };
  api.app.language = 'it';
  const value = (name) => api.loginValue(c, name);
  assert.equal(value('keyboard'), '#0564FF · 36/50');
  assert.equal(value('screen'), '77%');
  assert.equal(value('bar'), 'Spenta');
  assert.equal(value('linux'), 'Bilanciato');
  assert.equal(value('xmg'), 'Balanced');
  assert.equal(value('turbo'), '4,5 GHz');
  c.login.keyboard = { Effect: { mode: 3, level: 31 } };
  assert.equal(value('keyboard'), 'Onda · 31/50');
  c.login.keyboard = { Level: 0 };
  assert.equal(value('keyboard'), 'Spenta');
  c.supply.enabled = true;
  assert.equal(value('linux'), 'In base all’alimentazione');
  c.login.options.keyboard = false;
  assert.equal(value('keyboard'), '');
  c.login.options.enabled = false;
  assert.equal(value('linux'), '');
});
test('bar editor starts from EC readback, preserving a valid tint', () => {
  const bar = { on: true, effect: 'Fixed', rgb: [7, 0, 18] };
  const selection = api.barDraft(bar);
  assert.ok(api.sameStyle(bar, selection));
  selection.rgb[0] = 1;
  assert.equal(bar.rgb[0], 7);
  assert.ok(!api.sameStyle(bar, selection));
  assert.ok(!api.sameStyle({ ...bar, on: false }, api.barDraft(bar)));
  assert.ok(api.barDraft({ effect: 'Sequence', rgb: [0, 0, 0] }).rainbow);
});
test('overview keeps a separate series for the five-second CPU average', () => {
  const m = { cpu: { temp: 89, average5s: 52 }, gpu: null, memory: { total: 0 }, fans: [null, null] };
  api.record(m, 1000);
  api.record(m, 3000);
  assert.match(api.historyPlot('cpuAverage', true), /52,0 °C/);
  assert.doesNotMatch(api.historyPlot('cpuAverage', true), /89,0 °C/);
  assert.match(api.historyPlot('cpu'), /89,0 °C/);
  api.record({ ...m, cpu: { temp: null, average5s: null } }, 5000);
  assert.match(api.historyPlot('cpuAverage'), /emptyPlot/);
  api.app.history = [];
});
test('hidden windows leave a gap in history and absent sensors stay absent', () => {
  const m = { cpu: { temp: 43 }, gpu: null, memory: { total: 0 }, fans: [0, null] };
  api.record(m, 1000);
  api.record(m, 2050);
  api.record(m, 8000);
  assert.doesNotMatch(api.historyPlot('gpu'), /path|NaN/);
  assert.ok(api.historyPlot('fan1').includes('0,0 ' + catalogs.it.messages.rpm));
  assert.equal((api.historyPlot('cpu').match(/stroke-linejoin/g) || []).length, 2);
  api.record(m, 100000);
  assert.equal(api.app.history.length, 1);
  assert.equal(api.historyLabel(), 'In tempo reale');
});
test('desktop and device text are escaped and units are localized', () => {
  assert.equal(api.escapeHTML('GPU <x> & "'), 'GPU &lt;x&gt; &amp; &quot;');
  api.app.language = 'it';
  assert.equal(api.ghz(4500), '4,5 GHz');
  api.app.language = 'en';
  assert.equal(api.ghz(4500), '4.5 GHz');
  assert.equal(api.ghz(null), '—');
});

test('catalogs share keys and placeholders and resolve all interface labels', () => {
  const tokens = (s) => (s.match(/\{[a-z]+\}/g) || []).sort();
  const base = catalogs.en.messages;
  const aliases = new Set([...Object.keys(catalogs), 'c', 'posix']);
  for (const [code, locale] of Object.entries(catalogs)) {
    assert.match(code, /^[a-z]{2}$/);
    assert.ok(locale.name.trim());
    assert.match(locale.flag, /^[a-z]{2}$/);
    assert.ok(read('../ui/flags/' + locale.flag + '.svg').includes('<svg'));
    for (const alias of locale.aliases) {
      assert.match(alias, /^[a-z]{2}$/);
      assert.ok(!aliases.has(alias), 'Duplicate locale alias ' + alias);
      aliases.add(alias);
    }
    assert.deepEqual(Object.keys(locale.messages).sort(), Object.keys(base).sort());
    for (const [key, text] of Object.entries(locale.messages)) {
      assert.ok(text.trim().length, code + ' ' + key);
      assert.doesNotMatch(text, /[<>"]/);
      assert.deepEqual(tokens(text), tokens(base[key]), code + ' ' + key);
      assert.equal(text.endsWith(' '), base[key].endsWith(' '), code + ' ' + key);
    }
  }
  for (const file of [
    'app',
    'views',
    'overview',
    'requests',
    'lighting',
    'cooling',
    'curves',
    'core',
    'profiles',
    'automatic',
  ]) {
    const source = read('../ui/' + file + '.js');
    for (const [, key] of source.matchAll(/\bt\(['"]([a-z0-9_]+)['"]\)/g)) assert.ok(base[key], key);
  }
  for (const [, key] of [...Object.values(api.nav), ...Object.values(api.pages).flat(), ...api.effects])
    assert.ok(base[key], key);
});

test('only an authenticated offer shows release actions in all eight languages', () => {
  const panel = vm.runInContext('updatePanel', context);
  const a = api.app;
  const before = [a.language, a.updates, a.capture];
  try {
    for (a.language of Object.keys(catalogs)) {
      for (const status of ['missing','older','limited','current','invalid','failed','tools','offline']) {
        a.updates = {status};
        assert.doesNotMatch(panel(), /update:arch|update:source|ui_update_/);
      }
      a.updates = { status: 'available', version: '1.0.3' };
      assert.match(panel(), /update:arch/);
      assert.match(panel(), /update:source/);
      assert.match(panel(), /update:notes/);
      assert.doesNotMatch(panel(), /ui_update_|undefined|NaN/);
      a.capture = true;
      assert.match(panel(), /data-do="update:arch" disabled/);
      a.capture = false;
    }
  } finally {
    [a.language, a.updates, a.capture] = before;
  }
});


test('managed upgrades replace the Arch download and show the result in all eight languages', () => {
  const panel = vm.runInContext('updatePanel', context);
  const a = api.app;
  const previous = [a.language, a.updates, a.capture, a.updatePending];
  try {
    for (a.language of Object.keys(catalogs)) {
      a.capture = false;
      a.updates = {status: 'available', version: '0.7.0', native: true};
      assert.match(panel(), /update:install/);
      assert.doesNotMatch(panel(), /update:arch/);
      a.updatePending = 'install';
      assert.match(panel(), /data-do="update:install" disabled/);
      assert.ok(panel().includes(catalogs[a.language].messages.ui_update_installing));
      a.updatePending = false;
      for (const error of ['cancelled','invalid','manual','failed']) {
        a.updates.error = error;
        assert.doesNotMatch(panel(), /ui_update_|undefined|NaN/);
        assert.match(panel(), /update:install/);
      }
      for (const status of ['installed','app_installed','dkms']) {
        a.updates = {status};
        assert.doesNotMatch(panel(), /update:install|update:arch|ui_update_/);
        assert.ok(panel().includes(catalogs[a.language].messages['ui_update_' + status]));
      }
    }
  } finally {
    [a.language, a.updates, a.capture, a.updatePending] = previous;
  }
});
