const byte = (n) => n.toString(16).padStart(2, '0').toUpperCase();
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

function record(m, time = Date.now()) {
  const values = {
    time,
    cpu: m.cpu.temp,
    cpuAverage: m.cpu.average5s,
    gpu: m.gpu?.temp,
    gpuAverage: m.gpu?.average5s,
    load: m.cpu.util,
    download: m.network?.down,
    ram: m.memory.total ? (m.memory.used * 100) / m.memory.total : null,
    fan1: m.fans[0],
    fan2: m.fans[1],
  };
  if (app.history.length && time - app.history.at(-1).time < 500) app.history.pop();
  app.history.push(values);
  app.history = app.history.filter((v) => time - v.time <= 60000 && time >= v.time);
}
function historyLabel() {
  if (!app.history.length || app.errors.live) return '—';
  const seconds = Math.round(((app.history.at(-1)?.time ?? 0) - (app.history[0]?.time ?? 0)) / 1000);
  return seconds < 2 ? t('ui_live') : t('ui_last') + (seconds >= 58 ? 60 : seconds) + ' s';
}
function historyPlot(key, mini = false) {
  const list = app.history;
  const samples = list.map((v) => v[key]).filter(Number.isFinite);
  if (!samples.length || !Number.isFinite(list.at(-1)?.[key])) return '<span class="plot emptyPlot"></span>';
  const height = mini ? 54 : 95;
  const width = mini ? 112 : 400;
  const fan = key.startsWith('fan');
  const unit = fan
    ? ' ' + t('rpm')
    : key === 'download'
      ? ' KiB/s'
      : ['load', 'ram'].includes(key)
        ? '%'
        : ' °C';
  const low = Math.min(...samples),
    high = Math.max(...samples);
  const range = Math.max(
    high - low,
    fan ? 600 : key === 'load' ? 20 : key === 'download' ? 64 : unit === '%' ? 3 : 12,
  );
  const base = Math.max(0, (low + high - range) / 2);
  const duration = Math.max(1000, list.at(-1).time - list[0].time);
  const start = list.at(-1).time - duration;
  let previous = null;
  const parts = [];
  for (const item of list) {
    const value = item[key];
    if (!Number.isFinite(value)) {
      previous = null;
      continue;
    }
    const x = ((width - 8) * (item.time - start)) / duration + 4;
    const y = height - 6 - ((value - base) * (height - 12)) / range;
    if (previous === null || item.time - previous > 3500) parts.push([]);
    parts.at(-1).push([+x.toFixed(2), +y.toFixed(2)]);
    previous = item.time;
  }
  const last = parts.at(-1)?.at(-1);
  const id = 'fill-' + key;
  const label =
    t('ui_minimum') + ' ' + number(low, 1, unit) + ' · ' + t('ui_maximum') + ' ' + number(high, 1, unit);
  return `<svg class="plot ${key}" role="img" aria-label="${label}" viewBox="0 0 ${width} ${height}" preserveAspectRatio="none">
    <title>${label}</title>
    <defs><linearGradient id="${id}" x2="0" y2="1"><stop stop-color="currentColor" stop-opacity=".32"/>
      <stop offset="1" stop-color="currentColor" stop-opacity="0"/></linearGradient></defs>
    ${mini ? '' : [0.25, 0.5, 0.75].map((y) => `<path d="M0 ${y * height}h${width}" stroke="currentColor" stroke-opacity=".14" stroke-dasharray="3 4"/>`).join('')}
    ${parts
      .map((points) => {
        const line = 'M' + points.map((p) => p.join(' ')).join('L');
        return `<path fill="url(#${id})" d="${line}V${height}H${points[0][0]}Z"/>
        <path stroke="currentColor" stroke-width="1.8" vector-effect="non-scaling-stroke" stroke-linejoin="round" fill="none" d="${line}"/>`;
      })
      .join('')}
    <circle cx="${last[0]}" cy="${last[1]}" r="2.6" fill="currentColor"/></svg>`;
}
function fanStatus(compact = false) {
  const hw = app.live?.controller;
  const fan = hw?.curveEvent?.pending ? 'curve' : hw?.fan;
  return (
    {
      auto: compact ? t('ui_automatic') : t('ui_fans_auto'),
      boost: t('ui_boost'),
      external: t('ui_external_control'),
      curve: t('ui_temporary_curve'),
    }[fan] || '—'
  );
}
function fanSummary() {
  return panel(
    [0, 1].map((i) => row(t('ui_fan') + (i + 1), '', rpm(app.live?.fans[i]), 'fan')).join('') +
      `<div class="fanMode"><span>${t('ui_mode')}</span><strong>${fanStatus(true)}</strong></div>`,
    'fanRows',
  );
}
function trialBanner() {
  const hw = app.live?.controller;
  const trial = hw?.trial;
  const recovering = trial?.status === 'recovering' || hw?.curveEvent?.pending;
  const active = trial?.status === 'active' && !recovering;
  const uncertain = !trial && hw?.fan === 'curve';
  if (!active && !recovering && !uncertain) return '';
  const fresh = active && !app.errors.live;
  const title = fresh
    ? t('ui_temporary_curve') + ' · ' + trial.seconds + ' s'
    : recovering
      ? t('ui_cooling_recovery')
      : t('advanced_unconfirmed');
  return `<div class="trialBanner">${icon('fan')}<strong>${title}</strong>
    ${fresh ? `<span>${trial.points.join(' / ')} %</span>` : ''}
    ${button('stopTrial', active ? t('ui_fan_restore') : t('ui_request_restore'), {
      small: true,
      off: app.recovering || app.capture || !app.controls?.advanced,
      glyph: 'lock',
    })}</div>`;
}
function curveReason(reason) {
  return {
    expired: t('ui_curve_expired'),
    manual: t('ui_curve_manual'),
    suspend: t('ui_curve_suspend'),
    exit: t('ui_curve_exit'),
    guard: t('ui_curve_guard'),
    sensor: t('ui_curve_sensor'),
    table: t('ui_curve_table'),
    comm: t('ui_curve_comm'),
    start: t('ui_curve_start'),
    power: t('ui_curve_power'),
    profile: t('ui_curve_profile'),
    limits: t('ui_curve_limits'),
    timeout: t('ui_curve_timeout'),
    cpu: 'CPU · ' + t('ui_curve_threshold'),
    gpu: 'GPU · ' + t('ui_curve_threshold'),
  }[reason];
}
const curveTimes = new Map();
function curveElapsed(age) {
  if (!Number.isFinite(age) || age < 0) return '';
  if (age < 2) return t('ui_now');
  if (age < 60) return t('ui_seconds_ago').replace('{n}', number(age));
  if (!curveTimes.has(app.language)) {
    curveTimes.set(app.language, new Intl.RelativeTimeFormat(app.language, { style: 'short' }));
  }
  const format = curveTimes.get(app.language);
  return age < 3600 ? format.format(-Math.floor(age / 60), 'minute') : format.format(-Math.floor(age / 3600), 'hour');
}
function curveResult() {
  const hw = app.live.controller;
  const event = hw.curveEvent;
  if (!event || !curveReason(event.reason) || app.errors.live) return '';
  if (!event.pending && (hw.trial?.status !== 'idle' || hw.fan === 'curve')) return '';
  const age = Number.isFinite(app.live.uptime) ? curveElapsed(app.live.uptime - event.at) : '';
  const elapsed = age ? ' · ' + age : '';
  const rollback = event.pending ? t('trial_recovering') : t('ui_curve_stopped');
  return `<div class="curveResult${event.pending ? ' pending' : ''}">
    <strong>${t('ui_curve_last')}${elapsed}</strong>
    <span>${curveReason(event.reason)}</span>
    <span>${rollback} · ${t('ui_curve_attempts')} ${number(event.attempts)}</span>
  </div>`;
}
const historyMetric = (
  key,
  title,
  value,
) => `<div class="history ${key}"><div class="inline"><h3>${title}</h3>
      <strong>${value}</strong></div>${historyPlot(key)}</div>`;
function fanControl(hw) {
  if (hw.fan === 'curve' || hw.curveEvent?.pending || ['recovering', 'active'].includes(hw.trial?.status)) {
    const active = hw.trial?.status === 'active' && !hw.curveEvent?.pending;
    return row(
      t('ui_temporary_curve'),
      active ? t('ui_30_seconds_in_balanced') : t('trial_recovering'),
      link('editor', t('ui_edit_curve')),
    );
  }
  if (hw.fan === 'boost' && hw.auto) {
    return row(
      fanStatus(),
      t('ui_boost_cancel_hint'),
      button('automatic', t('ui_return_to_auto'), { glyph: 'lock', off: app.capture || app.recovering }),
    );
  }
  return row(t('ui_mode'), hw.fan === 'external' ? t('ui_fans_external') : '', fanStatus(), 'fan');
}
function coolingView() {
  const m = app.live,
    hw = m.controller;
  return (
    section(
      t('ui_fan_speeds'),
      panel(
        `<div class="split">${m.fans.map((v, i) => historyMetric('fan' + (i + 1), t('ui_fan') + (i + 1), rpm(v))).join('')}</div>` +
          fanControl(hw) + curveResult(),
      ),
      link('performance', hw.mode || t('ui_xmg_profiles')),
    ) +
    section(
      t('ui_temperatures'),
      panel(`<div class="split">
      ${historyMetric('cpu', 'CPU', degree(m.cpu.temp))}${historyMetric('gpu', 'GPU', degree(m.gpu?.temp))}</div>`),
      historyLabel(),
    ) +
    section(
      t('ui_adjustment'),
      panel(
        quickLink('editor', t('ui_temporary_adjustment'), '30 s', 'fan') +
          quickLink('curves', t('ui_compare_factory'), 'CPU / GPU', 'chart'),
      ),
    )
  );
}
function inspectButton(what) {
  const read = app.inspected[what];
  const waiting = read?.pending || Date.now() - read?.start < 3000;
  return button('inspect:' + what, what === 'check' ? t('fan_check') : t('ui_read_ec_again'), {
    small: true,
    glyph: 'refresh',
    off: waiting || app.busy || app.recovering,
  });
}
function inspectionPanel(what, content) {
  const read = app.inspected[what];
  const status = read?.pending ? t('ui_reading') : timeSince(read?.start);
  return panel(`<div class="pad"><div class="inline subtle">${icon('clock', 15)}${status}</div>
    ${read?.error ? note(escapeHTML(read.error), 'warning') : read?.value ? content(read.value) : ''}</div>`);
}
function driverStats(s) {
  if (!s) return '';
  const timing = (pair) => pair ? pair.map((v) => number(v, 3, ' ms')).join(' / ') : '—';
  return section(t('ui_wmi_title'), details([
    [t('ui_wmi_io'), number(s.reads) + ' / ' + number(s.writes)],
    [t('ui_wmi_errors'), number(s.errors)],
    [t('ui_wmi_time'), timing(s.wire_ms)],
    [t('ui_wmi_wait'), timing(s.wait_ms)],
    [t('ui_wmi_retry'), number(s.retries) + ' / ' + number(s.recoveries)],
  ]));
}

function rejectedLighting(report) {
  if (!report) return '';
  const label = t(report.after_write ? 'ui_ite_rejected_ack' : 'ui_ite_rejected_read');
  return section(t('ui_rgb_keyboard'), details([[label, report.bytes.map(byte).join(' ')]]));
}

function diagnostic() {
  const body = inspectionPanel('ec', (s) => {
    const d = s.data;
    const pair = (v) => v.join(' / ');
    return (
      note(escapeHTML(s.reason)) +
      note(escapeHTML(s.note || ''), 'warning') +
      details([
        [t('ui_profile_and_code'), (s.selection?.[1] || '—') + ' · 0x' + byte(d.raw)],
        [t('ui_family_and_variant'), d.family.toString(16).toUpperCase() + ' · ' + d.variant],
        ['CPU / GPU', s.degrees.map(degree).join(' / ')],
        [t('ui_fans_1_2'), d.rpm.map(rpm).join(' / ')],
        ['PL1 / PL2', pair(d.pl) + ' W'],
        [t('ui_ac_power'), enabledText(d.ac)],
        [t('ui_cpu_gpu_steps'), pair(d.steps)],
        [t('ui_cpu_gpu_demand'), pair(d.request)],
        [t('ec_target'), d.target],
        [t('ui_flags'), '0x' + byte(d.flags)],
        [t('ui_spin_up_hold'), d.spinup + ' / ' + d.cooldown],
        [t('ui_startup_wait'), d.startup + ' / ' + d.power_wait],
        [t('ui_raw_gpu_reading'), d.temp?.[1]],
        [t('ui_uptime'), number(app.live.uptime, 0, ' s')],
        [t('ui_failed_gpu_reads'), d.gpu_misses],
        ['GC6I', Number(d.gpu_skip)],
      ]) +
      note(escapeHTML(s.limit))
    );
  });
  return (
    section(t('ui_embedded_controller'), body, inspectButton('ec')) +
    note(t('ui_sample_hint')) +
    driverStats(app.live.controller?.stats) +
    rejectedLighting(app.controls?.keyboard?.rejected) +
    `<div class="actions">${link('curves', t('ui_view_factory_curves'))}</div>`
  );
}
