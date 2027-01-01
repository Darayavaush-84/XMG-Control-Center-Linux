//! Restore only confirmed settings, once per graphical login.
use crate::e20::{self, Fan, Mode, Request};
use crate::i18n as tr;
use crate::keyboard::Keyboard;
use crate::platform::{self, Action, State};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub enabled: bool,
    pub keyboard: bool,
    pub bar: bool,
    pub screen: bool,
    pub xmg: bool,
    pub linux: bool,
    #[serde(default)]
    pub turbo: bool,
}

impl Options {
    pub fn all(enabled: bool) -> Self {
        Self {
            enabled,
            keyboard: true,
            bar: true,
            screen: true,
            xmg: true,
            linux: true,
            turbo: false,
        }
    }
    pub fn any(&self) -> bool {
        self.keyboard || self.bar || self.screen || self.xmg || self.linux || self.turbo
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    // This token belongs to the bytes just loaded, never to the saved schema.
    #[serde(skip)]
    revision: Option<String>,
    pub options: Options,
    keyboard: Option<Keyboard>,
    // Keep an explicit off state separate from the last positive level and style.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    keyboard_off: bool,
    bar: Option<bool>,
    screen: Option<u8>,
    xmg: Option<Mode>,
    linux: Option<String>,
    #[serde(default)]
    turbo: Option<u16>,
}

fn location() -> Option<PathBuf> {
    Some(crate::config::directory()?.join("login.json"))
}

fn linux_key(mode: &str) -> Option<&'static str> {
    platform::PROFILES.iter().map(|p| p.0).find(|&s| s == mode)
}
impl Saved {
    fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 4096 {
            return None;
        }
        let data: Self = serde_json::from_slice(bytes).ok()?;
        if data
            .turbo
            .is_some_and(|n| !crate::turbo::LEVELS.contains(&n))
            || data.screen.is_some_and(|v| !(5..=100).contains(&v))
            || data.linux.as_ref().is_some_and(|v| linux_key(v).is_none())
        {
            return None;
        }
        if data.keyboard_off && data.keyboard.is_none() {
            return None;
        }
        if let Some(k) = &data.keyboard {
            let fixture = State {
                ite_level: Some(1),
                ite_on: true,
                key_power: true,
                key_dim: true,
                key_max: 50,
                ..State::default()
            };
            if !k.action().permitted(&fixture) {
                return None;
            }
        }
        Some(data)
    }

    fn load(path: &Path) -> Result<Self, &'static str> {
        let Some(bytes) = crate::config::document(path).map_err(|_| tr::read_failed())? else {
            return Ok(Self::default());
        };
        let mut data = Self::decode(&bytes).ok_or_else(tr::invalid_settings)?;
        data.revision = Some(crate::config::revision(Some(&bytes)));
        Ok(data)
    }

    pub(crate) fn checked() -> Result<Self, &'static str> {
        Self::load(&location().ok_or_else(tr::path_missing)?)
    }

    pub fn read() -> Self {
        Self::checked().unwrap_or_default()
    }

    fn store(&mut self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if Self::decode(&bytes).is_none() {
            return Err(io::Error::other(tr::invalid_settings()));
        }
        let absent = crate::config::revision(None);
        let token = self.revision.as_deref().unwrap_or(&absent);
        self.revision =
            Some(crate::config::replace_at(path, token, &bytes).map_err(io::Error::other)?);
        Ok(())
    }

    pub fn save(&mut self) -> io::Result<()> {
        self.store(&location().ok_or_else(|| io::Error::other(tr::path_missing()))?)
    }

    pub fn configure(&mut self, options: Options, s: &State, mode: Option<Mode>) {
        if options.enabled {
            if options.keyboard {
                if let Some(k) = Keyboard::capture(s, self.keyboard.clone()) {
                    self.keyboard_off = k.level() == 0;
                    if !self.keyboard_off || self.keyboard.is_none() {
                        self.keyboard = Some(k);
                    }
                }
            } else {
                self.keyboard = None;
                self.keyboard_off = false;
            }
            if options.bar {
                self.bar = s.lightbar.or(self.bar);
            } else {
                self.bar = None;
            }
            if options.screen {
                self.screen = s
                    .screen
                    .as_ref()
                    .map(|p| p.percent)
                    .filter(|v| (5..=100).contains(v))
                    .or(self.screen);
            } else {
                self.screen = None;
            }
            if options.xmg {
                self.xmg = mode.or(self.xmg);
            } else {
                self.xmg = None;
            }
            if options.turbo {
                self.turbo = s.turbo.or(self.turbo);
            } else {
                self.turbo = None;
            }
            if options.linux {
                self.linux = linux_key(&s.active).map(String::from).or(self.linux.take());
            } else {
                self.linux = None;
            }
        }
        self.options = options;
    }

    pub fn remember(&mut self, a: &Action, s: &State) {
        let o = &self.options;
        if !o.enabled {
            return;
        }
        match *a {
            Action::Turbo(v, _) if o.turbo && s.turbo == Some(v) => self.turbo = Some(v),
            Action::Display(v) if o.screen => self.screen = Some(v),
            Action::Lightbar(v) if o.bar => self.bar = Some(v),
            Action::Advanced(crate::advanced::Command::Bar(_)) if o.bar => self.bar = Some(true),
            // The notifier may be absent, delayed or superseded by a newer
            // choice. Only a confirmed Linux action updates its saved value.
            Action::Xmg(Request::Profile(mode), _) if o.xmg => self.xmg = Some(mode),
            Action::Mode(m) if o.linux => self.linux = Some(m.into()),
            Action::Color(rgb, n) if o.keyboard => {
                self.keyboard_off = false;
                self.keyboard = Some(Keyboard::Uniform(rgb, n));
            }
            Action::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            } if o.keyboard => {
                self.keyboard_off = false;
                self.keyboard = Some(Keyboard::Effect {
                    mode,
                    level,
                    speed,
                    color,
                    direction,
                });
            }
            Action::Keys(n) if o.keyboard => {
                self.keyboard_off = false;
                self.keyboard = Some(
                    Keyboard::capture(s, self.keyboard.clone())
                        .filter(|k| k.level() > 0)
                        .or_else(|| self.keyboard.clone())
                        .unwrap_or(Keyboard::Level(n))
                        .with_level(n),
                );
            }
            Action::Power(false) if o.keyboard => {
                self.keyboard_off = true;
                self.keyboard.get_or_insert(Keyboard::Level(0));
            }
            _ => {}
        }
    }
    // A deliberate turn-on can reuse the style retained while switched off.
    pub(crate) fn manual_keyboard(&self, level: u8) -> Keyboard {
        self.keyboard
            .clone()
            .filter(|_| self.options.enabled && self.options.keyboard)
            .map_or(Keyboard::Level(level), |k| k.with_level(level))
    }
    pub(crate) fn boot_keyboard(&self) -> Option<Keyboard> {
        if !self.options.enabled || !self.options.keyboard {
            return None;
        }
        if self.keyboard_off {
            return Some(Keyboard::Level(0));
        }
        self.keyboard.clone()
    }
    pub fn uniform(&self) -> Option<[u8; 3]> {
        match self.keyboard {
            Some(Keyboard::Uniform(rgb, _)) if self.options.enabled && self.options.keyboard => {
                Some(rgb)
            }
            _ => None,
        }
    }
    pub(crate) fn observed_uniform(&self, state: &State) -> Option<Keyboard> {
        if self.keyboard_off || !state.ite_on || state.ite_mode != Some(51) {
            return None;
        }
        let level = self.last_level()?;
        (state.ite_level == Some(level)).then_some(Keyboard::Uniform(self.uniform()?, level))
    }
    pub fn last_level(&self) -> Option<u8> {
        self.keyboard
            .as_ref()
            .map(Keyboard::level)
            .filter(|&n| n > 0 && self.options.enabled && self.options.keyboard)
    }
    pub fn level_only(&self) -> bool {
        !self.keyboard_off && matches!(self.keyboard,Some(Keyboard::Level(n)) if n>0)
    }
    pub fn turbo_limit(&self) -> Option<u16> {
        self.turbo
            .filter(|_| self.options.enabled && self.options.turbo)
    }
    pub fn missing(&self) -> bool {
        let o = &self.options;
        o.keyboard && self.keyboard.is_none()
            || o.screen && self.screen.is_none()
            || o.bar && self.bar.is_none()
            || o.xmg && self.xmg.is_none()
            || o.linux && self.linux.is_none()
            || o.turbo && self.turbo.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Turbo,
    Profile,
    Linux,
    Keyboard,
    Bar,
    Screen,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Turbo => "Turbo Boost",
            Self::Profile => tr::hardware_profile(),
            Self::Linux => tr::linux_profile(),
            Self::Keyboard => tr::keyboard(),
            Self::Bar => tr::bar(),
            Self::Screen => tr::screen(),
        }
    }
}

#[derive(Debug)]
enum Step {
    Skip,
    Wait,
    Apply(Action),
}

struct Observed<'a> {
    state: &'a State,
    ac: bool,
    controller: e20::Controller,
    estimate: Option<Mode>,
    local_profiles: bool,
}

impl Saved {
    fn for_supply(&self, supply: crate::config::Supply, state: &State, ac: Option<bool>) -> Self {
        let mut effective = self.clone();
        if supply.enabled && self.options.linux {
            effective.linux = supply
                .target(ac)
                .filter(|_| state.supply_supported)
                .map(str::to_owned);
        }
        effective
    }

    fn plan(&self, part: Part, now: &Observed<'_>) -> Step {
        use Step::*;
        let s = now.state;
        let o = &self.options;
        if !o.enabled {
            return Skip;
        }
        match part {
            Part::Turbo if o.turbo && s.boot.limit.is_none() => match (self.turbo, s.turbo) {
                (Some(target), Some(old)) if old != target => Apply(Action::Turbo(target, old)),
                (Some(_), None) => Wait,
                _ => Skip,
            },
            Part::Profile if o.xmg && now.ac && now.local_profiles && s.boot.profile.is_none() => {
                let Some(target) = self.xmg else { return Skip };
                let Some(obs) = now.controller.reading() else {
                    return Wait;
                };
                if !obs.writable || obs.fan != Fan::Auto {
                    Skip
                } else if Some(obs.mode) != now.estimate {
                    Wait
                } else if obs.mode == target {
                    Skip
                } else {
                    Apply(Action::Xmg(Request::Profile(target), obs.mode))
                }
            }
            Part::Linux if o.linux => {
                let Some(target) = self.linux.as_deref().and_then(linux_key) else {
                    return Skip;
                };
                if s.active == target {
                    return Skip;
                }
                if linux_key(&s.active).is_none() || !s.profiles.iter().any(|p| p == target) {
                    return Wait;
                }
                Apply(Action::Mode(target))
            }
            Part::Bar if o.bar && now.ac => {
                let Some(target) = self.bar else { return Skip };
                if s.lightbar == Some(target) {
                    return Skip;
                }
                if !s.lightbar_access || s.lightbar.is_none() {
                    return Wait;
                }
                match now.controller.reading() {
                    None => Wait,
                    Some(r) if r.writable && r.fan == Fan::Auto => Apply(Action::Lightbar(target)),
                    _ => Skip,
                }
            }
            Part::Keyboard if o.keyboard => {
                let Some(desired) = &self.keyboard else {
                    return Skip;
                };
                if s.ite_level.is_none() {
                    return Wait;
                }
                if self.keyboard_off || desired.level() == 0 {
                    return if !s.ite_on || s.ite_level == Some(0) {
                        Skip
                    } else if s.key_power {
                        Apply(Action::Power(false))
                    } else {
                        Wait
                    };
                }
                if matches!(desired, Keyboard::Level(n) if s.ite_on && s.ite_level==Some(*n))
                    || (matches!(desired, Keyboard::Effect { .. })
                        && Keyboard::capture(s, None).as_ref() == Some(desired))
                {
                    return Skip;
                }
                let a = desired.action();
                if a.permitted(s) {
                    Apply(a)
                } else {
                    Wait
                }
            }
            Part::Screen if o.screen => {
                let Some(n) = self.screen else { return Skip };
                match &s.screen {
                    None => Wait,
                    Some(p) if p.percent == n => Skip,
                    _ => Apply(Action::Display(n)),
                }
            }
            _ => Skip,
        }
    }
}

pub fn save_current() -> Result<(), &'static str> {
    let mut saved = Saved::checked()?;
    let s = State::read();
    let estimate = e20::current_estimate(e20::on_ac());
    let mode = e20::Controller::read()
        .reading()
        .filter(|r| r.fan == Fan::Auto && Some(r.mode) == estimate)
        .map(|r| r.mode);
    let mut options = Options::all(true);
    options.turbo = saved.options.turbo;
    saved.configure(options, &s, mode);
    if saved.missing() {
        return Err(tr::settings_missing());
    }
    saved.save().map_err(|_| tr::save_failed())?;
    crate::keyboard_boot::sync()
}

fn describe_action(action: &Action) -> String {
    match action {
        Action::Turbo(n, _) => crate::turbo::label(*n),
        Action::Boot(boot) => boot.description(),
        Action::Display(pct) => format!("{pct}%"),
        Action::Keys(level) => format!("{} {level}/50", tr::brightness()),
        Action::Color([r, g, b], level) => {
            format!("#{r:02X}{g:02X}{b:02X}, {} {level}/50", tr::brightness())
        }
        Action::Effect {
            mode,
            level,
            speed,
            color,
            direction,
        } => crate::effects::describe(*mode, *level, *speed, *color, *direction),
        Action::Lightbar(active) | Action::Power(active) => if *active {
            tr::enabled()
        } else {
            tr::disabled()
        }
        .into(),
        Action::Mode(key) => platform::PROFILES
            .iter()
            .find(|p| p.0 == *key)
            .map_or(tr::unknown(), |p| p.1)
            .into(),
        Action::Xmg(Request::Profile(mode), _) => mode.label().into(),
        Action::Xmg(Request::Auto, _) => tr::automatic().into(),
        Action::Advanced(crate::advanced::Command::Trial(_)) => tr::curve_trial().into(),
        Action::Advanced(crate::advanced::Command::Restore) => tr::automatic().into(),
        Action::Advanced(crate::advanced::Command::Bar(bar)) => bar.label(),
    }
}

const RESTORE_LIMIT: Duration = Duration::from_secs(e20::STARTUP_SECONDS);

pub(crate) fn try_automatic() -> Option<fs::File> {
    crate::session::reserve(false)
}

pub(crate) fn restoring() -> bool {
    crate::session::restoring()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Baseline {
    First,
    Initializing,
    Uncertain,
    Ready(Mode),
}

struct Restore {
    pending: Vec<Part>,
    baseline: Baseline,
    initial_linux: Option<String>,
    keep_profiles: bool,
}

impl Restore {
    fn new(options: &Options, dry: bool, system_keyboard: bool) -> Self {
        let pending = [
            (Part::Turbo, options.turbo),
            (Part::Keyboard, options.keyboard),
            (Part::Screen, options.screen),
            (Part::Profile, options.xmg),
            (Part::Linux, options.linux),
            (Part::Bar, options.bar),
        ]
        .into_iter()
        .filter(|(part, _)| !system_keyboard || *part != Part::Keyboard)
        .filter_map(|(part, enabled)| (enabled || dry).then_some(part))
        .collect();
        Self {
            pending,
            baseline: Baseline::First,
            initial_linux: None,
            keep_profiles: false,
        }
    }

    fn needs_energy(&self) -> bool {
        self.pending
            .iter()
            .any(|p| matches!(p, Part::Turbo | Part::Profile | Part::Linux))
    }

    // Keep observing a profile that was already restored when a later Linux
    // action still has to wait for the service to become available.
    fn watches_profile(&self) -> bool {
        self.pending.contains(&Part::Profile)
            || (self.pending.contains(&Part::Linux) && matches!(self.baseline, Baseline::Ready(_)))
    }

    fn expects(&self, controller: e20::Controller) -> bool {
        match self.baseline {
            Baseline::Ready(mode) => controller.reading().is_some_and(|r| r.mode == mode),
            _ => true,
        }
    }

    fn observe(&mut self, now: &Observed<'_>) {
        if self.pending.contains(&Part::Profile) || self.pending.contains(&Part::Linux) {
            if let Some(active) = linux_key(&now.state.active) {
                let initial = self.initial_linux.get_or_insert_with(|| active.into());
                if active != initial {
                    self.keep_profiles = true;
                }
            }
        }
        if !self.watches_profile() || now.state.boot.profile.is_some() {
            return;
        }
        if !self.pending.contains(&Part::Profile) && !self.expects(now.controller) {
            self.keep_profiles = true;
        }
        // Only the measured boot signature can lead to the expected Balanced
        // baseline. An arbitrary WMI failure tells us nothing about the old
        // selection. Even a mode whose power limits are settling is evidence.
        match now.controller {
            e20::Controller::Ready(r) => {
                self.keep_profiles |= match self.baseline {
                    Baseline::First => false,
                    Baseline::Initializing => r.mode != Mode::Balanced,
                    Baseline::Uncertain => true,
                    Baseline::Ready(old) => old != r.mode,
                };
                self.baseline = Baseline::Ready(r.mode);
            }
            e20::Controller::Initializing
                if matches!(self.baseline, Baseline::First | Baseline::Initializing) =>
            {
                self.baseline = Baseline::Initializing;
            }
            _ => self.baseline = Baseline::Uncertain,
        }
    }

    fn step(&self, saved: &Saved, part: Part, now: &Observed<'_>, defer_linux: bool) -> Step {
        if self.keep_profiles && matches!(part, Part::Profile | Part::Linux) {
            return Step::Skip;
        }
        if part == Part::Linux && defer_linux && saved.options.linux {
            return Step::Wait;
        }
        saved.plan(part, now)
    }

    fn read_state(&self) -> State {
        // Establish Linux's starting point before any slower USB / display
        // access. It will be rechecked immediately before a power command.
        let mut power = State::default();
        if self.pending.contains(&Part::Linux) {
            power.read_profiles();
        } else if self.pending.contains(&Part::Profile) {
            power.active = platform::active_profile().unwrap_or_default().into();
        }
        // Do not reopen USB or query the display once those settings are done.
        let mut state = if self.pending.contains(&Part::Keyboard) {
            State::read_keyboard()
        } else {
            State::default()
        };
        if self.pending.contains(&Part::Profile) || self.pending.contains(&Part::Turbo) {
            state.boot = crate::turbo::Boot::read();
        }
        if self.pending.contains(&Part::Turbo) {
            state.turbo = crate::turbo::current();
        }
        if self.pending.contains(&Part::Screen) {
            state.read_screen();
        }
        state.active = power.active;
        state.profiles = power.profiles;
        state.supply_supported = power.supply_supported;
        if self.pending.contains(&Part::Bar) {
            state.read_bar();
        }
        state
    }

    fn delay(&self, elapsed: Duration) -> Option<Duration> {
        if self.pending.is_empty() || elapsed >= RESTORE_LIMIT {
            return None;
        }
        Some(Duration::from_secs(1).min(RESTORE_LIMIT - elapsed))
    }
}

fn interrupted(initial: Option<u64>, current: Option<u64>, elapsed: Duration) -> bool {
    initial
        .zip(current)
        .is_some_and(|(start, end)| end < start || end - start > elapsed.as_secs() + 3)
}

pub fn restore(dry: bool) -> bool {
    let saved = match Saved::checked() {
        Ok(data) => data,
        Err(reason) => {
            eprintln!("{reason}");
            return false;
        }
    };
    if !saved.options.enabled || !saved.options.any() {
        return true;
    }
    let supply = crate::config::Supply::read();
    let started = Instant::now();
    let mut restore = Restore::new(&saved.options, dry, crate::keyboard_boot::system());
    let mut success = true;
    let mut energy = None;
    if !dry && restore.needs_energy() {
        energy = crate::session::reserve(true);
        if energy.is_none() {
            // Another process already owns power. Keep independent lighting
            // and panel options usable even if the session cannot coordinate.
            restore
                .pending
                .retain(|p| !matches!(p, Part::Turbo | Part::Profile | Part::Linux));
            eprintln!("{}", tr::wait());
            success = false;
        }
    }
    let initial_uptime = e20::uptime_seconds();
    let initial_supply = e20::on_ac();
    let mut announced = false;
    while started.elapsed() < RESTORE_LIMIT {
        if !dry && Saved::read() != saved {
            return false;
        }
        let needs_controller = restore.watches_profile() || restore.pending.contains(&Part::Bar);
        let controller = if needs_controller {
            e20::Controller::read()
        } else {
            e20::Controller::Absent
        };
        let state = restore.read_state();
        let ac = e20::on_ac();
        let effective = saved.for_supply(supply, &state, ac);
        let now = Observed {
            state: &state,
            ac: ac == Some(true),
            controller,
            estimate: if needs_controller {
                e20::current_estimate(ac)
            } else {
                None
            },
            local_profiles: e20::local_profiles(),
        };
        let preserving = restore.keep_profiles;
        restore.observe(&now);
        // Instant does not include suspend on Linux. A long discontinuity or
        // a different AC source invalidates the power choice from login.
        if ac != initial_supply
            || interrupted(initial_uptime, e20::uptime_seconds(), started.elapsed())
        {
            restore.keep_profiles = true;
        }
        if !dry && !preserving && restore.keep_profiles && restore.needs_energy() {
            eprintln!("{}  {}", tr::hardware_profile(), tr::state_changed());
        }
        if !dry && !announced && now.controller == e20::Controller::Initializing {
            eprintln!("{}", tr::initializing());
            announced = true;
        }
        let mut next = Vec::new();
        let mut profile_failed = false;
        for &part in &restore.pending {
            if part == Part::Linux && profile_failed {
                continue;
            }
            let step = restore.step(&effective, part, &now, next.contains(&Part::Profile));
            if dry {
                let action = match &step {
                    Step::Wait => tr::wait().to_string(),
                    Step::Skip => tr::nothing().to_string(),
                    Step::Apply(a) => format!("{} · {}", tr::apply(), describe_action(a)),
                };
                println!("{}  {}", part.name(), action);
                if matches!(step, Step::Wait) {
                    next.push(part);
                }
                continue;
            }
            match step {
                Step::Wait => next.push(part),
                Step::Skip if part == Part::Keyboard && effective.options.keyboard => {
                    // A real login may find the requested level already set.
                    // Ambiguous HID replies and dry runs must not affect the timer.
                    if let Some(level) = state.ite_level {
                        if state.ite_on == (level > 0) {
                            e20::keyboard_hint(state.ite_on);
                        }
                    }
                }
                Step::Skip => {}
                Step::Apply(action) => {
                    if started.elapsed() >= RESTORE_LIMIT || Saved::read() != saved {
                        return false;
                    }
                    let still_current = || {
                        started.elapsed() < RESTORE_LIMIT
                            && Saved::read() == saved
                            && e20::on_ac() == ac
                            && !interrupted(
                                initial_uptime,
                                e20::uptime_seconds(),
                                started.elapsed(),
                            )
                    };
                    let outcome = match action {
                        Action::Xmg(Request::Profile(target), previous) => {
                            let outcome = e20::apply_login_if(target, previous, || {
                                still_current()
                                    && crate::turbo::Boot::read().profile.is_none()
                                    && platform::active_profile().unwrap_or_default()
                                        == state.active
                            });
                            if outcome.is_ok() {
                                restore.baseline = Baseline::Ready(target);
                            }
                            outcome
                        }
                        Action::Mode(target) => {
                            platform::apply_profile_when(target, &state.active, || {
                                still_current()
                                    && crate::config::Supply::read() == supply
                                    && (!restore.watches_profile()
                                        || restore.expects(e20::Controller::read()))
                            })
                        }
                        _ => action.apply(false),
                    };
                    if let Err(reason) = outcome {
                        eprintln!("{}  {reason}", part.name());
                        success = false;
                        profile_failed = part == Part::Profile;
                    }
                }
            }
        }
        if dry || next.is_empty() {
            return success;
        }
        restore.pending = next;
        if !restore.needs_energy() {
            drop(energy.take());
        }
        let Some(delay) = restore.delay(started.elapsed()) else {
            break;
        };
        std::thread::sleep(delay);
    }
    eprintln!(
        "{}  {}",
        tr::incomplete(),
        restore
            .pending
            .iter()
            .map(|p| p.name())
            .collect::<Vec<_>>()
            .join(", ")
    );
    false
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
