//! Two sampling rates: lightweight live data and explicit readings of the EC.
use crate::{
    advanced::{self, Command, Trial},
    cooling::{Curve, Family, Sensor},
    e20::{self, Controller, Fan, Mode, Request},
    monitor::Monitor,
    platform::read_trim,
    turbo,
};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Sensors {
    monitor: Mutex<Option<Monitor>>,
    paused: AtomicBool,
}

fn dmi(name: &str) -> Option<String> {
    read_trim(&Path::new("/sys/class/dmi/id").join(name))
}

fn rpm(fans: &[(String, u32)], number: u8) -> Option<u32> {
    let label = format!("Ventola {number}");
    fans.iter().find(|f| f.0 == label).map(|f| f.1)
}

// Allowed commands and the fallback estimate originate in the same Rust
// policy used for execution. Never interpret a missing controller as writable.
fn hardware(
    controller: Controller,
    estimate: Option<Mode>,
    trial: Option<Trial>,
    ac: bool,
    battery_ready: bool,
) -> Value {
    let reading = controller.reading();
    let status = match controller {
        Controller::Ready(_) => "ready",
        Controller::Absent => "absent",
        Controller::Unavailable => "unavailable",
        Controller::Initializing => "initializing",
    };
    let allowed: Vec<_> = Mode::ALL
        .into_iter()
        .filter(|&m| {
            controller.allows(
                Request::Profile(m),
                if battery_ready && !ac {
                    reading.map(|r| r.mode)
                } else {
                    estimate
                },
            )
        })
        .collect();
    let trial_state = match trial {
        Some(Trial::Idle) => json!({"status":"idle"}),
        Some(Trial::Active(seconds, points)) => {
            json!({"status":"active","seconds":seconds,"points":points})
        }
        Some(Trial::Recovering) => json!({"status":"recovering"}),
        None => Value::Null,
    };
    json!({
        "status":status, "mode":controller.display(estimate), "estimate":estimate,
        "writable":reading.is_some_and(|r| r.writable),
        "fan":reading.map(|r| match r.fan {
            Fan::Auto => "auto", Fan::Boost => "boost", Fan::External => "external", Fan::Curve => "curve"
        }),
        "profiles":allowed,
        "auto":controller.allows(Request::Auto,estimate),
        "trial":trial_state,
        "canTest":Command::Trial(advanced::DEFAULT).allowed(controller,estimate,trial,ac),
        "canStop":Command::Restore.allowed(controller,estimate,trial,ac),
        "canStyle":Command::Bar(advanced::Bar::default()).allowed(controller,estimate,trial,ac),
    })
}

impl Sensors {
    pub(super) fn pause(self: &Arc<Self>) {
        self.paused.store(true, Ordering::Release);
        let sensors = Arc::clone(self);
        // An in-flight hardware sample may still own the lock. Never block GTK.
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(mut monitor) = sensors.monitor.lock() {
                if sensors.paused.load(Ordering::Acquire) {
                    *monitor = None;
                }
            }
        });
    }

    pub(super) fn resume(&self) {
        self.paused.store(false, Ordering::Release);
    }

    fn sample(m: &mut Monitor) -> Value {
        m.tick();
        let board = dmi("board_name");
        let bios = dmi("bios_version");
        let estimate = m
            .limits
            .and_then(|l| l.estimate(m.on_ac, &m.model, board.as_deref()?, bios.as_deref()?));
        let b = &m.battery;
        let load = &m.sample.load;
        let driver = e20::loaded_version();
        let battery_ready =
            m.on_ac == Some(false) && e20::battery_limits(m.limits, driver.as_deref());
        let mut controller = hardware(
            m.controller,
            estimate,
            m.trial,
            m.on_ac == Some(true),
            battery_ready,
        );
        controller["batteryProfiles"] = json!(driver.as_deref() == Some(e20::DRIVER_VERSION));
        controller["batteryReady"] = json!(battery_ready);
        controller["curveEvent"] = json!(m.curve_event);
        controller["stats"] = json!(m.stats);
        let mut gpu = m.sample.gpu.clone();
        if let Some(card) = gpu.as_mut().filter(|v| v.asleep) {
            card.name = crate::i18n::gpu_asleep().into();
        }
        json!({
            "model":m.model, "board":board, "bios":bios,
            "ec":dmi("ec_firmware_release"), "kernel":m.kernel,
            "driver":driver,
            "localProfiles":e20::local_profiles(),
            "ac":m.on_ac, "uptime":e20::uptime_seconds(),
            "controller":controller,
            "limits":m.limits.map(|l| l.watts()),
            "cpu":{"name":m.cpu_name, "cores":m.sample.logical_cpus, "temp":m.cpu_temp, "average5s":m.thermal.average_5s,
                "util":m.sample.usage, "thread":load.thread, "frequency":load.frequency, "clock":load.mhz,
                "power":load.cpu_w, "powerAverage5s":m.sample.power_average_5s, "powerPeak":m.sample.power_peak,
                "peak":m.thermal.peak, "events":m.thermal.events,
                "throttleMs":m.thermal.throttle_ms, "windowMs":m.thermal.window_ms},
            "gpu":gpu,
            "memory":{"used":m.mem_used_gb, "total":m.mem_total_gb},
            "network":{"down":m.net_down_kbs, "up":m.net_up_kbs},
            "disks":m.disks, "allFans":m.fans_rpm, "fans":[rpm(&m.fans_rpm,1),rpm(&m.fans_rpm,2)],
            "battery":{"percent":b.percent, "status":b.status, "capacity":b.capacities.map(|c|c.label()),
                "health":b.capacities.map(|c|c.health()), "chargeLimit":b.charge_limit,
                "power":b.power_w, "powerDerived":b.power_derived, "cycles":b.cycles, "minutes":b.minutes,
                "time":b.time_text(), "estimate":b.estimate_label(), "readings":b.readings()},
        })
    }
}

#[tauri::command]
pub(super) async fn sample(
    updates: tauri::State<'_, Arc<super::updates::Updates>>,
    sensors: tauri::State<'_, Arc<Sensors>>,
    queue: tauri::State<'_, Arc<super::queue::Queue>>,
) -> Result<Value, String> {
    let updates = Arc::clone(&updates);
    let queue = Arc::clone(&queue);
    let sensors = Arc::clone(&sensors);
    tauri::async_runtime::spawn_blocking(move || {
        let mut monitor = sensors
            .monitor
            .lock()
            .map_err(|_| crate::i18n::read_failed().to_owned())?;
        if sensors.paused.load(Ordering::Acquire) {
            return Err(crate::i18n::wait().to_owned());
        }
        let mut sample = Sensors::sample(monitor.get_or_insert_with(Monitor::new));
        drop(monitor);
        sample["updates"] = updates.view();
        sample["automatic"] = queue.automatic.view();
        Ok(sample)
    })
    .await
    .map_err(|e| e.to_string())?
}

// Serialise the original firmware tables once. Mouse movement never touches
// the controller or starts a process.
pub(super) fn tables() -> Value {
    let mut families = json!({});
    for family in Family::ALL {
        let mut modes = json!({});
        for mode in Mode::ALL {
            modes[mode.label()] = json!([Sensor::Cpu, Sensor::Gpu].map(|sensor| {
                let c = Curve::get(family, mode, sensor);
                json!({"up":c.up,"down":c.down,"levels":c.levels,"second":c.second_transition(),"stop":sensor.trial_stop()})
            }));
        }
        families[family.label()] = modes;
    }
    json!({
        "families":families,"turbo":turbo::LEVELS,
        "presets":{"Silent":advanced::LOW,"Balanced":advanced::DEFAULT,"Fast":advanced::HIGH,"Enhanced":advanced::ENHANCED},
        "top":advanced::TOP,"rgbMax":advanced::RGB_MAX,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use e20::Reading;

    #[test]
    fn browser_test_tables_match_the_controller_model() {
        let expected = format!("const fixtureTables = {};\n", tables());
        assert_eq!(include_str!("../../tests/tables.js"), expected);
    }
    #[test]
    fn fan_numbers_are_independent_of_enumeration_and_language() {
        let fans = vec![
            ("Ventola 2".into(), 0),
            ("Other".into(), 123),
            ("Ventola 1".into(), 2055),
        ];
        assert_eq!(rpm(&fans, 1), Some(2055));
        assert_eq!(rpm(&fans, 2), Some(0));
        assert_eq!(rpm(&fans, 3), None);
    }

    #[test]
    fn estimate_and_access_remain_separate() {
        let mode = Mode::Balanced;
        let fallback = hardware(Controller::Absent, Some(mode), None, true, false);
        assert_eq!(fallback["mode"], "Balanced");
        assert_eq!(fallback["profiles"], json!([]));
        assert_eq!(fallback["canTest"], false);
        let ready = Controller::Ready(Reading {
            mode,
            fan: Fan::Auto,
            writable: true,
        });
        let hw = hardware(ready, Some(mode), Some(Trial::Idle), true, false);
        assert_eq!(hw["profiles"], json!(["Enthusiast", "Overboost"]));
        assert_eq!(hw["canTest"], true);
        assert!(hw.get("boost").is_none());
        let legacy = hardware(
            Controller::Ready(Reading {
                mode: Mode::Enthusiast,
                fan: Fan::Boost,
                writable: true,
            }),
            None,
            Some(Trial::Idle),
            false,
            false,
        );
        assert_eq!(legacy["fan"], "boost");
        assert_eq!(legacy["auto"], true);
        assert!(legacy.get("boost").is_none());
        let battery = hardware(ready, None, Some(Trial::Idle), false, true);
        assert_eq!(battery["profiles"], json!(["Enthusiast", "Overboost"]));
        assert_eq!(battery["estimate"], Value::Null);
        assert_eq!(battery["canTest"], false);
        assert_eq!(battery["canStyle"], false);
        let blocked = hardware(ready, None, Some(Trial::Idle), false, false);
        assert_eq!(blocked["canStyle"], false);
        assert_eq!(blocked["profiles"], json!([]));
        assert_eq!(
            hardware(
                Controller::Unavailable,
                None,
                Some(Trial::Recovering),
                false,
                false
            )["canStop"],
            true
        );
    }
}
