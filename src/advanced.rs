//! Local previews and the small set of explicit, authenticated E20 requests.
//! Temporary fan settings never enter login.json.
use crate::{
    e20::{self, Controller, Fan, Mode},
    i18n as tr,
    platform::read_trim,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

const HELPER: &str = "/usr/lib/xmg-control-center/e20-advanced";
pub const LOW: [u8; 5] = [30, 30, 36, 45, 60];
pub const DEFAULT: [u8; 5] = [30, 30, 40, 50, 60];
pub const HIGH: [u8; 5] = [30, 33, 44, 55, 60];
// Temporary curve measured on the E20 with both thermal paths in Balanced.
pub const ENHANCED: [u8; 5] = [35, 40, 50, 60, 65];
pub const TOP: u8 = 65;
pub const RGB_MAX: u8 = 36;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Preset {
    Silent,
    Balanced,
    Fast,
    #[default]
    Enhanced,
    Custom,
}
#[cfg(test)]
impl Preset {
    pub const ALL: [Self; 5] = [
        Self::Silent,
        Self::Balanced,
        Self::Fast,
        Self::Enhanced,
        Self::Custom,
    ];
}

fn valid(points: [u8; 5]) -> bool {
    points.windows(2).all(|p| p[0] <= p[1])
        && points
            .iter()
            .zip(LOW)
            .all(|(&point, floor)| (floor..=TOP).contains(&point))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curve {
    pub preset: Preset,
    #[serde(deserialize_with = "read_points")]
    custom: [u8; 5],
}

pub(crate) fn read_points<'de, D: serde::Deserializer<'de>>(input: D) -> Result<[u8; 5], D::Error> {
    let points = <[u8; 5]>::deserialize(input)?;
    valid(points)
        .then_some(points)
        .ok_or_else(|| serde::de::Error::custom("Invalid curve"))
}

impl Default for Curve {
    fn default() -> Self {
        Self {
            preset: Preset::Enhanced,
            custom: ENHANCED,
        }
    }
}

impl Curve {
    pub fn points(self) -> [u8; 5] {
        match self.preset {
            Preset::Silent => LOW,
            Preset::Balanced => DEFAULT,
            Preset::Fast => HIGH,
            Preset::Enhanced => ENHANCED,
            Preset::Custom => self.custom,
        }
    }
    #[cfg(test)]
    pub fn bounds(self, index: usize) -> (u8, u8) {
        let data = self.points();
        (
            LOW[index].max(if index > 0 { data[index - 1] } else { 0 }),
            data.get(index + 1).copied().unwrap_or(TOP),
        )
    }
    #[cfg(test)]
    pub fn edit(&mut self, index: usize, value: u8) {
        let (min, max) = self.bounds(index);
        let mut next = self.points();
        next[index] = value.clamp(min, max);
        if next != self.points() {
            self.custom = next;
            self.preset = Preset::Custom;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bar {
    pub rainbow: bool,
    pub rgb: [u8; 3],
}
impl Default for Bar {
    fn default() -> Self {
        Self {
            rainbow: true,
            rgb: [0, 20, 36],
        }
    }
}
impl Bar {
    pub fn valid(self) -> bool {
        (1..=RGB_MAX).contains(self.rgb.iter().max().unwrap())
    }
    pub fn label(self) -> String {
        if self.rainbow {
            tr::rainbow().to_owned()
        } else {
            rgb_label(self.rgb)
        }
    }
}
pub fn rgb_label([r, g, b]: [u8; 3]) -> String {
    format!("RGB   {r}   {g}   {b}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trial {
    Idle,
    Active(u8, [u8; 5]),
    Recovering,
}
impl Trial {
    pub fn read() -> Option<Self> {
        let node = e20::device_path()?;
        Self::parse(&read_trim(&node.join("xmg_curve"))?)
    }
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "idle" => Some(Self::Idle),
            "recovering" => Some(Self::Recovering),
            _ => {
                let mut fields = raw.split_ascii_whitespace();
                if fields.next()? != "active" {
                    return None;
                }
                let seconds = fields.next()?.parse::<u8>().ok()?;
                let mut points = [0; 5];
                for p in &mut points {
                    *p = fields.next()?.parse::<u8>().ok()?;
                }
                (fields.next().is_none() && (1..=30).contains(&seconds) && valid(points))
                    .then_some(Self::Active(seconds, points))
            }
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Idle => tr::trial_idle().into(),
            Self::Recovering => tr::trial_recovering().into(),
            Self::Active(seconds, [a, b, c, d, e]) => format!(
                "{}   {seconds} s    ·    {a}   {b}   {c}   {d}   {e} %",
                tr::curve_trial()
            ),
        }
    }
}

// Optional, read-only extension in 0.2.1. A previous release or malformed
// record must never look like a confirmed rollback. No WMI command is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CurveEvent {
    reason: &'static str,
    at: u64,
    attempts: u32,
    pending: bool,
}

impl CurveEvent {
    const REASONS: [&'static str; 15] = [
        "expired", "manual", "suspend", "exit", "guard", "cpu", "gpu", "sensor", "power",
        "profile", "limits", "table", "comm", "timeout", "start",
    ];

    pub(crate) fn consistent(self, now: u64, trial: Trial) -> bool {
        self.at <= now
            && match trial {
                Trial::Idle => !self.pending,
                Trial::Recovering => self.pending,
                Trial::Active(..) => false,
            }
    }

    pub fn read() -> Option<Self> {
        if !matches!(
            e20::loaded_version().as_deref(),
            Some("0.2.1" | "0.3.0" | "0.3.1" | e20::DRIVER_VERSION)
        ) {
            return None;
        }
        let raw = read_trim(&e20::device_path()?.join("xmg_curve_event"))?;
        let event = Self::parse(&raw)?;
        (event.at <= e20::uptime_seconds()?).then_some(event)
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let mut fields = raw.split(' ');
        if fields.next()? != "v1" {
            return None;
        }
        let code = fields.next()?;
        let reason = Self::REASONS.into_iter().find(|&v| v == code)?;
        let decimal = |s: &str| {
            let value = s.parse::<u64>().ok()?;
            (value.to_string() == s).then_some(value)
        };
        let at = decimal(fields.next()?)?;
        let attempts = u32::try_from(decimal(fields.next()?)?).ok()?;
        let pending = match fields.next()? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        (attempts != 0 && fields.next().is_none()).then_some(Self {
            reason,
            at,
            attempts,
            pending,
        })
    }
}

pub fn installed() -> bool {
    e20::trusted_file(HELPER, true)
        && Path::new("/usr/bin/pkexec").is_file()
        && e20::supported_driver()
}

pub fn keyboard_timer() -> Option<String> {
    if !installed() {
        return None;
    }
    read_trim(&e20::device_path()?.join("xmg_keyboard_keepawake"))
        .filter(|s| matches!(s.as_str(), "on" | "off" | "error"))
}

pub fn set_keyboard_timer(enabled: bool) -> Result<(), &'static str> {
    keyboard_timer().ok_or_else(tr::advanced_missing)?;
    let (cmd, expected) = if enabled {
        ("keyboard:on", "on")
    } else {
        ("keyboard:off", "off")
    };
    run_helper(cmd)?;
    if keyboard_timer().as_deref() != Some(expected) {
        return Err(tr::advanced_unconfirmed());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Preflight {
    ready: bool,
    label: &'static str,
}

pub fn preflight() -> Result<&'static str, crate::cooling::Error> {
    preflight_state().map(|state| state.label)
}

pub fn preflight_state() -> Result<Preflight, crate::cooling::Error> {
    use crate::cooling::Error;
    let node = e20::device_path().ok_or(Error::Unsupported)?;
    let state =
        std::fs::read_to_string(node.join("xmg_curve_check")).map_err(|e| Error::from_read(&e))?;
    check_context(state.trim(), || e20::current_estimate(e20::on_ac()))
}

fn check_context(
    code: &str,
    estimate: impl FnOnce() -> Option<Mode>,
) -> Result<Preflight, crate::cooling::Error> {
    let code = if code == "ready" && estimate() != Some(Mode::Balanced) {
        "limits"
    } else {
        code
    };
    Ok(Preflight {
        ready: code == "ready",
        label: preflight_text(code).ok_or(crate::cooling::Error::Invalid)?,
    })
}

fn preflight_text(code: &str) -> Option<&'static str> {
    Some(match code {
        "ready" => tr::fan_ready(),
        "ac" => tr::ac_only(),
        "balanced" => tr::fan_needs_balanced(),
        "limits" => tr::limits_mismatch(),
        "warm" => tr::fan_too_warm(),
        "sensor" => tr::fan_sensors(),
        "layout" => tr::fan_layout(),
        "busy" => tr::fan_occupied(),
        "readonly" => tr::readonly(),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Trial([u8; 5]),
    Restore,
    Bar(Bar),
}
impl Command {
    fn argument(self) -> Option<String> {
        match self {
            Self::Restore => Some("restore".into()),
            Self::Trial(p) if valid(p) => {
                let [a, b, c, d, e] = p;
                Some(format!("trial:{a:02x}{b:02x}{c:02x}{d:02x}{e:02x}"))
            }
            Self::Bar(bar) if bar.valid() => {
                let [r, g, b] = bar.rgb;
                Some(if bar.rainbow {
                    "rainbow".into()
                } else {
                    format!("rgb:{r:02x}{g:02x}{b:02x}")
                })
            }
            _ => None,
        }
    }
    pub fn allowed(
        self,
        controller: Controller,
        estimate: Option<Mode>,
        trial: Option<Trial>,
        ac: bool,
    ) -> bool {
        if self == Self::Restore {
            return matches!(trial, Some(Trial::Active(..) | Trial::Recovering));
        }
        let Some(reading) = controller.reading() else {
            return false;
        };
        if !reading.writable || reading.fan != Fan::Auto || !ac || trial != Some(Trial::Idle) {
            return false;
        }
        match self {
            Self::Trial(p) => {
                valid(p) && reading.mode == Mode::Balanced && estimate == Some(Mode::Balanced)
            }
            Self::Bar(bar) => bar.valid(),
            Self::Restore => false,
        }
    }
    pub fn apply(self) -> Result<(), &'static str> {
        let argument = self.argument().ok_or_else(tr::command_missing)?;
        if !installed() {
            return Err(tr::advanced_missing());
        }
        let trial = Trial::read();
        if self == Self::Restore && trial == Some(Trial::Idle) {
            return Ok(());
        }
        let ready = if self == Self::Restore {
            true
        } else {
            let ac = e20::on_ac();
            self.allowed(
                Controller::read(),
                e20::current_estimate(ac),
                trial,
                ac == Some(true),
            )
        };
        if !ready {
            return Err(tr::state_changed());
        }
        run_helper(&argument)
    }
}

fn run_helper(argument: &str) -> Result<(), &'static str> {
    let status = std::process::Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", HELPER, argument])
        .status()
        .map_err(|_| tr::advanced_missing())?;
    match status.code() {
        Some(7) => Err(tr::advanced_blocked()),
        Some(6) => Err(tr::advanced_unconfirmed()),
        other => e20::result(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_drafts_are_never_commands() {
        let mut curve = Curve::default();
        curve.edit(2, 42);
        let bytes = serde_json::to_vec(&curve).unwrap();
        assert_eq!(serde_json::from_slice::<Curve>(&bytes).unwrap(), curve);
        assert!(serde_json::from_str::<Curve>(
            r#"{"preset":"Custom","custom":[30,30,40,50,60],"apply":true}"#
        )
        .is_err());
        let bar = Bar {
            rainbow: false,
            rgb: [36, 1, 25],
        };
        assert_eq!(
            serde_json::from_slice::<Bar>(&serde_json::to_vec(&bar).unwrap()).unwrap(),
            bar
        );
        assert!(!Bar {
            rainbow: true,
            rgb: [37, 0, 0]
        }
        .valid());
    }
    #[test]
    fn only_known_abis_can_use_the_existing_commands() {
        for version in [
            None,
            Some("0.2.0+1"),
            Some("0.2.01"),
            Some("0.2.2"),
            Some("0.4.1"),
        ] {
            assert!(!e20::compatible(version));
        }
        assert!(e20::compatible(Some("0.2.0")));
        assert!(e20::compatible(Some("0.2.1")));
        assert!(e20::compatible(Some("0.3.0")));
        assert!(!e20::compatible(Some("0.3.0+1")));
        assert!(e20::compatible(Some("0.3.1")));
        assert!(e20::monitor_protocol(Some("0.4.0")));
        assert!(!e20::compatible(Some("0.3.2")));
        assert!(!e20::monitor_protocol(Some("0.2.1")));
        assert!(e20::monitor_protocol(Some("0.3.0")));
        assert!(e20::monitor_protocol(Some("0.3.1")));
    }

    #[test]
    fn curve_events_are_optional_and_strictly_versioned() {
        for reason in CurveEvent::REASONS {
            for (raw, pending) in [("0", false), ("1", true)] {
                assert_eq!(
                    CurveEvent::parse(&format!("v1 {reason} 4300 2 {raw}")),
                    Some(CurveEvent {
                        reason,
                        at: 4300,
                        attempts: 2,
                        pending
                    })
                );
            }
        }
        for bad in [
            "",
            "v1 none",
            "v2 manual 3 2 0",
            "v1 unknown 1 1 1",
            "v1 manual 1",
            "v1 manual 1 1",
            "v1 manual 1 1 0 1",
            "v1 manual +1 1 0",
            "v1 manual 1 01 0",
            "v1 manual 1 0 0",
            "v1 manual 1 1 2",
            "v1 manual 1 4294967296 0",
            "v1 manual 1 1  0",
            "v1 manual 18446744073709551616 1 0",
        ] {
            assert_eq!(CurveEvent::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn enhanced_preset_only_uses_the_validated_temporary_command() {
        let proposed = Curve::default();
        assert_eq!(proposed.preset, Preset::Enhanced);
        assert_eq!(proposed.points(), [35, 40, 50, 60, 65]);
        assert_eq!(
            Command::Trial(proposed.points()).argument().as_deref(),
            Some("trial:2328323c41")
        );
        for preset in Preset::ALL {
            for custom in [
                [30, 30, 35, 45, 60],
                [30, 30, 65, 60, 65],
                [35, 40, 50, 60, 66],
            ] {
                let v = serde_json::json!({"preset":preset,"custom":custom});
                assert!(serde_json::from_value::<Curve>(v).is_err());
            }
        }
    }

    #[test]
    fn preflight_reports_permission_independently_of_translations() {
        for code in [
            "ac", "balanced", "limits", "warm", "sensor", "layout", "busy", "readonly",
        ] {
            let state =
                check_context(code, || panic!("blocked checks require no extra reads")).unwrap();
            assert!(!state.ready);
            assert_eq!(state.label, preflight_text(code).unwrap());
        }
        for mode in [
            None,
            Some(Mode::Overboost),
            Some(Mode::Enthusiast),
            Some(Mode::Balanced),
        ] {
            let state = check_context("ready", || mode).unwrap();
            assert_eq!(state.ready, mode == Some(Mode::Balanced));
            assert_eq!(
                serde_json::to_value(state).unwrap()["ready"],
                mode == Some(Mode::Balanced)
            );
        }
        assert!(check_context("ready unknown", || Some(Mode::Balanced)).is_err());
    }

    #[test]
    fn preflight_refuses_unknown_messages() {
        for code in [
            "ready", "ac", "balanced", "limits", "warm", "sensor", "layout", "busy", "readonly",
        ] {
            assert!(preflight_text(code).is_some());
        }
        assert!(preflight_text("ready extra").is_none());
    }
    use crate::e20::Reading;
    #[test]
    fn bounded_edits_keep_other_points_and_oem_presets() {
        for preset in Preset::ALL {
            let original = Curve {
                preset,
                ..Default::default()
            };
            for i in 0..5 {
                for value in 0..=u8::MAX {
                    let mut curve = original;
                    curve.edit(i, value);
                    assert!(valid(curve.points()));
                    for j in 0..5 {
                        if i != j {
                            assert_eq!(curve.points()[j], original.points()[j]);
                        }
                    }
                    assert_eq!(
                        curve.points()[i],
                        value.clamp(original.bounds(i).0, original.bounds(i).1)
                    );
                }
            }
        }
        let mut c = Curve {
            preset: Preset::Balanced,
            ..Curve::default()
        };
        c.edit(2, 42);
        assert_eq!(c.preset, Preset::Custom);
        c.preset = Preset::Silent;
        assert_eq!(c.points(), LOW);
        c.preset = Preset::Custom;
        assert_eq!(c.points(), [30, 30, 42, 50, 60]);
    }
    #[test]
    fn request_grammar_and_recovery() {
        assert_eq!(
            Command::Trial(DEFAULT).argument().as_deref(),
            Some("trial:1e1e28323c")
        );
        assert_eq!(Command::Trial([30; 5]).argument(), None);
        assert_eq!(
            Command::Bar(Bar {
                rainbow: false,
                rgb: [0, 36, 1]
            })
            .argument()
            .as_deref(),
            Some("rgb:002401")
        );
        assert_eq!(
            Command::Bar(Bar {
                rainbow: false,
                rgb: [0; 3]
            })
            .argument(),
            None
        );
        assert_eq!(
            Trial::parse("active 1 30 30 40 50 60"),
            Some(Trial::Active(1, DEFAULT))
        );
        for bad in [
            "",
            "idle 3",
            "active 0 30 30 40 50 60",
            "active 31 30 30 40 50 60",
            "active 30 30 30 40 50 50",
            "active 1 30 30 40 50 60 65",
        ] {
            assert_eq!(Trial::parse(bad), None);
        }
        assert!(Command::Restore.allowed(
            Controller::Unavailable,
            None,
            Some(Trial::Recovering),
            false
        ));
    }
    #[test]
    fn no_implicit_boost_or_profile_change() {
        for mode in Mode::ALL {
            for fan in [Fan::Auto, Fan::Curve, Fan::External, Fan::Boost] {
                for ac in [true, false] {
                    let h = Controller::Ready(Reading {
                        mode,
                        fan,
                        writable: true,
                    });
                    let trial = Command::Trial(DEFAULT);
                    assert_eq!(
                        trial.allowed(h, Some(mode), Some(Trial::Idle), ac),
                        mode == Mode::Balanced && fan == Fan::Auto && ac
                    );
                    assert!(!trial.allowed(h, None, Some(Trial::Idle), ac));
                    assert!(!trial.allowed(h, Some(mode), Some(Trial::Recovering), ac));
                    assert!(!trial.allowed(h, Some(mode), None, ac));
                }
            }
        }
    }
}
