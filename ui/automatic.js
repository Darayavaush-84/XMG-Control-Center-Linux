'use strict';
function automaticState() {
  const snapshot = app.controls.automatic;
  const live = app.live?.automatic;
  // The two requests can finish out of order after a hardware profile change.
  if (live?.generation > snapshot.generation) return live;
  return live?.revision === snapshot.revision && !snapshot.saveError ? live : snapshot;
}

function reasonText(decision, detail = false) {
  const labels = {
    light: 'auto_light',
    cpu: 'auto_cpu',
    thread: 'auto_thread',
    mixed: 'auto_mixed',
    graphics: 'auto_gpu',
    missing: 'auto_missing',
    stable: 'auto_stable',
  };
  if (!decision) return t('auto_wait');
  const label = t(labels[decision.reason] || 'auto_wait');
  if (!detail || !decision.load) return label;
  const { cpu, gpu, gpu_w, thread } = decision.load;
  const data = [];
  if (Number.isFinite(cpu)) data.push('CPU ' + percent(cpu));
  if (decision.reason === 'thread' && Number.isFinite(thread))
    data.push(t('ui_busiest_thread') + ' ' + percent(thread));
  if (decision.gpuBusy && Number.isFinite(gpu) && Number.isFinite(gpu_w))
    data.push('GPU ' + percent(gpu) + ' / ' + watts(gpu_w));
  return [label, ...data].join(' · ');
}

function automaticStatus(a, detail = false) {
  if (a.persisted == null) return t('invalid_settings');
  if (a.status === 'unrestored') return t('auto_unrestored');
  if (a.restore) return t('auto_restore') + ' ' + escapeHTML(a.restore);
  if (!a.enabled && !a.persisted && a.status === 'external')
    return t('ui_off') + ' · ' + t('osd_manual_change');
  if (!a.enabled) return a.persisted ? t('auto_unsaved') : t('ui_off');
  if (app.errors.live || app.errors.controls) return t('auto_missing');
  if (app.live.ac == null) return t('auto_supply');
  if (!app.live.ac && !a.battery) return t('ui_on_battery');
  if (!app.live.ac && !app.live.controller.batteryProfiles) return t('ui_profile_needs_ac');
  if (!a.owner) return t('suspended');
  if (a.status === 'running') return reasonText(a.decision, detail);
  return t(
    {
      permission: 'ui_authorization_required',
      boot: 'ui_profile_initializing',
      battery: 'ui_on_battery',
      fans: 'ui_profile_needs_auto',
      controller: 'ui_controller_busy',
      limits: 'ui_profile_wait',
      supply: 'auto_supply',
      error: 'xmg_error',
    }[a.status] || 'auto_wait',
  );
}

function automaticSwitching() {
  const a = automaticState(),
    on = a.enabled;
  const label = t('ui_automatic_switching');
  const expanded = !!app.draft.autoDetails;
  const action = `<button type="button" class="link autoDetails" data-do="autoDetails"
    aria-expanded="${expanded}" aria-controls="autoRules">${t('ui_manage')}${icon('down', 16)}</button>`;
  const unavailable = !a.owner || a.persisted == null || app.busy || app.recovering || app.capture;
  const control = toggle(
    'autoSwitch',
    label,
    on,
    unavailable || (!on && (blocked() || !app.live.localProfiles)),
  );
  const title = row(label, automaticStatus(a, true), action + control, 'performance');
  const batteryLabel = t('ui_auto_battery');
  const supported = app.live.controller.batteryProfiles && app.live.localProfiles;
  const battery = row(
    batteryLabel,
    t(supported ? 'ui_auto_battery_hint' : 'ui_profile_needs_ac'),
    toggle('autoBattery', batteryLabel, !!a.battery, unavailable || (!a.battery && !supported)),
  );
  let issues = '';
  if (a.saveError) {
    const retry =
      !on && a.persisted ? button('retrySave', t('ui_try_again'), { small: true, off: unavailable }) : '';
    issues += row(t('save_failed'), !on && a.persisted ? t('auto_unsaved') : '', retry);
  }
  if (a.restore)
    issues += row(
      t('ui_restore'),
      escapeHTML(a.restore),
      button('retryRestore', t('ui_try_again'), { small: true, off: blocked() || !(app.live.ac || (a.battery && app.live.controller.batteryReady)) }),
    );
  return panel(
    title +
      battery +
      issues +
      `<div id="autoRules" ${expanded ? '' : 'hidden'}>${expanded ? automaticRules(a) : ''}</div>`,
  );
}

const ruleBounds = {
  medium: [15, 40],
  high: [50, 95],
  low: [5, 25],
  release: [25, 55],
  rise: [6, 30],
  boost: [8, 40],
  boostFromMiddle: [6, 40],
  fall: [20, 90],
  idle: [30, 120],
  gpu: [50, 95],
};
function validRules(r) {
  return (
    Object.entries(ruleBounds).every(
      ([key, [lo, hi]]) => Number.isInteger(r[key]) && r[key] >= lo && r[key] <= hi,
    ) &&
    r.low + 5 <= r.medium &&
    r.medium <= r.release &&
    r.release + 10 <= r.high &&
    r.rise <= r.boost &&
    r.boostFromMiddle <= r.boost &&
    r.fall <= r.idle
  );
}

function automaticRules(a) {
  const d = app.draft,
    r = d.rules ?? a.rules;
  const stale = !!d.rules && d.ruleRevision !== a.revision;
  const off = blocked() || !a.owner || a.persisted == null;
  const pick = (key, label, suffix) => {
    const [min, max] = ruleBounds[key];
    return select(
      'rules.' + key,
      label,
      r[key],
      Array.from({ length: max - min + 1 }, (_, i) => {
        const n = min + i;
        return [n, n + suffix, !validRules({ ...r, [key]: n })];
      }),
      off || stale,
    );
  };
  const entry = (mode, up, threshold, delay) => {
    const action = up && mode === 'Overboost' ? 'Balanced → Overboost'
      : (up || mode === 'Balanced' ? t('auto_enter') : t('auto_leave')) + ' ' + mode;
    return `<div class="ruleLine"><span>${action}</span>
      <span class="threshold">CPU ${up ? '≥' : '&lt;'} ${pick(threshold, action + ' · CPU', '%')}</span>
      ${pick(delay, action + ' · ' + t('auto_duration'), ' s')}</div>`;
  };
  const fast = Math.max(r.release + 5, Math.ceil(r.high * 4 / 5));
  const last = a.lastChange;
  return `<div class="policyRules">
    <p>${t('auto_detail')}</p>
    ${last ? note(t('auto_last') + ' · ' + escapeHTML(last.target) + ' · ' + reasonText(last, true)) : ''}
    <div class="ruleGrid">
      ${entry('Enthusiast', true, 'medium', 'rise')}
      ${entry('Overboost', true, 'high', 'boost')}
      <div class="ruleLine"><span>Enthusiast → Overboost</span>
        <span class="threshold">CPU ≥ ${r.high}%</span>
        ${pick('boostFromMiddle', 'Enthusiast → Overboost · ' + t('auto_duration'), ' s')}</div>
      ${entry('Overboost', false, 'release', 'fall')}
      ${entry('Balanced', false, 'low', 'idle')}
    </div>
    <div class="ruleGpu"><span>${t('auto_graphics')}</span>${pick('gpu', t('auto_graphics'), '%')}</div>
    <p>${t('auto_gpu_path').replace('{gpu}', r.gpu - 15)}</p>
    <p>${t('auto_high').replace('{cpu}', fast)}</p>
    <p>${t('auto_manual')}</p>
    ${stale ? note(t('ui_settings_changed'), 'warning') : ''}
    <div class="actions">
      ${button('resetRules', t('auto_defaults'), { off: off || same(r, a.defaults) })}
      ${d.rules ? button('reloadRules', t('ui_reset_changes'), { off: app.busy }) : ''}
      ${button('saveRules', t('ui_save'), { primary: true, off: off || stale || !validRules(r) || same(r, a.rules) })}
    </div>
  </div>`;
}
