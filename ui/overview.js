'use strict';
function profileSummary() {
  const { mode, status } = app.live.controller;
  const a = automaticState();
  const cause =
    a.lastChange?.target === mode && a.status === 'running' ? reasonText(a.lastChange) : automaticStatus(a);
  const caption =
    a.enabled || a.saveError || a.restore || a.status === 'unrestored' || a.persisted == null
      ? cause
      : t('ui_manual');
  const glyph = modeIcons[modes.indexOf(mode)];
  return `<div class="profileControl">
    <h3>${t('ui_xmg_profile')}</h3>
    <div class="currentProfile">${glyph ? icon(glyph, 21) : ''}<strong>${escapeHTML(mode)}</strong>
    ${status === 'absent' && mode ? badge(t('ui_estimated'), 'warn') : ''}</div>
    <div class="profileReason">${status === 'ready' ? caption : escapeHTML(profileWarning())}</div>
  </div>`;
}
function quickScreen() {
  const c = app.controls,
    current = c?.panel;
  if (current == null) return row(t('ui_screen_brightness'), t('ui_panel_unavailable'), '—', 'sun');
  const percent = app.draft.display ?? clamp(current, 5, 100);
  return row(
    t('ui_screen_brightness'),
    '',
    slider('display', t('ui_screen_brightness'), percent, 5, 100, blocked(), '%'),
    'sun',
  );
}
function quickLink(page, title, value, glyph) {
  return `<button class="row fullLink" data-page="${page}">${icon(glyph, 21)}<span class="rowText">${title}</span>
    <span class="value">${escapeHTML(value)}</span>${icon('next', 16)}</button>`;
}

function hero() {
  const m = app.live;
  const name = m?.model === 'XMG NEO (CML/E20)' ? 'XMG NEO 15' : m?.model || 'XMG';
  const cpu = m?.cpu.name.replaceAll('(R)', '').replaceAll('(TM)', '').split(' CPU @')[0];
  const gpu = m?.gpu?.name;
  return `<div class="hero">
      <div class="heroCopy"><h2>${escapeHTML(name)}</h2>
      <p>${[cpu, gpu].filter(Boolean).map(escapeHTML).join(' <span>·</span> ') || t('ui_reading_hardware')}</p>
      ${profileSummary()}</div>
      ${deviceArt(false)}
    </div>`;
}

const watts = (n) => number(n, 1, ' W');
const throttleTime = (cpu) => {
  if (!Number.isFinite(cpu.throttleMs) || !cpu.windowMs) return t('ui_unavailable');
  const duration =
    cpu.throttleMs < 1000 ? number(cpu.throttleMs, 0, ' ms') : number(cpu.throttleMs / 1000, 1, ' s');
  return duration + ' / ' + number(cpu.windowMs / 1000, 0, ' s');
};
function monitorTiles() {
  const { cpu, gpu, memory } = app.live;
  const overview = app.page === 'overview';
  const ram = memory?.total ? (100 * memory.used) / memory.total : null;
  const tile = (key, title, value, unit, plot, info, foot, alt) => {
    const aria = [
      title,
      alt || (Number.isFinite(value) ? number(value) + unit : t('ui_unavailable')),
      info,
      foot,
    ]
      .filter(Boolean)
      .join(', ');
    return `<button class="metric ${key}" data-page="system" aria-label="${escapeHTML(aria)}">
      <span class="inline metricName">${icon(key, 19)}${title}</span>
      <span class="metricValue${alt ? ' asleep' : ''}">${alt || number(value)}<small>${value == null ? '' : unit}</small></span>
      ${alt ? '' : historyPlot(plot, true)}
      <span class="metricInfo">${info || ''}</span>
      <span class="metricFoot">${foot || ''}</span>
    </button>`;
  };
  const thermal = (key, sensor) => {
    const avg = overview && Number.isFinite(sensor?.average5s);
    const label = key.toUpperCase() + (avg ? ' · ' + t('ui_average_5s') : '');
    if (sensor?.asleep) return tile(key, label, null, '', null, '', '', t('ui_asleep'));
    const info = [
      percent(sensor?.util),
      watts(overview ? (sensor?.powerAverage5s ?? sensor?.power) : sensor?.power),
    ].join(' · ');
    const peak = Number.isFinite(sensor?.peak) ? t('ui_peak') + ' ' + degree(sensor.peak) : '';
    const clock = key === 'cpu' ? cpu.clock : gpu?.clock_core;
    const foot = [Number.isFinite(clock) ? ghz(clock) : '', peak].filter(Boolean).join(' · ');
    return tile(
      key,
      label,
      avg ? sensor.average5s : sensor?.temp,
      '°C',
      avg ? key + 'Average' : key,
      info,
      foot,
    );
  };
  return `<div class="metrics">${thermal('cpu', cpu)}${thermal('gpu', gpu)}
    ${tile('ram', t('ui_memory'), ram, '%', 'ram', number(memory?.used, 1, ' GiB') + ' / ' + number(memory?.total, 1, ' GiB'), '')}
  </div>`;
}

function readingLabel() {
  if (app.errors.live) return badge(t('ui_stale'), 'warn');
  return `<span class="liveLabel"><i></i>${historyLabel()}</span>`;
}

function overview() {
  const c = app.controls,
    { battery, cpu } = app.live;
  const power = Number.isFinite(battery.power)
    ? (battery.powerDerived ? '≈ ' : '') + watts(battery.power)
    : '';
  const batteryLabel = [Number.isFinite(battery.health) ? number(battery.health, 1, '%') : '', power]
    .filter(Boolean)
    .join(' · ');
  const quick = panel(
    quickScreen() +
      quickLink('turbo', t('ui_turbo_boost_limit'), ghz(c?.turbo), 'power') +
      quickLink('lighting', t('ui_rgb_keyboard'), keyboardState(c?.keyboard), 'keyboard'),
    'quickRows',
  );
  return (
    hero() +
    section(t('ui_monitoring'), monitorTiles(), readingLabel()) +
    `<div class="quickGrid">
      ${section(t('ui_quick_controls'), quick)}
      ${section(t('fans'), fanSummary(), link('cooling', t('ui_manage')))}
    </div>` +
    `<div class="readingLinks">
      ${quickLink('performance', t('ui_throttle_time'), throttleTime(cpu), 'waveform')}
      ${quickLink('battery', t('battery_health'), batteryLabel || t('ui_unavailable'), 'battery')}
    </div>`
  );
}
