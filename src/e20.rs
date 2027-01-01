//! Stato XMG tramite il driver E20. La stima da powercap è un ripiego di sola lettura.
use crate::i18n as tr;
use crate::platform::read_trim;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Balanced,
    Enthusiast,
    Overboost,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Enthusiast => "Enthusiast",
            Self::Overboost => "Overboost",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    long_uw: u64,
    short_uw: u64,
}

impl Limits {
    fn sample(read: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let value = |name| read(name)?.parse::<u64>().ok().filter(|v| *v > 0);
        Some(Self {
            long_uw: value("constraint_0_power_limit_uw")?,
            short_uw: value("constraint_1_power_limit_uw")?,
        })
    }

    fn from_reader(read: impl Fn(&str) -> Option<String>) -> Option<Self> {
        if read("name").as_deref() != Some("package-0")
            || read("enabled").as_deref() != Some("1")
            || read("constraint_0_name").as_deref() != Some("long_term")
            || read("constraint_1_name").as_deref() != Some("short_term")
        {
            return None;
        }
        let first = Self::sample(&read)?;
        // Non mostrare una coppia mista durante il passaggio fra due profili.
        (first == Self::sample(&read)?).then_some(first)
    }

    pub fn read() -> Option<Self> {
        let path = Path::new("/sys/class/powercap/intel-rapl:0");
        Self::from_reader(|key| read_trim(&path.join(key)))
    }

    pub(crate) fn microwatts(self) -> (u64, u64) {
        (self.long_uw, self.short_uw)
    }

    pub fn watts(self) -> (String, String) {
        let fmt = |uw: u64| tr::number(format!("{} W", uw as f64 / 1_000_000.0));
        (fmt(self.long_uw), fmt(self.short_uw))
    }

    pub fn estimate(
        self,
        on_ac: Option<bool>,
        product: &str,
        board: &str,
        bios: &str,
    ) -> Option<Mode> {
        if on_ac != Some(true)
            || product != "XMG NEO (CML/E20)"
            || board != "GMxMPxW"
            || bios != "N.1.06"
        {
            return None;
        }
        match (self.long_uw, self.short_uw) {
            (35_000_000, 60_000_000) => Some(Mode::Balanced),
            (55_000_000, 80_000_000) => Some(Mode::Enthusiast),
            (120_000_000, 120_000_000) => Some(Mode::Overboost),
            _ => None,
        }
    }
}

pub const DRIVER_VERSION: &str = "0.4.0";
const DRIVER: &str = "/sys/bus/wmi/drivers/xmg-e20";
const MODULE: &str = "/sys/module/xmg_e20";
const GUID: &str = "ABBC0F6F-8EA1-11D1-00A0-C90629100000-";
const HELPER: &str = "/usr/lib/xmg-control-center/e20-control";
const PROFILE: &str = "/usr/lib/xmg-control-center/e20-profile";
const PROFILE_POLICY: &str = "/usr/share/polkit-1/actions/local.xmg.e20.profile.policy";

pub(crate) fn trusted_file(path: &str, executable: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    Path::new(path).symlink_metadata().is_ok_and(|m| {
        m.is_file()
            && m.uid() == 0
            && m.mode() & 0o022 == 0
            && (!executable || m.mode() & 0o001 != 0)
    })
}

pub(crate) fn loaded_version() -> Option<String> {
    read_trim(Path::new("/sys/module/xmg_e20/version"))
}

pub(crate) fn compatible(version: Option<&str>) -> bool {
    matches!(version, Some("0.2.0" | "0.2.1")) || monitor_protocol(version)
}

pub(crate) fn monitor_protocol(version: Option<&str>) -> bool {
    matches!(version, Some("0.3.0" | "0.3.1" | DRIVER_VERSION))
}

pub(crate) fn supported_driver() -> bool {
    compatible(loaded_version().as_deref())
}

pub(crate) fn control_available() -> bool {
    supported_driver() && trusted_file(HELPER, true) && Path::new("/usr/bin/pkexec").is_file()
}

pub(crate) fn device_path() -> Option<std::path::PathBuf> {
    let driver = Path::new(DRIVER);
    if driver.join("module").canonicalize().ok()? != Path::new(MODULE) {
        return None;
    }
    let mut devices = std::fs::read_dir(driver)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(GUID));
    let device = devices.next()?.path();
    devices.next().is_none().then_some(device)
}

const BAR: &str = "/usr/lib/xmg-control-center/e20-lightbar";
const BAR_POLICY: &str = "/usr/share/polkit-1/actions/local.xmg.e20.lightbar.policy";

pub(crate) fn authorized_user() -> bool {
    use std::os::unix::fs::MetadataExt;
    const ACCOUNT: &str = "/etc/xmg-e20.user";
    trusted_file(ACCOUNT, false)
        && std::fs::metadata("/proc/self").is_ok_and(|m| {
            read_trim(Path::new(ACCOUNT)).is_some_and(|s| s.starts_with(&format!("{}:", m.uid())))
        })
}

pub fn local_lightbar() -> bool {
    supported_driver()
        && authorized_user()
        && trusted_file(BAR, true)
        && trusted_file(BAR_POLICY, false)
        && Path::new("/usr/bin/pkexec").is_file()
}

fn parse_lightbar(text: &str) -> Option<bool> {
    match text {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

// Read the most complete attribute available. Existing helpers keep their ABI.
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarEffect {
    Fixed,
    Sequence,
    Conditional,
}

impl BarEffect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => tr::bar_fixed(),
            Self::Sequence => tr::bar_sequence(),
            Self::Conditional => tr::bar_conditional(),
        }
    }
}

fn parse_bar_info(raw: &str) -> (Option<bool>, Option<BarEffect>) {
    match raw {
        "sequence" => (Some(true), Some(BarEffect::Sequence)),
        "fixed" => (Some(true), Some(BarEffect::Fixed)),
        "conditional" => (Some(true), Some(BarEffect::Conditional)),
        "off" => (Some(false), None),
        _ => (None, None),
    }
}

type BarInfo = (Option<bool>, Option<BarEffect>, Option<[u8; 3]>);

fn bar_channels(raw: &str) -> Option<BarInfo> {
    let (effect, rgb) = raw.split_once(' ')?;
    let (power, effect) = parse_bar_info(effect);
    if power.is_none() || rgb.len() != 6 || !rgb.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let color = u32::from_str_radix(rgb, 16).ok()?.to_be_bytes();
    Some((power, effect, Some([color[1], color[2], color[3]])))
}

#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarControl {
    pub value: u8,
    pub supported: bool,
}

fn bar_details(raw: &str) -> Option<(BarInfo, BarControl)> {
    let mut fields = raw.strip_prefix("v1 ")?.splitn(3, ' ');
    let hex = fields.next()?;
    if hex.len() != 2 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u8::from_str_radix(hex, 16).ok()?;
    let supported = match fields.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    let channels = bar_channels(fields.next()?)?;
    let effect = if value & 4 != 0 {
        "off"
    } else if value & 2 != 0 {
        "conditional"
    } else if value & 0x80 != 0 {
        "sequence"
    } else {
        "fixed"
    };
    if parse_bar_info(effect) != (channels.0, channels.1) || (supported && value & 0x32 != 0) {
        return None;
    }
    Some((channels, BarControl { value, supported }))
}

pub fn bar_info() -> (BarInfo, Option<BarControl>) {
    let Some(dev) = device_path() else {
        return Default::default();
    };
    match std::fs::read_to_string(dev.join("xmg_bar_details")) {
        Ok(raw) => {
            return bar_details(raw.trim())
                .map(|(channels, control)| (channels, Some(control)))
                .unwrap_or_default()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Default::default(),
    }
    (legacy_bar(&dev), None)
}

fn legacy_bar(dev: &Path) -> BarInfo {
    match std::fs::read_to_string(dev.join("xmg_bar_style")) {
        Ok(raw) => return bar_channels(raw.trim()).unwrap_or_default(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return (None, None, None),
    }
    match std::fs::read_to_string(dev.join("xmg_lightbar_info")) {
        Ok(raw) => {
            let (power, effect) = parse_bar_info(raw.trim());
            (power, effect, None)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (lightbar(), None, None),
        Err(_) => (None, None, None),
    }
}

pub fn lightbar() -> Option<bool> {
    parse_lightbar(&read_trim(&device_path()?.join("xmg_lightbar"))?)
}

pub fn set_lightbar(on: bool) -> Result<(), &'static str> {
    if !local_lightbar() || lightbar() != Some(!on) {
        return Err(tr::bar_changed());
    }
    let status = std::process::Command::new("/usr/bin/pkexec")
        .args([
            "--disable-internal-agent",
            BAR,
            if on { "on" } else { "off" },
        ])
        .status()
        .map_err(|_| tr::bar_unavailable())?;
    match status.code() {
        Some(0) if lightbar() == Some(on) => Ok(()),
        Some(126 | 127) => Err(tr::bar_denied()),
        _ => Err(tr::bar_unconfirmed()),
    }
}

pub fn local_profiles() -> bool {
    supported_driver()
        && authorized_user()
        && trusted_file(PROFILE, true)
        && trusted_file(PROFILE_POLICY, false)
}

impl Mode {
    pub const ALL: [Mode; 3] = [Self::Balanced, Self::Enthusiast, Self::Overboost];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Enthusiast => "enthusiast",
            Self::Overboost => "overboost",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fan {
    Auto,
    Boost,
    External,
    Curve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Profile(Mode),
    Auto,
}

impl Request {
    fn helper(self, local: bool) -> &'static str {
        match self {
            Self::Profile(_) if local => PROFILE,
            _ => HELPER,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Profile(mode) => mode.key(),
            Self::Auto => "auto",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub mode: Mode,
    pub fan: Fan,
    pub writable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    Absent,
    Initializing,
    Unavailable,
    Ready(Reading),
}

pub const STARTUP_SECONDS: u64 = 90;

pub fn uptime_seconds() -> Option<u64> {
    read_trim(Path::new("/proc/uptime")).and_then(|line| line.split_once('.')?.0.parse().ok())
}

pub fn on_ac() -> Option<bool> {
    match read_trim(Path::new("/sys/class/power_supply/AC0/online"))?.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

// Battery PLs are shared by multiple modes. They may gate a command but
// cannot supply a missing profile or authorize any other EC control.
pub(crate) fn battery_limits(limits: Option<Limits>, version: Option<&str>) -> bool {
    version == Some(DRIVER_VERSION)
        && limits.map(Limits::microwatts) == Some((50_000_000, 50_000_000))
}

pub(crate) fn profile_evidence(controller: Controller, ac: Option<bool>) -> Option<Mode> {
    match ac? {
        true => current_estimate(Some(true)),
        false if battery_limits(Limits::read(), loaded_version().as_deref()) => {
            controller.reading().map(|r| r.mode)
        }
        false => None,
    }
}

pub fn current_estimate(ac: Option<bool>) -> Option<Mode> {
    let dmi = |name| read_trim(&Path::new("/sys/class/dmi/id").join(name)).unwrap_or_default();
    Limits::read()?.estimate(
        ac,
        &dmi("product_name"),
        &dmi("board_name"),
        &dmi("bios_version"),
    )
}

impl Controller {
    // Only the observed E20 startup sequence qualifies. Other errors stay visible.
    pub(crate) fn read_failure(
        errno: Option<i32>,
        uptime: Option<u64>,
        ac: Option<bool>,
        limits: Option<Limits>,
    ) -> Self {
        const EPROTO: i32 = 71; // Linux x86_64
        if errno == Some(EPROTO)
            && uptime.is_some_and(|s| s < STARTUP_SECONDS)
            && ac == Some(true)
            && limits
                == Some(Limits {
                    long_uw: 45_000_000,
                    short_uw: 135_000_000,
                })
        {
            Self::Initializing
        } else {
            Self::Unavailable
        }
    }

    pub(crate) fn parse(line: &str, helper: bool) -> Self {
        let mut words = line.split_ascii_whitespace();
        let mode = words
            .next()
            .and_then(|key| Mode::ALL.into_iter().find(|mode| mode.key() == key));
        let Some(mode) = mode else {
            return Self::Unavailable;
        };
        let fan = match words.next() {
            Some("auto") => Fan::Auto,
            Some("boost") => Fan::Boost,
            Some("external") => Fan::External,
            Some("curve") => Fan::Curve,
            _ => return Self::Unavailable,
        };
        let writable = match words.next() {
            Some("rw") => helper,
            Some("ro") => false,
            _ => return Self::Unavailable,
        };
        if words.next().is_some() {
            return Self::Unavailable;
        }
        Self::Ready(Reading {
            mode,
            fan,
            writable,
        })
    }

    pub fn read() -> Self {
        let Some(device) = device_path() else {
            return if Path::new(DRIVER).exists() {
                Self::Unavailable
            } else {
                Self::Absent
            };
        };
        let helper = control_available();
        match std::fs::read_to_string(device.join("xmg_status")) {
            Ok(value) => Self::parse(&value, helper),
            Err(error) => Self::read_failure(
                error.raw_os_error(),
                uptime_seconds(),
                on_ac(),
                Limits::read(),
            ),
        }
    }

    pub fn reading(self) -> Option<Reading> {
        match self {
            Self::Ready(s) => Some(s),
            _ => None,
        }
    }

    pub fn display(self, estimate: Option<Mode>) -> Option<Mode> {
        match self {
            Self::Ready(s) => Some(s.mode),
            Self::Absent => estimate,
            Self::Initializing | Self::Unavailable => None,
        }
    }

    pub fn allows(self, request: Request, estimate: Option<Mode>) -> bool {
        let Some(s) = self.reading() else {
            return false;
        };
        if !s.writable {
            return false;
        }
        if request == Request::Auto {
            return s.fan == Fan::Boost;
        }
        if s.fan != Fan::Auto || estimate != Some(s.mode) {
            return false;
        }
        match request {
            Request::Profile(mode) => mode != s.mode,
            Request::Auto => false,
        }
    }
}

pub(crate) fn result(code: Option<i32>) -> Result<(), &'static str> {
    match code {
        Some(0) => Ok(()),
        Some(126) => Err(tr::auth_cancelled()),
        Some(127) => Err(tr::auth_denied()),
        Some(3) => Err(tr::state_changed()),
        Some(4) => Err(tr::limits_mismatch()),
        Some(5) => Err(tr::reverted()),
        _ => Err(tr::xmg_error()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Manual,
    Paired,
    Automatic,
    Login,
}

impl Origin {
    fn choice(self, request: Request) -> Option<crate::session::Choice> {
        let Request::Profile(mode) = request else {
            return None;
        };
        Some(crate::session::Choice::Xmg {
            target: mode.key(),
            // Login controls Linux only when its own setting is selected.
            paired: matches!(self, Self::Paired | Self::Login),
        })
    }

    fn helper(
        self,
        request: Request,
        local: bool,
        allowed: impl FnOnce() -> bool,
    ) -> Option<&'static str> {
        if matches!(self, Self::Automatic | Self::Login)
            && (!matches!(request, Request::Profile(_)) || !local || !allowed())
        {
            return None;
        }
        Some(request.helper(local))
    }
}

// /proc/<pid>/stat field 22. The executable name may contain spaces and ')'.
fn start_ticks(stat: &str) -> Option<u64> {
    stat.rsplit_once(')')?
        .1
        .split_ascii_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

fn noninteractive_profile() -> bool {
    noninteractive(
        "local.xmg.e20.profile",
        PROFILE_POLICY,
        include_bytes!("../driver/local.xmg.e20.profile.policy"),
    )
}

pub(crate) fn noninteractive(action: &str, path: &str, policy: &[u8]) -> bool {
    use std::os::unix::fs::MetadataExt;
    let subject = || {
        let pid = std::process::id();
        let start = start_ticks(&read_trim(Path::new("/proc/self/stat"))?)?;
        let uid = std::fs::metadata("/proc/self").ok()?.uid();
        Some(format!("{pid},{start},{uid}"))
    };
    let Some(subject) = subject() else {
        return false;
    };
    // Authorize only the narrow, locally installed policy. Never ask an
    // authentication agent or fall back to the administrative helper.
    if std::fs::read(path).as_deref().ok() != Some(policy) {
        return false;
    }
    std::process::Command::new("/usr/bin/timeout")
        .args([
            "2s",
            "/usr/bin/pkcheck",
            "--action-id",
            action,
            "--process",
            &subject,
        ])
        .output()
        .is_ok_and(|out| out.status.success())
}

// This advice can only pause an already authorized timer. Skipping it
// cannot invalidate a confirmed HID operation or change the user's setting.
fn keyboard_advice(enabled: &str, hint: &str, lit: bool) -> Option<&'static str> {
    match (enabled, hint, lit) {
        ("on", "normal", false) => Some("keyboard:dark"),
        ("on", "dark", true) => Some("keyboard:normal"),
        _ => None,
    }
}

pub(crate) fn keyboard_hint(lit: bool) {
    if !monitor_protocol(loaded_version().as_deref()) {
        return;
    }
    let Some(node) = device_path() else { return };
    let Some(arg) = keyboard_advice(
        &read_trim(&node.join("xmg_keyboard_keepawake")).unwrap_or_default(),
        &read_trim(&node.join("xmg_keyboard_hint")).unwrap_or_default(),
        lit,
    ) else {
        return;
    };
    if local_lightbar()
        && noninteractive(
            "local.xmg.e20.lightbar",
            BAR_POLICY,
            include_bytes!("../driver/local.xmg.e20.lightbar.policy"),
        )
    {
        let _ = std::process::Command::new("/usr/bin/timeout")
            .args([
                "3s",
                "/usr/bin/pkexec",
                "--disable-internal-agent",
                BAR,
                arg,
            ])
            .status();
    }
}

pub fn apply(request: Request, previous: Mode) -> Result<(), &'static str> {
    apply_inner(request, previous, Origin::Manual, || true)
}

pub fn apply_paired(request: Request, previous: Mode) -> Result<(), &'static str> {
    apply_inner(request, previous, Origin::Paired, || true)
}

pub fn apply_automatic_if(
    target: Mode,
    previous: Mode,
    current: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    apply_inner(
        Request::Profile(target),
        previous,
        Origin::Automatic,
        current,
    )
}

pub(crate) fn apply_login_if(
    target: Mode,
    previous: Mode,
    current: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    apply_inner(Request::Profile(target), previous, Origin::Login, current)
}

fn validate_request(
    request: Request,
    previous: Mode,
    controller: Controller,
    estimate: Option<Mode>,
    current: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let observed = controller.reading().ok_or_else(tr::controller_missing)?;
    if !controller.allows(request, estimate)
        || (request != Request::Auto && observed.mode != previous)
        || !current()
    {
        return Err(tr::xmg_changed());
    }
    Ok(())
}

fn apply_inner(
    request: Request,
    previous: Mode,
    source: Origin,
    current: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let supply = on_ac();
    let battery = matches!(request, Request::Profile(_)) && supply == Some(false);
    if battery && matches!(source, Origin::Login) {
        return Err(tr::ac_only());
    }
    let helper = source
        .helper(request, local_profiles(), noninteractive_profile)
        .ok_or_else(tr::auth_denied)?;
    let run = || {
        // Reconfirm after receiving the OSD acknowledgement. The privileged
        // helper repeats this after any manual authentication.
        let controller = Controller::read();
        validate_request(
            request,
            previous,
            controller,
            profile_evidence(controller, supply),
            || current() && on_ac() == supply,
        )?;
        let mut command = std::process::Command::new("/usr/bin/pkexec");
        command.args([
            "--disable-internal-agent",
            helper,
            request.key(),
            previous.key(),
        ]);
        if battery {
            command.arg("battery");
        }
        command
            .status()
            .map_err(|_| tr::auth_failed())
            .and_then(|status| result(status.code()))
    };
    if let Some(choice) = source.choice(request) {
        crate::session::coordinate(choice, tr::no_confirmation(), run)
    } else {
        run()
    }
}

#[cfg(test)]
#[path = "e20_tests.rs"]
mod tests;

#[cfg(test)]
mod advanced_tests {
    use super::*;
    #[test]
    fn bar_control_and_effect_must_agree() {
        for value in 0..=255u8 {
            let effect = if value & 4 != 0 {
                "off"
            } else if value & 2 != 0 {
                "conditional"
            } else if value & 128 != 0 {
                "sequence"
            } else {
                "fixed"
            };
            let supported = value & 0x32 == 0;
            let code = format!("v1 {value:02x} {} {effect} 00000c", u8::from(supported));
            let (channels, control) = bar_details(&code).unwrap();
            assert_eq!(channels.2, Some([0, 0, 12]));
            assert_eq!(control, BarControl { value, supported });
        }
        for s in [
            "v1 89 1 fixed 000000",
            "v1 01 1 sequence 00000c",
            "v1 82 1 conditional 000000",
            "v2 89 1 sequence 000000",
            "v1 89 2 sequence 000000",
            "v1 8 1 fixed 000000",
        ] {
            assert!(bar_details(s).is_none());
        }
    }
    #[test]
    fn rgb_does_not_conflate_disabled_and_unknown_states() {
        assert_eq!(
            bar_channels("fixed 001a24"),
            Some((Some(true), Some(BarEffect::Fixed), Some([0, 26, 36])))
        );
        assert_eq!(
            bar_channels("off 011a24"),
            Some((Some(false), None, Some([1, 26, 36])))
        );
        for v in [
            "off",
            "fixed ff",
            "fixed abcxyz",
            "fixed 1234567",
            "unknown 000000",
            "off -00000",
        ] {
            assert!(bar_channels(v).is_none());
        }
    }

    #[test]
    fn pending_trial_excludes_existing_commands() {
        let c = Controller::parse("balanced curve rw", true);
        assert_eq!(c.reading().unwrap().fan, Fan::Curve);
        for r in [Request::Auto, Request::Profile(Mode::Overboost)] {
            assert!(!c.allows(r, Some(Mode::Balanced)));
        }
    }
}
