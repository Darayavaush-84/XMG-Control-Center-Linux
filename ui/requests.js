'use strict';
// A new user action or tray event invalidates only earlier replies. A slow
// reply must never cancel the next read, even if it is still pending.
let generation = 0;
let readingId = 0;
let controlsId = 0;
let refreshAgain = false;

function invalidate() {
  generation++;
  app.controlsPending = app.samplePending = false;
}

function externalUpdate() {
  invalidate();
  if (inTray || !app.config) return;
  if (app.busy || app.recovering || app.refreshing || screenWrites.job) {
    refreshAgain = true;
    return;
  }
  refresh();
}
function flushUpdates() {
  if (refreshAgain && !inTray && !app.busy && !app.recovering && !app.refreshing && !screenWrites.job) {
    refreshAgain = false;
    refresh();
  }
}

async function sample(force = false) {
  if (!force && (app.samplePending || app.busy || app.recovering)) return;
  app.samplePending = true;
  const start = generation;
  const id = ++readingId;
  const current = () => generation === start && id === readingId;
  try {
    const startUpdate = app.updateRevision;
    const m = await native.invoke('sample');
    if (!current()) return;
    if (m.updates && !app.updatePending && startUpdate === app.updateRevision)
      app.updates = m.updates;
    app.live = m;
    record(m);
    delete app.errors.live;
  } catch (e) {
    if (current()) {
      app.errors.live = t('ui_readings_stale') + String(e);
      app.history = [];
    }
  } finally {
    if (current()) {
      app.samplePending = false;
      render();
    }
  }
}

async function readControls(force = false) {
  if (!force && (app.controlsPending || app.busy || app.recovering || app.draft.display != null)) return;
  const start = generation;
  const screenStart = screenWrites.revision;
  const id = ++controlsId;
  const current = () => generation === start && id === controlsId;
  app.controlsPending = true;
  try {
    const c = await native.invoke('controls');
    if (!current()) return;
    if (screenStart !== screenWrites.revision) {
      refreshAgain = true;
      return;
    }
    if (c.keyboard.mode != null && c.keyboard.mode !== 51) app.lastRgb = null;
    if (c.keyboard.on && c.keyboard.level > 0) app.lastKeyLevel = c.keyboard.level;
    app.controls = c;
    app.controlAt = Date.now();
    delete app.errors.controls;
    return true;
  } catch (e) {
    if (current() && screenStart === screenWrites.revision)
      app.errors.controls = t('ui_could_not_refresh_controls') + String(e);
  } finally {
    if (current()) {
      app.controlsPending = false;
      render();
      flushUpdates();
    }
  }
}

async function refresh() {
  if (app.refreshing || app.busy || app.recovering) {
    refreshAgain = true;
    return;
  }
  app.refreshing = true;
  refreshAgain = false;
  try {
    const what = readingFor[app.page];
    await Promise.all([sample(), readControls(), what ? inspect(what) : null]);
  } finally {
    app.refreshing = false;
    render();
    flushUpdates();
  }
}

// Only the final level can update the login preference. An intermediate
// rejection may race the release, which still belongs to this interaction.
const screenWrites = { pending: null, job: null, revision: 0, last: -Infinity, adjusting: false };
async function drainDisplay() {
  try {
    while (screenWrites.pending) {
      if (screenWrites.pending.adjusting) {
        const delay = Math.max(0, screenWrites.last + 40 - performance.now());
        if (delay) await new Promise((resolve) => setTimeout(resolve, delay));
      }
      const { id, change } = screenWrites.pending;
      screenWrites.pending = null;
      screenWrites.last = performance.now();
      try {
        await native.invoke('apply', { change });
        if (id !== screenWrites.revision) continue;
        const c = app.controls;
        c.panel = change.percent;
        if (!change.adjusting && c.login.options.enabled && c.login.options.screen) {
          c.login.screen = change.percent;
        }
      } catch (e) {
        if (change.adjusting || id !== screenWrites.revision) continue;
        show(e?.message || String(e), true);
        await readControls(true);
      }
    }
  } finally {
    screenWrites.job = null;
    if (!screenWrites.adjusting) delete app.draft.display;
    render();
    flushUpdates();
  }
}
function queueDisplay(percent, adjusting) {
  const id = ++screenWrites.revision;
  screenWrites.adjusting = adjusting;
  screenWrites.pending = { id, change: { kind: 'display', percent, adjusting } };
  screenWrites.job ??= Promise.resolve().then(drainDisplay);
}
function finishDisplay() {
  if (screenWrites.adjusting) queueDisplay(app.draft.display, false);
  return screenWrites.job;
}

async function send(change, clear = []) {
  const urgent = ['stopCurve', 'automatic'].includes(change.kind);
  const switchingOff = change.kind === 'toggleAutomatic' && !change.enabled;
  if (
    app.capture ||
    app.recovering ||
    (!urgent && (app.busy || (blocked() && !switchingOff && change.kind !== 'appearance')))
  )
    return;
  const flag = urgent ? 'recovering' : 'busy';
  const screenJob = urgent ? null : finishDisplay();
  invalidate();
  app[flag] = true;
  render();
  const priorIds = change.kind === 'editPreset' ? new Set(app.controls.custom.map((item) => item.id)) : null;
  let edited = false;
  let storedFanPreset = false;
  try {
    if (screenJob) await screenJob;
    const notice = await native.invoke('apply', { change });
    if (['automatic', 'profile', 'testCurve', 'stopCurve', 'preset'].includes(change.kind)) {
      delete app.inspected.check;
      delete app.inspected.ec;
    }
    if (change.kind === 'appearance') {
      app.config.appearance = change.value;
      appearance();
      app.inspected = {};
    }
    if (change.kind === 'color') {
      app.lastRgb = copy(change.rgb);
      app.rgbUnknown = false;
    }
    if (change.kind === 'editPreset') edited = true;
    if (change.kind === 'storeFanPreset') storedFanPreset = true;
    for (const key of clear) delete app.draft[key];
    show(notice);
  } catch (e) {
    if (change.kind === 'color') {
      // A short transfer may have reached only some ITE rows.
      app.lastRgb = null;
      app.rgbUnknown = true;
    }
    show(e?.message || String(e), true);
  } finally {
    invalidate();
    const end = generation;
    const [fresh] = await Promise.all([readControls(true), sample(true)]);
    if (edited) reconcilePreset(change, priorIds, fresh && end === generation);
    if (storedFanPreset && fresh && end === generation &&
        sameFanPoints(curvePoints(change.curve), app.controls.fanPreset?.points)) reloadFanPreset();
    app[flag] = false;
    render();
    flushUpdates();
  }
}

async function inspect(what, follow = false) {
  const current = app.inspected[what];
  if (current?.pending || Date.now() - current?.start < 3000 || app.busy) return;
  const item = { start: Date.now(), pending: true };
  app.inspected[what] = item;
  render();
  try {
    item.value = await native.invoke('inspect', { what });
    if (follow && what === 'ec') {
      delete app.draft.family;
      delete app.draft.chartMode;
    }
  } catch (e) {
    item.error = String(e);
  } finally {
    item.time = Date.now();
    item.pending = false;
    render();
  }
}

// Updates have their own worker. Network delays never block hardware actions.
async function manageUpdate(action) {
  if (app.capture || app.updatePending || app.updates?.busy) return;
  app.updatePending = action;
  const dialog = action === 'install' ? byId('updateProgress') : null;
  render();
  try {
    const progress = new native.Channel();
    if (dialog) {
      const revision = app.updateRevision;
      const stage = byId('updateStage');
      byId('updateTitle').textContent = 'XMG Control Center ' + app.updates.version;
      stage.textContent = t('ui_update_stage_prepare');
      dialog.oncancel = (event) => event.preventDefault();
      dialog.showModal();
      progress.onmessage = (step) => {
        if (dialog.open && revision === app.updateRevision)
          stage.textContent = t('ui_update_stage_' + step);
      };
    }
    const result = await native.invoke('update', { action, progress });
    if (typeof result.enabled === 'boolean') app.config.updateAuto = result.enabled;
    else {
      app.updates = result;
      if (result.error) show(t(result.error === 'cancelled' ? 'auth_cancelled' : 'ui_update_' + result.error), true);
      else if (action === 'install') show(t('ui_update_' + result.status), result.status === 'dkms');
      else if (result.saved) show(t('ui_update_saved') + ' · ~/Downloads');
    }
  } catch (error) {
    show(error, true);
  } finally {
    app.updateRevision++;
    app.updatePending = false;
    if (dialog?.open) dialog.close();
    render();
  }
}
