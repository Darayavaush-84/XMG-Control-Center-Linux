'use strict';
// Local Balanced preview and firmware charts. Only the explicit confirmation applies a curve.
function presetLabel(preset) {
  return {
    Silent: t('ui_silent'),
    Balanced: t('ui_curve_base'),
    Fast: t('ui_fast'),
    Enhanced: t('ui_curve_enhanced'),
    Custom: t('ui_custom'),
  }[preset];
}
const curvePoints = (curve) => (curve.preset === 'Custom' ? curve.custom : app.tables.presets[curve.preset]);
function editBounds(curve, i) {
  const values = curvePoints(curve);
  return [Math.max(app.tables.presets.Silent[i], values[i - 1] ?? 0), values[i + 1] ?? app.tables.top];
}
function editCurve(curve, i, value) {
  if (!Number.isInteger(i) || i < 0 || i >= 5 || !Number.isFinite(value)) return;
  const points = [...curvePoints(curve)];
  const next = clamp(Math.round(value), ...editBounds(curve, i));
  if (points[i] !== next) {
    points[i] = next;
    curve.preset = 'Custom';
    curve.custom = points;
  }
}
function initialCurve() {
  const saved = app.controls?.fanPreset?.points;
  return saved
    ? { preset: 'Custom', custom: [...saved] }
    : { preset: 'Enhanced', custom: [...app.tables.presets.Enhanced] };
}
function reloadFanPreset() {
  app.draft.curve = initialCurve();
  app.draft.curveRevision = app.controls?.fanPreset?.revision ?? null;
}
function sameFanPoints(points, other) {
  return !!other && points.every((point, index) => point === other[index]);
}
function factoryComparison(points) {
  // All supported Balanced families share these five CPU and GPU levels.
  // Show each request in the same units as the editor, independently of RPM.
  return app.tables.families['5B9F'].Balanced.map((table, i) => {
    const values = table.levels.slice(1, 6).map((level) => level / 2);
    return {
      sensor: i === 0 ? 'CPU' : 'GPU',
      values,
      lower: values.map((value, j) => points[j] < value),
    };
  });
}
function curveWarning(points) {
  const reduced = factoryComparison(points)
    .filter((entry) => entry.lower.includes(true))
    .map((entry) => entry.sensor + ' ' + entry.lower.flatMap((below, i) => below ? ['T' + (i + 1)] : []).join(', '));
  return reduced.length ? t('ui_curve_lower') + ' ' + reduced.join(' · ') + '.' : '';
}
function curveConfirmation(curve) {
  const points = curvePoints(curve);
  return [`${points.join(' / ')} %.`, curveWarning(points), t('ui_trial_warning')].filter(Boolean).join(' ');
}
function curveInputs(curve) {
  const points = curvePoints(curve);
  const controls = points.map((value, i) => {
    const [min, max] = editBounds(curve, i);
    const step = t('ui_curve_point') + ' ' + (i + 1);
    const range = t('ui_minimum') + ' ' + percent(min) + ', ' + t('ui_maximum') + ' ' + percent(max);
    return `<td><div class="stepper" role="group" aria-label="${escapeHTML(step)}" aria-describedby="range${i}">
      ${iconButton('step:' + i + ':-1', 'minus', t('ui_decrease') + ' · ' + step, value <= min)}
      <output aria-label="${escapeHTML(step)}">${percent(value)}</output>
      ${iconButton('step:' + i + ':1', 'add', t('ui_increase') + ' · ' + step, value >= max)}
    </div>
      <small id="range${i}" aria-label="${escapeHTML(range)}" title="${escapeHTML(range)}">${percent(min)} … ${percent(max)}</small>
    </td>`;
  }).join('');
  const rows = factoryComparison(points).map(({ sensor, values, lower }) => {
    const label = `${t('ui_curve_firmware')} ${sensor}`;
    return `<tr><th scope="row" aria-label="${escapeHTML(label)}">${sensor}</th>` +
      values.map((v, i) => `<td${lower[i] ? ' class="warn"' : ''}>${lower[i] ? '↓ ' : ''}${percent(v)}</td>`).join('') +
      '</tr>';
  }).join('');
  return `<table class="curveTable" aria-label="${escapeHTML(t('ui_compare_factory'))}">
    <thead><tr><th scope="col">${t('ui_curve_point')}</th>${points.map((_, i) => `<th scope="col">T${i+1}</th>`).join('')}</tr></thead>
    <tbody><tr><th scope="row">${t('ui_preview')}</th>${controls}</tr></tbody>
    <tbody class="factoryReadings" aria-label="${escapeHTML(t('ui_curve_original'))}">${rows}</tbody>
  </table>`;
}
function curveAvailability(hw, check) {
  const valid = hw.canTest && hw.trial?.status === 'idle' && hw.fan === 'auto' &&
    hw.mode === 'Balanced' && app.live.ac === true && !hw.curveEvent?.pending && app.controls.advanced;
  if (check?.pending) return { ready: false, message: t('ui_checking') };
  if (!valid || app.errors.live || app.errors.controls) {
    let message = t('ui_trial_check');
    if (hw.trial?.status === 'active' || hw.trial?.status === 'recovering' || hw.curveEvent?.pending) {
      message = '';
    } else if (!app.controls.advanced) message = t('ui_advanced_required');
    else if (app.live.ac === false) message = t('ac_only');
    else if (hw.fan && hw.fan !== 'auto') message = t('ui_profile_needs_auto');
    else if (hw.mode && hw.mode !== 'Balanced') message = t('fan_needs_balanced');
    return { ready: false, message };
  }
  // Manual checks are short-lived advice. Every command still checks all
  // conditions again in the helper and driver, independent of this preview.
  if (check && Date.now() - check.time < 15000) {
    return {
      ready: !check.error && check.value?.ready === true,
      message: check.error || check.value?.label || t('ui_trial_check'),
    };
  }
  return { ready: true, message: '' };
}
function curveGraph(points) {
  const height = (value) => 190 - (value - 30) * 4;
  const dots = points.map((value, i) => [152 + i * 144, height(value)]);
  const path = 'M' + dots.map((p) => p.join(' ')).join('L');
  // Scale only lines. Text and pointer targets retain their native dimensions.
  const ticks = [30, 40, 50, 60, 65];
  return `<div id="editorChart" aria-hidden="true">
    <svg viewBox="0 0 800 238" preserveAspectRatio="none">
      <defs><linearGradient id="demand" x2="0" y2="1"><stop stop-color="currentColor" stop-opacity=".23"/>
        <stop offset="1" stop-color="currentColor" stop-opacity=".01"/></linearGradient></defs>
      ${ticks.map((v) => `<path d="M66 ${height(v)}H782" stroke="var(--line)" stroke-dasharray="3 4"/>`).join('')}
      <path d="${path}V208H152Z" fill="url(#demand)"/>
      <path d="${path}" fill="none" stroke="currentColor" stroke-width="2.5" vector-effect="non-scaling-stroke"/>
    </svg>
    ${ticks.filter((v) => v !== 60).map((v) => `<span style="top:${height(v) / 2.38}%">${percent(v)}</span>`).join('')}
    ${dots.map(([x, y], i) => `<span class="curveHandle" style="left:${x / 8}%;top:${y / 2.38}%"
      data-point="${i}" data-value="${percent(points[i])}"></span>`).join('')}
  </div>`;
}
function curveEditor() {
  if (!app.draft.curve) reloadFanPreset();
  const curve = app.draft.curve;
  const points = curvePoints(curve);
  const saved = app.controls.fanPreset;
  const stale = !!saved && saved.revision !== app.draft.curveRevision;
  const unchanged = sameFanPoints(points, saved?.points);
  const issue = !saved ? t('ui_fan_profile_invalid') : stale ? t('ui_settings_changed') : '';
  const title = t('ui_balanced_curve');
  const presets = segments(
    title,
    ['Silent', 'Balanced', 'Fast', 'Enhanced', 'Custom']
      .map((p) => segment('preset:' + p, presetLabel(p), p === curve.preset))
      .join(''),
    'fill',
  );
  const graph = curveGraph(points);
  const warning = curveWarning(points);
  const hw = app.live.controller;
  const status = curveAvailability(hw, app.inspected.check);
  return (
    section(
      title,
      panel(`<div class="pad">${presets}${note(t('ui_editor_hint'))}${graph}${curveInputs(curve)}</div>
    <div class="pad actions">
      ${note(escapeHTML(warning), 'warning')}
      ${link('compare', t('ui_compare'))}
      ${button('reloadCurve', t(saved?.points ? 'ui_reset_changes' : 'ui_reset_to_balanced'), { off: blocked() })}
      ${button('storeFanPreset', t('ui_store_curve'), { primary: true, off: blocked() || !!issue || unchanged })}
    </div>
    <div class="fanPresetNote">${note(issue || t('ui_fan_profile_hint'), issue ? 'warning' : '')}</div>`),
      `<div class="inline"><span>${fanStatus()}</span>${badge(t('ui_preview'), 'blue')}</div>`,
    ) +
    section(
      t('ui_temporary_control'),
      panel(
        row(
          t('ui_30_seconds_in_balanced'),
          t('ui_trial_requirements'),
          inspectButton('check') +
            button('testCurve', t('ui_apply_for_30_s'), {
              glyph: 'lock',
              off: blocked() || !status.ready,
            }),
        ) + curveResult(),
      ),
      badge(t('ui_experimental'), 'warn'),
    ) +
    note(escapeHTML(status.message), status.ready ? '' : 'warning')
  );
}
function stepIndex(table, temp, rising) {
  const values = rising ? table.up : table.down;
  return values.filter((value) => (rising ? temp > value : temp >= value)).length;
}
function demand(table, temp, rising, overlay = null) {
  const index = stepIndex(table, temp, rising);
  return overlay && index > 0 && index <= 5 ? overlay[index - 1] * 2 : table.levels[index];
}

function curveChart(table, sensor, overlay, reading) {
  // Plot integer thresholds, with separate upward and downward sweeps.
  const x = (t) => 46 + (t - 35) * 5.5;
  const y = (level) => 207 - level * 0.9;
  const lines = (rising, changed) => {
    let path = '',
      last = null;
    for (let temp = 35; temp <= 105; temp++) {
      const base = demand(table, temp, rising);
      const level = changed ? demand(table, temp, rising, overlay) : base;
      if (changed && (temp >= table.stop || level === base)) {
        last = null;
        continue;
      }
      const height = y(level);
      if (last === null) path += `M${x(temp)} ${height}`;
      else if (last !== height) path += `V${height}`;
      if (temp < 105) path += 'H' + x(temp + 1);
      last = height;
    }
    return `<path d="${path}" stroke="var(--${changed ? 'ok' : rising ? 'accent' : 'warn'})" fill="none"
      stroke-width="${changed ? 2.8 : 1.9}" ${rising ? '' : changed ? 'stroke-dasharray="3 3"' : 'stroke-dasharray="7 4"'}/>`;
  };
  const marker =
    reading && reading.temp >= 35 && reading.temp <= 105 && reading.request <= 200
      ? `<circle cx="${x(reading.temp)}" cy="${y(reading.request)}" r="5" stroke="var(--card)" stroke-width="2" fill="var(--ink)"><title>EC · ${reading.temp} °C · ${reading.request}</title></circle>`
      : '';
  return `<div class="curvePlot"><h3>${sensor}<small>${t('ui_chart_hover')}</small></h3>
    <svg viewBox="0 0 450 250" data-sensor="${sensor}" aria-label="${sensor} · ${escapeHTML(t('ui_factory_curves'))}" aria-describedby="readout${sensor}" role="img">
    ${[0, 50, 100, 150, 200].map((level) => `<text x="5" y="${y(level) + 4}">${level}</text><path d="M46 ${y(level)}H431" stroke="var(--line)"/>`).join('')}
    ${[35, 45, 55, 65, 75, 85, 95, 105].map((temp) => `<text x="${x(temp)}" y="232" text-anchor="middle">${temp}°</text>`).join('')}
    ${table.second ? `<rect fill="var(--accent)" opacity=".09" x="${x(table.second[1] + 1)}" width="${x(table.second[0]) - x(table.second[1] + 1)}" y="27" height="180"/>` : ''}
    ${
      overlay
        ? `<rect fill="var(--warn)" opacity=".07" x="${x(table.stop)}" width="${431 - x(table.stop)}" y="27" height="180"/>
    <text x="${x(table.stop) + 4}" y="16">${t('ui_stop')} ${table.stop}°</text>`
        : ''
    }
    ${lines(false, false)}${lines(true, false)}
    ${overlay ? lines(false, true) + lines(true, true) : ''}
    ${marker}<path class="cursor" transform="translate(183.5)" d="M0 27V207" stroke="var(--muted)" stroke-dasharray="3 4"/>
    </svg>
    <input type="range" min="35" max="105" step="1" value="60" data-readout="${sensor}" id="explore${sensor}"
      aria-label="${sensor} · ${escapeHTML(t('ui_temperatures'))}" aria-valuetext="${degree(60)}"
      title="${escapeHTML(t('ui_chart_hover'))}">
    <output id="readout${sensor}" for="explore${sensor}">${curveValues(table, 60, overlay)}</output></div>`;
}
function chartOptions() {
  const s = app.inspected.ec?.value?.selection;
  const family = app.draft.family || s?.[0] || '5B9F';
  const profile = app.draft.compare ? 'Balanced' : app.draft.chartMode || s?.[1] || 'Balanced';
  const overlay = app.draft.compare ? curvePoints(app.draft.curve || initialCurve()) : null;
  return { family, profile, tables: app.tables.families[family][profile], overlay };
}
function curveValues(table, temp, overlay) {
  const levels = (points) =>
    `↑ T${stepIndex(table, temp, true)} · ${demand(table, temp, true, points)}   ↓ T${stepIndex(table, temp, false)} · ${demand(table, temp, false, points)}`;
  const base = `${degree(temp)} · ${t('ui_curve_firmware')}   ${levels(null)}`;
  if (!overlay) return base;
  const preview = temp < table.stop ? levels(overlay) : t('ui_stop') + ' ' + degree(table.stop);
  return base + '\n' + t('ui_edited_curve') + '   ' + preview;
}
function curveReadout(event) {
  const input = event.target.closest('input[data-readout]');
  const plot = event.target.closest('.curvePlot');
  const svg = input ? plot?.querySelector('svg[data-sensor]') : event.target.closest('svg[data-sensor]');
  if (!svg || (input && event.type !== 'input')) return;
  const { tables, overlay } = chartOptions();
  const table = tables[svg.dataset.sensor === 'CPU' ? 0 : 1];
  const rect = svg.getBoundingClientRect();
  const degrees = input ? Number(input.value) : (((event.clientX - rect.left) * 450) / rect.width - 46) / 5.5 + 35;
  if (!Number.isFinite(degrees)) return;
  const temp = clamp(Math.round(degrees), 35, 105);
  const slider = plot.querySelector('input[data-readout]');
  slider.value = temp;
  slider.setAttribute('aria-valuetext', degree(temp));
  svg.querySelector('.cursor').setAttribute('transform', `translate(${46 + (temp - 35) * 5.5})`);
  plot.querySelector('output').textContent = curveValues(table, temp, overlay);
}
function curvesView() {
  const { family, profile, tables, overlay } = chartOptions();
  const sample = app.inspected.ec;
  const selection = sample?.value?.selection;
  const status = sample?.pending
    ? t('ui_reading')
    : selection
      ? t('ui_detected') + ' · ' + selection.join(' / ') + ' · ' + timeSince(sample.start)
      : escapeHTML(sample?.error || t('ui_family_unconfirmed'));
  const readings =
    selection && selection[0] === family && selection[1] === profile
      ? sample.value.degrees.map((temp, i) =>
          temp == null ? null : { temp, request: sample.value.data.request[i] },
        )
      : [];
  const [rise, fall] = tables[0].second || [];
  const pickFamily = select(
    'family',
    t('ui_ec_family'),
    family,
    Object.keys(app.tables.families).map((v) => [v, v]),
  );
  const pickMode = select(
    'chartMode',
    t('ui_xmg_profile'),
    profile,
    modes.map((v) => [v, v]),
    !!overlay,
  );
  return (
    section(
      t('ui_firmware_tables'),
      panel(
        row(t('ui_ec_family_and_profile'), status, pickFamily + pickMode) +
          row(
            t('ui_compare_with_balanced'),
            t('ui_chart_green'),
            toggle('compare', t('ui_compare_curve'), !!overlay),
          ) +
          `<div class="split charts" data-static data-key="${[app.language, family, profile, overlay, sample?.time].join('/')}">
        ${tables.map((table, i) => curveChart(table, i ? 'GPU' : 'CPU', overlay, readings[i])).join('')}</div>
      <div class="legend"><span>${t('ui_rising')}</span><span>${t('ui_falling')}</span>${overlay ? `<span>${t('ui_edited_curve')}</span>` : ''}</div>`,
      ),
      inspectButton('ec'),
    ) +
    (overlay ? note(curveWarning(overlay), 'warning') : '') +
    note(t('ui_chart_scale')) +
    (rise ? note(t('ui_step_info').replace('{rise}', rise).replace('{fall}', fall)) : '') +
    `<div class="actions">${link('editor', t('ui_edit_curve'))}</div>`
  );
}
