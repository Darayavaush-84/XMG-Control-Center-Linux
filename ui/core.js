'use strict';
const byId = (id) => document.getElementById(id);
const copy = (value) => structuredClone(value);
const clamp = (n, low, high) => Math.min(high, Math.max(low, n));
const escapeHTML = (value) =>
  String(value ?? '—').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
const modes = ['Balanced', 'Enthusiast', 'Overboost'];
const linuxModes = ['power-saver', 'balanced', 'performance'];
const modeIcons = ['balanced', 'performance', 'overboost'];
const nav = {
  overview: ['overview', 'ui_overview'],
  performance: ['performance', 'performance'],
  cooling: ['fan', 'ui_cooling'],
  lighting: ['keyboard', 'ui_lighting'],
  energy: ['power', 'ui_power'],
  system: ['system', 'ui_system'],
  settings: ['settings', 'ui_settings'],
};
const pages = {
  performance: [
    ['performance', 'ui_xmg_profiles'],
    ['profiles', 'custom_profiles'],
    ['turbo', 'ui_turbo_boost'],
  ],
  cooling: [
    ['cooling', 'fans'],
    ['editor', 'editor'],
    ['curves', 'ui_factory_curves'],
  ],
  lighting: [
    ['lighting', 'ui_rgb_keyboard'],
    ['bar', 'ui_light_bar'],
  ],
  energy: [
    ['energy', 'ui_linux_profiles'],
    ['battery', 'battery'],
    ['diagnostics', 'ui_battery_details'],
  ],
  system: [
    ['system', 'ui_hardware'],
    ['ec', 'ui_ec_diagnostics'],
  ],
  settings: [
    ['settings', 'ui_general'],
    ['language', 'ui_language'],
    ['startup', 'ui_startup_and_login'],
  ],
};
const app = {
  page: 'overview',
  language: 'en',
  capture: false,
  config: null,
  tables: null,
  live: null,
  controls: null,
  history: [],
  busy: false,
  recovering: false,
  inspected: {},
  draft: {},
  errors: {},
  controlAt: 0,
  controlsPending: false,
  samplePending: false,
  updatePending: false,
  updateRevision: 0,
  updates: {},
};
const t = (key) =>
  app.config?.catalogs?.[app.language]?.messages[key] ?? app.config?.catalogs?.en?.messages[key] ?? key;
const formatters = new Map();
function number(v, digits = 0, unit = '') {
  if (!Number.isFinite(v)) return '—';
  const key = app.language + digits;
  if (!formatters.has(key))
    formatters.set(
      key,
      new Intl.NumberFormat(app.language, {
        minimumFractionDigits: digits,
        maximumFractionDigits: digits,
      }),
    );
  return formatters.get(key).format(v) + unit;
}
const degree = (value) => number(value, 0, ' °C');
const ghz = (mhz) => (mhz == null ? '—' : number(mhz / 1000, 1, ' GHz'));
const rpm = (value) => number(value, 0, ' ' + t('rpm'));
const percent = (value) => number(value, 0, '%');
const enabledText = (on) => (on == null ? '—' : on ? t('ui_on') : t('ui_off'));
const linuxName = (key) =>
  ({
    'power-saver': t('ui_power_saver'),
    balanced: t('balanced'),
    performance: t('performance'),
  })[key] || '—';
const disabled = (when) => (when ? 'disabled' : '');
const checked = (when) => (when ? 'checked' : '');
const blocked = () => app.busy || app.recovering || app.capture || !!app.errors.live || !!app.errors.controls;
const currentGroup = () =>
  Object.keys(pages).find((group) => pages[group].some(([id]) => id === app.page)) || 'overview';

function button(action, label, opts = {}) {
  const { primary, small, glyph, off, title, id } = opts;
  return `<button type="button" class="button ${primary ? 'primary' : ''} ${small ? 'small' : ''}"
    ${id ? `id="${id}"` : ''} data-do="${action}" ${disabled(off)}
    ${title ? `title="${escapeHTML(title)}"` : ''}>${glyph ? icon(glyph, 16) : ''}${label}</button>`;
}
function iconButton(action, glyph, label, off = false) {
  return `<button type="button" class="iconButton" data-do="${action}" title="${escapeHTML(label)}" aria-label="${escapeHTML(label)}" ${disabled(off)}>${icon(glyph, 18)}</button>`;
}
function link(page, label) {
  return `<button class="link" data-page="${page}">${label}${icon('next', 15)}</button>`;
}
function toggle(field, label, on, off = false) {
  return `<label class="switch"><input type="checkbox" role="switch" aria-label="${escapeHTML(label)}"
    data-field="${field}" ${checked(on)} ${disabled(off)}><span></span></label>`;
}
function select(field, label, value, options, off = false) {
  return `<span class="select"><select data-field="${field}" aria-label="${escapeHTML(label)}" ${disabled(off)}>
    ${options
      .map(
        ([
          key,
          text,
          unavailable,
        ]) => `<option value="${escapeHTML(key)}" ${String(key) === String(value) ? 'selected' : ''}
    ${disabled(unavailable)}>${escapeHTML(text)}</option>`,
      )
      .join('')}</select>${icon('down', 16)}</span>`;
}
function slider(field, label, value, low, high, off = false, suffix = '') {
  return `<div class="slider"><input type="range" min="${low}" max="${high}" value="${value}"
    aria-label="${escapeHTML(label)}" aria-valuetext="${value}${suffix}" data-field="${field}"
    style="--pct:${(100 * (value - low)) / Math.max(1, high - low)}%" ${disabled(off)}>
    <output>${value}${suffix}</output></div>`;
}
function segment(action, text, selected, off = false, glyph = '', title = '') {
  return `<button type="button" data-do="${action}" aria-pressed="${!!selected}" ${disabled(off)}
    ${title ? `title="${escapeHTML(title)}"` : ''}>${glyph ? icon(glyph, 18) : ''}${text}</button>`;
}
function segments(label, children, cls = '') {
  return `<div class="segments ${cls}" role="group" aria-label="${escapeHTML(label)}">${children}</div>`;
}
function section(title, content, action = '', cls = '') {
  return `<section class="section ${cls}"><div class="sectionTitle"><h2>${title}</h2>${action}</div>${content}</section>`;
}
function row(title, detail, control, glyph = '') {
  return `<div class="row">${glyph ? icon(glyph, 21) : ''}<div class="rowText"><h3>${title}</h3>
    ${detail ? `<p>${detail}</p>` : ''}</div><div class="rowAction">${control}</div></div>`;
}
function panel(content, cls = '') {
  return `<div class="panel ${cls}">${content}</div>`;
}
function note(text, tone = '') {
  return text ? `<p class="note ${tone}">${icon('info', 16)}<span>${text}</span></p>` : '';
}
function details(entries) {
  return `<dl class="details">${entries
    .map(([key, value]) => `<div><dt>${escapeHTML(key)}</dt><dd>${escapeHTML(value)}</dd></div>`)
    .join('')}</dl>`;
}
function badge(text, tone = '') {
  return `<span class="badge ${tone}">${text}</span>`;
}
function timeSince(stamp) {
  if (!stamp) return '—';
  const seconds = Math.max(0, Math.floor((Date.now() - stamp) / 1000));
  return seconds < 2 ? t('ui_now') : t('ui_seconds_ago').replace('{n}', seconds);
}

// Reconcile instead of replacing the controls on every sample. This keeps
// keyboard focus, native popups, pointer capture and scroll positions intact.
function patch(current, next) {
  if (
    current.nodeType !== next.nodeType ||
    current.nodeName !== next.nodeName ||
    (current.nodeType === 1 && current.getAttribute('data-key') !== next.getAttribute('data-key'))
  ) {
    current.replaceWith(next);
    return;
  }
  if (current.nodeType === 3) {
    if (current.data !== next.data) current.data = next.data;
    return;
  }
  if (current.nodeType !== 1) return;
  for (const attr of Array.from(current.attributes)) {
    if (!next.hasAttribute(attr.name)) current.removeAttribute(attr.name);
  }
  for (const attr of Array.from(next.attributes)) {
    if (current.getAttribute(attr.name) !== attr.value) current.setAttribute(attr.name, attr.value);
  }
  if (next.hasAttribute('data-static')) return;
  patchChildren(current, next);
  if (current instanceof HTMLInputElement) {
    if (current.type === 'checkbox') current.checked = next.checked;
    else if (current.value !== next.value && current.type !== 'color') current.value = next.value;
    else if (current.type === 'color' && current !== document.activeElement) current.value = next.value;
  }
  if (current instanceof HTMLSelectElement && current.value !== next.value) current.value = next.value;
}
function patchChildren(current, next) {
  const children = [...next.childNodes];
  while (current.childNodes.length > children.length) current.lastChild.remove();
  for (const [i, child] of children.entries()) {
    if (current.childNodes[i]) patch(current.childNodes[i], child);
    else current.append(child);
  }
}
function draw(id, html) {
  const dst = byId(id);
  if (dst._html === html) return;
  const template = document.createElement('template');
  template.innerHTML = html.trim();
  patchChildren(dst, template.content);
  dst._html = html;
}
