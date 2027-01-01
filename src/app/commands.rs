//! The webview describes a choice, never a path, privilege level or command line.
pub(super) use super::queue::Queue;
use super::{policy::Rules, profiles, Launch};
use crate::{
    advanced::{self, Bar, Command, Curve},
    config::{self, Supply},
    cooling::Sample,
    e20::{self, BarEffect, Fan, Mode, Request},
    i18n as tr,
    pack::Pack,
    platform::{Action, State, PROFILES},
    startup::{Options, Saved},
    turbo::{self, Boot},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

pub(super) type Outcome<T> = Result<T, &'static str>;

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Serialize)]
#[serde(transparent)]
struct Language(String);

impl Default for Language {
    fn default() -> Self {
        Self("system".into())
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = String::deserialize(deserializer)?;
        if code == "system" || tr::catalogs().contains_key(&code) {
            Ok(Self(code))
        } else {
            Err(serde::de::Error::custom("Unsupported language"))
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Appearance {
    theme: Theme,
    #[serde(default)]
    language: Language,
}

impl Appearance {
    const FILE: &'static str = "interface.json";

    pub(super) fn read() -> Self {
        let read = || {
            let path = config::directory()?.join(Self::FILE);
            let meta = path.symlink_metadata().ok()?;
            if !meta.is_file() || meta.len() > 512 {
                return None;
            }
            serde_json::from_slice(&std::fs::read(path).ok()?).ok()
        };
        read().unwrap_or_default()
    }

    pub(super) fn activate(&self) {
        tr::set_language(&self.language.0);
    }

    fn save(self) -> Outcome<()> {
        let data = serde_json::to_vec(&self).map_err(|_| tr::invalid_settings())?;
        config::save(Self::FILE, &data).map_err(|_| tr::save_failed())?;
        self.activate();
        Ok(())
    }
}

// Only an explicit null can request deletion, never an omitted value.
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Change {
    AutomaticBattery {
        revision: String,
        enabled: bool,
    },
    ToggleAutomatic {
        revision: String,
        enabled: bool,
    },
    AutomaticRules {
        revision: String,
        rules: Rules,
    },
    RetryRestore {
        revision: String,
    },
    EditPreset {
        revision: String,
        #[serde(deserialize_with = "present")]
        id: Option<u32>,
        #[serde(deserialize_with = "present")]
        value: Option<profiles::Preset>,
    },
    Preset {
        revision: String,
        id: u32,
    },
    ToggleKeyboard,
    #[serde(skip)]
    QuickProfile {
        target: Mode,
    },
    Bios {
        confirmed: bool,
    },
    Profile {
        target: Mode,
        previous: Mode,
    },
    Automatic {
        previous: Mode,
    },
    Turbo {
        target: u16,
        previous: u16,
    },
    Boot {
        profile: Option<Mode>,
        limit: Option<u16>,
        previous: Boot,
    },
    Display {
        percent: u8,
        #[serde(default)]
        adjusting: bool,
    },
    Linux {
        profile: String,
    },
    KeyboardBattery {
        enabled: bool,
    },
    KeyboardKeepawake {
        enabled: bool,
    },
    KeyboardPower {
        on: bool,
    },
    Brightness {
        level: u8,
    },
    Color {
        rgb: [u8; 3],
        level: u8,
    },
    Effect {
        mode: u8,
        level: u8,
        speed: u8,
        color: u8,
        direction: u8,
    },
    BarPower {
        on: bool,
    },
    BarStyle {
        bar: Bar,
    },
    StoreFanPreset {
        revision: String,
        curve: Curve,
    },
    TestCurve {
        curve: Curve,
    },
    StopCurve,
    Sync {
        enabled: bool,
    },
    Supply {
        enabled: bool,
        plugged: String,
        battery: String,
    },
    Login {
        options: Options,
    },
    Appearance {
        value: Appearance,
    },
}

pub(super) fn linux_profile(key: &str) -> Outcome<&'static str> {
    PROFILES
        .iter()
        .map(|p| p.0)
        .find(|p| *p == key)
        .ok_or_else(tr::command_missing)
}

fn boot_supported(limit: Option<u16>) -> bool {
    limit.is_some() && e20::trusted_file("/usr/lib/xmg-control-center/e20-boot", true)
}

pub(super) fn allow_bar(style: bool) -> Outcome<()> {
    let mut state = State::default();
    state.read_bar();
    let on_ac = e20::on_ac() == Some(true);
    let auto = e20::Controller::read()
        .reading()
        .is_some_and(|r| r.writable && r.fan == Fan::Auto);
    if !on_ac {
        return Err(tr::ac_only());
    }
    if !auto {
        return Err(tr::bar_readonly());
    }
    if style {
        if state.bar_control.is_some_and(|c| !c.supported)
            || state.bar_rgb.is_none()
            || state.bar_effect == Some(BarEffect::Conditional)
        {
            return Err(tr::bar_layout());
        }
    } else if !state.lightbar_access {
        return Err(tr::bar_readonly());
    }
    Ok(())
}

fn set_login(options: Options) -> Outcome<&'static str> {
    if options.enabled && !options.any() {
        return Err(tr::invalid_settings());
    }
    let mut saved = Saved::checked()?;
    let state = State::read();
    let estimate = e20::current_estimate(e20::on_ac());
    let mode = e20::Controller::read()
        .reading()
        .filter(|r| r.fan == Fan::Auto && Some(r.mode) == estimate)
        .map(|r| r.mode);
    saved.configure(options, &state, mode);
    saved.save().map_err(|_| tr::login_save_error())?;
    crate::keyboard_boot::sync()?;
    if !saved.options.enabled {
        Ok(tr::restore_disabled())
    } else if saved.missing() {
        Ok(tr::restore_partial())
    } else if saved.options.keyboard && saved.level_only() {
        Ok(tr::level_recorded())
    } else {
        Ok(tr::login_saved())
    }
}

fn set_supply(enabled: bool, plugged: String, battery: String) -> Outcome<&'static str> {
    let next = Supply {
        enabled,
        plugged: linux_profile(&plugged)?,
        battery: linux_profile(&battery)?,
    };
    if enabled {
        let mut state = State::default();
        state.read_profiles();
        if !state.supply_supported {
            return Err(tr::supply_model());
        }
        if ![plugged, battery]
            .iter()
            .all(|v| state.profiles.contains(v))
        {
            return Err(tr::supply_unavailable());
        }
    }
    next.save().map_err(|_| tr::save_failed())?;
    Ok(if enabled {
        tr::supply_saved()
    } else {
        tr::supply_disabled()
    })
}

impl Change {
    pub fn commit(self, q: &Queue, screen_revision: u64) -> Result<&'static str, String> {
        let Self::Preset { revision, id } = self else {
            return self.execute_single(q).map_err(str::to_owned);
        };
        let preset = profiles::get(&revision, id)?;
        let applied = preset.apply(q, screen_revision)?;
        let saved = if applied.manual {
            q.automatic.manual()
        } else {
            Ok(())
        };
        match (applied.result, saved) {
            (Ok(()), Ok(())) => Ok(tr::confirmed()),
            (Ok(()), Err(e)) => Err(e.into()),
            (Err(e), Ok(())) => Err(e),
            (Err(e), Err(s)) => Err(format!("{e}\n{s}")),
        }
    }

    pub fn execute_single(self, q: &Queue) -> Outcome<&'static str> {
        let action = match self {
            Self::AutomaticBattery { revision, enabled } => {
                q.automatic.battery(&revision, enabled)?;
                return Ok(tr::confirmed());
            }
            Self::ToggleAutomatic { revision, enabled } => {
                q.automatic.toggle(&revision, enabled)?;
                return Ok(tr::confirmed());
            }
            Self::AutomaticRules { revision, rules } => {
                q.automatic.rules(&revision, rules)?;
                return Ok(tr::confirmed());
            }
            Self::RetryRestore { revision } => {
                q.automatic.retry(&revision)?;
                return Ok(tr::confirmed());
            }
            Self::EditPreset {
                revision,
                id,
                value,
            } => {
                profiles::edit(&revision, id, value)?;
                return Ok(tr::confirmed());
            }
            Self::Preset { .. } | Self::QuickProfile { .. } => return Err(tr::invalid_settings()),
            Self::ToggleKeyboard => {
                let s = State::read_keyboard();
                if s.ite_on {
                    q.observe_light(s.ite_level);
                    Action::Power(false)
                } else if s.ite_level.is_some() && s.key_dim {
                    Action::Keys(q.last_level(Saved::read().last_level()).unwrap_or(25))
                } else {
                    return Err(tr::command_missing());
                }
            }
            Self::Bios { confirmed } => {
                if !confirmed {
                    return Err(tr::invalid_settings());
                }
                super::firmware::reboot()?;
                return Ok(tr::confirmed());
            }
            Self::Appearance { value } => {
                value.save()?;
                return Ok(tr::confirmed());
            }
            Self::Sync { enabled } => {
                config::save_sync(enabled).map_err(|_| tr::preference_error())?;
                return Ok(if enabled {
                    tr::sync_enabled()
                } else {
                    tr::separate()
                });
            }
            Self::Login { options } => {
                let _lock = q.login.lock().map_err(|_| tr::wait())?;
                return set_login(options);
            }
            Self::Supply {
                enabled,
                plugged,
                battery,
            } => return set_supply(enabled, plugged, battery),
            Self::Profile { target, previous } => Action::Xmg(Request::Profile(target), previous),
            Self::Automatic { previous } => Action::Xmg(Request::Auto, previous),
            // Change the panel immediately. Only the final level can update login.json.
            Self::Display {
                percent,
                adjusting: true,
            } => {
                Action::Display(percent).apply(false)?;
                return Ok(tr::confirmed());
            }
            Self::Display {
                percent,
                adjusting: false,
            } => Action::Display(percent),
            Self::Linux { profile } => Action::Mode(linux_profile(&profile)?),
            Self::Turbo { target, previous } => Action::Turbo(target, previous),
            Self::Boot {
                profile,
                limit,
                previous,
            } => {
                let value = Boot { profile, limit };
                if Boot::read() != previous || value == previous {
                    return Err(tr::state_changed());
                }
                if value.enabled() && !boot_supported(turbo::current()) {
                    return Err(tr::turbo_unsupported());
                }
                Action::Boot(value)
            }
            Self::KeyboardBattery { enabled } => {
                let _lock = q.login.lock().map_err(|_| tr::wait())?;
                super::resume::set_battery(enabled)?;
                crate::keyboard_boot::sync()?;
                if enabled {
                    q.light.capture(&State::read_keyboard());
                }
                return Ok(tr::confirmed());
            }
            Self::KeyboardKeepawake { enabled } => {
                advanced::set_keyboard_timer(enabled)?;
                if enabled {
                    q.light.capture(&State::read_keyboard());
                }
                return Ok(tr::confirmed());
            }
            Self::KeyboardPower { on } => Action::Power(on),
            Self::Brightness { level } => Action::Keys(level),
            Self::Color { rgb, level } => Action::Color(rgb, level),
            Self::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            } => Action::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            },
            Self::BarPower { on } => {
                allow_bar(false)?;
                Action::Lightbar(on)
            }
            Self::BarStyle { bar } => {
                allow_bar(true)?;
                Action::Advanced(Command::Bar(bar))
            }
            Self::StoreFanPreset { revision, curve } => {
                super::fan_profile::store(&revision, curve)?;
                return Ok(tr::confirmed());
            }
            Self::TestCurve { curve } => Action::Advanced(Command::Trial(curve.points())),
            Self::StopCurve => Action::Advanced(Command::Restore),
        };
        match action {
            Action::Display(level) => super::screen::final_level(level)?,
            _ => action.apply(false)?,
        }
        match action {
            Action::Xmg(Request::Profile(target), prev) => q.scheduler.switched(prev, target),
            Action::Keys(level) | Action::Color(_, level) | Action::Effect { level, .. } => {
                q.light.confirmed(&action);
                q.observe_light(Some(level))
            }
            Action::Power(false) => q.light.confirmed(&action),
            _ => {}
        }
        let persisted = if matches!(
            action,
            Action::Xmg(Request::Profile(_), _) | Action::Mode(_)
        ) {
            q.automatic.manual()
        } else {
            Ok(())
        };
        let _lock = q.login.lock().map_err(|_| tr::save_command_error())?;
        let mut saved = Saved::read();
        if saved.options.enabled {
            let old = saved.clone();
            let state = match action {
                Action::Keys(_) => State::read_keyboard(),
                Action::Turbo(..) => State {
                    turbo: turbo::current(),
                    ..State::default()
                },
                _ => State::default(),
            };
            saved.remember(&action, &state);
            if saved != old {
                saved.save().map_err(|_| tr::save_command_error())?;
            }
        }
        if matches!(
            action,
            Action::Keys(_) | Action::Power(_) | Action::Color(..) | Action::Effect { .. }
        ) {
            crate::keyboard_boot::sync()?;
        }
        persisted?;
        Ok(match action {
            Action::Boot(_) => tr::boot_saved(),
            Action::Turbo(..) => tr::turbo_applied(),
            _ => tr::confirmed(),
        })
    }
}

fn read_controls(q: &Queue) -> Value {
    let state = State::read();
    if state.ite_on {
        q.observe_light(state.ite_level);
        q.light.capture(&state);
    }
    let stored = Saved::checked();
    let login_invalid = stored.is_err();
    let saved = stored.unwrap_or_default();
    let list = profiles::read();
    let invalid = list.is_err();
    let (revision, items) = list.unwrap_or_default();
    json!({
        "fanPreset": super::fan_profile::read(),
        "automatic":q.automatic.view(),"custom":items,"customRevision":revision,"customInvalid":invalid,
        "turbo":state.turbo, "boot":state.boot, "bootSupported":boot_supported(state.turbo),
        "panel":state.screen.map(|s|s.percent),
        "keyboardBoot":crate::keyboard_boot::system(),
        "keyboardBootOwner":e20::authorized_user(),
        "keyboard":{"present":state.keyboard,"backend":state.backend, "busy":state.usb_busy,
            "rejected":crate::diagnostics::last_ite_error(),
            "canPower":state.key_power,"canDim":state.key_dim,"max":state.key_max,
            "level":state.ite_level,"mode":state.ite_mode,"on":state.ite_on,"effect":state.ite_effect,
            "batteryRestore":super::resume::battery_option(),
            "keepawake":advanced::keyboard_timer(), "savedRgb":saved.uniform(),"lastLevel":q.last_level(saved.last_level())},
        "bar":{"on":state.lightbar,"canPower":state.lightbar_access,"effect":state.bar_effect,
            "rgb":state.bar_rgb,"control":state.bar_control},
        "advanced":state.advanced_access, "active":state.active, "profiles":state.profiles,
        "supplySupported":state.supply_supported,"supply":Supply::read(),
        "sync":config::sync_setting(),"login":saved,"loginInvalid":login_invalid,"savedLimit":saved.turbo_limit(),
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Inspection {
    Gpu,
    Ec,
    Battery,
    Check,
}

impl Inspection {
    fn read(self) -> Outcome<Value> {
        match self {
            Self::Gpu => Ok(json!({"powerdFailed": crate::gpu::powerd_failure()})),
            Self::Ec => {
                let s = Sample::read().map_err(|e| e.label())?;
                Ok(json!({
                    "data":s, "degrees":[s.degrees(0),s.degrees(1)],
                    "selection":s.selection().map(|(f,m)|(f.label(),m)),
                    "reason":s.reason(),"note":s.gpu_note(),"limit":s.limit_detail(),
                }))
            }
            Self::Battery => {
                let pack = Pack::read().map_err(|e| e.label())?;
                Ok(json!({"summary":pack.display(),"note":pack.note(),
                    "difference":crate::battery::read_battery().comparison(pack)}))
            }
            Self::Check => advanced::preflight_state()
                .map(|text| json!(text))
                .map_err(|e| e.label()),
        }
    }
}

async fn worker<T: Send + 'static, E: Into<String> + Send + 'static>(
    queue: tauri::State<'_, Arc<Queue>>,
    operation: impl FnOnce(&Queue) -> Result<T, E> + Send + 'static,
) -> Result<T, String> {
    let queue = Arc::clone(&queue);
    tauri::async_runtime::spawn_blocking(move || operation(&queue))
        .await
        .map_err(|e| e.to_string())?
        .map_err(Into::into)
}

#[tauri::command]
pub(super) async fn apply(
    app: tauri::AppHandle,
    launch: tauri::State<'_, Launch>,
    queue: tauri::State<'_, Arc<Queue>>,
    change: Change,
) -> Result<&'static str, String> {
    let writable = launch.writable();
    let update = !matches!(change, Change::Display { .. } | Change::Brightness { .. });
    let outcome = worker(queue, move |q| q.write(change, writable)).await;
    if update && writable {
        super::tray::refresh(&app, false);
    }
    outcome
}

#[tauri::command]
pub(super) async fn controls(queue: tauri::State<'_, Arc<Queue>>) -> Result<Value, String> {
    worker(queue, |q| {
        let _io = q.io.lock().map_err(|_| tr::read_failed())?;
        Ok::<_, &'static str>(read_controls(q))
    })
    .await
}

#[tauri::command]
pub(super) async fn inspect(
    queue: tauri::State<'_, Arc<Queue>>,
    what: Inspection,
) -> Result<Value, String> {
    worker(queue, move |q| q.read(what, Instant::now(), || what.read())).await
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
