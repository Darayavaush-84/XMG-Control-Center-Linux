//! Window-only telemetry. Automatic mode only needs metrics::Meter and does
//! not create a display monitor, a thermal polling loop or an EC sampler.
use crate::{
    battery::{read_battery, Battery},
    driver_stats::DriverStats,
    i18n as tr,
    metrics::{uptime, Meter, Sample},
    platform::read_trim,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "controller_frame.rs"]
mod controller_frame;

#[derive(serde::Serialize, Clone)]
pub struct Disk {
    pub name: String,
    pub size_gb: f32,
    pub temp: Option<f32>,
}

struct Hardware {
    at: Option<Duration>,
    on_ac: Option<bool>,
    limits: Option<crate::e20::Limits>,
    controller: crate::e20::Controller,
    trial: Option<crate::advanced::Trial>,
    curve_event: Option<crate::advanced::CurveEvent>,
    stats: Option<DriverStats>,
    fans: Vec<(String, u32)>,
}
impl Hardware {
    fn read() -> Self {
        let at = uptime();
        let before = (read_ac(), crate::e20::Limits::read());
        let mut frame = controller_frame::Frame::read(before.0, before.1);
        let after = (read_ac(), crate::e20::Limits::read());
        let limits = frame.validate_power(before, after);
        frame.retain_recovery(crate::advanced::Trial::read);
        if frame.event.is_none() && frame.trial == Some(crate::advanced::Trial::Recovering) {
            frame.event = crate::advanced::CurveEvent::read().filter(|e| {
                crate::e20::uptime_seconds()
                    .is_some_and(|now| e.consistent(now, crate::advanced::Trial::Recovering))
            });
        }
        Self {
            at,
            controller: frame.controller,
            trial: frame.trial,
            curve_event: frame.event,
            stats: DriverStats::read(),
            fans: frame.fans,
            on_ac: after.0,
            limits,
        }
    }

    fn listen() -> Arc<Mutex<Option<Self>>> {
        let latest = Arc::new(Mutex::new(None));
        let active = Arc::downgrade(&latest);
        let _ = std::thread::Builder::new()
            .name("xmg-controller".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_secs(2));
                if active.strong_count() == 0 {
                    break;
                }
                let sample = Self::read();
                let Some(slot) = active.upgrade() else {
                    break;
                };
                let Ok(mut slot) = slot.lock() else {
                    break;
                };
                // The UI can stall during a dialog. Never queue older samples.
                *slot = Some(sample);
            });
        latest
    }
}

pub struct Monitor {
    thermal_watch: Option<crate::thermal::Watch>,
    pub thermal: crate::thermal::Summary,
    pub controller: crate::e20::Controller,
    pub trial: Option<crate::advanced::Trial>,
    pub curve_event: Option<crate::advanced::CurveEvent>,
    pub stats: Option<DriverStats>,
    hardware: Arc<Mutex<Option<Hardware>>>,
    sampled: Option<Duration>,
    last: Option<Duration>,
    meter: Meter,
    pub sample: Sample,
    prev_net: Option<Network>,
    pub cpu_name: String,
    pub cpu_temp: Option<f32>,
    pub mem_total_gb: Option<f32>,
    pub mem_used_gb: Option<f32>,
    pub net_down_kbs: Option<f32>,
    pub net_up_kbs: Option<f32>,
    pub battery: Battery,
    pub on_ac: Option<bool>,
    pub limits: Option<crate::e20::Limits>,
    pub disks: Vec<Disk>,
    pub fans_rpm: Vec<(String, u32)>,
    pub kernel: String,
    pub model: String,
}

fn fresh(now: Option<Duration>, at: Option<Duration>, seconds: u64) -> bool {
    now.zip(at)
        .and_then(|(end, start)| end.checked_sub(start))
        .is_some_and(|age| age < Duration::from_secs(seconds))
}

impl Monitor {
    pub fn new() -> Self {
        let cpu_name = fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| Some(l.split_once(':')?.1.trim().to_owned()))
            })
            .unwrap_or_else(|| tr::cpu().into());
        let model = read_trim(Path::new("/sys/class/dmi/id/product_name")).unwrap_or_default();
        // WMI can take hundreds of milliseconds. Only the initial sample is
        // synchronous so --diagnose obtains a complete report immediately.
        let first = Hardware::read();
        let mut m = Self {
            thermal_watch: crate::thermal::Watch::start(),
            thermal: crate::thermal::Summary::default(),
            controller: first.controller,
            trial: first.trial,
            curve_event: first.curve_event,
            stats: first.stats,
            sampled: first.at,
            hardware: Hardware::listen(),
            last: None,
            meter: Meter::default(),
            sample: Sample::default(),
            prev_net: None,
            cpu_name,
            cpu_temp: None,
            mem_total_gb: None,
            mem_used_gb: None,
            net_down_kbs: None,
            net_up_kbs: None,
            battery: Battery::default(),
            on_ac: first.on_ac,
            limits: first.limits,
            disks: read_disks(),
            fans_rpm: first.fans,
            kernel: read_trim(Path::new("/proc/sys/kernel/osrelease")).unwrap_or_default(),
            model,
        };
        m.tick();
        m
    }

    pub fn tick(&mut self) {
        if !fresh(uptime(), self.last, 1) {
            self.refresh();
        }
        if let Some(sample) = self.hardware.lock().ok().and_then(|mut slot| slot.take()) {
            self.sampled = sample.at;
            self.on_ac = sample.on_ac;
            self.limits = sample.limits;
            self.controller = sample.controller;
            self.trial = sample.trial;
            self.curve_event = sample.curve_event;
            self.stats = sample.stats;
            self.fans_rpm = sample.fans;
        }
        if !fresh(uptime(), self.sampled, 5) {
            self.controller = crate::e20::Controller::Unavailable;
            self.trial = None;
            self.curve_event = None;
            self.stats = None;
            self.fans_rpm.clear();
            self.on_ac = None;
            self.limits = None;
        }
    }

    fn refresh(&mut self) {
        self.last = uptime();
        (self.mem_used_gb, self.mem_total_gb) = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|v| memory(&v))
            .unzip();
        let network = fs::read_to_string("/proc/net/dev")
            .ok()
            .and_then(|v| Network::parse(&v, uptime()?));
        (self.net_down_kbs, self.net_up_kbs) = network
            .as_ref()
            .and_then(|n| n.rates(self.prev_net.as_ref()?))
            .unzip();
        self.prev_net = network;
        self.battery = read_battery();
        for d in &mut self.disks {
            d.temp = disk_temp(&d.name);
        }
        self.sample = self.meter.view();
        self.thermal = self
            .thermal_watch
            .as_ref()
            .map(crate::thermal::Watch::summary)
            .unwrap_or_default();
        self.cpu_temp = self.thermal.current.or(self.sample.load.cpu_temp);
    }
}

fn memory(text: &str) -> Option<(f32, f32)> {
    let get = |key: &str| {
        let mut fields = text
            .lines()
            .find(|l| l.starts_with(key))?
            .split_ascii_whitespace();
        let kb = fields.nth(1)?.parse::<u64>().ok()?;
        (fields.next()? == "kB").then_some(kb)
    };
    let total = get("MemTotal:")?;
    let used = total.checked_sub(get("MemAvailable:")?)?;
    (total > 0).then_some((used as f32 / 1048576.0, total as f32 / 1048576.0))
}

struct Network {
    time: Duration,
    counters: BTreeMap<String, (u64, u64)>,
}
impl Network {
    fn parse(text: &str, time: Duration) -> Option<Self> {
        let mut counters = BTreeMap::new();
        for line in text.lines().skip(2) {
            let (iface, rest) = line.split_once(':')?;
            let iface = iface.trim();
            if iface == "lo"
                || ["docker", "veth", "br-"]
                    .iter()
                    .any(|name| iface.starts_with(name))
            {
                continue;
            }
            let mut fields = rest.split_ascii_whitespace();
            let rx = fields.next()?.parse().ok()?;
            let tx = fields.nth(7)?.parse().ok()?;
            counters.insert(iface.to_owned(), (rx, tx));
        }
        (!counters.is_empty()).then_some(Self { time, counters })
    }
    fn rates(&self, prev: &Self) -> Option<(f32, f32)> {
        let dt = self.time.checked_sub(prev.time)?;
        if dt.is_zero() || dt > Duration::from_secs(8) || self.counters.len() != prev.counters.len()
        {
            return None;
        }
        let (mut down, mut up) = (0u64, 0u64);
        for (name, &(rx, tx)) in &self.counters {
            let &(r, t) = prev.counters.get(name)?;
            down = down.checked_add(rx.checked_sub(r)?)?;
            up = up.checked_add(tx.checked_sub(t)?)?;
        }
        let scale = dt.as_secs_f32() * 1024.0;
        Some((down as f32 / scale, up as f32 / scale))
    }
}
fn hwmon_dirs() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/class/hwmon") {
        for e in rd.flatten() {
            let p = e.path();
            let name = read_trim(&p.join("name")).unwrap_or_default();
            out.push((name, p));
        }
    }
    out
}

fn read_fans(skip_e20: bool) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for (name, p) in hwmon_dirs() {
        // Querying the GPU driver through hwmon could wake a sleeping GPU.
        if (skip_e20 && name == "xmge20") || name.starts_with("nvidia") || name == "nouveau" {
            continue;
        }
        for i in 1..=4 {
            if let Some(v) =
                read_trim(&p.join(format!("fan{i}_input"))).and_then(|v| v.parse::<u32>().ok())
            {
                let label = read_trim(&p.join(format!("fan{i}_label")))
                    .unwrap_or_else(|| format!("{name} {i}"));
                out.push((label, v));
            }
        }
    }
    out
}

fn read_ac() -> Option<bool> {
    for e in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        if read_trim(&e.path().join("type")).as_deref() == Some("Mains") {
            return match read_trim(&e.path().join("online"))?.as_str() {
                "0" => Some(false),
                "1" => Some(true),
                _ => None,
            };
        }
    }
    None
}

fn read_disks() -> Vec<Disk> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/block") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("loop")
                || name.starts_with("ram")
                || name.starts_with("zram")
                || name.starts_with("dm-")
            {
                continue;
            }
            let sectors = read_trim(&e.path().join("size"))
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
            if sectors <= 0.0 {
                continue;
            }
            out.push(Disk {
                name,
                size_gb: (sectors * 512.0 / 1e9) as f32,
                temp: None,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn disk_temp(name: &str) -> Option<f32> {
    let base = Path::new("/sys/block").join(name).join("device");
    if let Ok(entries) = fs::read_dir(&base) {
        for entry in entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("hwmon"))
        {
            if let Some(v) =
                read_trim(&entry.path().join("temp1_input")).and_then(|v| v.parse::<f32>().ok())
            {
                return Some(v / 1000.0);
            }
        }
    }
    let dirs = [base.join("hwmon"), base.join("device/hwmon")];
    for d in dirs {
        if let Ok(rd) = fs::read_dir(d) {
            for e in rd.flatten() {
                if let Some(v) =
                    read_trim(&e.path().join("temp1_input")).and_then(|v| v.parse::<f32>().ok())
                {
                    return Some(v / 1000.0);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurement_age_includes_suspend_and_rejects_missing_or_backwards_clock() {
        let t = |n| Some(Duration::from_secs(n));
        assert!(fresh(t(4), t(0), 5));
        assert!(!fresh(t(5), t(0), 5));
        assert!(!fresh(t(60), t(0), 5));
        assert!(!fresh(t(4), t(5), 5));
        assert!(!fresh(None, t(5), 5));
        assert!(!fresh(t(5), None, 5));
    }
    #[test]
    fn network_has_a_real_baseline_and_resets_after_interface_or_time_changes() {
        let sample = |t, name, down, up| {
            Network::parse(&format!("first\nsecond\nlo: 88 0 0 0 0 0 0 0 145\n {name}: {down} 1 0 0 0 0 0 0 {up} 1 0 0 0 0 0 0"),Duration::from_secs(t)).unwrap()
        };
        let prev = sample(2, "eth0", 100, 500);
        assert_eq!(sample(4, "eth0", 4196, 2548).rates(&prev), Some((2., 1.)));
        for current in [
            sample(5, "wlan0", 100, 500),
            sample(5, "eth0", 90, 510),
            sample(5, "eth0", 120, 0),
            sample(2, "eth0", 200, 555),
            sample(25, "eth0", 0, 555),
        ] {
            assert_eq!(current.rates(&prev), None);
        }
        assert!(Network::parse("first\nsecond\neth0: 0 0 bad", Duration::ZERO).is_none());
    }
    #[test]
    fn false_full_memory_is_not_inferred_from_missing_available() {
        assert_eq!(
            memory("MemTotal: 1048576 kB\nMemAvailable: 524288 kB"),
            Some((0.5, 1.0))
        );
        for text in [
            "",
            "MemTotal: 1024 kB",
            "MemTotal: 4 kB\nMemAvailable: 5 kB",
            "MemTotal: 15 MB\nMemAvailable: 4 kB",
        ] {
            assert_eq!(memory(text), None);
        }
    }
}
