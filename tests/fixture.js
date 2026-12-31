// In-memory hardware fixture loaded only by the browser tests.
const fixture = (() => {
  const limits = {
    Balanced: ['35 W', '60 W'],
    Enthusiast: ['55 W', '80 W'],
    Overboost: ['120 W', '120 W'],
  };
  let step = 0,
    stopAt = 0,
    driverBoost = false,
    trialPoints = null;
  let nextId = 1,
    revision = 0,
    automaticRevision = 0;
  const rules = {
    medium: 20,
    high: 65,
    low: 12,
    release: 35,
    gpu: 65,
    rise: 6,
    boost: 12,
    boostFromMiddle: 8,
    fall: 40,
    idle: 60,
  };
  const settings = {
    fanPreset: { revision: 'f0', points: null },
    custom: [],
    customRevision: 'p0',
    customInvalid: false,
    automatic: {
      battery: false,
      owner: true,
      enabled: false,
      persisted: false,
      status: '',
      revision: 'a0',
      rules: copy(rules),
      defaults: copy(rules),
    },
    active: 'balanced',
    profiles: linuxModes,
    turbo: 4500,
    boot: { profile: null, limit: null },
    bootSupported: true,
    savedLimit: null,
    sync: false,
    supplySupported: true,
    supply: { enabled: false, plugged: 'balanced', battery: 'power-saver' },
    advanced: true,
    panel: 75,
    keyboard: {
      keepawake: 'off',
      batteryRestore: false,
      present: true,
      backend: 'hidraw',
      busy: false,
      canPower: true,
      canDim: true,
      max: 50,
      level: 36,
      on: true,
      mode: 3,
      effect: [5, 0, 1],
      savedRgb: null,
    },
    bar: {
      on: true,
      effect: 'Fixed',
      rgb: [0, 20, 36],
      control: { value: 1, supported: true },
      canPower: true,
    },
    login: {
      options: {
        enabled: false,
        keyboard: true,
        bar: true,
        screen: true,
        xmg: true,
        linux: true,
        turbo: false,
      },
    },
  };
  const hw = { batteryProfiles: true, mode: 'Balanced', fan: 'auto', status: 'ready', writable: true, trial: { status: 'idle' } };
  const source = {
    model: 'XMG NEO (CML/E20)',
    board: 'GMxMPxW',
    bios: 'N.1.06',
    ec: '1.18',
    kernel: '7.3.9-1-cachyos',
    driver: '0.4.0',
    localProfiles: true,
    uptime: 7854,
    ac: true,
    controller: hw,
    cpu: {
      name: 'Intel(R) Core(TM) i7-10875H CPU @ 2.30GHz',
      cores: 16,
      peak: 72,
      events: 0,
      throttleMs: 260,
      windowMs: 60000,
      power: 17.2,
      powerAverage5s: 16.5,
      powerPeak: 31.2,
      thread: 44,
      frequency: 70,
    },
    gpu: {
      name: 'NVIDIA GeForce RTX 2070 SUPER',
      clock_core: 1215,
      clock_mem: 5500,
      power: 21.4,
      limit: 115,
      state: 'active',
      rtd3: 'disabled',
      dynamicBoostSupported: true,
      average5s: 42,
      peak: 55,
      powerPeak: 33,
      powerAverage5s: 19.2,
    },
    memory: { used: 10.4, total: 31.2 },
    network: { down: 782, up: 121 },
    disks: [{ name: 'nvme0n1', size_gb: 1024, temp: 41 }],
    battery: {
      percent: 96,
      status: 'Charging',
      capacity: '83,5 / 93,5 Wh',
      health: 89.3,
      power: 9.54,
      powerDerived: false,
      chargeLimit: null,
      time: '0 h 21 min',
      estimate: 'Time to 100%',
      readings: [
        ['Capacity', '80.16 Wh'],
        ['Power', '9.54 W'],
        ['Voltage', '16.42 V'],
        ['Current', '0.58 A'],
        ['Wear', '10.7%'],
        ['Cycles', '132'],
      ],
    },
    fans: [2120, 1860],
    allFans: [],
  };
  function sample() {
    const n = ++step;
    const wave = (a, b) => Math.sin(n * a) + Math.cos(n * b) + Math.sin(n * 2.7 + a) * 0.8;
    const load = modes.indexOf(hw.mode);
    source.limits = source.ac ? limits[hw.mode] : ['50 W', '50 W'];
    hw.batteryReady = !source.ac && hw.batteryProfiles;
    source.cpu.average5s = 47;
    source.cpu.temp = Math.round(52 + wave(0.32, 0.68) * 2.5 + load * 3);
    source.cpu.clock = 2870 + Math.round(wave(0.14, 0.79) * 350);
    source.cpu.util = Math.round(18 + wave(0.1, 1.8) * 5);
    source.gpu.temp = Math.round(43 + wave(0.22, 0.85) * 1.8 + load * 2);
    source.gpu.util = Math.round(9 + wave(0.47, 0.32) * 3);
    source.memory.used = 10.4 + wave(0.18, 0.67) * 0.22;
    const seconds = Math.max(0, Math.ceil((stopAt - Date.now()) / 1000));
    hw.fan = seconds ? 'curve' : driverBoost ? 'boost' : 'auto';
    hw.estimate = source.ac ? hw.mode : null;
    hw.trial = seconds ? { status: 'active', seconds, points: trialPoints } : { status: 'idle' };
    hw.profiles = hw.fan === 'auto' && (source.ac || hw.batteryReady) ? modes.filter((v) => v !== hw.mode) : [];
    hw.canTest = source.ac && hw.fan === 'auto' && hw.mode === 'Balanced';
    hw.canStop = seconds > 0;
    hw.canStyle = source.ac && hw.fan === 'auto';
    hw.auto = driverBoost && !seconds;
    source.fans = driverBoost
      ? [5050, 5100]
      : [2140 + Math.round(wave(0.23, 0.18) * 85), 1850 + Math.round(wave(0.36, 0.09) * 100)];
    return copy(source);
  }
  function controls() {
    return copy(settings);
  }
  function apply(change) {
    const k = settings.keyboard;
    switch (change.kind) {
      case 'editPreset': {
        if (settings.customRevision !== change.revision) throw Error('Stale preset');
        const index = settings.custom.findIndex((it) => it.id === change.id);
        if (change.id == null && change.value)
          settings.custom.push({ id: nextId++, preset: copy(change.value) });
        else if (index < 0) throw Error('Missing preset');
        else if (change.value) settings.custom[index].preset = copy(change.value);
        else settings.custom.splice(index, 1);
        settings.customRevision = 'p' + ++revision;
        break;
      }
      case 'preset': {
        if (settings.customRevision !== change.revision) throw Error('Stale preset');
        const p = settings.custom.find((it) => it.id === change.id)?.preset;
        if (!p) throw Error('Missing preset');
        if (p.xmg) hw.mode = p.xmg;
        if (p.linux) settings.active = p.linux;
        if (p.turbo) settings.turbo = p.turbo;
        if (p.screen) settings.panel = p.screen;
        if (p.keyboard != null) {
          k.level = p.keyboard;
          k.on = k.level > 0;
        }
        if (p.bar != null) settings.bar.on = p.bar;
        if (p.xmg || p.linux) settings.automatic.enabled = settings.automatic.persisted = false;
        break;
      }
      case 'automaticBattery':
      case 'automaticRules':
      case 'toggleAutomatic': {
        const a = settings.automatic;
        if (a.revision !== change.revision) throw Error('Stale rules');
        if (change.kind === 'toggleAutomatic') a.enabled = a.persisted = change.enabled;
        else if (change.kind === 'automaticBattery') a.battery = change.enabled;
        else a.rules = copy(change.rules);
        a.revision = 'a' + ++automaticRevision;
        break;
      }
      case 'profile':
        settings.automatic.enabled = settings.automatic.persisted = false;
        hw.mode = change.target;
        if (settings.sync) settings.active = hw.mode === 'Overboost' ? 'performance' : 'balanced';
        break;
      case 'automatic':
        driverBoost = false;
        break;
      case 'display':
        settings.panel = change.percent;
        if (!change.adjusting && settings.login.options.enabled && settings.login.options.screen) {
          settings.login.screen = change.percent;
        }
        break;
      case 'linux':
        settings.automatic.enabled = settings.automatic.persisted = false;
        settings.active = change.profile;
        break;
      case 'turbo':
        settings.turbo = change.target;
        break;
      case 'sync':
        settings.sync = change.enabled;
        break;
      case 'boot':
        settings.boot = { profile: change.profile, limit: change.limit };
        break;
      case 'login':
        settings.login.options = copy(change.options);
        settings.login.keyboard = { Level: k.level };
        settings.login.linux = settings.active;
        settings.login.screen = settings.panel;
        settings.login.turbo = settings.turbo;
        settings.login.bar = settings.bar.on;
        settings.login.xmg = hw.mode;
        break;
      case 'supply':
        settings.supply = { enabled: change.enabled, plugged: change.plugged, battery: change.battery };
        break;
      case 'keyboardBattery':
        k.batteryRestore = change.enabled;
        break;
      case 'keyboardKeepawake':
        k.keepawake = change.enabled ? 'on' : 'off';
        break;
      case 'keyboardPower':
        k.on = change.on;
        if (!k.on) k.level = 0;
        break;
      case 'brightness':
        k.on = true;
        k.level = change.level;
        break;
      case 'color':
        k.on = true;
        k.level = change.level;
        k.mode = 51;
        k.savedRgb = change.rgb;
        break;
      case 'effect':
        k.on = true;
        k.level = change.level;
        k.mode = change.mode;
        k.effect = [change.speed, change.color, change.direction];
        break;
      case 'barPower':
        settings.bar.on = change.on;
        break;
      case 'barStyle':
        settings.bar.on = true;
        settings.bar.effect = change.bar.rainbow ? 'Sequence' : 'Fixed';
        settings.bar.rgb = copy(change.bar.rgb);
        break;
      case 'storeFanPreset':
        if (change.revision !== settings.fanPreset?.revision) throw Error('stale preset');
        settings.fanPreset = { revision: change.revision + '+', points: [...curvePoints(change.curve)] };
        break;
      case 'testCurve':
        stopAt = Date.now() + 30000;
        trialPoints = curvePoints(change.curve);
        break;
      case 'stopCurve':
        stopAt = 0;
        break;
      case 'appearance':
        break;
      default:
        throw Error(change.kind);
    }
    settings.savedLimit =
      settings.login.options.enabled && settings.login.options.turbo ? settings.turbo : null;
    return t(
      'Anteprima aggiornata. Nessuna modifica al notebook.',
      'Preview updated. The notebook is unchanged.',
    );
  }
  function inspect(what) {
    if (what === 'gpu') return { powerdFailed: true };
    if (what === 'check')
      return {
        ready: hw.canTest,
        label: hw.canTest
          ? t('Condizioni simulate idonee alla prova.', 'Simulated preflight passed.')
          : t('Serve il profilo Balanced.', 'Balanced profile required.'),
      };
    if (what === 'battery')
      return {
        summary: 'EC  8350 / 9350   (89.3%)    CYCN  132',
        note: t('Contatore del controller.', 'Controller counter.'),
        difference: '0,0 pp',
      };
    return {
      selection: ['5B9F', hw.mode],
      degrees: [source.cpu.temp, source.gpu.temp],
      reason: t('Gestione automatica del controller.', 'Automatic controller mode.'),
      limit: t('Nessun limite secondario rilevato.', 'No secondary limit detected.'),
      data: {
        raw: [160, 32, 48][modes.indexOf(hw.mode)],
        family: 0x5b9f,
        variant: [1, 3, 4][modes.indexOf(hw.mode)],
        ac: true,
        steps: [1, 0],
        request: [60, 0],
        target: 60,
        rpm: source.fans,
        flags: 0,
        spinup: 0,
        cooldown: 0,
        pl: limits[hw.mode].map(parseFloat),
        startup: 0,
        power_wait: 0,
        gpu_misses: 0,
        gpu_skip: false,
        sensor_codes: [0, 0],
        limit_code: 0,
        caps: [0, 0],
      },
    };
  }
  return { sample, controls, apply, inspect,
    supply(ac, supported = true) { source.ac = ac; hw.batteryProfiles = supported; },
    simulateDriverBoost() { driverBoost = true; } };
})();
