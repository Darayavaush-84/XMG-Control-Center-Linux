//! Firmware setup is available only through an explicit, confirmed command.
use crate::{i18n as tr, platform};
use std::path::Path;

pub(super) fn bios_available() -> bool {
    platform::bus(
        true,
        &[
            "call",
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "CanRebootToFirmwareSetup",
        ],
    )
    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    .is_some_and(|v| matches!(v["data"][0].as_str(), Some("yes" | "challenge")))
        && Path::new("/usr/bin/systemctl").is_file()
}
pub(super) fn reboot() -> Result<(), &'static str> {
    if bios_available()
        && std::process::Command::new("/usr/bin/systemctl")
            .args(["--check-inhibitors=yes", "--firmware-setup", "reboot"])
            .status()
            .is_ok_and(|v| v.success())
    {
        Ok(())
    } else {
        Err(tr::bios_failed())
    }
}
