//! Linux charge, capacity, electrical readings and instantaneous estimates.
use crate::{i18n as tr, platform::read_trim};

#[derive(Clone, Default)]
pub struct Battery {
    pub percent: Option<f32>,
    pub status: String,
    pub capacities: Option<Capacities>,
    pub cycles: Option<u32>,
    pub power_w: Option<f32>,
    pub power_derived: bool,
    pub charge_limit: Option<u32>,
    pub voltage: Option<f64>,
    pub current: Option<f64>,
    pub remaining: Option<(u64, bool)>,
    pub minutes: Option<u32>,
}

impl Battery {
    pub fn wear(&self) -> Option<f64> {
        let health = self.capacities?.health();
        (health <= 100.).then_some(100. - health)
    }

    pub fn estimate_label(&self) -> String {
        match self.status.as_str() {
            "Charging" => format!("{} {}%", tr::time_to(), self.charge_limit.unwrap_or(100)),
            "Discharging" => tr::time_left().to_owned(),
            _ => tr::duration_estimate().to_owned(),
        }
    }

    pub fn readings(&self) -> [(&'static str, String); 6] {
        let num = |n: Option<f64>, unit: &str| {
            n.map(|v| tr::number(format!("{v:.2} {unit}")))
                .unwrap_or_else(|| tr::na().into())
        };
        let power = num(self.power_w.map(f64::from), "W");
        let power = if self.power_derived {
            format!("≈ {power}")
        } else {
            power
        };
        [
            (
                tr::remaining_capacity(),
                self.remaining.map_or_else(
                    || tr::na().into(),
                    |(n, energy)| {
                        if energy {
                            tr::number(format!("{:.2} Wh", n as f64 / 1e6))
                        } else {
                            tr::number(format!("{:.0} mAh", n as f64 / 1e3))
                        }
                    },
                ),
            ),
            (tr::battery_power(), power),
            (tr::voltage(), num(self.voltage, "V")),
            (tr::current(), num(self.current, "A")),
            (
                tr::wear(),
                self.wear()
                    .map_or_else(|| tr::na().into(), |v| tr::number(format!("{v:.1}%"))),
            ),
            (
                tr::cycles(),
                self.cycles
                    .map_or_else(|| tr::na().into(), |n| n.to_string()),
            ),
        ]
    }

    pub fn time_text(&self) -> String {
        self.minutes.map_or_else(
            || tr::na().into(),
            |m| format!("{} h {:02} min", m / 60, m % 60),
        )
    }

    pub fn comparison(&self, ec: crate::pack::Pack) -> Option<String> {
        let delta = ec.ratio() - self.capacities?.health();
        Some(format!(
            "{}   {}   {}",
            tr::health_delta(),
            tr::number(format!("{delta:+.1}")),
            tr::percent_points()
        ))
    }
}

// Use matching pairs from one reading. Never derive energy from the pack's
// design voltage, or predict charge completion when the current is zero.
fn estimate(
    status: &str,
    now: Option<u64>,
    full: Option<u64>,
    rate: Option<u64>,
    limit: Option<u32>,
) -> Option<u32> {
    let (now, rate) = (now?, rate?);
    if rate == 0 || full.is_some_and(|full| now > full) {
        return None;
    }
    let amount = match status {
        "Discharging" => now,
        "Charging" if (1..=100).contains(&limit.unwrap_or(100)) => {
            (full?.checked_mul(u64::from(limit.unwrap_or(100)))? / 100).checked_sub(now)?
        }
        _ => return None,
    };
    let minutes = amount.checked_mul(60)?.checked_add(rate / 2)? / rate;
    (1..=7 * 24 * 60)
        .contains(&minutes)
        .then_some(minutes as u32)
}

/// Keep the numerator and denominator in one reporting unit. ACPI may have
/// rescaled both values before the battery driver received them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capacities {
    full: u64,
    design: u64,
    energy: bool,
}
impl Capacities {
    pub fn health(self) -> f64 {
        100.0 * self.full as f64 / self.design as f64
    }

    pub fn label(self) -> String {
        if self.energy {
            tr::number(format!(
                "{:.1} / {:.1} Wh",
                self.full as f64 / 1e6,
                self.design as f64 / 1e6
            ))
        } else {
            tr::number(format!(
                "{:.0} / {:.0} mAh",
                self.full as f64 / 1e3,
                self.design as f64 / 1e3
            ))
        }
    }
}

pub fn read_battery() -> Battery {
    let Some(dir) = crate::platform::battery_dir() else {
        return Battery::default();
    };
    battery_from(|f| read_trim(&dir.join(f)))
}

fn battery_from(read: impl Fn(&str) -> Option<String>) -> Battery {
    if read("present").is_some_and(|v| v != "1") {
        return Battery::default();
    }
    let before = read("status");
    let num = |f: &str| {
        read(f)?
            .parse::<u64>()
            .ok()
            .filter(|v| *v < u32::MAX as u64)
    };
    let energy_full = num("energy_full").filter(|v| *v > 0);
    let charge_full = num("charge_full").filter(|v| *v > 0);
    let pair = |full: Option<u64>, design, energy| {
        let full = full?;
        let design = num(design)?;
        (full > 0 && design > 0 && full < u32::MAX as u64 && design < u32::MAX as u64).then_some(
            Capacities {
                full,
                design,
                energy,
            },
        )
    };
    let capacities = pair(energy_full, "energy_full_design", true)
        .or_else(|| pair(charge_full, "charge_full_design", false));
    let magnitude = |name| {
        read(name)?
            .parse::<i64>()
            .ok()
            .map(i64::unsigned_abs)
            .filter(|&n| n < u32::MAX as u64)
    };
    let power = magnitude("power_now");
    let amps = magnitude("current_now");
    let volts = num("voltage_now").filter(|&v| v > 0);
    let power_w = power
        .map(|p| p as f32 / 1e6)
        .or_else(|| Some(amps? as f32 * volts? as f32 / 1e12));
    let percent = num("capacity").filter(|&v| v <= 100).map(|v| v as f32);
    let status = before.clone().unwrap_or_else(|| {
        if percent.is_some() || capacities.is_some() {
            "Unknown".to_owned()
        } else {
            String::new()
        }
    });
    let charge_limit = num("charge_control_end_threshold")
        .filter(|v| (1..=100).contains(v))
        .map(|v| v as u32);
    let energy = num("energy_now");
    let charge = num("charge_now");
    // A plug/unplug between reads can mix direction and magnitude. Discard
    // this frame rather than displaying a time for the previous direction.
    if read("status") != before {
        return Battery::default();
    }
    let inconsistent = energy.zip(energy_full).is_some_and(|(n, f)| n > f)
        || charge.zip(charge_full).is_some_and(|(n, f)| n > f);
    let minutes = if inconsistent {
        None
    } else if energy.is_some() && power.is_some() && (status != "Charging" || energy_full.is_some())
    {
        estimate(&status, energy, energy_full, power, charge_limit)
    } else {
        estimate(&status, charge, charge_full, amps, charge_limit)
    };
    Battery {
        percent,
        status,
        capacities,
        cycles: num("cycle_count")
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0 && *v < u16::MAX as u32),
        power_w,
        power_derived: power.is_none() && power_w.is_some(),
        charge_limit,
        minutes,
        remaining: if inconsistent {
            None
        } else {
            energy
                .map(|v| (v, true))
                .or_else(|| charge.map(|v| (v, false)))
        },
        current: amps.map(|a| a as f64 / 1e6),
        voltage: volts.map(|v| v as f64 / 1e6),
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;
    fn measure(values: &[(&str, &str)]) -> Battery {
        battery_from(|name| {
            values
                .iter()
                .find(|row| row.0 == name)
                .map(|row| row.1.into())
        })
    }

    #[test]
    fn estimates_use_matching_units_and_a_reported_target_only() {
        let b = measure(&[
            ("status", "Discharging"),
            ("energy_now", "24000000"),
            ("power_now", "-12000000"),
            ("energy_full", "54000000"),
            ("energy_full_design", "60000000"),
        ]);
        assert_eq!(b.minutes, Some(120));
        assert_eq!(b.wear(), Some(10.));
        let b = measure(&[
            ("status", "Charging"),
            ("charge_now", "2000000"),
            ("charge_full", "5000000"),
            ("charge_control_end_threshold", "80"),
            ("current_now", "1000000"),
            ("voltage_now", "11500000"),
        ]);
        assert_eq!(b.minutes, Some(120));
        assert_eq!(b.current, Some(1.));
        assert_eq!(b.voltage, Some(11.5));
        assert_eq!(b.power_w, Some(11.5));
        assert_eq!(b.time_text(), "2 h 00 min");
        for status in ["Not charging", "Full", "Unknown", ""] {
            assert_eq!(estimate(status, Some(100), Some(200), Some(50), None), None);
        }
        assert_eq!(
            estimate("Charging", Some(160), Some(200), Some(50), Some(80)),
            None
        );
        assert_eq!(
            estimate("Discharging", Some(201), Some(200), Some(50), None),
            None
        );
        assert_eq!(estimate("Discharging", Some(1), None, Some(0), None), None);
        assert_eq!(
            estimate("Discharging", Some(200), None, Some(1), None),
            None
        );
        let mixed = measure(&[
            ("status", "Discharging"),
            ("energy_now", "2000000"),
            ("current_now", "1000000"),
            ("cycle_count", "65535"),
            ("voltage_now", "12000000"),
        ]);
        assert!(mixed.minutes.is_none() && mixed.cycles.is_none());
    }
    #[test]
    fn energy_pair_precedes_charge_and_percent_remains_independent() {
        let b = measure(&[
            ("energy_full", "54000000"),
            ("energy_full_design", "60000000"),
            ("charge_full", "1000"),
            ("charge_full_design", "1000"),
            ("capacity", "50"),
            ("power_now", "-7200000"),
            ("cycle_count", "40"),
        ]);
        let cap = b.capacities.unwrap();
        assert_eq!(cap.health(), 90.);
        assert!(cap.label().contains("Wh"));
        assert_eq!(b.percent, Some(50.));
        assert_eq!(b.power_w, Some(7.2));
        assert_eq!(b.cycles, Some(40));
    }

    #[test]
    fn units_are_not_mixed_and_an_unknown_threshold_is_not_invented() {
        let b = measure(&[
            ("energy_full", "54000000"),
            ("charge_full_design", "6000000"),
            ("capacity", "101"),
            ("charge_control_end_threshold", "255"),
            ("cycle_count", "-1"),
        ]);
        assert!(b.capacities.is_none() && b.charge_limit.is_none());
        assert!(b.percent.is_none() && b.cycles.is_none());
        let b = measure(&[
            ("energy_full", "0"),
            ("energy_full_design", "1"),
            ("charge_full", "5555000"),
            ("charge_full_design", "6000000"),
            ("charge_control_end_threshold", "80"),
        ]);
        assert_eq!(b.capacities.unwrap().label(), "5555 / 6000 mAh");
        assert_eq!(b.charge_limit, Some(80));
        assert_eq!(b.status, "Unknown");
    }

    #[test]
    fn absent_pack_and_unsupported_values() {
        let absent = measure(&[("present", "0"), ("capacity", "64"), ("status", "Charging")]);
        assert!(absent.status.is_empty() && absent.percent.is_none());
        let bad = measure(&[
            ("charge_full", "0"),
            ("charge_full_design", "0"),
            ("power_now", "NaN"),
            ("current_now", "-2000000"),
            ("voltage_now", "10000000"),
        ]);
        assert!(bad.capacities.is_none());
        assert_eq!(bad.power_w, Some(20.0));
    }

    #[test]
    fn full_status_with_nonzero_current_has_no_eta_and_marks_derived_watts() {
        let b = measure(&[
            ("status", "Full"),
            ("capacity", "100"),
            ("charge_now", "5800000"),
            ("charge_full", "5800000"),
            ("charge_full_design", "8200000"),
            ("current_now", "323000"),
            ("voltage_now", "12361000"),
        ]);
        assert_eq!(b.percent, Some(100.));
        assert!((b.capacities.unwrap().health() - 70.7317).abs() < 0.0001);
        assert!(b.power_derived && (b.power_w.unwrap() - 3.992603).abs() < 0.0001);
        assert!(b.readings()[1].1.starts_with('≈'));
        assert!(b.minutes.is_none());
        let b = measure(&[
            ("power_now", "0"),
            ("current_now", "333000"),
            ("voltage_now", "12361000"),
        ]);
        assert!(!b.power_derived && !b.readings()[1].1.starts_with('≈'));
        assert_eq!(b.power_w, Some(0.));
    }

    #[test]
    fn changing_state_and_contradictory_units_do_not_create_an_eta() {
        let reads = std::cell::Cell::new(0);
        let b = battery_from(|key| match key {
            "status" => {
                let n = reads.get();
                reads.set(n + 1);
                Some(if n == 0 { "Charging" } else { "Discharging" }.into())
            }
            "charge_now" => Some("1000".into()),
            "current_now" => Some("500".into()),
            _ => None,
        });
        assert!(b.status.is_empty() && b.minutes.is_none() && b.current.is_none());
        let b = measure(&[
            ("status", "Discharging"),
            ("energy_now", "200"),
            ("energy_full", "100"),
            ("power_now", "100"),
            ("charge_now", "100"),
            ("charge_full", "100"),
            ("current_now", "20"),
        ]);
        assert!(b.remaining.is_none() && b.minutes.is_none());
        assert_eq!(
            estimate("Charging", Some(1), Some(u64::MAX), Some(100), Some(80)),
            None
        );
        assert_eq!(
            estimate("Charging", Some(1), Some(100), Some(100), Some(255)),
            None
        );
        assert_eq!(
            estimate("Discharging", Some(u64::MAX), None, Some(60), None),
            None
        );
    }
}
