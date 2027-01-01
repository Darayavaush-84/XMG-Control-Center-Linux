//! Restore only a previously lit ITE keyboard after a power transition
//! or wake, including return from an observed KDE idle period. Battery operation requires a separate, local opt-in. Preserve
//! the last known style across an ITE reset without changing preferences.
use super::queue::Queue;
use crate::keyboard::Keyboard;
use crate::platform::Action;
use crate::{advanced, config, e20, i18n as tr, metrics, platform, startup};
use std::sync::{Mutex, Weak};
use std::time::{Duration, Instant};

const BATTERY_FILE: &str = "keyboard-battery";

fn decode(raw: Option<&[u8]>) -> Option<bool> {
    match raw {
        None | Some(b"0\n") => Some(false),
        Some(b"1\n") => Some(true),
        _ => None,
    }
}

pub(crate) fn battery_setting() -> Option<bool> {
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

// None means no observation yet. A zero level is an explicit switch-off.
// Keep style and brightness together, including when login restore is off.
#[derive(Default)]
pub(super) struct Light(Mutex<Option<Keyboard>>);
impl Light {
    pub fn confirmed(&self, action: &Action) {
        let Ok(mut last) = self.0.lock() else { return };
        *last = Some(match *action {
            Action::Power(false) => last.take().unwrap_or(Keyboard::Level(0)).with_level(0),
            Action::Keys(n @ 1..=50) => last.take().unwrap_or(Keyboard::Level(n)).with_level(n),
            Action::Color(rgb, n) => Keyboard::Uniform(rgb, n),
            Action::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            } => Keyboard::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            },
            _ => return,
        });
    }
    fn last(&self) -> Option<Keyboard> {
        self.0.lock().ok()?.clone()
    }
    pub fn capture(&self, state: &platform::State) {
        if !state.ite_on || !matches!(state.ite_level, Some(1..=50)) {
            return;
        }
        // Mode 51 has no RGB readback. At session start use the login
        // colour only if the observed mode and positive level agree.
        let seed = if state.ite_mode == Some(51) && self.last().is_none() {
            startup::Saved::read().observed_uniform(state)
        } else {
            None
        };
        let Ok(mut last) = self.0.lock() else { return };
        // A passive sample cannot undo a deliberate switch-off.
        if last.as_ref().is_some_and(|k| k.level() == 0) {
            return;
        }
        *last = Keyboard::capture(state, last.take().or(seed));
    }
}

// Coalesce notifications on the GTK thread. All device access stays on
// the existing worker, serialized with manual commands. No input is read.
#[derive(Default)]
pub(super) struct Idle(Mutex<Option<bool>>);
impl Idle {
    pub fn signal(&self, idle: bool) {
        if let Ok(mut event) = self.0.lock() {
            *event = Some(idle);
        }
    }
    fn take(&self) -> Option<bool> {
        self.0.lock().ok()?.take()
    }
}

#[derive(Default)]
struct Edges {
    capture_idle: bool,
    armed: bool,
    after_idle: bool,
    ac: Option<bool>,
    clock: Option<(Duration, Duration)>,
    pending: Option<Duration>,
}
impl Edges {
    fn activity(&mut self, idle: bool, now: Duration) {
        self.capture_idle = idle;
        if !idle && self.armed && self.pending.is_none() {
            self.pending = Some(now);
            self.after_idle = true;
        }
        self.armed = false;
    }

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
        if ac.is_none() || woke || changed {
            self.armed = false;
            self.capture_idle = false;
            if self.after_idle {
                self.pending = None;
                self.after_idle = false;
            }
        }
        if woke || changed {
            self.pending = Some(now);
        }
        let Some(since) = self.pending else {
            return false;
        };
        let age = now.saturating_sub(since);
        if age > Duration::from_secs(if self.after_idle { 10 } else { 90 }) {
            self.pending = None;
            return false;
        }
        ac.is_some() && (self.after_idle || age >= Duration::from_secs(2))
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
    // Migrate existing preferences once the user's tray owns the session.
    // Only the next boot consumes the preset. No HID writes here.
    let Some(owner) = queue.upgrade() else { return };
    let synced = owner
        .login
        .lock()
        .map_err(|_| tr::wait())
        .and_then(|_lock| crate::keyboard_boot::sync());
    if let Err(reason) = synced {
        eprintln!("{}  {reason}", tr::keyboard());
    }
    drop(owner);
    let first = Instant::now();
    let mut edges = Edges::default();
    let mut seeded = false;
    let mut seed_attempts = 0;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let Some(q) = queue.upgrade() else { break };
        let boot = metrics::uptime();
        let ac = e20::on_ac();
        let now = first.elapsed();
        if let Some(idle) = q.idle.take() {
            edges.activity(idle, now);
        }
        let requested = edges.observe(now, boot, ac);
        if seeded && !requested && !edges.capture_idle {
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
            if q.light.last().is_none()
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
        if edges.capture_idle {
            edges.capture_idle = false;
            // Do not infer the pre-idle state from a saved preference. In
            // particular, leave a keyboard already dark at idle entry alone.
            if edges.pending.is_none() && ac.is_some_and(permitted) {
                let state = platform::State::read_keyboard();
                q.light.capture(&state);
                edges.armed = state.ite_on
                    && matches!(state.ite_level, Some(1..=50))
                    && q.light.last().is_some_and(|k| k.level() > 0);
            }
        }
        if !requested {
            continue;
        }
        let Some(ac) = ac else { continue };
        let Some(last) = q.light.last() else {
            edges.pending = None;
            continue;
        };
        if !(1..=50).contains(&last.level()) || !permitted(ac) {
            edges.pending = None;
            continue;
        }
        let Some(_login) = startup::try_automatic() else {
            continue;
        };
        let state = platform::State::read_keyboard();
        match plan(last.level(), state.ite_level, state.ite_on, state.key_dim) {
            Plan::Wait => continue, // The HID ACL can arrive after session activation.
            Plan::Done => {
                q.light.capture(&state);
            }
            Plan::Restore(level) => {
                if !active.current() {
                    continue;
                }
                if q.light.last().as_ref() == Some(&last) && permitted(ac) {
                    // A lost write acknowledgement is never a reason to retry.
                    if platform::restore_dark(&last, ac) {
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
