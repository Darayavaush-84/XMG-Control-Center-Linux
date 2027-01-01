//! Only the authorized account can publish the system preset. The service
//! checks the AC timer directly, so it never needs a stale copy of that flag.
use crate::{app, config, e20, i18n as tr, keyboard::Keyboard, startup::Saved};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const HELPER: &str = "/usr/lib/xmg-control-center/e20-keyboard";
const POLICY: &str = "/usr/share/polkit-1/actions/local.xmg.e20.keyboard.policy";
const CONFIG: &str = "/etc/xmg-e20-keyboard-boot.conf";

pub fn system() -> bool {
    // App-only installations have no driver account or power options.
    // A missing module at runtime must never trigger a second HID write.
    Path::new("/usr/lib/xmg-control-center/e20-profile").exists() || Path::new(CONFIG).exists()
}

fn command(saved: &Saved, battery: bool) -> Option<String> {
    let light = match saved.boot_keyboard()? {
        Keyboard::Level(n) => format!("level {n}"),
        Keyboard::Uniform([r, g, b], level) => format!("rgb {r} {g} {b} {level}"),
        Keyboard::Effect {
            mode,
            level,
            speed,
            color,
            direction,
        } => format!("effect {mode} {level} {speed} {color} {direction}"),
    };
    Some(format!("{} {light}", u8::from(battery)))
}

fn current(expected: Option<&str>) -> bool {
    let path = Path::new(CONFIG);
    match expected {
        None => matches!(path.try_exists(), Ok(false)),
        Some(value) => {
            e20::trusted_file(CONFIG, false)
                && config::document(path).ok().flatten().as_deref() == Some(value.as_bytes())
        }
    }
}

pub fn sync() -> Result<(), &'static str> {
    if !system() || !e20::authorized_user() {
        return Ok(());
    }
    let saved = Saved::checked()?;
    let battery = app::resume::battery_setting();
    let args = command(&saved, battery.unwrap_or(false));
    if args.is_some() && battery.is_none() {
        return Err(tr::invalid_settings());
    }
    let uid = std::fs::metadata("/proc/self")
        .map_err(|_| tr::boot_failed())?
        .uid();
    let expected = args.as_ref().map(|a| format!("v1 {uid} {a}\n"));
    if current(expected.as_deref()) {
        return Ok(());
    }
    if !e20::trusted_file(HELPER, true)
        || !e20::trusted_file(POLICY, false)
        || !e20::noninteractive(
            "local.xmg.e20.keyboard",
            POLICY,
            include_bytes!("../driver/local.xmg.e20.keyboard.policy"),
        )
    {
        return Err(tr::boot_failed());
    }
    let status = std::process::Command::new("/usr/bin/timeout")
        .args(["3s", "/usr/bin/pkexec"])
        .args(["--disable-internal-agent", HELPER])
        .args(
            args.as_deref()
                .unwrap_or("disable")
                .split_ascii_whitespace(),
        )
        .status()
        .map_err(|_| tr::boot_failed())?;
    if status.success() && current(expected.as_deref()) {
        Ok(())
    } else {
        Err(tr::boot_failed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_selected_and_confirmed_keyboard_values_are_published() {
        let saved = Saved::default();
        assert!(command(&saved, true).is_none());
        let mut saved = saved;
        saved.options = crate::startup::Options::all(true);
        assert!(command(&saved, true).is_none());
        let mut value = serde_json::to_value(saved).unwrap();
        for (style, expected) in [
            (json!({"Level":36}), "level 36"),
            (json!({"Uniform":[[255,128,0],50]}), "rgb 255 128 0 50"),
            (
                json!({"Effect":{"mode":3,"level":17,"speed":5,"color":0,"direction":2}}),
                "effect 3 17 5 0 2",
            ),
        ] {
            value["keyboard"] = style;
            let mut s: Saved = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(command(&s, true), Some(format!("1 {expected}")));
            assert_eq!(command(&s, false), Some(format!("0 {expected}")));
            s.options.keyboard = false;
            assert!(command(&s, true).is_none());
            s.options.keyboard = true;
            s.options.enabled = false;
            assert!(command(&s, true).is_none());
        }
        value["keyboard_off"] = json!(true);
        let s = serde_json::from_value(value).unwrap();
        assert_eq!(command(&s, true).as_deref(), Some("1 level 0"));
    }
}
