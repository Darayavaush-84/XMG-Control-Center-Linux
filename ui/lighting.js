const effects = [
  [51, 'ui_solid_colour'],
  [2, 'breathing'],
  [3, 'wave'],
  [5, 'rainbow'],
  [6, 'ripple'],
  [9, 'marquee'],
  [10, 'ui_raindrops'],
  [4, 'random'],
  [14, 'ui_aurora'],
  [17, 'ui_fireworks'],
];
const swatches = [
  ['#ff343c', 'red'],
  ['#ff962c', 'ui_orange'],
  ['#ffe232', 'yellow'],
  ['#34e884', 'green'],
  ['#3c75ff', 'blue'],
  ['#33ddff', 'cyan'],
  ['#ad68ff', 'purple'],
  ['#ffffff', 'ui_white'],
];
const colourValues = ['#ff0000', '#ffa500', '#ffff00', '#00ff00', '#0000ff', '#00ffff', '#8800ff', '#ffffff'];
const effectName = (id) => {
  const match = effects.find(([v]) => v === id);
  return match ? t(match[1]) : t('unknown');
};
const hex = (rgb) => '#' + rgb.map((v) => v.toString(16).padStart(2, '0')).join('');
const fromHex = (value) => [1, 3, 5].map((i) => parseInt(value.slice(i, i + 2), 16));
function keyboardState(k) {
  if (!k || k.level == null) return k?.backend === 'offline' ? '—' : k?.backend;
  return !k.on ? t('ui_keyboard_off') : `${effectName(k.mode)} · ${k.level}/50`;
}
// Off and the last confirmed color are independent. Legacy level zero is still off.
function savedKeyboard(login) {
  if (!login?.options.enabled || !login.options.keyboard) return null;
  if (login.keyboard_off) return { level: 0, name: '' };
  const k = login.keyboard;
  if (k?.Uniform) return { level: k.Uniform[1], name: hex(k.Uniform[0]).toUpperCase() };
  if (k?.Effect) return { level: k.Effect.level, name: effectName(k.Effect.mode) };
  if (k?.Level != null) return { level: k.Level, name: '' };
  return null;
}
function keyboardDraft(k) {
  const [speed, colour, direction] = k.effect || [];
  return {
    mode: effects.some((e) => e[0] === k.mode) ? k.mode : 51,
    level: clamp(
      k.level || app.lastKeyLevel || k.lastLevel || savedKeyboard(app.controls?.login)?.level || 25,
      1,
      k.max || 50,
    ),
    speed: speed <= 10 ? speed : 5,
    color: colour >= 1 && colour <= 8 ? colour : 8,
    direction: direction >= 1 && direction <= 4 ? direction : 1,
    rgb: app.lastRgb || k.savedRgb || [0, 182, 255],
  };
}
function keyboardChange(draft) {
  const { mode, level, speed, color, direction, rgb } = draft;
  if (mode === 51) return { kind: 'color', level, rgb };
  return {
    kind: 'effect',
    mode,
    level,
    speed: mode === 5 ? 0 : speed,
    color: [3, 5, 9].includes(mode) ? 0 : color,
    direction: mode === 3 ? direction : 0,
  };
}

function deviceArt(previewing) {
  const c = app.controls;
  const k = c?.keyboard;
  const isKeys = previewing && app.page === 'lighting';
  const isBar = previewing && app.page === 'bar';
  const key = isKeys ? (app.draft.keyboard ?? keyboardDraft(k)) : k;
  const style = isBar ? (app.draft.style ?? barDraft(c.bar)) : c?.bar;
  const enabled = isKeys || key?.on;
  const rgb = isKeys ? key.rgb : app.rgbUnknown ? null : app.lastRgb || key?.savedRgb;
  const dynamic = !key || key.mode !== 51;
  const index = isKeys ? key.color : key?.effect?.[1];
  const color =
    key && ![3, 5, 9, 51].includes(key.mode) && index >= 1 && index <= 7 ? colourValues[index - 1] : null;
  const direction = key?.mode === 3 ? (isKeys ? key.direction : key.effect?.[2]) : 1;
  const rainbow = direction > 2 ? 'url(#neo-rows)' : 'url(#neo-keys)';
  const keys = color || (dynamic ? rainbow : rgb ? hex(rgb) : '#deefff');
  const level = enabled && keys !== '#000000' ? clamp(key?.level ?? 0, 0, 50) : 0;
  const steady = isBar ? !style.rainbow : style?.effect === 'Fixed';
  const strip =
    steady && style.rgb
      ? hex(style.rgb.map((v) => Math.round((255 * clamp(v, 0, app.tables.rgbMax)) / app.tables.rgbMax)))
      : 'url(#neo-front)';
  const stripOn = (isBar || style?.on) && strip !== '#000000';

  // Static readback on the overview. Motion belongs to the effect being edited.
  const keyEffect =
    !isKeys || !level || !dynamic ? 'still' : key.mode === 2 ? 'pulse' : color ? 'still' : 'cycle';
  const barEffect = isBar && stripOn && !steady ? 'cycle' : 'still';
  const period = isKeys && key.mode !== 5 ? 7 - clamp(key.speed, 0, 10) * 0.48 : 5;
  return `<div class="deviceArt" data-static data-key-effect="${keyEffect}" data-bar-effect="${barEffect}"
    style="--keys:${keys};--keyLight:${Math.sqrt(level / 50)};--strip:${strip};--stripLight:${stripOn ? 1 : 0};--period:${period}s;--flow:${[2, 3].includes(direction) ? 'reverse' : 'normal'}"></div>`;
}

function palette(field, value, random = false) {
  return `<div class="palette" role="group" aria-label="${t('ui_colours')}">${swatches
    .map(([color, keyText], i) => {
      const special = random && i === 7;
      const label = special ? t('random') : t(keyText);
      return `<button type="button" aria-label="${label}" title="${label}" aria-pressed="${value === i}"
      data-do="${field}:${i}" style="--swatch:${special ? 'conic-gradient(#f75,#ff6,#0bb,#95f,#f75)' : color}"></button>`;
    })
    .join('')}</div>`;
}
function lightingArt(title, status) {
  return panel(
    `<div class="deviceScene">${deviceArt(true)}</div>
    <div class="sceneCaption"><h3>${title}</h3><span>${escapeHTML(status)}</span></div>`,
    'scene',
  );
}

function keyboardTimerRow(status) {
  if (!['on', 'off', 'error'].includes(status)) return '';
  const label = t('ui_keep_keyboard_backlight_on');
  const detail = status === 'error' ? t('ui_keyboard_timer_error') : t('ui_keyboard_timer_hint');
  if (status === 'error') {
    return row(
      label,
      detail,
      button('stopKeepawake', t('ui_turn_off'), { off: blocked(), small: true }),
      'keyboard',
    );
  }
  return row(label, detail, toggle('keyboardKeepawake', label, status === 'on', blocked()));
}

function lightingView() {
  const k = app.controls.keyboard;
  const draft = app.draft.keyboard ?? keyboardDraft(k);
  const direct = k.level != null;
  const { mode, level, speed, color, direction, rgb } = draft;
  const fixed = mode === 51;
  const power = t('ui_backlight');
  const canWake = direct && !k.on && k.canDim;
  const brightness = direct && !k.on ? t('ui_level_when_turned_on') : t('brightness');
  const actions = direct
    ? !k.on && !canWake
      ? ''
      : button(k.on ? 'off' : 'applyLevel', k.on ? t('ui_turn_off') : t('ui_turn_on'), {
          small: true,
          off: blocked() || !(k.on ? k.canPower : canWake),
        })
    : button('off', t('ui_turn_off'), { small: true, off: blocked() || !k.canPower }) +
      button('on', t('ui_turn_on'), { small: true, off: blocked() || !k.canPower });
  const found = direct
    ? keyboardState(k)
    : k.canDim || k.canPower
      ? t('ui_keyboard_service')
      : k.busy
        ? t('ui_usb_interface_busy')
        : k.present
          ? t('ui_rgb_access_unavailable')
          : t('ui_ite_keyboard_not_detected');
  const levelRow = `<div class="row"><div class="rowText"><h3>${brightness}</h3></div><div class="rowAction">
    ${slider('keyboard.level', brightness, level, 1, k.max || 50, blocked() || !(direct || k.canDim), '/' + (k.max || 50))}
    ${direct && !k.on ? '' : button('applyLevel', t('ui_set_level'), { small: true, off: blocked() || !k.canDim || level === k.level })}</div></div>`;
  const batteryLabel = t('ui_keyboard_battery');
  const batteryRow = k.keepawake && (direct || k.batteryRestore) && k.batteryRestore != null
    ? row(batteryLabel, t('ui_keyboard_battery_hint'),
        toggle('keyboardBattery', batteryLabel, k.batteryRestore, blocked() || (!k.batteryRestore && k.keepawake === 'error')))
    : '';
  const controls =
    row(power, escapeHTML(found), actions, 'keyboard') + levelRow + keyboardTimerRow(k.keepawake) + batteryRow;
  const label = t('ui_effect');
  const effectOptions = effects.map(([id, keyText]) => [id, t(keyText)]);
  let editor = row(label, '', select('keyboard.mode', label, mode, effectOptions));
  if (fixed) {
    editor +=
      row(
        t('ui_colour'),
        '',
        `<label class="picker"><input type="color" aria-label="RGB" data-field="keyboard.rgb" value="${hex(rgb)}">${hex(rgb).toUpperCase()}</label>`,
      ) + `<div class="paletteRow">${palette('swatch', colourValues.indexOf(hex(rgb)))}</div>`;
  } else {
    if (mode !== 5) editor += row(t('speed'), '', slider('keyboard.speed', t('speed'), speed, 0, 10));
    if (mode === 3) {
      const directions = [t('right'), t('left'), t('up'), t('down')];
      const title = t('ui_direction');
      editor += row(
        title,
        '',
        select(
          'keyboard.direction',
          title,
          direction,
          directions.map((v, i) => [i + 1, v]),
        ),
      );
    } else if (![5, 9].includes(mode)) {
      editor += row(t('ui_colour'), '', palette('effectColor', color - 1, true));
    }
  }
  const hint =
    direct && !k.canDim
      ? t('ui_keyboard_enable_hint')
      : direct
        ? fixed
          ? t('ui_keyboard_feedback')
          : t('ui_effect_overwrite')
        : t('ui_effect_preview');
  return (
    section(t('keyboard'), panel(controls)) +
    section(
      t('ui_customize'),
      `<div class="lights">${lightingArt(t('ui_illustrative_preview'), effectName(mode))}
      ${panel(
        editor +
          `<div class="pad actions">${button('resetKeys', t('ui_reset_changes'), { off: blocked() })}
        ${button('applyKeys', fixed ? t('ui_apply_colour') : t('ui_apply_effect'), { primary: true, off: blocked() || !direct })}</div>`,
      )}</div>`,
    ) +
    note(hint) +
    note(
      app.controls.login.options.enabled && app.controls.login.options.keyboard
        ? (app.controls.keyboardBoot ? t('ui_keyboard_boot_hint') : t('ui_restore_confirmed'))
        : '',
    )
  );
}

function barDraft(bar) {
  const valid = bar.rgb?.some((v) => v > 0) && bar.rgb.every((v) => v <= app.tables.rgbMax);
  return { rainbow: bar.effect !== 'Fixed', rgb: valid ? [...bar.rgb] : [0, 20, 36] };
}
function sameStyle(current, next) {
  return (
    current.on === true &&
    (next.rainbow ? current.effect === 'Sequence' : current.effect === 'Fixed' && same(current.rgb, next.rgb))
  );
}
function barView() {
  const c = app.controls,
    hw = app.live.controller;
  const b = c.bar,
    style = app.draft.style ?? barDraft(c.bar);
  const readable = b.on != null && app.live.ac === true;
  const canSwitch = readable && b.canPower && hw.writable && hw.fan === 'auto';
  const supported = b.control?.supported !== false && b.rgb != null && b.effect !== 'Conditional';
  const valid = style.rgb.some((v) => v > 0) && style.rgb.every((v) => v <= app.tables.rgbMax);
  const canApply = c.advanced && supported && valid && hw.canStyle && !sameStyle(b, style);
  const status = readable
    ? !b.on
      ? t('ui_keyboard_off')
      : b.effect === 'Sequence'
        ? t('rainbow')
        : b.effect === 'Fixed'
          ? `RGB · ${b.rgb?.join(' / ') ?? '—'}`
          : t('ui_automatic')
    : '—';
  const title = t('ui_chassis_light_bar');
  const options = segments(
    t('ui_effect'),
    segment('style:fixed', t('ui_solid_colour'), !style.rainbow) +
      segment('style:rainbow', t('rainbow'), style.rainbow),
    'fill',
  );
  const channels = [t('red'), t('green'), t('blue')];
  const rgb = channels
    .map((name, i) =>
      row(name, '', slider('channel.' + i, name, style.rgb[i], 0, app.tables.rgbMax, style.rainbow)),
    )
    .join('');
  const hint =
    app.live.ac !== true
      ? t('ui_bar_ac_hint')
      : !c.advanced
        ? t('ui_advanced_required')
        : !supported
          ? t('ui_bar_color_unsupported')
          : !valid
            ? t('ui_bar_channel_min')
            : !hw.canStyle
              ? t('ui_bar_requirements')
              : t('ui_bar_color_hint');
  return (
    section(
      title,
      panel(
        row(
          t('ui_bar_power'),
          status + (b.control ? ' · EC 0x' + byte(b.control.value) : ''),
          toggle('barPower', title, readable && b.on, blocked() || !canSwitch),
          'bar',
        ),
      ),
    ) +
    section(
      t('ui_colour_and_effect'),
      `<div class="lights">${lightingArt(t('ui_illustrative_preview'), style.rainbow ? t('rainbow') : 'RGB · ' + style.rgb.join(' / '))}
      ${panel(`<div class="pad">${options}</div>${rgb}`)}</div>`,
    ) +
    `<div class="actions">${button('reloadBar', t('ui_reset_changes'), { off: blocked() })}
    ${button('applyBar', b.on ? t('ui_apply_effect') : t('ui_turn_on_and_apply'), { glyph: 'lock', primary: true, off: blocked() || !canApply })}</div>` +
    note(hint, canApply ? '' : 'warning') +
    note(t('ui_bar_restore_hint'))
  );
}
