'use strict';
function currentPreset() {
  const c = app.controls;
  return {
    name: '',
    xmg: app.live.controller.status === 'ready' ? app.live.controller.mode : null,
    linux: linuxModes.includes(c.active) ? c.active : null,
    turbo: c.turbo ?? null,
    screen: c.panel >= 5 ? c.panel : null,
    keyboard: c.keyboard.level == null ? null : c.keyboard.on ? c.keyboard.level : 0,
    bar: c.bar.on ?? null,
  };
}
function presetMatches(left, right) {
  return (
    left &&
    right &&
    ['name', 'xmg', 'linux', 'turbo', 'screen', 'keyboard', 'bar'].every(
      (key) => (left[key] ?? null) === (right[key] ?? null),
    )
  );
}
function reconcilePreset(change, previousIds, fresh) {
  const c = app.controls;
  if (fresh && !c.customInvalid && c.customRevision !== change.revision) {
    if (change.value == null && !c.custom.some((item) => item.id === change.id)) {
      selectPreset(null);
      return;
    }
    const matches = c.custom.filter(
      (item) =>
        (change.id == null ? !previousIds.has(item.id) : item.id === change.id) &&
        presetMatches(change.value, item.preset),
    );
    if (matches.length === 1) {
      selectPreset(matches[0].id);
      return;
    }
  }
  // Another edit or an invalidated response must not bind the draft to
  // a replacement even if the user-visible name is exactly the same.
  app.draft.presetConflict = true;
  show(t('ui_settings_changed'), true);
}
function selectPreset(id) {
  const item = app.controls.custom.find((item) => item.id === id);
  Object.assign(app.draft, {
    presetConflict: false,
    presetId: item?.id ?? null,
    preset: copy(item?.preset ?? currentPreset()),
    presetRevision: app.controls.customRevision,
  });
}
function editPreset(remove) {
  const d = app.draft;
  if (d.presetConflict || app.controls.customInvalid || d.presetRevision !== app.controls.customRevision) {
    return show(t('ui_settings_changed'), true);
  }
  const change = {
    kind: 'editPreset',
    revision: d.presetRevision,
    id: d.presetId,
    value: remove ? null : { ...d.preset, name: d.preset.name.trim() },
  };
  if (!remove) return send(change);
  const original = app.controls.custom.find((item) => item.id === d.presetId);
  if (!original) return show(t('ui_settings_changed'), true);
  return confirmAction(t('preset_delete'), escapeHTML(original.preset.name), t('preset_delete'), change);
}
function profileEditor() {
  const c = app.controls,
    d = app.draft;
  if (c.customInvalid) return note(t('invalid_settings'), 'warning');
  if (!d.preset) selectPreset(null);
  const items = c.custom;
  const editing = d.presetId != null;
  const original = items.find((item) => item.id === d.presetId)?.preset;
  const stale = d.presetConflict || d.presetRevision !== c.customRevision;
  const p = d.preset;
  const skip = [['', t('ui_skip')]];
  const field = (key, label, values) =>
    row(label, '', select('preset.' + key, label, p[key] ?? '', skip.concat(values), blocked()));
  const name = t('preset_name');
  const hasValue = ['xmg', 'linux', 'turbo', 'screen', 'keyboard', 'bar'].some((key) => p[key] != null);
  const duplicate = items.some(
    (item) => item.id !== d.presetId && item.preset.name.toLowerCase() === p.name.trim().toLowerCase(),
  );
  const saved = !stale && presetMatches(original, p);
  const edit = panel(
    row(
      name,
      '',
      '<input type="text" maxlength="40" class="profileText" data-field="preset.name" aria-label="' +
        escapeHTML(name) +
        '" value="' +
        escapeHTML(p.name) +
        '" ' +
        disabled(blocked()) +
        '>',
    ) +
      field(
        'xmg',
        t('ui_xmg_profile'),
        modes.map((m) => [m, m]),
      ) +
      field(
        'linux',
        t('linux_profile'),
        linuxModes.map((m) => [m, linuxName(m)]),
      ) +
      field(
        'turbo',
        t('ui_turbo_boost_limit'),
        app.tables.turbo.map((n) => [n, ghz(n)]),
      ) +
      field(
        'screen',
        t('ui_screen_brightness'),
        Array.from({ length: 96 }, (_, i) => [i + 5, percent(i + 5)]),
      ) +
      field(
        'keyboard',
        t('ui_rgb_keyboard'),
        Array.from({ length: 51 }, (_, i) => [i, i ? i + ' / 50' : t('ui_keyboard_off')]),
      ) +
      field('bar', t('ui_light_bar'), [
        [true, t('ui_on')],
        [false, t('ui_off')],
      ]) +
      '<div class="pad stack">' +
      (stale
        ? note(t('ui_settings_changed'), 'warning') +
          button('reloadPreset', t('ui_reset_changes'), { small: true })
        : '') +
      note(duplicate ? t('preset_duplicate') : t('preset_hint'), duplicate ? 'warning' : '') +
      '<div class="actions">' +
      (editing
        ? button('deletePreset', t('preset_delete'), { off: blocked() || stale }) +
          button('clonePreset', t('preset_copy'), { off: blocked() || items.length >= 24 })
        : '') +
      button('savePreset', t('ui_save'), {
        primary: !saved,
        off:
          blocked() ||
          stale ||
          saved ||
          duplicate ||
          !p.name.trim() ||
          !hasValue ||
          (!editing && items.length >= 24),
      }) +
      (editing ? button('applyPreset', t('apply'), { primary: true, off: blocked() || !saved }) : '') +
      '</div></div>',
  );
  return (
    section(
      t('custom_profiles'),
      panel(
        row(
          t('ui_xmg_profiles'),
          '',
          select(
            'presetId',
            t('custom_profiles'),
            original ? d.presetId : 0,
            [[0, t('preset_new')], ...items.map((q) => [q.id, q.preset.name])],
            blocked(),
          ),
        ),
      ),
    ) +
    section(
      escapeHTML(p.name.trim() || t('preset_new')),
      edit,
      button('capturePreset', t('preset_capture'), { small: true, off: blocked() }),
    )
  );
}
