//! Arbitration for both the tray and webview. A panel drag does not own
//! the EC, and only its confirmed final step takes the preferences lock.
use super::{
    automatic::Automatic,
    commands::{Change, Inspection, Outcome},
    scheduler::{Priority, Scheduler},
};
use crate::{
    advanced::Trial,
    e20::{Controller, Fan},
    i18n as tr,
};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Queue {
    pub automatic: Automatic,
    pub light: super::resume::Light,
    pub idle: super::resume::Idle,
    pub scheduler: Scheduler,
    pub io: Mutex<[Option<Instant>; 4]>,
    pub login: Mutex<()>,
    pub display: super::screen::Screen,
    last_brightness: std::sync::atomic::AtomicU8,
    // A fan trial and a package transaction must never start together.
    pub upgrade_gate: Mutex<()>,
    pub fan_uncertain: std::sync::atomic::AtomicBool,
}

fn auto_fans() -> bool {
    Trial::read() == Some(Trial::Idle)
        && Controller::read()
            .reading()
            .is_some_and(|r| r.fan == Fan::Auto)
}

impl Queue {
    pub fn observe_light(&self, level: Option<u8>) {
        if let Some(n @ 1..=50) = level {
            self.last_brightness
                .store(n, std::sync::atomic::Ordering::Release);
        }
    }
    pub fn last_level(&self, saved: Option<u8>) -> Option<u8> {
        let n = self
            .last_brightness
            .load(std::sync::atomic::Ordering::Acquire);
        (n > 0).then_some(n).or(saved)
    }

    pub fn read(
        &self,
        what: Inspection,
        now: Instant,
        op: impl FnOnce() -> Outcome<Value>,
    ) -> Outcome<Value> {
        let mut times = self.io.lock().map_err(|_| tr::read_failed())?;
        let last = &mut times[what as usize];
        if last.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(3)) {
            return Err(tr::wait());
        }
        *last = Some(Instant::now().max(now));
        op()
    }
    pub fn stop(&self) -> Outcome<()> {
        let _active = self
            .scheduler
            .reserve(Priority::Exit)
            .ok_or_else(tr::wait)?;
        let _io = self.io.lock().map_err(|_| tr::read_failed())?;
        self.display.drain()?;
        self.automatic.stop()
    }
    pub fn write(&self, mut change: Change, writable: bool) -> Result<&'static str, String> {
        use std::sync::atomic::Ordering;
        if !writable {
            return Err(tr::preview_readonly().into());
        }
        if matches!(change, Change::Display { .. }) {
            return self
                .display
                .manual(|| change.execute_single(self))
                .map_err(str::to_owned);
        }
        let _trial = if matches!(change, Change::TestCurve { .. }) {
            Some(self.upgrade_gate.try_lock().map_err(|_| tr::wait())?)
        } else {
            None
        };
        let screen_revision = self.display.revision();
        let priority = match change {
            Change::StopCurve | Change::Automatic { .. } => Priority::Recovery,
            Change::Profile { .. }
            | Change::QuickProfile { .. }
            | Change::Linux { .. }
            | Change::Preset { .. }
            | Change::AutomaticBattery { .. }
            | Change::ToggleAutomatic { .. }
            | Change::RetryRestore { .. } => Priority::Manual,
            _ => Priority::Action,
        };
        let active = self.scheduler.reserve(priority).ok_or_else(tr::wait)?;
        let _io = self.io.lock().map_err(|_| tr::read_failed())?;
        if priority == Priority::Recovery {
            if auto_fans() {
                self.fan_uncertain.store(false, Ordering::Release);
                return Ok(tr::confirmed());
            }
            let result = change.execute_single(self);
            let restored = auto_fans();
            self.fan_uncertain.store(!restored, Ordering::Release);
            return if restored {
                Ok(tr::confirmed())
            } else {
                result
                    .and(Err(tr::no_confirmation()))
                    .map_err(str::to_owned)
            };
        }
        if self.fan_uncertain.load(Ordering::Acquire) {
            if auto_fans() {
                self.fan_uncertain.store(false, Ordering::Release);
            } else if matches!(
                change,
                Change::Profile { .. }
                    | Change::QuickProfile { .. }
                    | Change::Preset { .. }
                    | Change::TestCurve { .. }
                    | Change::RetryRestore { .. }
            ) {
                return Err(tr::advanced_unconfirmed().into());
            }
        }
        // The tray requests a target, never a stale cached starting profile.
        if let Change::QuickProfile { target } = change {
            let previous = Controller::read()
                .reading()
                .ok_or_else(tr::controller_missing)?
                .mode;
            change = Change::Profile { target, previous };
        }
        if let Change::Profile { target, previous } = &mut change {
            let seen = Controller::read()
                .reading()
                .ok_or_else(tr::controller_missing)?
                .mode;
            if seen == *target {
                self.automatic.manual()?;
                return Ok(tr::confirmed());
            }
            if active.previous_switch == Some((*previous, seen)) {
                *previous = seen;
            }
        }
        change.commit(self, screen_revision)
    }
}
