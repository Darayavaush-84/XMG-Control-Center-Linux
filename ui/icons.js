// Small single-stroke pictograms. Each icon inherits the control's colour.
const glyphs = {
  globe:
    '<circle cx="12" cy="12" r="9.5"/><ellipse cx="12" cy="12" rx="4" ry="9.5"/><path d="M2.5 12h19M4 6.8q8 3 16 0M4 17.2q8-3 16 0"/>',
  overview:
    '<rect x="3" y="3" width="7" height="8" rx="1.5"/><rect x="14" y="3" width="7" height="5" rx="1.5"/><rect x="3" y="15" width="7" height="6" rx="1.5"/><rect x="14" y="12" width="7" height="9" rx="1.5"/>',
  performance:
    '<path d="M3.3 18a10 10 0 1 1 17.4 0zM12 14l5-6M5 12h1m6-7v1m-5 2 .7.7M18 12h1"/><circle cx="12" cy="14" r="1"/>',
  fan: '<circle cx="12" cy="12" r="2"/><path d="M10 10C7 3 12 1 16 3c3 2-1 4-2 7M14 10c7-3 9 2 7 6-2 3-4-1-7-2M14 14c3 7-2 9-6 7-3-2 1-4 2-7M10 14c-7 3-9-2-7-6 2-3 4 1 7 2"/>',
  lighting: '<path d="M8 16c0-3-3-3-3-8a7 7 0 0 1 14 0c0 5-3 5-3 8M9 19h6m-5 3h4M10 9l2 2 2-2m-2 2v5"/>',
  power: '<path d="M13.5 2 4 14h7l-.5 8L20 9h-7z"/>',
  battery: '<rect x="2" y="6" width="17" height="12" rx="2.5"/><path d="M22 10v4M6 10v4m4-4v4m4-4v4"/>',
  system: '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8m-4-4v4M5 10h3l2-4 3 8 2-4h4"/>',
  settings:
    '<circle cx="12" cy="12" r="3.3"/><path d="m9 4 .8-2h4.4l.8 2 2 .9 2-.8 2.2 3.8-1.6 1.8v4.6l1.6 1.8-2.2 3.8-2-.8-2 .9-.8 2H9.8L9 20l-2-.9-2 .8-2.2-3.8 1.6-1.8V9.7L2.8 7.9 5 4.1l2 .8z"/>',
  cpu: '<rect x="5" y="5" width="14" height="14" rx="2.5"/><rect x="9" y="9" width="6" height="6" rx=".7"/><path d="M8 2v3m4-3v3m4-3v3M8 19v3m4-3v3m4-3v3M2 8h3m-3 4h3m-3 4h3m14-8h3m-3 4h3m-3 4h3"/>',
  gpu: '<rect x="3" y="6" width="19" height="12" rx="1.8"/><path d="M3 4H1m2 2v14m6-2v2h8v-2m-3-8h5m-5 4h5"/><circle cx="8.5" cy="12" r="3"/>',
  ram: '<rect x="2" y="6" width="20" height="12" rx="1.8"/><path d="M6 10v4m4-4v4m4-4v4m4-4v4M6 18v2m4-2v2m4-2v2m4-2v2"/>',
  plug: '<path d="M8 2v6m8-6v6M4 8h16M6 8v3a6 6 0 1 0 12 0V8m-6 9v5"/>',
  down: '<path d="m7 10 5 5 5-5"/>',
  next: '<path d="m9 5 7 7-7 7"/>',
  back: '<path d="m14 5-7 7 7 7"/>',
  close: '<path d="m6 6 12 12M6 18 18 6"/>',
  refresh: '<path d="M20 5v5h-5m5 0A8 8 0 1 0 19 17"/>',
  balanced:
    '<path d="M12 3v17m-4 1h8M3 7l18-2M6 7l-4 8a5 5 0 0 0 8 0zm12-1-4 8a5 5 0 0 0 8 0zM2 15h8m4-1h8"/>',
  overboost:
    '<path d="M9 16c-1-6 5-13 12-13 0 7-7 13-13 12zM9 11H3l4-4h5m1 8v6l4-4v-5M4 17l-2 5 5-2"/><circle cx="16" cy="8" r="1.5"/>',
  keyboard:
    '<rect x="1.5" y="5" width="21" height="14" rx="2"/><path d="M5 9h.1M8.5 9h.1M12 9h.1M15.5 9h.1M19 9h.1M5 12h.1M8.5 12h.1M12 12h.1M15.5 12h.1M19 12h.1M8 15h8"/>',
  sun: '<circle cx="12" cy="12" r="4.3"/><path d="M12 1v3m0 16v3M1 12h3m16 0h3M4.2 4.2l2.2 2.2m11.2 11.2 2.2 2.2M4.2 19.8l2.2-2.2M17.6 6.4l2.2-2.2"/>',
  moon: '<path d="M20 15a9 9 0 0 1-11-12 9.5 9.5 0 1 0 11 12z"/>',
  check: '<path d="m4 12 5 5L20 6"/>',
  add: '<path d="M5 12h14M12 5v14"/>',
  minus: '<path d="M5 12h14"/>',
  info: '<circle cx="12" cy="12" r="9.5"/><path d="M12 11v5m0-9v.4"/>',
  lock: '<rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3m-4 4v3"/>',
  bar: '<path d="m3 8 2 6h14l2-6zM7 17l-1 2m6-2v2m5-2 1 2"/>',
  chart: '<path d="M3 4v16h18M6 15l4-6 4 3 6-8"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 6v6l4 2"/>',
  drive:
    '<path d="m2 13 3-8h14l3 8"/><rect x="2" y="13" width="20" height="6" rx="2"/><path d="M6 16h.1M10 16h.1"/>',
  wifi: '<path d="M2 8a15 15 0 0 1 20 0M5 12a11 11 0 0 1 14 0M8 16a6.5 6.5 0 0 1 8 0M12 20h.1"/>',
  waveform: '<path d="M2 13h5l3-9 4 16 3-7h5"/>',
  laptop: '<path d="M4 16V5q0-1 1-1h14q1 0 1 1v11M4 16h16l2 3H2z"/>',
  screen: '<rect x="2" y="3.5" width="20" height="14" rx="2"/><path d="M8 21h8m-4-3v3"/>',
};
function icon(name, size = 20) {
  return `<svg aria-hidden="true" class="icon" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">${glyphs[name]}</svg>`;
}
const brand =
  '<svg aria-hidden="true" width="36" height="32" viewBox="0 0 94 74"><defs><linearGradient id="brand" x2="1" y2=".6"><stop stop-color="#98eaff"/><stop offset="1" stop-color="#3b9eff"/></linearGradient></defs><path fill="url(#brand)" d="M0 2h27l21 26L69 2h25L61 42l25 30H60L0 2Zm0 70 27-32 12 15-14 17Z"/></svg>';
