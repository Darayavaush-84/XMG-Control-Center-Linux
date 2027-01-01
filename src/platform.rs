//! Interfacce Linux disponibili all'utente della sessione Plasma.
use crate::i18n as tr;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};
pub fn read_trim(p: &Path) -> Option<String> {
    Some(fs::read_to_string(p).ok()?.trim().into())
}
pub fn battery_dir() -> Option<PathBuf> {
    fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .map(|d| d.path())
        .find(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with("BAT")
                && read_trim(&p.join("type")).as_deref() == Some("Battery")
        })
}
const PPD: &str = "org.freedesktop.UPower.PowerProfiles";
const PP_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
const KDE: &str = "org.kde.ScreenBrightness";
const ROOT: &str = "/org/kde/ScreenBrightness";
const SCREEN: &str = "org.kde.ScreenBrightness.Display";
const XMG: &str = "org.xmg.Backlight";
const XPATH: &str = "/org/xmg/Backlight1";
const XI: &str = "org.xmg.Backlight1";
pub static PROFILES: std::sync::LazyLock<[(&str, &str, &str); 3]> =
    std::sync::LazyLock::new(|| {
        [
            ("power-saver", tr::power_saver(), tr::saver_description()),
            ("balanced", tr::balanced(), tr::balanced_description()),
            (
                "performance",
                tr::performance(),
                tr::performance_description(),
            ),
        ]
    });
#[cfg(test)]
pub(crate) use tests::bus;

#[cfg(not(test))]
pub(crate) fn bus(system: bool, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new("/usr/bin/busctl")
        .args([
            if system { "--system" } else { "--user" },
            "--timeout=2s",
            "--auto-start=no",
            "--json=short",
        ])
        .args(args)
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    String::from_utf8(o.stdout).ok()
}
pub(crate) fn prop(
    system: bool,
    service: &str,
    path: &str,
    interface: &str,
    n: &str,
) -> Option<Value> {
    let raw = bus(system, &["get-property", service, path, interface, n])?;
    serde_json::from_str::<Value>(&raw)
        .ok()?
        .get("data")
        .cloned()
}
pub(crate) fn tray_available() -> bool {
    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    prop(
        false,
        WATCHER,
        "/StatusNotifierWatcher",
        WATCHER,
        "IsStatusNotifierHostRegistered",
    ) == Some(Value::Bool(true))
}

#[derive(Clone, Debug)]
pub struct Panel {
    pub path: String,
    pub max: i64,
    pub percent: u8,
}
fn panel() -> Option<Panel> {
    let displays = prop(false, KDE, ROOT, KDE, "DisplaysDBusNames")?;
    for id in displays.as_array()?.iter().filter_map(|s| s.as_str()) {
        if !id.starts_with("display") || !id[7..].bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let path = format!("{ROOT}/{id}");
        if prop(false, KDE, &path, SCREEN, "IsInternal") != Some(Value::Bool(true)) {
            continue;
        }
        let max = prop(false, KDE, &path, SCREEN, "MaxBrightness")?.as_i64()?;
        let current = prop(false, KDE, &path, SCREEN, "Brightness")?.as_i64()?;
        if (1..=i32::MAX as i64).contains(&max) && (0..=max).contains(&current) {
            return Some(Panel {
                path,
                max,
                percent: ((100 * current + max / 2) / max) as u8,
            });
        }
    }
    None
}
fn xmg(method: &str, args: &[&str]) -> Option<Value> {
    let mut a = vec!["call", XMG, XPATH, XI, method];
    a.extend_from_slice(args);
    let response = bus(false, &a)?;
    let reply = serde_json::from_str::<Value>(&response).ok()?;
    let entry = serde_json::from_str::<Value>(reply["data"][0].as_str()?).ok()?;
    if entry["apiVersion"] != 1 || !entry["error"].is_null() {
        return None;
    }
    entry.get("result").cloned()
}
#[cfg(not(test))]
fn lighting(args: &[&str]) -> Option<Value> {
    // Incorporato nell'eseguibile. Nessuna shell e nessun processo privilegiato.
    let output = std::process::Command::new("/usr/bin/timeout")
        .args([
            "6s",
            "/usr/bin/python3",
            "-I",
            "-S",
            "-B",
            "-c",
            include_str!("ite_lights.py"),
        ])
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        crate::diagnostics::record_ite_error(&output.stderr);
        return None;
    }
    let v: Value = serde_json::from_slice(&output.stdout).ok()?;
    if v["level"].as_u64()? > 50 || !v["power"].is_boolean() || !v["can_dim"].is_boolean() {
        return None;
    }
    Some(v)
}
#[cfg(test)]
fn lighting(args: &[&str]) -> Option<Value> {
    assert_eq!(args, ["read"]);
    None
}
fn style_args(last: &crate::keyboard::Keyboard, operation: &str) -> Vec<String> {
    use crate::keyboard::Keyboard;
    let mut args = vec![operation.to_owned(), last.level().to_string()];
    match *last {
        Keyboard::Uniform(rgb, _) => {
            args.push("rgb".into());
            args.extend(rgb.map(|n| n.to_string()));
        }
        Keyboard::Effect {
            mode,
            speed,
            color,
            direction,
            ..
        } => {
            args.push("effect".into());
            args.extend([mode, speed, color, direction].map(|n| n.to_string()));
        }
        Keyboard::Level(_) => {}
    }
    args
}

// The HID helper rechecks power and the dark report under its device lock.
pub(crate) fn restore_dark(last: &crate::keyboard::Keyboard, ac: bool) -> bool {
    if !(1..=50).contains(&last.level()) {
        return false;
    }
    let args = style_args(last, if ac { "resume" } else { "resume-battery" });
    lighting(&args.iter().map(String::as_str).collect::<Vec<_>>())
        .is_some_and(|v| v["power"] == true && v["level"] == last.level())
}

#[derive(Debug, Default, Clone)]
pub struct State {
    pub turbo: Option<u16>,
    pub boot: crate::turbo::Boot,
    pub lightbar: Option<bool>,
    pub bar_effect: Option<crate::e20::BarEffect>,
    pub bar_rgb: Option<[u8; 3]>,
    pub bar_control: Option<crate::e20::BarControl>,
    pub advanced_access: bool,
    pub supply_supported: bool,
    pub lightbar_access: bool,
    pub active: String,
    pub profiles: Vec<String>,
    pub screen: Option<Panel>,
    pub backend: String,
    pub key_power: bool,
    pub key_dim: bool,
    pub key_max: u8,
    pub ite_level: Option<u8>,
    pub ite_mode: Option<u8>,
    pub ite_effect: Option<[u8; 3]>,
    pub ite_on: bool,
    pub usb_busy: bool,
    pub keyboard: bool,
}
impl State {
    pub fn read() -> Self {
        let mut state = Self::read_keyboard();
        state.read_screen();
        state.read_profiles();
        state.read_bar();
        state.turbo = crate::turbo::current();
        state.boot = crate::turbo::Boot::read();
        state
    }

    pub(crate) fn read_screen(&mut self) {
        self.screen = panel();
    }

    pub(crate) fn read_bar(&mut self) {
        (
            (self.lightbar, self.bar_effect, self.bar_rgb),
            self.bar_control,
        ) = crate::e20::bar_info();
        self.advanced_access = crate::advanced::installed();
        self.lightbar_access = crate::e20::local_lightbar();
    }

    pub(crate) fn read_profiles(&mut self) {
        self.supply_supported = [
            ("product_name", "XMG NEO (CML/E20)"),
            ("board_name", "GMxMPxW"),
            ("bios_version", "N.1.06"),
            ("ec_firmware_release", "1.18"),
        ]
        .into_iter()
        .all(|(key, value)| {
            read_trim(&Path::new("/sys/class/dmi/id").join(key)).as_deref() == Some(value)
        }) && matches!(
            read_trim(Path::new("/sys/class/power_supply/AC0/online")).as_deref(),
            Some("1" | "0")
        );
        self.active = active_profile().unwrap_or_default().into();
        let modes = prop(true, PPD, PP_PATH, PPD, "Profiles").unwrap_or_default();
        self.profiles = modes
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x["Profile"]["data"].as_str().map(String::from))
            .collect();
    }

    pub(crate) fn read_keyboard() -> Self {
        let status = xmg("GetBackendStatus", &[]).unwrap_or_default();
        let backend = status["backend"].as_str().unwrap_or("offline").to_string();
        let caps = &status["capabilities"];
        let usable = matches!(backend.as_str(), "direct_usb" | "usb" | "sysfs" | "tcc");
        let usb_busy = status["reason"]
            .as_str()
            .is_some_and(|s| s.contains("Kernel driver owns USB"));
        let keyboard = fs::read_dir("/sys/bus/usb/devices")
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                let p = e.path();
                read_trim(&p.join("idVendor")).as_deref() == Some("048d")
                    && read_trim(&p.join("idProduct")).as_deref() == Some("6004")
            });
        let key_max = caps["maxBrightness"].as_u64().unwrap_or(0).min(50) as u8;
        let lights = if keyboard
            && !usable
            && matches!(backend.as_str(), "blocked" | "unavailable" | "offline")
        {
            lighting(&["read"])
        } else {
            None
        };
        let ite_level = lights
            .as_ref()
            .and_then(|v| v["level"].as_u64())
            .map(|n| n as u8);
        let ite_on = lights.as_ref().is_some_and(|v| v["power"] == true);
        Self {
            ite_level,
            ite_mode: lights
                .as_ref()
                .and_then(|v| v["mode"].as_u64())
                .and_then(|m| u8::try_from(m).ok()),
            ite_effect: lights.as_ref().and_then(|v| {
                let byte = |key: &str| u8::try_from(v[key].as_u64()?).ok();
                Some([byte("speed")?, byte("color")?, byte("direction")?])
            }),
            ite_on,
            backend: if ite_level.is_some() {
                "hidraw".into()
            } else {
                backend
            },
            usb_busy: usb_busy && ite_level.is_none(),
            keyboard,
            key_power: ite_level.is_some() || (usable && caps["power"] == true),
            key_dim: lights.as_ref().is_some_and(|v| v["can_dim"] == true)
                || (usable && key_max > 0 && caps["brightness"] == true),
            key_max: if ite_level.is_some() { 50 } else { key_max },
            ..Self::default()
        }
    }
    pub fn title(&self) -> &'static str {
        PROFILES
            .iter()
            .find(|p| p.0 == self.active)
            .map(|p| p.1)
            .unwrap_or(tr::unavailable())
    }
}
#[derive(Clone, Debug)]
pub enum Action {
    Turbo(u16, u16),
    Boot(crate::turbo::Boot),
    Advanced(crate::advanced::Command),
    Lightbar(bool),
    Xmg(crate::e20::Request, crate::e20::Mode),
    Mode(&'static str),
    Display(u8),
    Power(bool),
    Keys(u8),
    Color([u8; 3], u8),
    Effect {
        mode: u8,
        level: u8,
        speed: u8,
        color: u8,
        direction: u8,
    },
}
pub(crate) fn active_profile() -> Option<&'static str> {
    let v = prop(true, PPD, PP_PATH, PPD, "ActiveProfile")?;
    PROFILES.iter().map(|p| p.0).find(|m| v == *m)
}

// Re-read rather than repeat a Set whose result is uncertain. Only the
// previously active value and a temporarily unavailable service can settle.
fn confirm_profile(
    target: &str,
    old: &str,
    mut read: impl FnMut() -> Option<&'static str>,
    mut pause: impl FnMut(),
) -> bool {
    let started = std::time::Instant::now();
    for attempt in 0..3 {
        if attempt != 0 {
            if started.elapsed() > std::time::Duration::from_millis(450) {
                break;
            }
            pause();
        }
        match read() {
            Some(m) if m == target => return true,
            Some(m) if m != old => return false,
            _ => {}
        }
    }
    false
}

pub(crate) fn apply_profile_if(target: &'static str, expected: &str) -> Result<(), &'static str> {
    apply_profile_when(target, expected, || true)
}

pub(crate) fn apply_profile_when(
    target: &'static str,
    expected: &str,
    valid: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    if !PROFILES.iter().any(|p| p.0 == target) || !PROFILES.iter().any(|p| p.0 == expected) {
        return Err(tr::command_missing());
    }
    crate::session::coordinate(crate::session::Choice::Linux, tr::no_confirmation(), || {
        let mut state = State::default();
        state.read_profiles();
        if !Action::Mode(target).permitted(&state) {
            return Err(tr::command_missing());
        }
        // The Power Profiles service can change independently of this app.
        // Check again *after* obtaining the reservation and reading Profiles.
        let current = active_profile().ok_or_else(tr::no_confirmation)?;
        if current == target {
            return Ok(());
        }
        if current != expected || state.active != expected || !valid() {
            return Err(tr::state_changed());
        }
        let sent = bus(
            true,
            &[
                "set-property",
                PPD,
                PP_PATH,
                PPD,
                "ActiveProfile",
                "s",
                target,
            ],
        )
        .is_some();
        let observed = confirm_profile(target, current, active_profile, || {
            std::thread::sleep(std::time::Duration::from_millis(80))
        });
        if sent && observed {
            Ok(())
        } else {
            Err(tr::no_confirmation())
        }
    })
}

impl Action {
    pub(crate) fn permitted(&self, s: &State) -> bool {
        match self {
            Self::Turbo(..)
            | Self::Boot(_)
            | Self::Xmg(_, _)
            | Self::Lightbar(_)
            | Self::Advanced(_) => false, // Validated separately.
            Self::Mode(m) => {
                PROFILES.iter().any(|p| p.0 == *m) && s.profiles.iter().any(|p| p == m)
            }
            Self::Display(v) => s.screen.is_some() && (5..=100).contains(v),
            Self::Keys(v) => s.key_dim && *v <= s.key_max && *v > 0,
            Self::Power(on) => s.key_power && (s.ite_level.is_none() || !on && s.ite_on),
            Self::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            } => {
                s.ite_level.is_some()
                    && (1..=50).contains(level)
                    && *speed <= 10
                    && match mode {
                        5 => *speed == 0 && *color == 0 && *direction == 0,
                        3 => *color == 0 && (1..=4).contains(direction),
                        9 => *color == 0 && *direction == 0,
                        2 | 4 | 6 | 10 | 14 | 17 => (1..=8).contains(color) && *direction == 0,
                        _ => false,
                    }
            }
            Self::Color(_, level) => s.ite_level.is_some() && (1..=50).contains(level),
        }
    }
    pub fn apply(&self, readonly: bool) -> Result<(), &'static str> {
        if readonly {
            return Err(tr::preview_readonly());
        }
        if let Self::Turbo(target, previous) = self {
            return crate::turbo::set(*target, *previous);
        }
        if let Self::Boot(value) = self {
            return value.save();
        }
        if let Self::Advanced(command) = self {
            return command.apply();
        }
        if let Self::Lightbar(on) = self {
            return crate::e20::set_lightbar(*on);
        }
        if let Self::Xmg(request, previous) = self {
            return crate::e20::apply(*request, *previous);
        }
        let mut state = State::default();
        match self {
            Self::Mode(target) => {
                let current = active_profile().ok_or_else(tr::no_confirmation)?;
                return apply_profile_if(target, current);
            }
            Self::Display(_) => state.read_screen(),
            _ => state = State::read_keyboard(),
        }
        if !self.permitted(&state) {
            return Err(tr::command_missing());
        }
        let ok = match self {
            Self::Turbo(..)
            | Self::Boot(_)
            | Self::Xmg(_, _)
            | Self::Lightbar(_)
            | Self::Advanced(_)
            | Self::Mode(_) => false,
            Self::Display(v) => {
                let panel = state.screen.unwrap();
                // Releasing the slider often confirms a level already applied while dragging.
                if panel.percent == *v {
                    return Ok(());
                }
                let value = ((panel.max * i64::from(*v) + 50) / 100).max(1);
                bus(
                    false,
                    &[
                        "call",
                        KDE,
                        &panel.path,
                        SCREEN,
                        "SetBrightness",
                        "iu",
                        &value.to_string(),
                        "0",
                    ],
                )
                .is_some()
            }
            Self::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            } => lighting(&[
                "effect",
                &mode.to_string(),
                &level.to_string(),
                &speed.to_string(),
                &color.to_string(),
                &direction.to_string(),
            ])
            .is_some_and(|v| v["power"] == true && v["level"] == *level && v["mode"] == *mode),
            Self::Color([r, g, b], level) => lighting(&[
                "rgb",
                &r.to_string(),
                &g.to_string(),
                &b.to_string(),
                &level.to_string(),
            ])
            .is_some_and(|v| v["power"] == true && v["level"] == *level && v["mode"] == 51),
            Self::Keys(level) if state.ite_level.is_some() => {
                // Only a reset report under the HID lock can select the saved
                // style. A normal dimmer change keeps the current device mode.
                let saved = crate::startup::Saved::read().manual_keyboard(*level);
                let args = style_args(&saved, "manual-level");
                lighting(&args.iter().map(String::as_str).collect::<Vec<_>>())
                    .is_some_and(|v| v["power"] == true && v["level"] == *level)
            }
            Self::Power(false) if state.ite_level.is_some() => {
                lighting(&["off"]).is_some_and(|v| v["power"] == false)
            }
            Self::Power(p) => {
                xmg("SetPower", &["b", &p.to_string()]).is_some_and(|r| r["success"] == true)
            }
            Self::Keys(v) => {
                xmg("SetBrightness", &["i", &v.to_string()]).is_some_and(|r| r["success"] == true)
            }
        };
        if ok {
            if state.ite_level.is_some() {
                match self {
                    Self::Power(false) => crate::e20::keyboard_hint(false),
                    Self::Keys(_) | Self::Color(..) | Self::Effect { .. } => {
                        crate::e20::keyboard_hint(true)
                    }
                    _ => {}
                }
            }
            Ok(())
        } else {
            Err(tr::no_confirmation())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_passes_only_the_known_style_and_session_level() {
        use crate::keyboard::Keyboard;
        assert_eq!(
            style_args(&Keyboard::Level(31), "resume-battery"),
            ["resume-battery", "31"]
        );
        assert_eq!(
            style_args(&Keyboard::Uniform([255; 3], 50), "resume"),
            ["resume", "50", "rgb", "255", "255", "255"]
        );
        let wave = Keyboard::Effect {
            mode: 3,
            level: 18,
            speed: 4,
            color: 0,
            direction: 2,
        };
        assert_eq!(
            style_args(&wave, "resume-battery"),
            ["resume-battery", "18", "effect", "3", "4", "0", "2"]
        );
        for n in [0, 51, 255] {
            assert!(!restore_dark(&Keyboard::Level(n), true));
        }
    }

    #[test]
    fn no_service() {
        let s = State::default();
        for a in [
            Action::Keys(5),
            Action::Power(true),
            Action::Mode("balanced"),
            Action::Display(25),
        ] {
            assert!(!a.permitted(&s));
        }
    }
    #[test]
    fn only_reported_modes() {
        let s = State {
            profiles: vec!["balanced".into(), "boost".into()],
            ..State::default()
        };
        assert!(Action::Mode("balanced").permitted(&s));
        assert!(!Action::Mode("performance").permitted(&s));
        assert!(!Action::Mode("boost").permitted(&s));
    }
    #[test]
    fn brightness_limits() {
        let s = State {
            screen: Some(Panel {
                path: String::new(),
                max: 10000,
                percent: 30,
            }),
            key_dim: true,
            key_max: 40,
            ..State::default()
        };
        assert!(Action::Display(30).permitted(&s));
        for v in [0, 4, 101] {
            assert!(!Action::Display(v).permitted(&s))
        }
        assert!(!Action::Keys(41).permitted(&s));
        assert!(Action::Keys(40).permitted(&s));
    }
    #[test]
    fn readonly() {
        for a in [
            Action::Turbo(4500, 5100),
            Action::Boot(Default::default()),
            Action::Xmg(crate::e20::Request::Auto, crate::e20::Mode::Enthusiast),
            Action::Xmg(
                crate::e20::Request::Profile(crate::e20::Mode::Balanced),
                crate::e20::Mode::Enthusiast,
            ),
            Action::Mode("balanced"),
            Action::Display(50),
            Action::Keys(1),
            Action::Power(false),
            Action::Lightbar(false),
            Action::Lightbar(true),
            Action::Advanced(crate::advanced::Command::Trial(crate::advanced::DEFAULT)),
            Action::Advanced(crate::advanced::Command::Restore),
            Action::Advanced(crate::advanced::Command::Bar(Default::default())),
            Action::Color([255, 0, 0], 25),
        ] {
            assert_eq!(a.apply(true), Err(tr::preview_readonly()));
        }
    }

    // La suite non apre mai i bus di sistema e di sessione del portatile.
    thread_local! {
        static MODE: std::cell::RefCell<String> = std::cell::RefCell::new("balanced".to_string());
        static DIM: std::cell::Cell<i64> = const {std::cell::Cell::new(3000)};
        static DIM_WRITES: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
    }
    pub(crate) fn bus(system: bool, args: &[&str]) -> Option<String> {
        use serde_json::json;
        let data=match (system,args){
        (true,["get-property",PPD,PP_PATH,PPD,"ActiveProfile"])=>MODE.with(|m|json!(*m.borrow())),
        (true,["get-property",PPD,PP_PATH,PPD,"Profiles"])=>json!([{"Profile":{"data":"balanced"}},{"Profile":{"data":"power-saver"}},{"Profile":{"data":"performance"}}]),
        (true,["set-property",PPD,PP_PATH,PPD,"ActiveProfile","s","performance"])=>return None,
        (true,["set-property",PPD,PP_PATH,PPD,"ActiveProfile","s",mode])=>{MODE.with(|m|*m.borrow_mut()=mode.to_string());return Some(String::new())},
        (false,["get-property",KDE,ROOT,KDE,"DisplaysDBusNames"])=>json!(["display0","display1"]),
        (false,["get-property",KDE,path,SCREEN,"IsInternal"])=>json!(path.ends_with("/display1")),
        (false,["get-property",KDE,_,SCREEN,"MaxBrightness"])=>json!(10000),
        (false,["get-property",KDE,_,SCREEN,"Brightness"])=>DIM.with(|c|json!(c.get())),
        (false,["call",KDE,"/org/kde/ScreenBrightness/display1",SCREEN,"SetBrightness","iu",value,"0"])=>{
             DIM_WRITES.with(|c|c.set(c.get()+1));
             DIM.with(|c|c.set(value.parse().unwrap())); return Some(String::new())
        }
        (false,["call",XMG,XPATH,XI,"GetBackendStatus"])=>json!([json!({"apiVersion":1,"result":{"backend":"blocked","reason":"Kernel driver owns USB interface(s) 1","capabilities":{"brightness":true,"power":true,"maxBrightness":50}}}).to_string()]),
        _=>panic!("Richiesta inattesa {args:?}")
       };
        Some(json!({"data":data}).to_string())
    }
    #[test]
    fn internal_display_only() {
        let screen = panel().unwrap();
        assert_eq!(screen.percent, 30);
        assert!(screen.path.ends_with("/display1"));
        Action::Display(35).apply(false).unwrap();
        assert_eq!(panel().unwrap().percent, 35);
        Action::Display(35).apply(false).unwrap();
        assert_eq!(DIM_WRITES.with(|n| n.get()), 1);
    }
    #[test]
    fn blocked_service_denies_writes() {
        let state = State::read();
        assert!(state.usb_busy);
        assert!(Action::Keys(10).apply(false).is_err());
        assert!(Action::Power(true).apply(false).is_err());
    }
    #[test]
    fn stale_linux_profile_is_not_restored_after_a_late_manual_choice() {
        MODE.with(|m| *m.borrow_mut() = "power-saver".into());
        assert_eq!(
            apply_profile_if("balanced", "performance"),
            Err(tr::state_changed())
        );
        assert!(apply_profile_if("balanced", "").is_err());
        assert_eq!(
            apply_profile_when("balanced", "power-saver", || false),
            Err(tr::state_changed())
        );
        assert_eq!(active_profile(), Some("power-saver"));
        assert!(apply_profile_if("power-saver", "performance").is_ok());
        assert_eq!(active_profile(), Some("power-saver"));
    }

    #[test]
    fn delayed_linux_result_waits_for_readback_and_respects_newer_changes() {
        let mut pauses = 0;
        let mut values = [None, Some("balanced"), Some("performance")].into_iter();
        assert!(confirm_profile(
            "performance",
            "balanced",
            || values.next().unwrap(),
            || pauses += 1
        ));
        assert_eq!(pauses, 2);
        let mut values = [Some("balanced"), Some("power-saver"), Some("performance")].into_iter();
        assert!(!confirm_profile(
            "performance",
            "balanced",
            || values.next().unwrap(),
            || {}
        ));
        assert_eq!(values.len(), 1);
        let mut reads = 0;
        assert!(!confirm_profile(
            "performance",
            "balanced",
            || {
                reads += 1;
                None
            },
            || {}
        ));
        assert_eq!(reads, 3);
    }

    #[test]
    fn mode_and_permission_denied() {
        Action::Mode("power-saver").apply(false).unwrap();
        assert_eq!(State::read().active, "power-saver");
        assert!(Action::Mode("performance").apply(false).is_err());
        assert_eq!(State::read().active, "power-saver");
    }

    #[test]
    fn hid_level_controls() {
        let mut s = State {
            ite_level: Some(0),
            key_dim: true,
            key_power: true,
            key_max: 50,
            ..State::default()
        };
        assert!(!Action::Power(false).permitted(&s));
        assert!(Action::Keys(15).permitted(&s));
        assert!(!Action::Keys(0).permitted(&s));
        s.ite_on = true;
        s.ite_level = Some(15);
        assert!(Action::Power(false).permitted(&s));
        s.key_dim = false;
        assert!(!Action::Keys(15).permitted(&s));
    }
    #[test]
    fn effects_require_supported_parameters_and_explicit_application() {
        let mut s = State::default();
        let wave = |direction| Action::Effect {
            mode: 3,
            level: 25,
            speed: 5,
            color: 0,
            direction,
        };
        assert!(!wave(1).permitted(&s));
        s.ite_level = Some(0);
        assert!(wave(1).permitted(&s));
        assert!(!wave(0).permitted(&s));
        assert!(!wave(5).permitted(&s));
        assert!(wave(1).apply(true).is_err());
    }
    #[test]
    fn rgb_requires_confirmed_device_and_valid_level() {
        let mut s = State::default();
        assert!(!Action::Color([1, 2, 3], 25).permitted(&s));
        s.ite_level = Some(20);
        for level in [1, 25, 50] {
            assert!(Action::Color([1, 2, 3], level).permitted(&s));
        }
        for level in [0, 51, 255] {
            assert!(!Action::Color([1, 2, 3], level).permitted(&s));
        }
    }
}
