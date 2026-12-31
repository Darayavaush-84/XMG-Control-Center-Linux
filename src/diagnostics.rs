//! Diagnostic information is kept separate from actionable hardware state.
use crate::{advanced, config, cooling, e20, i18n as tr, monitor, pack, platform, turbo};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

// Only the eight bytes of an ITE lighting feature report. Do not retain
// arbitrary stderr, device paths or input reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RejectedLighting {
    after_write: bool,
    bytes: [u8; 8],
}

static LAST_REJECTION: Mutex<Option<RejectedLighting>> = Mutex::new(None);

fn rejection_path() -> Option<PathBuf> {
    Some(
        crate::session::runtime()
            .ok()?
            .join("xmg-ite-rejected.json"),
    )
}

impl RejectedLighting {
    fn decode(data: &[u8]) -> Option<Self> {
        serde_json::from_slice(data).ok()
    }

    fn hex(self) -> String {
        self.bytes.map(|b| format!("{b:02X}")).join(" ")
    }

    fn save(self, path: &Path) {
        if let Ok(data) = serde_json::to_vec(&self) {
            let _ = config::save_at(path, &data);
        }
    }

    fn load(path: &Path) -> Option<Self> {
        Self::decode(&config::document(path).ok()??)
    }
}

pub(crate) fn record_ite_error(stderr: &[u8]) {
    let Some(report) = RejectedLighting::decode(stderr) else {
        return;
    };
    let Ok(mut last) = LAST_REJECTION.lock() else {
        return;
    };
    if *last == Some(report) {
        return;
    }
    *last = Some(report);
    // Read-only invocations may show a fresh error, but leave the session
    // record from login or the tray untouched.
    if std::env::args_os()
        .any(|a| a == "--diagnose" || a == "--check-restore" || a == "--screenshot")
    {
        return;
    }
    if let Some(path) = rejection_path() {
        report.save(&path);
    }
}

pub(crate) fn last_ite_error() -> Option<RejectedLighting> {
    (*LAST_REJECTION.lock().ok()?).or_else(|| RejectedLighting::load(&rejection_path()?))
}

pub(crate) fn report() {
    let module = platform::read_trim(std::path::Path::new("/sys/module/xmg_e20/version"));
    println!(
        "XMG Control Center {}    xmg_e20 {}",
        env!("CARGO_PKG_VERSION"),
        module.as_deref().unwrap_or_else(|| tr::na())
    );
    let mut m = monitor::Monitor::new();
    if let Some(s) = m.stats {
        let times = |pair: Option<[f64; 2]>| match pair {
            Some([avg, peak]) => tr::number(format!("{avg:.3} / {peak:.3} ms")),
            None => tr::na().into(),
        };
        println!("{}  {} / {}", tr::ui_wmi_io(), s.reads, s.writes);
        println!("{}  {}", tr::ui_wmi_errors(), s.errors);
        println!("{}  {}", tr::ui_wmi_time(), times(s.wire_ms));
        println!("{}  {}", tr::ui_wmi_wait(), times(s.wait_ms));
        println!("{}  {} / {}", tr::ui_wmi_retry(), s.retries, s.recoveries);
    }
    // One complete interval for RAPL. A single energy counter is not power.
    let first = std::time::Instant::now();
    let metric =
        |v: Option<f32>, unit: &str| v.map_or_else(|| tr::na().into(), |x| format!("{x:.0}{unit}"));
    println!(
        "{}  Linux {}  CPU {}  {} {}",
        m.model,
        m.kernel,
        metric(m.cpu_temp, " °C"),
        tr::battery(),
        metric(m.battery.percent, "%")
    );
    if let Some(count) = m.sample.logical_cpus {
        println!("{}  {count}", tr::ui_logical_cpus());
    }
    if let Some(cap) = m.battery.capacities {
        println!(
            "{}  {}    {}  {}",
            tr::battery_capacity(),
            cap.label(),
            tr::battery_health(),
            tr::number(format!("{:.1}%", cap.health()))
        );
    }
    if !m.battery.status.is_empty() {
        for (name, value) in m.battery.readings() {
            println!("{name}  {value}");
        }
        println!("{}  {}", m.battery.estimate_label(), m.battery.time_text());
        println!(
            "{}  {}",
            tr::charge_limit(),
            m.battery
                .charge_limit
                .map_or_else(|| tr::na().into(), |v| format!("{v}%"))
        );
    }
    if let Ok(pack) = pack::Pack::read() {
        println!("{}\n{}", pack.display(), pack.note());
        if let Some(delta) = m.battery.comparison(pack) {
            println!("{delta}");
        }
    }
    let thermal = cooling::Sample::read();
    if m.fans_rpm.is_empty() && thermal.is_err() {
        println!("{}", tr::no_rpm());
    }
    for (name, rpm) in &m.fans_rpm {
        println!("{}  {rpm} {}", tr::fan_label(name), tr::rpm());
    }
    let dmi = |key| {
        platform::read_trim(&std::path::Path::new("/sys/class/dmi/id").join(key))
            .unwrap_or_default()
    };
    let inferred = m
        .limits
        .and_then(|l| l.estimate(m.on_ac, &m.model, &dmi("board_name"), &dmi("bios_version")));
    if let Some(limits) = m.limits {
        let (pl1, pl2) = limits.watts();
        println!("{}  PL1 {pl1}  PL2 {pl2}", tr::limits());
    }
    match m.controller {
        e20::Controller::Absent => println!(
            "{}  {}",
            tr::no_driver(),
            inferred.map_or(tr::missing(), |m| m.label())
        ),
        e20::Controller::Initializing => println!("{}", tr::initializing()),
        e20::Controller::Unavailable => println!("{}", tr::suspended()),
        e20::Controller::Ready(h) => {
            let mode = h.mode.label();
            let fan = match h.fan {
                e20::Fan::Auto => tr::auto_fans(),
                e20::Fan::Boost => tr::boost_fans(),
                e20::Fan::External => tr::outside_fans(),
                e20::Fan::Curve => tr::curve_trial(),
            };
            let check = match inferred {
                Some(actual) if actual == h.mode => tr::consistent(),
                Some(_) => tr::inconsistent(),
                None => tr::no_comparison(),
            };
            let access = if h.writable && e20::local_profiles() {
                tr::local_access()
            } else if h.writable {
                tr::needs_auth()
            } else {
                tr::read_only()
            };
            println!(
                "{}  {mode}, {} {fan}, {} {check}, {} {access}",
                tr::controller(),
                tr::fan_state(),
                tr::limit_state(),
                tr::access_state()
            );
        }
    }
    match thermal {
        Ok(row) => println!("{}", row.describe()),
        Err(error) => println!("{}", error.label()),
    }
    let state = platform::State::read();
    if let Some(rejected) = last_ite_error() {
        let label = if rejected.after_write {
            tr::ui_ite_rejected_ack()
        } else {
            tr::ui_ite_rejected_read()
        };
        println!("{label}  {}", rejected.hex());
    }
    println!(
        "Turbo Boost  {}",
        state
            .turbo
            .map_or_else(|| tr::unavailable().to_owned(), turbo::label)
    );
    println!("{}  {}", tr::before_login(), state.boot.description());
    if let Some(trial) = m.trial {
        println!("{}  {}", tr::editor(), trial.label());
        if trial == advanced::Trial::Idle {
            let check = advanced::preflight().unwrap_or_else(cooling::Error::label);
            println!("{}  {check}", tr::fan_check());
        }
    }
    let supply = config::Supply::read();
    println!(
        "{}  {}  AC {}   {} {}",
        tr::supply_profiles(),
        if supply.enabled {
            tr::enabled()
        } else {
            tr::disabled()
        },
        supply.plugged,
        tr::battery(),
        supply.battery
    );
    if let Some(ctrl) = state.bar_control {
        println!(
            "{}  EC 0x{:02X}    RGB {}",
            tr::bar(),
            ctrl.value,
            if ctrl.supported {
                tr::enabled()
            } else {
                tr::bar_layout()
            }
        );
    }
    if let (Some(e20::BarEffect::Fixed), Some(rgb)) = (state.bar_effect, state.bar_rgb) {
        println!("{}  {}", tr::bar(), advanced::rgb_label(rgb));
    }
    println!(
        "{}  {}",
        tr::bar(),
        match state.lightbar {
            Some(true) if state.bar_effect.is_some() => state
                .bar_effect
                .map_or(tr::enabled(), e20::BarEffect::label),
            Some(true) => tr::enabled(),
            Some(false) => tr::disabled(),
            None => tr::state_unknown(),
        }
    );
    println!(
        "Linux  {}  {} {}  {} {}  {} {}",
        state.title(),
        tr::screen(),
        state
            .screen
            .map_or_else(|| tr::na().into(), |panel| format!("{}%", panel.percent)),
        tr::keyboard(),
        state.backend,
        tr::level(),
        state
            .ite_level
            .map_or_else(|| tr::na().into(), |level| level.to_string())
    );
    std::thread::sleep(std::time::Duration::from_millis(1100).saturating_sub(first.elapsed()));
    m.tick();
    if let Some(w) = m.sample.load.cpu_w {
        println!(
            "CPU  {}  {} W",
            tr::ui_measured_power(),
            tr::number(format!("{w:.1}"))
        );
    }
    if let (Some(t), Some(total)) = (m.thermal.throttle_ms, m.thermal.window_ms) {
        println!("{}  {t} ms / {total} ms", tr::ui_throttle_time());
    }
    if let Some(gpu) = &m.sample.gpu {
        if gpu.asleep {
            println!("{}", tr::gpu_asleep());
        } else {
            let show = |v: Option<f32>| {
                v.map_or_else(|| tr::na().into(), |n| tr::number(format!("{n:.1} W")))
            };
            println!(
                "GPU  {}  {}  {}  {}  {}",
                gpu.name,
                tr::ui_measured_power(),
                show(gpu.power),
                tr::ui_active_limit(),
                show(gpu.limit)
            );
            if let Some(supported) = gpu.dynamic_boost_supported {
                println!(
                    "{}  {}",
                    tr::ui_dynamic_support(),
                    if supported { tr::ui_yes() } else { tr::ui_no() }
                );
            }
            if crate::gpu::powerd_failure() == Some(true) {
                println!("{}", tr::ui_dynamic_error());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lighting_diagnostics_require_an_exact_report_and_stage() {
        for error in [
            "Device busy",
            r#"{"after_write":false,"bytes":[136,4,5,5,0,8,1]}"#,
            r#"{"after_write":false,"bytes":[136,4,5,5,0,8,1,0,0]}"#,
            r#"{"after_write":false,"bytes":[136,256,5,5,0,8,1,0]}"#,
            r#"{"after_write":0,"bytes":[136,4,5,5,0,8,1,0]}"#,
            r#"{"bytes":[136,4,5,5,0,8,1,0]}"#,
            r#"{"after_write":false,"bytes":[136,4,5,5,0,8,1,0],"path":"extra"}"#,
        ] {
            assert_eq!(RejectedLighting::decode(error.as_bytes()), None);
            record_ite_error(error.as_bytes());
        }
    }

    #[test]
    fn last_lighting_report_is_private_and_replaced_instead_of_appended() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = std::env::temp_dir().join(format!("xmg-ite-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("last.json");
        let first = RejectedLighting::decode(
            br#"{"after_write": false, "bytes": [136, 240, 5, 5, 0, 8, 1, 0]}"#,
        )
        .unwrap();
        assert_eq!(first.hex(), "88 F0 05 05 00 08 01 00");
        assert_eq!(RejectedLighting::load(&path), None);
        first.save(&path);
        assert_eq!(RejectedLighting::load(&path), Some(first));
        let second = RejectedLighting {
            after_write: true,
            bytes: [136, 0, 5, 5, 17, 8, 1, 0],
        };
        second.save(&path);
        assert_eq!(RejectedLighting::load(&path), Some(second));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
