//! Restore only a previously lit ITE keyboard after a power transition
//! or wake. Battery operation requires a separate, local opt-in. Never change login settings, colors, profiles or the EC timer.
use super::queue::Queue;
use crate::{advanced, config, e20, i18n as tr, metrics, platform, startup};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Weak,
};
use std::time::{Duration, Instant};

const BATTERY_FILE: &str = "keyboard-battery";

fn decode(raw: Option<&[u8]>) -> Option<bool> {
    match raw {
        None | Some(b"0\n") => Some(false),
        Some(b"1\n") => Some(true),
        _ => None,
    }
}

pub(super) fn battery_setting() -> Option<bool> {
    decode(config::source(BATTERY_FILE).ok()?.as_deref())
}

pub(super) fn battery_option() -> Option<bool> {
    e20::monitor_protocol(e20::loaded_version().as_deref())
        .then(battery_setting)
        .flatten()
}

pub(super) fn set_battery(enabled: bool) -> Result<(), &'static str> {
    let raw = config::source(BATTERY_FILE)?;
    let previous = decode(raw.as_deref()).ok_or_else(tr::invalid_settings)?;
    if enabled != previous {
        config::replace(
            BATTERY_FILE,
            &config::revision(raw.as_deref()),
            if enabled { b"1\n" } else { b"0\n" },
        )?;
    }
    Ok(())
}

// 0 means no observation yet. A manual off must survive a resume even
// though the driver clears its volatile hint during that transition.
const OFF: u8 = 255;

#[derive(Default)]
pub(super) struct Light(AtomicU8);
impl Light {
    pub fn confirmed(&self, n: u8) {
        if n <= 50 {
            self.0
                .store(if n == 0 { OFF } else { n }, Ordering::Release);
        }
    }
    fn level(&self) -> u8 {
        self.0.load(Ordering::Acquire)
    }
    pub fn capture(&self, state: &platform::State) {
        if let (true, Some(level @ 1..=50)) = (state.ite_on, state.ite_level) {
            // Passive observations can refresh a brightness, but only a
            // confirmed explicit action can cancel a deliberate switch-off.
            let prior = self.level();
            if prior != OFF && prior != level {
                let _ = self
                    .0
                    .compare_exchange(prior, level, Ordering::AcqRel, Ordering::Acquire);
            }
        }
    }
}

#[derive(Default)]
struct Edges {
    ac: Option<bool>,
    clock: Option<(Duration, Duration)>,
    pending: Option<Duration>,
}
impl Edges {
    // Relative time excludes sleep. A slow application alone is not a wake.
    fn observe(&mut self, now: Duration, boot: Option<Duration>, ac: Option<bool>) -> bool {
        let woke = boot.zip(self.clock).is_some_and(|(b, (prev, then))| {
            b.saturating_sub(prev) > now.saturating_sub(then) + Duration::from_secs(1)
        });
        if let Some(b) = boot {
            self.clock = Some((b, now));
        }
        let changed = ac.zip(self.ac).is_some_and(|(next, prior)| next != prior);
        if ac.is_some() {
            self.ac = ac;
        }
        if woke || changed {
            self.pending = Some(now);
        }
        let Some(since) = self.pending else {
            return false;
        };
        let age = now.saturating_sub(since);
        if age > Duration::from_secs(90) {
            self.pending = None;
            return false;
        }
        ac.is_some() && age >= Duration::from_secs(2)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Wait,
    Done,
    Restore(u8),
}
fn plan(last: u8, level: Option<u8>, powered: bool, can_dim: bool) -> Plan {
    match (last, level, powered, can_dim) {
        (1..=50, None, _, _) => Plan::Wait,
        (1..=50, Some(0), false, true) => Plan::Restore(last),
        _ => Plan::Done,
    }
}

pub(super) fn watch(queue: Weak<Queue>) {
    let first = Instant::now();
    let mut edges = Edges::default();
    let mut seeded = false;
    let mut seed_attempts = 0;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let Some(q) = queue.upgrade() else { break };
        let boot = metrics::uptime();
        let ac = e20::on_ac();
        let requested = edges.observe(first.elapsed(), boot, ac);
        if seeded && !requested {
            continue;
        }
        if boot.is_none_or(|b| b.as_secs() < e20::STARTUP_SECONDS) || startup::restoring() {
            continue;
        }
        let Some(active) = q.scheduler.background() else {
            continue;
        };
        let Ok(_io) = q.io.try_lock() else { continue };
        if !seeded {
            // Capture once, after login, even if the window was never opened.
            if q.light.level() == 0
                && (advanced::keyboard_timer().as_deref() == Some("on")
                    || battery_setting() == Some(true))
            {
                let state = platform::State::read_keyboard();
                seed_attempts += 1;
                if state.ite_level.is_none() && seed_attempts < 6 {
                    continue;
                }
                q.light.capture(&state);
            }
            seeded = true;
        }
        if !requested {
            continue;
        }
        let Some(ac) = ac else { continue };
        let last = q.light.level();
        if !(1..=50).contains(&last) || !permitted(ac) {
            edges.pending = None;
            continue;
        }
        let Some(_login) = startup::try_automatic() else {
            continue;
        };
        let state = platform::State::read_keyboard();
        match plan(last, state.ite_level, state.ite_on, state.key_dim) {
            Plan::Wait => continue, // The HID ACL can arrive after session activation.
            Plan::Done => {
                q.light.capture(&state);
            }
            Plan::Restore(level) => {
                if !active.current() {
                    continue;
                }
                if q.light.level() == last && permitted(ac) {
                    // A lost write acknowledgement is never a reason to retry.
                    if platform::restore_dark(level, ac) {
                        q.observe_light(Some(level));
                    }
                }
            }
        }
        edges.pending = None;
    }
}

fn opted_in(ac: bool, timer: Option<&str>, battery: Option<bool>) -> bool {
    match (ac, timer) {
        (true, Some("on")) => true,
        (false, Some("on" | "off")) => battery == Some(true),
        _ => false,
    }
}

fn permitted(ac: bool) -> bool {
    e20::on_ac() == Some(ac)
        && e20::monitor_protocol(e20::loaded_version().as_deref())
        && opted_in(ac, advanced::keyboard_timer().as_deref(), battery_setting())
        && e20::device_path()
            .and_then(|d| platform::read_trim(&d.join("xmg_keyboard_hint")))
            .as_deref()
            == Some("normal")
}

#[cfg(test)]
#[path = "resume_tests.rs"]
mod tests;
