//! Pure workload policy. All intervals are covered by consecutive measurements.
//! No I/O, process detection, labels or requests to hardware belong here.
use crate::{e20::Mode, metrics::Load};
use serde::{Deserialize, Serialize};

pub(super) const PERIOD: u64 = 2;
pub(super) const MAX_INTERVAL: u64 = 6500; // milliseconds, including time asleep

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Rules {
    medium: u8,
    high: u8,
    low: u8,
    release: u8,
    gpu: u8,
    rise: u8,
    boost: u8,
    #[serde(default = "middle_delay")]
    boost_from_middle: u8,
    fall: u8,
    idle: u8,
}

fn middle_delay() -> u8 {
    8
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            medium: 20,
            high: 65,
            low: 12,
            release: 35,
            gpu: 65,
            rise: 6,
            boost: 12,
            boost_from_middle: middle_delay(),
            fall: 40,
            idle: 60,
        }
    }
}

impl Rules {
    pub fn valid(self) -> bool {
        (15..=40).contains(&self.medium)
            && (50..=95).contains(&self.high)
            && (5..=25).contains(&self.low)
            && self.low + 5 <= self.medium
            && (25..=55).contains(&self.release)
            && self.release >= self.medium
            && self.release + 10 <= self.high
            && (50..=95).contains(&self.gpu)
            && (6..=30).contains(&self.rise)
            && (8..=40).contains(&self.boost)
            && self.boost >= self.rise
            && (6..=self.boost).contains(&self.boost_from_middle)
            && (20..=90).contains(&self.fall)
            && (30..=120).contains(&self.idle)
            && self.idle >= self.fall
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reason {
    Light,
    Cpu,
    Thread,
    Mixed,
    Graphics,
    Missing,
    Stable,
}

#[derive(Debug, Copy, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Decision {
    pub observed: Mode,
    pub target: Option<Mode>,
    pub reason: Reason,
    pub gpu_busy: bool,
    pub load: Load,
}

#[derive(Default, Debug)]
pub(super) struct Policy {
    medium: u64,
    high: CpuWindow,
    release: u64,
    idle: u64,
    gpu: u64,
    last_gpu: bool,
}

// CPU utilization covers an interval. Keep the last uninterrupted run
// plus at most one short trough. More than one trough drops the older run.
// No gap, invalid reading, or pre-suspend interval can enter this window.
#[derive(Default, Debug)]
struct CpuWindow {
    previous: u64,
    gap: u64,
    recent: u64,
}

impl CpuWindow {
    fn push(&mut self, strong: bool, ms: u64, delay: u64) -> (bool, u64) {
        if strong {
            self.recent = self.recent.saturating_add(ms).min(delay);
        } else if self.recent != 0 || self.previous != 0 {
            if self.recent > 0 {
                self.previous = self.recent;
                self.recent = 0;
                self.gap = 0;
            }
            self.gap = self.gap.saturating_add(ms);
            // The nominal 2 s period also includes time spent in the driver.
            // Accept scheduling jitter but still require 75% real CPU demand.
            if self.gap > (delay / 4 + 350).min(2500) {
                *self = Self::default();
            }
        }
        let work = self.previous + self.recent;
        let span = work + self.gap;
        // Never promote during the dip. Require a fresh high reading.
        (strong && span >= delay && work >= delay * 3 / 4, span)
    }
}

fn elapsed(counter: &mut u64, yes: bool, ms: u64) -> u64 {
    *counter = if yes { counter.saturating_add(ms) } else { 0 };
    *counter
}

fn graphics(load: Load, threshold: u8) -> bool {
    if load.gpu_asleep {
        return false;
    }
    match (load.gpu, load.gpu_w, load.gpu_limit_w) {
        (Some(u @ 0..=100), Some(w), Some(limit))
            if w.is_finite() && limit.is_finite() && limit > 0.0 && w <= 1.5 * limit =>
        {
            (u >= threshold && w >= 0.5 * limit)
                || (u >= threshold.saturating_sub(15) && w >= 0.9 * limit)
        }
        _ => false,
    }
}

impl Policy {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn choose(&mut self, rules: Rules, current: Mode, load: Load, ms: u64) -> Decision {
        use Mode::*;
        let mut d = Decision {
            observed: current,
            target: None,
            reason: Reason::Missing,
            gpu_busy: false,
            load,
        };
        if !(1..=MAX_INTERVAL).contains(&ms) {
            self.reset();
            return d;
        }
        // Temperature and throttling are telemetry only. A gap in CPU
        // utilization invalidates the interval for both rises and falls.
        let Some(cpu) = load.cpu.filter(|n| *n <= 100) else {
            self.reset();
            return d;
        };
        // Require load and power from the same observation. A single power
        // limit flag was also present at idle on the E20.
        let gpu_now = graphics(load, rules.gpu);
        // Power and utilization are point observations. Do not assign the
        // preceding interval to the first reading after idle or a missing one.
        let continuous = self.last_gpu && gpu_now && ms <= 4500;
        d.gpu_busy = elapsed(&mut self.gpu, continuous, ms) >= 4000;
        self.last_gpu = gpu_now;

        let fast = load.frequency.is_some_and(|p| (80..=100).contains(&p));
        let power = load.cpu_w.filter(|w| (0.0..=250.0).contains(w));
        let threaded = load.thread.is_some_and(|p| (85..=100).contains(&p))
            && fast
            && power.is_some_and(|w| w >= 20.0);
        // A GPU-bound renderer can request Enthusiast independently.
        // Overboost is strictly CPU-driven, including its fast path.
        let accelerated = (u16::from(rules.high) * 4).div_ceil(5) as u8;
        let accelerated = accelerated.max(rules.release + 5);
        let demanding =
            cpu >= rules.high || (cpu >= accelerated && fast && power.is_some_and(|w| w >= 35.0));
        let moderate = cpu >= rules.medium || threaded;
        let under = cpu < rules.release;
        let quiet = cpu < rules.low && !threaded && !d.gpu_busy;
        let medium = elapsed(&mut self.medium, moderate, ms);
        let delay = if current == Enthusiast {
            rules.boost_from_middle
        } else {
            rules.boost
        };
        let (high, pending) = self.high.push(demanding, ms, u64::from(delay) * 1000);
        let release = elapsed(&mut self.release, under, ms);
        let idle = elapsed(&mut self.idle, quiet, ms);
        d.reason = if demanding {
            Reason::Cpu
        } else if d.gpu_busy && moderate {
            Reason::Mixed
        } else if threaded && cpu < rules.medium {
            Reason::Thread
        } else if moderate {
            Reason::Cpu
        } else if d.gpu_busy {
            Reason::Graphics
        } else if quiet {
            Reason::Light
        } else {
            Reason::Stable
        };

        let reached = |measured, seconds: u8| measured >= u64::from(seconds) * 1000;
        // A task can build up over a first medium sample. Avoid two firmware
        // changes a few seconds apart if a direct rise is already in progress.
        let middle =
            |time: u64| reached(time, rules.rise) && (pending == 0 || time > pending + 2500);
        d.target = match current {
            // A credible GPU point can defer a drop, but can't reset the
            // idle window on its own. This avoids dropping just as work starts.
            Overboost | Enthusiast if !gpu_now && reached(idle, rules.idle) => Some(Balanced),
            Overboost if reached(release, rules.fall) && release != idle => Some(Enthusiast),
            Balanced | Enthusiast if high => Some(Overboost),
            Balanced if middle(medium) || (d.gpu_busy && middle(self.gpu)) => Some(Enthusiast),
            _ => None,
        };
        if d.target.is_some() {
            self.medium = 0;
            self.high = CpuWindow::default();
            self.release = 0;
            self.idle = 0;
        }
        d
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
