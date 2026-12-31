'use strict';
const native = window.__TAURI__?.core;
const notebookRenderer = createNotebookRenderer();
const renderPage = {
  overview,
  performance: performanceView,
  profiles: profileEditor,
  turbo: turboView,
  cooling: coolingView,
  editor: curveEditor,
  curves: curvesView,
  lighting: lightingView,
  bar: barView,
  energy,
  battery: () => batteryView(false),
  diagnostics: () => batteryView(true),
  system: systemView,
  ec: diagnostic,
  settings,
  language: languageView,
  startup: starting,
};
const readingFor = { system: 'gpu', diagnostics: 'battery', ec: 'ec', curves: 'ec' };
const systemTheme = window.matchMedia('(prefers-color-scheme: light)');
let toastTimer;
let inTray = false;
window.addEventListener('xmg-update', externalUpdate);
window.addEventListener('xmg-hide', () => {
  inTray = true;
  invalidate();
  finishDisplay();
});
window.addEventListener('xmg-show', () => {
  if (!inTray) return;
  inTray = false;
  if (app.config) refresh();
});
let drag = null;
function show(message, error = false) {
  const toast = byId('toast');
  clearTimeout(toastTimer);
  toast.className = error ? 'error' : '';
  toast.textContent = String(message);
  toastTimer = setTimeout(
    () => {
      toast.textContent = '';
    },
    error ? 8000 : 4200,
  );
}
function appearance() {
  const { theme, language } = app.config.appearance;
  const effective = language === 'system' ? app.config.locale : language;
  app.language = Object.hasOwn(app.config.catalogs, effective) ? effective : 'en';
  document.documentElement.lang = app.language;
  document.documentElement.dataset.theme =
    theme === 'system' ? (systemTheme.matches ? 'light' : 'dark') : theme;
}
function render() {
  if (!app.config) return;
  draw('rail', rail());
  draw('top', topBar());
  draw('trial', trialBanner());
  const errors = Object.values(app.errors).filter(Boolean);
  const warning = errors.map((err) => note(escapeHTML(err), 'warning')).join('');
  const pending =
    app.busy || app.recovering ? `<span class="working" role="status">${t('ui_working')}</span>` : '';
  const content =
    app.page === 'language' || (app.live && app.controls)
      ? renderPage[app.page]()
      : `<div class="placeholder">${errors.length ? button('refresh', t('ui_try_again')) : `<span class="spinner"></span>${t('ui_reading_notebook')}`}</div>`;
  draw(
    'content',
    `<article data-key="${app.page}" class="page ${app.page}">${tabBar()}<div class="warnings">${warning}</div>${content}</article>${pending}`,
  );
  const art = document.querySelector('.deviceArt:empty');
  if (art) notebookRenderer.mount(art);
}

let sampleTimer;
function scheduleSamples() {
  clearInterval(sampleTimer);
  if (app.capture) return;
  sampleTimer = setInterval(
    () => {
      if (!inTray && !document.hidden) sample();
    },
    ['system', 'ec', 'curves', 'cooling', 'editor'].includes(app.page) ? 1050 : 2000,
  );
}

function navigate(page) {
  finishDisplay();
  if (page === 'compare') {
    app.draft.compare = true;
    page = 'curves';
  }
  if (!Object.hasOwn(renderPage, page)) return;
  app.page = page;
  scheduleSamples();
  drag = null;
  render();
  byId('content').scrollTop = 0;
  byId('content').focus({ preventScroll: true });
  const what = readingFor[page];
  if (what) inspect(what);
}

let pendingConfirmation;
function confirmAction(title, text, label, change, clear = []) {
  pendingConfirmation = { change, clear };
  const dialog = byId('confirm');
  draw(
    'confirm',
    `<h2 id="dialogTitle">${title}</h2><p id="dialogText">${text}</p>
    <div class="actions">${button('cancel', t('ui_cancel'))}${button('confirm', label, { primary: true, glyph: 'lock' })}</div>`,
  );
  dialog.showModal();
  dialog.querySelector('[data-do="cancel"]').focus();
  dialog.oncancel = () => {
    pendingConfirmation = null;
  };
}

function doAction(name) {
  const [action, value, delta] = name.split(':');
  const c = app.controls,
    d = app.draft,
    hw = app.live?.controller;
  if (['swatch', 'effectColor', 'applyKeys', 'applyLevel'].includes(action))
    d.keyboard ??= keyboardDraft(c.keyboard);
  if (action === 'style' || action === 'applyBar') d.style ??= barDraft(c.bar);
  switch (action) {
    case 'update':
      if (value === 'install') {
        if (app.capture || app.updatePending || app.updates?.busy || !app.updates?.native ||
            app.updates.status !== 'available') return;
        return confirmAction(t('ui_update_install') + ' ' + escapeHTML(app.updates.version),
          t('ui_update_confirm'), t('ui_update_install'), {kind: 'installUpdate', version: app.updates.version});
      }
      return manageUpdate(value);
    case 'refresh':
      return refresh();
    case 'inspect':
      return inspect(value, true);
    case 'cancel':
      pendingConfirmation = null;
      return byId('confirm').close();
    case 'confirm': {
      const pending = pendingConfirmation;
      pendingConfirmation = null;
      const dialog = byId('confirm');
      if (!pending || !dialog.open) return;
      dialog.close();
      if (pending.change.kind === 'installUpdate') {
        if (app.updates?.native && app.updates.status === 'available' &&
            app.updates.version === pending.change.version) return manageUpdate('install');
        return show(t('state_changed'), true);
      }
      return send(pending.change, pending.clear);
    }
    case 'bios':
      return confirmAction(t('bios_title'), t('bios_warning'), t('bios_title'), {
        kind: 'bios',
        confirmed: true,
      });
    case 'autoDetails':
      d.autoDetails = !d.autoDetails;
      break;
    case 'saveRules':
      return send({ kind: 'automaticRules', revision: d.ruleRevision, rules: copy(d.rules) }, [
        'rules',
        'ruleRevision',
      ]);
    case 'resetRules':
      d.ruleRevision = automaticState().revision;
      d.rules = copy(automaticState().defaults);
      break;
    case 'reloadRules':
      delete d.ruleRevision;
      delete d.rules;
      break;
    case 'retryRestore':
      return send({ kind: 'retryRestore', revision: automaticState().revision });
    case 'retrySave':
      return send({ kind: 'toggleAutomatic', enabled: false, revision: automaticState().revision });
    case 'capturePreset':
      d.preset = { ...currentPreset(), name: d.preset.name };
      break;
    case 'clonePreset':
      d.presetConflict = false;
      d.presetId = null;
      d.presetRevision = c.customRevision;
      d.preset = { ...d.preset, name: '' };
      break;
    case 'reloadPreset':
      selectPreset(d.presetId);
      break;
    case 'savePreset':
      return editPreset(false);
    case 'deletePreset':
      return editPreset(true);
    case 'applyPreset':
      return send({ kind: 'preset', id: d.presetId, revision: d.presetRevision });
    case 'profile':
      return send({ kind: 'profile', target: value, previous: hw.mode });
    case 'automatic':
      return send({ kind: 'automatic', previous: hw.mode });
    case 'turbo':
      d.turbo = Number(value);
      d.previousTurbo = c.turbo;
      break;
    case 'applyTurbo':
      return send({ kind: 'turbo', target: d.turbo, previous: d.previousTurbo }, ['turbo', 'previousTurbo']);
    case 'linux':
      return send({ kind: 'linux', profile: value });
    case 'saveSupply':
      return send({ kind: 'supply', ...d.supply }, ['supply']);
    case 'saveLogin':
      return send({ kind: 'login', options: d.login || c.login.options }, ['login']);
    case 'saveBoot': {
      const current = d.boot;
      const previous = d.previousBoot;
      if (!same(previous, c.boot)) {
        delete d.boot;
        delete d.previousBoot;
        render();
        return show(t('ui_settings_changed'), true);
      }
      return confirmAction(
        t('ui_system_startup'),
        t('ui_next_boot_scope') + bootText(current) + '. ' + t('ui_current_unchanged'),
        t('ui_confirm'),
        { kind: 'boot', ...current, previous },
        ['boot', 'previousBoot'],
      );
    }
    case 'language':
      if (value === app.config.appearance.language) return;
      return send({ kind: 'appearance', value: { ...app.config.appearance, language: value } });
    case 'theme':
      return send({ kind: 'appearance', value: { ...app.config.appearance, theme: value } });
    case 'stopKeepawake':
      return send({ kind: 'keyboardKeepawake', enabled: false });
    case 'off':
    case 'on':
      return send({ kind: 'keyboardPower', on: action === 'on' }, ['keyboard']);
    case 'applyLevel':
      return send({ kind: 'brightness', level: d.keyboard.level }, ['keyboard']);
    case 'applyKeys':
      return send(keyboardChange(d.keyboard), ['keyboard']);
    case 'swatch':
      d.keyboard.rgb = fromHex(colourValues[Number(value)]);
      break;
    case 'effectColor':
      d.keyboard.color = Number(value) + 1;
      break;
    case 'resetKeys':
      delete d.keyboard;
      break;
    case 'style':
      d.style.rainbow = value === 'rainbow';
      break;
    case 'reloadBar':
      delete d.style;
      break;
    case 'applyBar':
      return send({ kind: 'barStyle', bar: copy(d.style) }, ['style']);
    case 'preset':
      d.curve.preset = value;
      break;
    case 'step':
      editCurve(d.curve, Number(value), curvePoints(d.curve)[Number(value)] + Number(delta));
      break;
    case 'reloadCurve':
      reloadFanPreset();
      break;
    case 'storeFanPreset':
      if (!c.fanPreset || c.fanPreset.revision !== d.curveRevision) return;
      return send({ kind: 'storeFanPreset', revision: d.curveRevision, curve: copy(d.curve) });
    case 'testCurve':
      return confirmAction(t('ui_trial_confirm'), curveConfirmation(d.curve), t('ui_confirm'), {
        kind: 'testCurve',
        curve: copy(d.curve),
      });
    case 'stopTrial':
      return send({ kind: 'stopCurve' });
  }
  render();
}
function fieldInput(input) {
  const [field, sub] = input.dataset.field.split('.');
  const d = app.draft,
    c = app.controls;
  const v =
    input.type === 'checkbox' ? input.checked : input.type === 'range' ? Number(input.value) : input.value;
  switch (field) {
    case 'updateAuto':
      return manageUpdate(v ? 'enable' : 'disable');
    case 'autoBattery':
      return send({ kind: 'automaticBattery', revision: automaticState().revision, enabled: v });
    case 'autoSwitch':
      return send({ kind: 'toggleAutomatic', revision: automaticState().revision, enabled: v });
    case 'rules':
      d.ruleRevision ??= automaticState().revision;
      d.rules ??= copy(automaticState().rules);
      d.rules[sub] = Number(v);
      break;
    case 'presetId':
      selectPreset(Number(v) || null);
      break;
    case 'preset':
      d.preset[sub] =
        sub === 'name'
          ? v
          : v === ''
            ? null
            : sub === 'bar'
              ? v === 'true'
              : ['linux', 'xmg'].includes(sub)
                ? v
                : Number(v);
      break;
    case 'display':
      if (blocked() || c.panel == null || d.display === v) return;
      d.display = v;
      queueDisplay(v, true);
      break;
    case 'sync':
      return send({ kind: 'sync', enabled: v });
    case 'keyboardBattery':
      return send({ kind: 'keyboardBattery', enabled: v });
    case 'keyboardKeepawake':
      return send({ kind: 'keyboardKeepawake', enabled: v });
    case 'barPower':
      return send({ kind: 'barPower', on: v });
    case 'supply':
      d.supply = { ...(d.supply || c.supply), [sub]: v };
      break;
    case 'boot':
      d.previousBoot ??= copy(c.boot);
      d.boot = { ...(d.boot || c.boot), [sub]: v ? (sub === 'limit' ? Number(v) : v) : null };
      break;
    case 'login':
      d.login = { ...(d.login || c.login.options), [sub]: v };
      if (sub === 'enabled' && v && !Object.entries(d.login).some(([k, on]) => k !== 'enabled' && on)) {
        Object.assign(d.login, { keyboard: true, bar: true, screen: true, xmg: true, linux: true });
      }
      break;
    case 'keyboard':
      d.keyboard ??= keyboardDraft(c.keyboard);
      d.keyboard[sub] = sub === 'rgb' ? fromHex(v) : Number(v);
      break;
    case 'channel':
      d.style ??= barDraft(c.bar);
      d.style.rgb[Number(sub)] = v;
      break;
    case 'compare':
      d.compare = v;
      break;
    case 'family':
    case 'chartMode':
      d[field] = v;
      break;
  }
  render();
}
function isInteractive(event) {
  return event.target instanceof Element && !event.target.closest('[disabled]');
}
document.addEventListener('click', (event) => {
  if (!isInteractive(event)) return;
  const item = event.target.closest('[data-page],[data-do]');
  if (!item) return;
  if (item.dataset.page) navigate(item.dataset.page);
  else doAction(item.dataset.do);
});
document.addEventListener('input', (event) => {
  if (isInteractive(event) && event.target.matches('[data-readout]')) return curveReadout(event);
  if (
    isInteractive(event) &&
    event.target.matches(
      'input[type="range"][data-field],input[type="color"][data-field],input[type="text"][data-field]',
    )
  )
    fieldInput(event.target);
});
document.addEventListener('change', (event) => {
  if (event.target.matches('input[data-field="display"]')) finishDisplay();
  if (isInteractive(event) && event.target.matches('select[data-field],input[type="checkbox"][data-field]'))
    fieldInput(event.target);
});
document.addEventListener('pointerdown', (event) => {
  const dot = event.target.closest('[data-point]');
  if (!dot || event.button !== 0) return;
  const plot = byId('editorChart');
  event.preventDefault();
  plot.setPointerCapture(event.pointerId);
  drag = { id: event.pointerId, i: Number(dot.dataset.point), plot };
});
document.addEventListener('pointermove', (event) => {
  if (drag && drag.id === event.pointerId) {
    const rect = drag.plot.getBoundingClientRect();
    const y = (238 * (event.clientY - rect.top)) / rect.height;
    editCurve(app.draft.curve, drag.i, 30 + (190 - y) / 4);
    render();
  } else if (app.page === 'curves') curveReadout(event);
});
window.addEventListener('blur', finishDisplay);
for (const name of ['pointerup', 'pointercancel', 'lostpointercapture']) {
  document.addEventListener(name, (event) => {
    if (drag?.id === event.pointerId) drag = null;
    if (name !== 'lostpointercapture') finishDisplay();
  });
}
systemTheme.addEventListener('change', () => {
  if (app.config) appearance();
});

async function boot() {
  if (!native) throw new Error('XMG Control Center · Desktop required');
  const config = await native.invoke('initialize');
  Object.assign(app, { config, tables: config.tables, capture: config.capture });
  app.page = Object.hasOwn(renderPage, config.page) ? config.page : 'overview';
  appearance();
  render();
  await refresh();
  if (app.capture) {
    await new Promise((resolve) => setTimeout(resolve, 1100));
    await sample();
    await document.fonts.ready;
    await notebookRenderer.ready;
    await document.querySelector('.neoChassis')?.decode();
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    await native.invoke('screenshot');
    return;
  }
  scheduleSamples();
  setInterval(() => {
    if (!inTray && !document.hidden && Date.now() - app.controlAt >= 5000) readControls();
  }, 1050);
  document.addEventListener('visibilitychange', () => {
    if (inTray || document.hidden) finishDisplay();
    else {
      sample();
      readControls();
    }
  });
}
boot().catch((error) => {
  console.error(error);
  byId('content').textContent = String(error);
});
