function rail() {
  const item = (key) => {
    const [glyph, keyText] = nav[key];
    return `<button data-page="${key}" class="${key === 'settings' && app.updates?.status === 'available' ? 'hasUpdate' : ''}" title="${key === 'settings' && app.updates?.status === 'available' ? t('update_available') : t(keyText)}" ${currentGroup() === key ? 'aria-current="page"' : ''}>
      ${icon(glyph, 20)}<span>${t(keyText)}</span></button>`;
  };
  return `<div class="brand">${brand}<strong>Control Center</strong></div>
    <nav aria-label="${t('ui_sections')}">${Object.keys(nav).slice(0, 6).map(item).join('')}</nav>
    <footer>${item('settings')}<div class="version"><span>XMG Control Center</span><span>v${app.config.version}</span></div></footer>`;
}

function topBar() {
  const m = app.live;
  const [, keyText] = nav[currentGroup()];
  const battery = m?.battery.percent;
  const power = m?.ac == null ? '' : m.ac ? t('ui_plugged_in') : t('ui_on_battery');
  return `<h1>${t(keyText)}</h1>
    <div class="topStatus">
      ${power ? `<span class="powerSource">${icon(m.ac ? 'plug' : 'power', 17)}<span>${power}</span></span>` : ''}
      ${battery == null ? '' : `<span class="batteryStatus" title="${batteryState(m.battery.status)}"><i style="--pct:${clamp(battery, 0, 100)}%;--charge:var(--${battery < 15 ? 'warn' : 'ok'})"></i>${percent(battery)}</span>`}
      <span class="divider"></span>
      ${iconButton('refresh', 'refresh', t('ui_refresh_readings'), app.busy || app.refreshing)}
    </div>`;
}

function tabBar() {
  const group = currentGroup();
  if (!pages[group]) return '';
  return `<nav class="tabs" aria-label="${t('ui_pages')}">${pages[group]
    .map(
      ([key, keyText]) =>
        `<button data-page="${key}" ${app.page === key ? 'aria-current="page"' : ''}>${t(keyText)}</button>`,
    )
    .join('')}</nav>`;
}

function profileWarning() {
  const m = app.live,
    hw = m?.controller;
  if (!hw) return '';
  if (hw.status === 'initializing') return t('ui_profile_initializing');
  if (hw.status === 'absent') return hw.mode ? t('ui_profile_estimate') : t('ui_profile_missing');
  if (hw.status !== 'ready') return t('ui_controller_busy');
  if (!hw.writable) return t('ui_read_only_controller');
  if (m.ac == null) return t('auto_supply');
  if (!m.ac && !hw.batteryProfiles) return t('ui_profile_needs_ac');
  if (hw.fan === 'boost') return t('ui_profile_needs_auto');
  if (hw.fan === 'external') return t('ui_fans_external');
  if (m.ac ? hw.estimate !== hw.mode : !hw.batteryReady) return t('ui_profile_wait');
  return '';
}
function performanceView() {
  const m = app.live,
    c = app.controls,
    hw = m.controller;
  const descriptions = [
    t('ui_balanced_description'),
    t('ui_enthusiast_description'),
    t('ui_overboost_description'),
  ];
  const profiles = modes
    .map(
      (mode, i) => `<button class="profileCard" aria-pressed="${mode === hw.mode}" data-do="profile:${mode}"
    ${disabled(blocked() || (!hw.profiles.includes(mode) && !(mode === hw.mode && hw.status === 'ready' && automaticState().enabled)))}>
    <span class="inline">${icon(modeIcons[i], 23)}<strong>${mode}</strong>${mode === hw.mode ? icon('check', 18) : ''}</span>
    <span class="description">${descriptions[i]}</span><span>${m.ac ? 'PL1 / PL2 <b>' + ['35 / 60', '55 / 80', '120 / 120'][i] + ' W</b>' : escapeHTML(t(m.ac === false ? 'ui_on_battery' : 'auto_supply'))}</span></button>`,
    )
    .join('');
  return (
    section(
      t('ui_hardware_profile'),
      `<div class="profileCards">${profiles}</div>` + note(profileWarning() || t(m.ac ? 'ui_profile_limit_hint' : 'ui_battery_limits')),
      m.localProfiles ? '' : badge(t('ui_authorization_required'), 'warn'),
    ) +
    automaticSwitching() +
    section(
      t('ui_active_limits'),
      panel(
        details([
          ['PL1 · ' + t('ui_sustained'), m.limits?.[0]],
          ['PL2 · ' + t('ui_short_term'), m.limits?.[1]],
          ['Turbo Boost', ghz(c.turbo)],
          [t('linux_profile'), linuxName(c.active)],
        ]),
      ),
      link('turbo', t('ui_adjust_turbo_boost')),
    ) +
    section(
      t('ui_cpu_temperatures'),
      panel(
        row(t('ui_peak_in_the_last_60_s'), '', degree(m.cpu.peak), 'waveform') +
          row(t('ui_throttle_time'), '', throttleTime(m.cpu), 'waveform') +
          row(t('ui_thermal_throttling_events'), t('ui_throttle_delta'), number(m.cpu.events), 'performance'),
      ),
      link('cooling', t('ui_cooling')),
    ) +
    section(t('ui_monitoring'), monitorTiles())
  );
}

function turboView() {
  const c = app.controls;
  const value = app.draft.turbo ?? c.turbo;
  const label = t('ui_cpu_limit');
  const options = app.tables.turbo
    .map((n) => segment('turbo:' + n, ghz(n), value === n, blocked() || !c.turbo))
    .join('');
  const conflict = app.draft.turbo != null && app.draft.previousTurbo !== c.turbo;
  return (
    section(
      t('ui_maximum_cpu_frequency'),
      panel(
        row(t('ui_active_limit'), t('ui_turbo_scope'), ghz(c.turbo), 'cpu') +
          `<div class="pad stack">${segments(label, options, 'fill')}${note(!c.turbo ? t('ui_turbo_requirements') : t('ui_turbo_default'))}
    ${conflict ? note(t('ui_turbo_changed'), 'warning') : ''}
    <div class="actions">${button('applyTurbo', t('ui_apply_limit'), { primary: true, off: blocked() || conflict || !c.turbo || value === c.turbo })}</div></div>`,
      ),
    ) +
    section(
      t('ui_restore'),
      panel(
        row(
          t('before_login'),
          t('ui_boot_priority'),
          c.boot.limit ? ghz(c.boot.limit) : t('ui_no_saved_limit'),
          'laptop',
        ) +
          row(
            t('ui_kde_login'),
            t('ui_restore_changes'),
            c.boot.limit
              ? t('ui_managed_at_boot')
              : c.savedLimit
                ? ghz(c.savedLimit)
                : t('ui_no_saved_limit'),
            'settings',
          ),
      ),
      link('startup', t('ui_startup_settings')),
    )
  );
}

function energy() {
  const c = app.controls;
  const p = app.draft.supply ?? c.supply;
  const options = linuxModes.map((key) => [key, linuxName(key), !c.profiles.includes(key)]);
  const canSave =
    !p.enabled || (c.supplySupported && c.profiles.includes(p.battery) && c.profiles.includes(p.plugged));
  const title = t('ui_linux_power_profile');
  return (
    section(
      title,
      panel(
        `<div class="pad stack">${segments(
          title,
          linuxModes
            .map((key) =>
              segment(
                'linux:' + key,
                linuxName(key),
                key === c.active,
                blocked() || !c.profiles.includes(key) || key === c.active,
              ),
            )
            .join(''),
          'fill',
        )}
    ${note(c.active ? t('ui_profiles_separate') : t('ui_power_service_missing'))}</div>` +
          row(
            t('ui_sync_with_xmg'),
            t('ui_profile_sync_hint'),
            toggle('sync', t('ui_sync_with_xmg'), c.sync, blocked()),
          ),
      ),
    ) +
    section(
      t('ui_power_source_changes'),
      panel(
        row(
          t('ui_linux_supply'),
          t('ui_supply_switch_hint'),
          toggle('supply.enabled', t('ui_linux_supply'), p.enabled, blocked()),
        ) +
          ['plugged', 'battery']
            .map((key, i) => {
              const title = i ? t('ui_supply_battery') : t('ui_on_ac_power');
              return row(
                title,
                '',
                select('supply.' + key, title, p[key], options, blocked() || !p.enabled),
                i ? 'battery' : 'plug',
              );
            })
            .join('') +
          `<div class="actions pad">${!canSave ? note(t('ui_supply_unavailable'), 'warning') : ''}
      ${button('saveSupply', t('ui_save'), { primary: true, off: blocked() || !canSave || same(p, c.supply) })}</div>`,
      ),
    ) +
    note(t('ui_supply_login_hint'))
  );
}

function batteryState(value) {
  return (
    {
      Charging: t('ui_charging'),
      Discharging: t('ui_discharging'),
      Full: t('ui_fully_charged'),
      'Not charging': t('ui_not_charging'),
    }[value] || t('ui_status_unknown')
  );
}
function batteryView(detail) {
  const b = app.live.battery;
  const info = [
    [t('ui_full_design_capacity'), b.capacity],
    [t('ui_reported_health'), number(b.health, 1, '%')],
    [b.estimate || t('ui_time_estimate'), b.time],
    ...(b.chargeLimit == null ? [] : [[t('ui_charge_threshold'), percent(b.chargeLimit)]]),
    ...(Number.isFinite(b.power)
      ? [[t('battery_power'), (b.powerDerived ? '≈ ' : '') + watts(b.power)]]
      : []),
  ];
  if (detail)
    return (
      section(t('ui_linux_readings'), panel(details(b.readings))) +
      section(
        t('ui_controller_comparison'),
        inspectionPanel(
          'battery',
          (v) => `<div class="stack"><strong>${escapeHTML(v.summary)}</strong>
      <p>${escapeHTML(v.note)}</p><p>${escapeHTML(v.difference)}</p></div>`,
        ),
        inspectButton('battery'),
      ) +
      note(t('ui_battery_health_hint'))
    );
  return (
    section(
      t('ui_current_charge'),
      panel(
        `<div class="charge pad">
    <div class="batteryCell" style="--pct:${clamp(b.percent ?? 0, 0, 100)}%;--charge:var(--${b.percent < 15 ? 'warn' : 'ok'})"><i></i></div>
    <div><h2>${percent(b.percent)}</h2><p>${batteryState(b.status)}</p></div></div>` + details(info),
      ),
    ) +
    section(
      t('ui_live_measurements'),
      panel(details(b.readings.slice(0, 4))),
      link('diagnostics', t('ui_all_details')),
    ) +
    note(t(b.chargeLimit == null ? 'ui_battery_health_hint' : 'ui_battery_threshold_hint'))
  );
}

function gpuDiagnostics(g) {
  const values = [];
  if (g?.rtd3 === 'enabled' || g?.rtd3 === 'disabled')
    values.push(['Runtime D3', enabledText(g.rtd3 === 'enabled')]);
  if (g?.dynamicBoostSupported != null)
    values.push([t('ui_dynamic_support'), g.dynamicBoostSupported ? t('ui_yes') : t('ui_no')]);
  const warning =
    app.inspected.gpu?.value?.powerdFailed === true ? note(t('ui_dynamic_error'), 'warning') : '';
  return values.length || warning ? section('NVIDIA', panel(details(values)) + warning) : '';
}

function systemView() {
  const m = app.live,
    g = m.gpu,
    c = app.controls;
  const rate = (n) => (n > 1024 ? number(n / 1024, 1, ' MiB/s') : number(n, 0, ' KiB/s'));
  return (
    section(
      t('ui_notebook'),
      panel(
        details([
          [t('ui_model'), m.model],
          [t('ui_mainboard'), m.board],
          ['BIOS', m.bios],
          ['EC', m.ec],
          [t('ui_kernel'), m.kernel],
          [t('ui_driver'), m.driver],
          ['Control Center', app.config.version],
          [t('keyboard'), c.keyboard.backend],
          ...m.allFans
            .filter(([name]) => !['Ventola 1', 'Ventola 2'].includes(name))
            .map(([name, value]) => [name, rpm(value)]),
        ]),
      ),
      link('ec', t('ui_ec_diagnostics')),
    ) +
    (app.config.biosAvailable
      ? panel(row('UEFI', t('bios_hint'), button('bios', t('bios_title'), { off: blocked() }), 'system'))
      : '') +
    `<div class="pair">
    ${section(
      'CPU',
      panel(
        details([
          [t('cpu'), m.cpu.name],
          [t('ui_logical_cpus'), m.cpu.cores],
          [t('ui_average_clock'), number(m.cpu.clock, 0, ' MHz')],
          [t('ui_load'), percent(m.cpu.util)],
          [t('ui_temperature'), degree(m.cpu.temp)],
          [t('ui_60_s_peak'), degree(m.cpu.peak)],
          [t('ui_busiest_thread'), percent(m.cpu.thread)],
          [t('ui_measured_power'), watts(m.cpu.power)],
          [t('ui_power_avg'), watts(m.cpu.powerAverage5s)],
          [t('ui_power_peak'), watts(m.cpu.powerPeak)],
          [t('ui_throttle_time'), throttleTime(m.cpu)],
        ]),
        'single',
      ),
    )}
    ${section(
      'GPU',
      panel(
        details([
          [t('ui_graphics'), g?.asleep ? t('ui_asleep') : g?.name],
          [t('ui_load'), percent(g?.util)],
          [t('ui_temperature'), degree(g?.temp)],
          [t('ui_clock_core'), number(g?.clock_core, 0, ' MHz')],
          [t('ui_memory'), number(g?.clock_mem, 0, ' MHz')],
          [t('ui_measured_power'), watts(g?.power)],
          [t('ui_power_avg'), watts(g?.powerAverage5s)],
          [t('ui_power_peak'), watts(g?.powerPeak)],
          [t('ui_active_limit'), watts(g?.limit)],
          [t('ui_60_s_peak'), degree(g?.peak)],
        ]),
        'single',
      ),
    )}
  </div>` +
    gpuDiagnostics(g) +
    section(
      t('ui_activity'),
      panel(`<div class="split">
    ${historyMetric('load', t('ui_cpu_usage'), percent(m.cpu.util))}
    ${historyMetric('download', t('ui_download'), rate(m.network.down))}</div>`),
      readingLabel(),
    ) +
    section(
      t('ui_memory_network_and_drives'),
      panel(
        row('RAM', '', number(m.memory.used, 1, ' GiB') + ' / ' + number(m.memory.total, 1, ' GiB'), 'ram') +
          row(t('ui_network'), '', `↓ ${rate(m.network.down)}　 ↑ ${rate(m.network.up)}`, 'wifi') +
          m.disks
            .map((d) =>
              row(escapeHTML(d.name), '', number(d.size_gb, 0, ' GB') + ' · ' + degree(d.temp), 'drive'),
            )
            .join(''),
      ),
    )
  );
}

function languageView() {
  const { catalogs, appearance, locale } = app.config;
  const system = catalogs[locale] || catalogs.en;
  const flag = (entry) =>
    `<img class="languageFlag" src="flags/${entry.flag}.svg" alt="" width="36" height="24">`;
  const option = (code, body) => {
    const active = appearance.language === code;
    return `<button type="button" class="languageChoice" data-do="language:${code}"
      aria-pressed="${active}" ${disabled(app.busy || app.capture)}>
      ${body}<span class="choiceCircle">${active ? icon('check', 14) : ''}</span></button>`;
  };
  const automatic = option(
    'system',
    `${icon('globe', 25)}
    <span class="choiceLabel"><strong>${t('ui_system_language')}</strong>
    <small>${t('ui_follow_system')}</small></span>
    <span class="systemLocale">${flag(system)}${escapeHTML(system.name)}</span>`,
  );
  const names =
    typeof Intl.DisplayNames === 'function'
      ? new Intl.DisplayNames([app.language], { type: 'language' })
      : null;
  const choices = Object.entries(catalogs)
    .sort(([, a], [, b]) => a.name.localeCompare(b.name, 'en'))
    .map(([code, entry]) => {
      const local = names?.of(code);
      const detail = local && local.toLowerCase() !== entry.name.toLowerCase() ? local : code.toUpperCase();
      return option(
        code,
        `${flag(entry)}
        <span class="choiceLabel"><strong lang="${code}">${escapeHTML(entry.name)}</strong>
        <small>${escapeHTML(detail)}</small></span>`,
      );
    })
    .join('');
  return (
    section(t('ui_app_language'), panel(automatic, 'systemChoice')) +
    section(t('ui_manual'), panel(choices, 'languageList'))
  );
}

function settings() {
  const prefs = app.config.appearance;
  const theme = t('ui_theme');
  const choices = [
    ['system', t('ui_system'), 'screen'],
    ['dark', t('ui_dark'), 'moon'],
    ['light', t('ui_light'), 'sun'],
  ];
  return (
    section(
      t('ui_appearance'),
      panel(
        row(
          theme,
          t('ui_theme_hint'),
          segments(
            theme,
            choices
              .map(([key, label, glyph]) =>
                segment('theme:' + key, label, prefs.theme === key, blocked(), glyph),
              )
              .join(''),
          ),
        ) + quickLink('language', t('ui_language'), app.config.catalogs[app.language].name, 'globe'),
      ),
    ) +
    section(
      t('ui_startup'),
      panel(
        quickLink('startup', t('before_login'), bootText(app.controls.boot), 'laptop') +
          quickLink(
            'startup',
            app.controls.keyboardBoot ? t('ui_restore_settings') : t('ui_restore_at_kde_login'),
            enabledText(app.controls.login.options.enabled),
            'settings',
          ),
      ),
    ) +
    updatePanel() +
    section(
      t('ui_about'),
      panel(
        row('XMG Control Center', t('ui_about_description'), 'v' + app.config.version, 'info') +
          quickLink('system', t('ui_hardware_and_driver'), app.live.model, 'system'),
      ),
    )
  );
}
function bootText(boot) {
  return [boot.profile, boot.limit ? ghz(boot.limit) : null].filter(Boolean).join(' · ') || t('ui_off');
}
function loginValue(c, name) {
  const saved = c.login;
  if (!saved.options.enabled || !saved.options[name]) return '';
  const missing = t('ui_no_saved_value');
  if (name === 'linux' && c.supply.enabled) return t('ui_by_power_source');
  if (saved[name] == null) return missing;
  switch (name) {
    case 'keyboard': {
      const k = savedKeyboard(saved);
      if (!k) return missing;
      if (k.level === 0) return t('ui_keyboard_off');
      return [k.name, k.level + '/50'].filter(Boolean).join(' · ');
    }
    case 'bar':
      return saved.bar ? t('ui_keyboard_on') : t('ui_keyboard_off');
    case 'screen':
      return percent(saved.screen);
    case 'linux':
      return linuxName(saved.linux);
    case 'xmg':
      return saved.xmg;
    case 'turbo':
      return ghz(saved.turbo);
    default:
      return '';
  }
}
function starting() {
  const c = app.controls;
  const boot = app.draft.boot ?? c.boot;
  const opts = app.draft.login ?? c.login.options;
  const skip = t('ui_skip'),
    before = t('before_login');
  const active = boot.profile || boot.limit;
  const fields = [
    ['keyboard', t('ui_rgb_keyboard') + (c.keyboardBoot ? ' · ' + before : '')],
    ['bar', t('ui_light_bar_on_off_only')],
    ['screen', t('ui_screen_brightness')],
    ['linux', t('linux_profile')],
    ['xmg', t('ui_xmg_profile')],
    ['turbo', t('ui_turbo_boost_limit')],
  ];
  const hasOption = fields.some(([name]) => opts[name]);
  const canSaveBoot = !same(boot, c.boot) && (!active || c.bootSupported);
  return (
    section(
      before,
      panel(
        row(
          t('ui_xmg_profile'),
          t('ui_only_on_ac_power'),
          select(
            'boot.profile',
            t('ui_xmg_profile_at_boot'),
            boot.profile ?? '',
            [['', skip], ...modes.map((m) => [m, m])],
            blocked() || (!c.bootSupported && !c.boot.profile),
          ),
          'performance',
        ) +
          row(
            'Turbo Boost',
            t('ui_also_on_battery'),
            select(
              'boot.limit',
              t('ui_cpu_limit_at_boot'),
              boot.limit ?? '',
              [['', skip], ...app.tables.turbo.map((n) => [n, ghz(n)])],
              blocked() || (!c.bootSupported && !c.boot.limit),
            ),
            'cpu',
          ) +
          `<div class="pad actions">${note(c.bootSupported ? t('ui_boot_scope') : t('ui_boot_unavailable'))}
    ${button('saveBoot', !active && (c.boot.limit || c.boot.profile) ? t('ui_disable_startup') : t('ui_save_startup'), { primary: true, glyph: 'lock', off: blocked() || !canSaveBoot })}</div>`,
      ),
      badge(bootText(c.boot)),
    ) +
    section(
      c.keyboardBoot ? t('ui_startup_and_login') : t('ui_at_kde_login'),
      c.loginInvalid
        ? note(t('invalid_settings'), 'warning')
        : panel(
            row(
              t('ui_restore_settings'),
              c.login.options.enabled && opts.enabled ? t('ui_login_saved_hint') : t('ui_login_choose_hint'),
              toggle('login.enabled', t('ui_restore_settings'), opts.enabled, blocked()),
            ) +
              `<div class="checkGrid">${fields
                .map(([name, label]) => {
                  const lockedKeyboard = name === 'keyboard' && c.keyboardBoot && !c.keyboardBootOwner;
                  const system = (name === 'xmg' && c.boot.profile) || (name === 'turbo' && c.boot.limit);
                  const value = system
                    ? name === 'turbo'
                      ? ghz(c.boot.limit)
                      : c.boot.profile
                    : opts.enabled && opts[name]
                      ? loginValue(c, name)
                      : '';
                  return `<label><input type="checkbox" data-field="login.${name}" ${checked(opts[name])} ${disabled(!opts.enabled || blocked() || !!system || lockedKeyboard)}>
        <span>${label} ${system || lockedKeyboard ? badge(t('ui_system')) : ''}${value ? `<small>${escapeHTML(value)}</small>` : ''}</span></label>`;
                })
                .join('')}</div>
    <div class="pad actions">${note(t('ui_login_ac_only'))}
    ${button('saveLogin', c.keyboardBoot ? t('ui_save') : t('ui_save_login'), { primary: true, off: blocked() || (opts.enabled && !hasOption) || (!opts.enabled && !c.login.options.enabled) })}</div>`,
          ),
    ) +
    (c.keyboardBoot ? note(t('ui_keyboard_boot_hint')) : '') +
    note(t('ui_keyboard_restore_color'))
  );
}

function updatePanel() {
  const u = app.updates || {};
  const busy = app.updatePending || u.busy;
  const done = ['installed', 'app_installed', 'dkms'].includes(u.status);
  const off = !!busy || app.capture;
  const available = u.status === 'available';
  const installing = app.updatePending === 'install' || u.installing;
  const status = busy ? t(installing ? 'ui_update_installing' : 'ui_checking')
    : u.error ? t(u.error === 'cancelled' ? 'auth_cancelled' : 'ui_update_' + u.error)
    : available ? t('update_available') + ' ' + escapeHTML(u.version) + ' · ' + t('ui_update_signed')
    : u.status ? t('ui_update_' + u.status) : 'v' + escapeHTML(app.config.version);
  const get = (kind, label) => button('update:' + kind, label, {off, primary: ['arch', 'install'].includes(kind)});
  const primary = u.native ? get('install', t('ui_update_install')) : get('arch', t('ui_update_arch'));
  return section(t('ui_updates'), panel(
    row('GitHub Releases', status, button('update:check', t('ui_update_check'), {off: off || done, glyph: 'refresh'})) +
    row(t('ui_update_auto'), t('ui_update_hint'), toggle('updateAuto', t('ui_update_auto'), app.config.updateAuto, off))
  ) + (available ? `<div class="actions updateActions">${get('notes', t('ui_update_notes'))}${get('source', t('ui_update_source'))}${primary}</div>` : '') +
    (!u.error && u.saved ? note(t('ui_update_saved') + ' · ~/Downloads/xmg-neo-e20-control-center-' + escapeHTML(u.version) +
        (u.saved === 'arch' ? '-arch-x86_64.tar.gz' : '-source.tar.gz')) : ''));
}
