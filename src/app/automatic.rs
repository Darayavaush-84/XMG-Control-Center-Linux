//! Automatic XMG session. Only this module owns the previous profile and
//! the evidence for changing it. The scheduler arbitrates all EC commands.
use super::{
    commands::Queue,
    policy::{Decision, Policy, Rules, MAX_INTERVAL, PERIOD},
    preferences::Preferences,
    scheduler::Permit,
};
use crate::{
    advanced::Trial,
    e20::{self, Controller, Fan, Mode},
    i18n as tr,
    metrics::{Load, Meter},
    startup,
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

type Result<T> = std::result::Result<T, &'static str>;

fn now_ms() -> Option<u64> {
    crate::metrics::uptime()?.as_millis().try_into().ok()
}

fn ready(now: u64, ac: bool) -> Result<Mode> {
    let (mode, blocked) = hardware(now, ac, true)?;
    blocked.map_or(Ok(mode), Err)
}

// The mode can already reflect the physical key while PL1 and PL2 are
// still settling. Keep observing it during backoff, even when writes are blocked.
fn hardware(now: u64, ac: bool, battery_enabled: bool) -> Result<(Mode, Option<&'static str>)> {
    if now < e20::STARTUP_SECONDS * 1000 {
        return Err("boot");
    }
    let controller = Controller::read();
    let r = controller.reading().ok_or("controller")?;
    if e20::on_ac() != Some(ac) {
        return Err("supply");
    }
    // A disabled battery policy blocks writes, not button observation.
    if !ac && !battery_enabled {
        return Ok((r.mode, Some("battery")));
    }
    if !e20::local_profiles() || !r.writable {
        return Ok((r.mode, Some("permission")));
    }
    if r.fan != Fan::Auto || !matches!(Trial::read(), Some(Trial::Idle)) {
        return Ok((r.mode, Some("fans")));
    }
    if e20::profile_evidence(controller, Some(ac)) != Some(r.mode) {
        return Ok((r.mode, Some("limits")));
    }
    Ok((r.mode, None))
}

// Even while the limits are catching up, a different raw profile is
// evidence of an intervening choice. A blocked reading can never confirm
// that we own a change.
fn after_command(
    state: Result<(Mode, Option<&'static str>)>,
    from: Mode,
    target: Mode,
    confirmed: bool,
) -> Option<Mode> {
    match state {
        Ok((mode, None)) => Some(mode),
        Ok((mode, Some(_))) if mode != from && (mode != target || !confirmed) => Some(mode),
        _ => None,
    }
}

#[derive(Default)]
struct Session {
    policy: Policy,
    ac: Option<bool>,
    settling_until: u64,
    last: Option<Mode>,
    original: Option<Mode>,
    at: Option<u64>,
    decision: Option<Decision>,
    last_change: Option<Decision>,
    retry: u64,
    restore_pending: bool,
    status: &'static str,
}

impl Session {
    // Drop ownership across changes of supply, suspend or unknown hardware.
    // A new baseline is never evidence of a physical key press.
    fn pause(&mut self, reason: &'static str) {
        self.policy.reset();
        *self = Self {
            policy: std::mem::take(&mut self.policy),
            retry: self.retry,
            status: reason,
            ..Self::default()
        };
    }

    fn supply(&mut self, ac: bool, now: u64) -> bool {
        if self.ac.is_some_and(|old| old != ac) {
            self.pause("wait");
            self.settling_until = now.saturating_add(2500);
        }
        self.ac = Some(ac);
        now >= self.settling_until
    }

    fn track(&mut self, current: Mode, now: u64) -> Result<Option<u64>> {
        let dt = self
            .at
            .and_then(|t| now.checked_sub(t))
            .filter(|n| (1..=MAX_INTERVAL).contains(n));
        if dt.is_none() {
            let ac = self.ac;
            self.pause("wait");
            self.ac = ac;
        }
        if self.last.is_some_and(|last| last != current) {
            self.pause("manual");
            return Err("manual");
        }
        self.last = Some(current);
        self.at = Some(now);
        Ok(dt)
    }

    fn hold(&mut self, current: Mode, now: u64, reason: &'static str) -> Result<()> {
        self.track(current, now)?;
        self.decision = None;
        self.policy.reset();
        self.status = reason;
        Ok(())
    }

    fn observe(
        &mut self,
        current: Mode,
        now: u64,
        sample: Load,
        rules: Rules,
    ) -> Result<Option<Mode>> {
        let dt = self.track(current, now)?;
        let Some(ms) = dt else { return Ok(None) };
        let d = self.policy.choose(rules, current, sample, ms);
        self.decision = Some(d);
        self.status = "running";
        Ok(d.target)
    }

    fn finish(
        &mut self,
        from: Mode,
        target: Mode,
        observed: Option<Mode>,
        now: u64,
        confirmed: bool,
    ) {
        // A matching profile after a rejected command might be the user's own
        // change. It must not be rolled back on disable or exit.
        if confirmed && observed == Some(target) {
            self.original.get_or_insert(from);
            self.last = Some(target);
            self.last_change = self.decision;
            self.at = Some(now);
            self.status = "running";
        } else {
            if observed.is_some_and(|mode| mode != from) {
                self.pause("manual");
                return;
            }
            if observed.is_none() {
                self.original = None;
            }
            self.last = Some(from);
            self.at = Some(now);
            self.status = "error";
            self.retry = now.saturating_add(60000);
            self.policy.reset();
        }
    }

    fn target(&self) -> Option<(Mode, Mode)> {
        self.last
            .zip(self.original)
            .filter(|(last, original)| last != original)
    }

    // Only undo a change we still own. A failed action retains enough
    // information for a deliberate retry, never a delayed background write.
    fn restore(
        &mut self,
        read: impl Fn() -> Result<Mode>,
        apply: impl Fn(Mode, Mode) -> Result<()>,
    ) -> Result<()> {
        let Some((last, target)) = self.target() else {
            self.pause("off");
            return Ok(());
        };
        let current = match read() {
            Ok(m) => m,
            Err(_) => {
                self.pause("unrestored");
                return Err(tr::no_confirmation());
            }
        };
        if current != last {
            self.pause("off");
            return Ok(());
        }
        let result = apply(target, last);
        match read() {
            Ok(m) if m == target => {
                self.pause("off");
                Ok(())
            }
            Ok(m) if m != last => {
                self.pause("manual");
                Err(tr::state_changed())
            }
            Err("battery" | "supply") => {
                self.pause("unrestored");
                Err(tr::ac_only())
            }
            _ => {
                self.status = "restore";
                self.restore_pending = true;
                Err(result.err().unwrap_or_else(tr::no_confirmation))
            }
        }
    }

    fn try_restore(&mut self) -> Result<()> {
        if self.target().is_none() {
            self.pause("off");
            return Ok(());
        }
        if self.at.zip(now_ms()).is_none_or(|(a, b)| {
            b < a
                || b - a
                    > if self.restore_pending {
                        60000
                    } else {
                        MAX_INTERVAL
                    }
        }) {
            self.pause("unrestored");
            return Err(tr::no_confirmation());
        }
        let Some(_login) = startup::try_automatic() else {
            self.pause("unrestored");
            return Err(tr::no_confirmation());
        };
        let ac = self.ac.ok_or_else(tr::no_confirmation)?;
        self.restore(
            || ready(now_ms().unwrap_or_default(), ac),
            |to, from| e20::apply_automatic_if(to, from, || e20::on_ac() == Some(ac)),
        )
    }
}

#[derive(Default)]
struct Data {
    prefs: Preferences,
    session: Session,
    stop: bool,
    owner: bool,
    last_tick: Option<(u64, std::time::Instant)>,
}

impl Data {
    // CLOCK_BOOTTIME includes sleep. Instant excludes it. Even a short
    // suspend invalidates the last observation and any restoration target.
    fn resumed(&mut self, now: u64, clock: std::time::Instant) -> bool {
        let Some((then, previous)) = self.last_tick.replace((now, clock)) else {
            return false;
        };
        let elapsed = clock.saturating_duration_since(previous).as_millis();
        if u128::from(now.saturating_sub(then)) <= elapsed + 1000 {
            return false;
        }
        self.session.pause("wait");
        true
    }

    fn external_change(&mut self, mode: Mode) {
        if !self.prefs.settings.enabled {
            return;
        }
        // Even a failed save turns off the live policy. The UI offers a retry.
        let _ = self.prefs.change(Some(false), None);
        self.session.status = "external";
        crate::session::switching_notice(Some(mode.label()));
    }

    fn enable(&mut self) -> Result<()> {
        self.prefs.change(Some(true), None)?;
        self.session = Session {
            status: "wait",
            ..Session::default()
        };
        crate::session::switching_notice(None);
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Automatic {
    state: Mutex<Data>,
    wake: Condvar,
}

impl Automatic {
    pub fn claim(&self) {
        self.state.lock().unwrap().owner = true;
    }

    pub fn view(&self) -> Value {
        let data = self.state.lock().unwrap();
        let Data {
            prefs: p,
            session: s,
            ..
        } = &*data;
        let age = s.at.zip(now_ms()).and_then(|(a, b)| b.checked_sub(a));
        let fresh = age.is_some_and(|n| n <= MAX_INTERVAL);
        json!({"owner":data.owner,"enabled":p.settings.enabled,"battery":p.settings.battery,"rules":p.settings.rules,"defaults":Rules::default(),
            "revision":p.revision,"generation":p.generation,"persisted":p.persisted,"saveError":p.save_error,
            "status":s.status,"restore":s.restore_pending.then_some(s.original).flatten(),
            "lastChange":s.last_change,"ageMs":age,"decision":if fresh && s.status=="running" {s.decision}else{None}})
    }

    pub fn toggle(&self, revision: &str, on: bool) -> Result<()> {
        let mut d = self.state.lock().unwrap();
        d.prefs.check(revision)?;
        if !d.owner {
            return Err(tr::preview_readonly());
        }
        if on && !e20::local_profiles() {
            return Err(tr::controller_missing());
        }
        if on && d.prefs.settings.enabled {
            return Ok(());
        }
        if on {
            d.enable()?;
            d.last_tick = None;
            // Catch a button press before the first workload sample. This
            // baseline grants no ownership and contributes no load history.
            if !startup::restoring() {
                if let (Some(now), Some(ac)) = (now_ms(), e20::on_ac()) {
                    if let Ok((mode, _)) = hardware(now, ac, d.prefs.settings.battery) {
                        d.session.ac = Some(ac);
                        d.session.last = Some(mode);
                        d.session.at = Some(now);
                    }
                }
            }
            self.wake.notify_one();
            return Ok(());
        }
        let was_enabled = d.prefs.settings.enabled;
        let save = d.prefs.change(Some(false), None);
        self.wake.notify_one();
        if was_enabled {
            let restore = d.session.try_restore();
            save.and(restore)
        } else {
            // Retrying persistence is independent of retrying a restoration.
            save
        }
    }
    pub fn battery(&self, revision: &str, enabled: bool) -> Result<()> {
        let mut d = self.state.lock().unwrap();
        d.prefs.check(revision)?;
        if !d.owner {
            return Err(tr::preview_readonly());
        }
        if enabled
            && (!e20::local_profiles()
                || e20::loaded_version().as_deref() != Some(e20::DRIVER_VERSION))
        {
            return Err(tr::controller_missing());
        }
        d.prefs.battery(enabled)?;
        if d.session.ac == Some(false) {
            d.session.pause("wait");
        }
        self.wake.notify_one();
        Ok(())
    }

    pub fn rules(&self, revision: &str, rules: Rules) -> Result<()> {
        let mut d = self.state.lock().unwrap();
        d.prefs.check(revision)?;
        if !d.owner {
            return Err(tr::preview_readonly());
        }
        d.prefs.change(None, Some(rules))?;
        d.session.policy.reset();
        d.session.decision = None;
        self.wake.notify_one();
        Ok(())
    }
    pub fn retry(&self, revision: &str) -> Result<()> {
        let mut d = self.state.lock().unwrap();
        d.prefs.check(revision)?;
        if d.prefs.settings.enabled || !d.session.restore_pending {
            return Err(tr::state_changed());
        }
        d.session.try_restore()
    }

    pub fn manual(&self) -> Result<()> {
        let mut d = self.state.lock().unwrap();
        d.session.pause("manual");
        self.wake.notify_one();
        if d.prefs.settings.enabled {
            d.prefs.change(Some(false), None)?;
        }
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        let mut d = self.state.lock().unwrap();
        d.stop = true;
        self.wake.notify_one();
        if d.prefs.settings.enabled {
            d.session.try_restore()?;
        }
        Ok(())
    }

    pub fn run(q: Arc<Queue>, changed: impl Fn()) {
        let auto = &q.automatic;
        let mut meter = Meter::default();
        loop {
            let mut d = auto.state.lock().unwrap();
            if !d.prefs.settings.enabled {
                meter.reset();
                d = auto
                    .wake
                    .wait_while(d, |d| !d.stop && !d.prefs.settings.enabled)
                    .unwrap();
            }
            if d.stop {
                return;
            }
            let (d, timeout) = auto
                .wake
                .wait_timeout(d, Duration::from_secs(PERIOD))
                .unwrap();
            if d.stop {
                return;
            }
            if !timeout.timed_out() || !d.prefs.settings.enabled {
                meter.reset();
                continue;
            }
            drop(d);
            let notify = if let Some(active) = q.scheduler.background() {
                if let Ok(_io) = q.io.try_lock() {
                    auto.tick(&active, &mut meter)
                } else {
                    false
                }
            } else {
                false
            };
            if notify {
                changed();
            }
        }
    }

    fn tick(&self, active: &Permit<'_>, meter: &mut Meter) -> bool {
        let now = now_ms().unwrap_or_default();
        let Some(ac) = e20::on_ac() else {
            meter.reset();
            self.state.lock().unwrap().session.pause("supply");
            return false;
        };
        let battery = {
            let mut d = self.state.lock().unwrap();
            if !d.prefs.settings.enabled || d.stop {
                meter.reset();
                return false;
            }
            if d.resumed(now, std::time::Instant::now()) {
                meter.reset();
            }
            if !d.session.supply(ac, now) {
                meter.reset();
                return false;
            }
            if d.session.at.is_none() || d.session.status == "wait" {
                meter.reset();
            }
            d.prefs.settings.battery
        };
        let (current, blocked) = match hardware(now, ac, battery) {
            Ok(state) if !startup::restoring() => state,
            result => {
                meter.reset();
                self.state
                    .lock()
                    .unwrap()
                    .session
                    .pause(result.err().unwrap_or("boot"));
                return false;
            }
        };
        {
            let mut d = self.state.lock().unwrap();
            let hold = blocked.or_else(|| (now < d.session.retry).then_some("error"));
            if let Some(reason) = hold {
                meter.reset();
                if d.session.hold(current, now, reason).is_err() {
                    d.external_change(current);
                    return true;
                }
                return false;
            }
        }
        let sample = meter.sample();
        let Some(now) = meter.measured_at_ms() else {
            self.state.lock().unwrap().session.pause("wait");
            return false;
        };
        let target = {
            let mut d = self.state.lock().unwrap();
            let rules = d.prefs.settings.rules;
            match d.session.observe(current, now, sample, rules) {
                Ok(Some(m)) => m,
                Ok(None) => return false,
                Err(_) => {
                    // A change seen during continuous observation takes precedence.
                    d.external_change(current);
                    return true;
                }
            }
        };
        // A newer manual choice can cancel a proposal before any write.
        let Some(_login) = startup::try_automatic() else {
            return false;
        };
        if !active.current()
            || ready(now, ac) != Ok(current)
            || now_ms()
                .and_then(|n| n.checked_sub(now))
                .is_none_or(|dt| dt > PERIOD * 1000)
            || !active.current()
        {
            return false;
        }
        let result = e20::apply_automatic_if(target, current, || {
            active.current()
                && e20::on_ac() == Some(ac)
                && now_ms()
                    .and_then(|n| n.checked_sub(now))
                    .is_some_and(|dt| dt <= PERIOD * 1000)
        });
        let actual = after_command(
            hardware(now_ms().unwrap_or_default(), ac, battery),
            current,
            target,
            result.is_ok(),
        );
        let after = now_ms().unwrap_or(now);
        let mut d = self.state.lock().unwrap();
        d.session
            .finish(current, target, actual, after, result.is_ok());
        if let Some(mode) = actual.filter(|_| d.session.status == "manual") {
            d.external_change(mode);
        }
        if result.is_ok() && actual == Some(target) {
            active.switched(current, target);
        }
        // Never attribute pre-switch work to the new profile.
        meter.reset();
        true
    }
}

#[cfg(test)]
#[path = "automatic_tests.rs"]
mod tests;
