//! E20 1.18 diagnostics. Nothing in this module can issue a controller command.
//! The table describes requests for two thermal inputs, not per-fan RPM.
use crate::e20::{self, Mode};
use crate::i18n as tr;
use std::io;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    F8f,
    F9f,
    Faf,
}

impl Family {
    pub const ALL: [Self; 3] = [Self::F8f, Self::F9f, Self::Faf];

    pub fn from_word(word: u16) -> Option<Self> {
        match word {
            0x5b8f => Some(Self::F8f),
            0x5b9f => Some(Self::F9f),
            0x5baf => Some(Self::Faf),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::F8f => "5B8F",
            Self::F9f => "5B9F",
            Self::Faf => "5BAF",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sensor {
    Cpu,
    Gpu,
}

impl Sensor {
    // Admission thresholds in the E20 trial watchdog, in degrees Celsius.
    pub fn trial_stop(self) -> u8 {
        match self {
            Self::Cpu => 75,
            Self::Gpu => 68,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Curve {
    pub up: &'static [u8],
    pub down: &'static [u8],
    pub levels: &'static [u8],
}

// Each boundary is crossed above 'up' and below 'down'. For a given family
// Balanced A and B have identical factory data. The optional draft overlay
// uses the very same transitions. No table is sent to the hardware here.
impl Curve {
    pub fn get(family: Family, mode: Mode, sensor: Sensor) -> Self {
        let compact = family == Family::F8f;
        let balanced = mode == Mode::Balanced;
        let extended = !compact
            && (mode == Mode::Overboost || (mode == Mode::Enthusiast && family == Family::F9f));
        let (up, down, high, low): (&[u8], &[u8], &[u8], &[u8]) = match sensor {
            Sensor::Cpu => (
                if compact {
                    &[52, 58, 64, 70, 76, 82, 86, 90]
                } else {
                    &[48, 55, 60, 65, 68, 72, 76, 88, 92]
                },
                if compact {
                    &[48, 53, 65, 71, 77, 83, 87, 91]
                } else {
                    &[45, 50, 61, 66, 69, 73, 77, 89, 93]
                },
                &[0, 60, 60, 80, 100, 120, 140, 160, 180, 200],
                &[0, 60, 60, 80, 100, 120, 130],
            ),
            Sensor::Gpu => (
                if compact {
                    &[50, 60, 63, 66, 69, 72, 75]
                } else {
                    &[53, 56, 59, 62, 65, 68, 71, 74]
                },
                if compact {
                    &[48, 61, 64, 67, 70, 73, 76]
                } else {
                    &[50, 57, 60, 63, 66, 69, 72, 75]
                },
                &[0, 60, 80, 100, 120, 140, 160, 180, 200],
                &[0, 60, 80, 100, 120, 130],
            ),
        };
        let levels = if balanced {
            low
        } else if extended {
            high
        } else {
            &high[..high.len() - 1]
        };
        let boundaries = levels.len() - 1;
        Self {
            up: &up[..boundaries],
            down: &down[..boundaries],
            levels,
        }
    }

    // Steady state on a slow sweep. The real EC advances one step at a time.
    #[cfg(test)]
    pub fn sweep_index(self, temperature: u8, rising: bool) -> usize {
        if rising {
            self.up.partition_point(|&v| temperature > v)
        } else {
            self.down.partition_point(|&v| temperature >= v)
        }
    }

    #[cfg(test)]
    pub fn sweep(self, temperature: u8, rising: bool) -> u8 {
        self.levels[self.sweep_index(temperature, rising)]
    }

    #[cfg(test)]
    pub fn preview(self, temperature: u8, rising: bool, points: [u8; 5]) -> u8 {
        let step = self.sweep_index(temperature, rising);
        match step {
            1..=5 => points[step - 1].saturating_mul(2),
            _ => self.levels[step],
        }
    }

    // The CPU's first and second positive steps request the same level.
    // The second output can still change with the GPU at step zero.
    pub fn second_transition(self) -> Option<(u8, u8)> {
        if self.levels.get(1..3)? != [60, 60] {
            return None;
        }
        let rise = self.up.get(1)?.checked_add(1)?;
        let fall = self.down.get(1)?.checked_sub(1)?;
        (rise > fall).then_some((rise, fall))
    }
}

#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub raw: u8,
    pub ac: bool,
    pub flags: u8,
    pub pl: [u8; 2],
    pub family: u16,
    pub variant: u8,
    pub temp: [u8; 2],
    pub steps: [u8; 2],
    pub request: [u8; 2],
    pub target: u8,
    pub spinup: u8,
    pub cooldown: u8,
    pub rpm: [u16; 2],
    pub startup: u8,
    pub power_wait: u8,
    pub gpu_misses: u8,
    pub gpu_skip: bool,
    pub sensor_codes: [u8; 2],
    pub limit_code: u8,
    pub caps: [u8; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    NoData,
    Changed,
    Busy,
    Timeout,
    Invalid,
    Io,
}

impl Error {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unsupported => tr::ec_missing(),
            Self::NoData => tr::ec_no_pack(),
            Self::Changed => tr::ec_retry(),
            Self::Busy => tr::ec_busy(),
            Self::Timeout => tr::ec_timeout(),
            Self::Invalid => tr::ec_invalid(),
            Self::Io => tr::read_failed(),
        }
    }

    pub(crate) fn from_read(e: &io::Error) -> Self {
        match e.raw_os_error() {
            Some(2 | 19) => Self::Unsupported,
            Some(11) => Self::Changed,
            Some(61) => Self::NoData,
            Some(16) => Self::Busy,
            Some(110) => Self::Timeout,
            Some(34 | 71) => Self::Invalid,
            _ => Self::Io,
        }
    }
}

impl Sample {
    pub fn read() -> Result<Self, Error> {
        let path = e20::device_path()
            .ok_or(Error::Unsupported)?
            .join("xmg_telemetry");
        let text = std::fs::read_to_string(path).map_err(|e| Error::from_read(&e))?;
        Self::parse(&text).ok_or(Error::Invalid)
    }

    // Only the documented v1 record may contribute to this display.
    fn parse(text: &str) -> Option<Self> {
        if !text.is_ascii() || text.len() > 512 {
            return None;
        }
        let mut words = text.split_ascii_whitespace();
        if words.next()? != "v1" {
            return None;
        }
        let mut field = |key: &str| {
            let (name, v) = words.next()?.split_once('=')?;
            (name == key && !v.is_empty() && v.bytes().all(|c| c.is_ascii_hexdigit())).then_some(v)
        };
        let sample = Self {
            raw: u8::from_str_radix(field("mode")?, 16).ok()?,
            ac: match field("ac")? {
                "1" => true,
                "0" => false,
                _ => return None,
            },
            flags: u8::from_str_radix(field("flags")?, 16).ok()?,
            pl: [field("pl1")?.parse().ok()?, field("pl2")?.parse().ok()?],
            family: u16::from_str_radix(field("family")?, 16).ok()?,
            variant: field("variant")?.parse().ok()?,
            temp: [field("cpu")?.parse().ok()?, field("gpu")?.parse().ok()?],
            steps: [
                field("cpu_step")?.parse().ok()?,
                field("gpu_step")?.parse().ok()?,
            ],
            request: [
                field("cpu_request")?.parse().ok()?,
                field("gpu_request")?.parse().ok()?,
            ],
            target: field("target")?.parse().ok()?,
            spinup: field("spinup")?.parse().ok()?,
            cooldown: field("cooldown")?.parse().ok()?,
            rpm: [field("rpm1")?.parse().ok()?, field("rpm2")?.parse().ok()?],
            startup: field("startup")?.parse().ok()?,
            power_wait: field("power_wait")?.parse().ok()?,
            gpu_misses: field("gpu_misses")?.parse().ok()?,
            gpu_skip: match field("gpu_skip")? {
                "0" => false,
                "1" => true,
                _ => return None,
            },
            sensor_codes: [
                u8::from_str_radix(field("cpu_code")?, 16).ok()?,
                u8::from_str_radix(field("gpu_code")?, 16).ok()?,
            ],
            limit_code: u8::from_str_radix(field("limit_code")?, 16).ok()?,
            caps: [field("cap1")?.parse().ok()?, field("cap2")?.parse().ok()?],
        };
        if words.next().is_some()
            || !matches!(sample.raw, 0xa0 | 0xb0 | 0x20 | 0x30)
            || sample.flags & !0x21 != 0
            || sample.rpm.iter().any(|&v| v > 12000)
        {
            return None;
        }
        Some(sample)
    }

    pub fn degrees(self, i: usize) -> Option<u8> {
        if i == 1 && (self.gpu_misses != 0 || self.gpu_skip) {
            return None;
        }
        self.temp.get(i).copied().filter(|v| (1..=125).contains(v))
    }

    // The tenth failed GPU transaction can replace the last reading with 32.
    // A real sample of 32 on its own does not indicate a failed transaction.
    pub fn gpu_note(self) -> Option<&'static str> {
        if self.gpu_misses == 10 && self.temp[1] == 32 {
            Some(tr::ec_gpu_substitute())
        } else if self.gpu_skip || self.gpu_misses != 0 {
            Some(tr::ec_gpu_stale())
        } else {
            None
        }
    }

    pub fn mode(self) -> Option<Mode> {
        match self.raw {
            0xa0 => Some(Mode::Balanced),
            0xb0 if self.pl == [35, 60] => Some(Mode::Balanced),
            0x20 => Some(Mode::Enthusiast),
            0x30 => Some(Mode::Overboost),
            _ => None,
        }
    }

    // Never infer the family from a product name, a wattage or a model ID.
    pub fn selection(self) -> Option<(Family, Mode)> {
        let family = Family::from_word(self.family)?;
        let mode = self.mode()?;
        if self.flags != 0
            || !matches!(
                (mode, self.variant),
                (Mode::Balanced, 1 | 2) | (Mode::Enthusiast, 3) | (Mode::Overboost, 4)
            )
        {
            return None;
        }
        Some((family, mode))
    }

    fn matches_table(self) -> bool {
        let Some((family, mode)) = self.selection() else {
            return false;
        };
        [Sensor::Cpu, Sensor::Gpu]
            .into_iter()
            .enumerate()
            .all(|(i, sensor)| {
                Curve::get(family, mode, sensor)
                    .levels
                    .get(self.steps[i] as usize)
                    == Some(&self.request[i])
            })
    }

    pub fn reason(self) -> &'static str {
        if self.flags != 0 {
            return tr::ec_managed();
        }
        if self.startup > 0 || self.power_wait > 0 {
            return tr::ec_waiting();
        }
        if !self.matches_table() || self.target > 200 || self.cooldown > 180 || self.spinup > 20 {
            return tr::ec_unmatched();
        }
        if self.spinup > 0 {
            return tr::ec_spinup();
        }
        if self.request == [0, 0] && self.target == 60 && self.cooldown > 0 {
            return tr::ec_hold();
        }
        if self.steps == [1, 0] && self.target == 60 && self.rpm[1] == 0 {
            return tr::ec_fan_stop();
        }
        if self.steps == [2, 0] && self.target == 60 && self.rpm[1] != 0 {
            return tr::ec_fan_both();
        }
        if self.request[0].max(self.request[1]) != self.target {
            return tr::ec_unmatched();
        }
        tr::ec_normal()
    }

    // EC 1.18, secondary policy at 11475. A positive entry is one of
    // several inputs to the final minimum. It does not identify a cause.
    fn candidate_cap(self) -> Option<u8> {
        let cap = [0, 45, 40, 35, 30, 25, 20, 10][usize::from(self.limit_code & 7)];
        (self.caps == [cap, cap]).then_some(cap)
    }

    pub fn limit_note(self) -> String {
        match self.candidate_cap() {
            Some(0) => tr::ec_no_cap().into(),
            Some(cap) => format!("{}  {cap} W", tr::ec_cap()),
            None => format!(
                "{}  {} / {}",
                tr::ec_cap_unclear(),
                self.caps[0],
                self.caps[1]
            ),
        }
    }

    pub fn limit_detail(self) -> String {
        format!(
            "{}     {}  {:02X} / {:02X}     {}  {:02X}",
            self.limit_note(),
            tr::ec_sensor_codes(),
            self.sensor_codes[0],
            self.sensor_codes[1],
            tr::ec_aggregate(),
            self.limit_code
        )
    }

    pub fn describe(self) -> String {
        let t = |i| {
            self.degrees(i)
                .map(|v| format!("{v} °C"))
                .unwrap_or_else(|| tr::na().into())
        };
        let report = format!("EC {:02X}    PL1 / PL2  {} / {} W    {} {:04X} · {} {}\nCPU {}    GPU {}    {} {} / {}    {} {} / {}    {} {}\n{} {} / {} {}    {} {} / {}    {} {} / {}\n{}",
            self.raw,self.pl[0],self.pl[1],tr::ec_family(),self.family,tr::ec_variant(),self.variant,
            t(0),t(1),tr::ec_steps(),self.steps[0],self.steps[1],tr::ec_request(),self.request[0],self.request[1],tr::ec_target(),self.target,
            tr::fans(),self.rpm[0],self.rpm[1],tr::rpm(),tr::ec_start_wait(),self.startup,self.power_wait,
            tr::ec_counters(),self.spinup,self.cooldown,self.reason());
        let report = format!("{report}\n{}", self.limit_detail());
        match self.gpu_note() {
            Some(note) => format!(
                "{report}\n{note}   EC {}   069D={}   GC6I={}",
                self.temp[1],
                self.gpu_misses,
                u8::from(self.gpu_skip)
            ),
            None => report,
        }
    }

    fn values(self) -> String {
        format!(
            "{:02x};{};{:02x};{};{};{:04x};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{:02x};{:02x};{:02x};{};{}",
            self.raw,
            u8::from(self.ac),
            self.flags,
            self.pl[0],
            self.pl[1],
            self.family,
            self.variant,
            self.temp[0],
            self.temp[1],
            self.steps[0],
            self.steps[1],
            self.request[0],
            self.request[1],
            self.target,
            self.spinup,
            self.cooldown,
            self.rpm[0],
            self.rpm[1],
            self.startup,
            self.power_wait,
            self.gpu_misses,
            u8::from(self.gpu_skip),
            self.sensor_codes[0],
            self.sensor_codes[1],
            self.limit_code,
            self.caps[0],
            self.caps[1]
        )
    }
}

pub const CSV_HEADER:&str="start_ms;end_ms;uptime_ms;pl1_cpu_uw;pl2_cpu_uw;mode_hex;ac;flags_hex;pl1_ec;pl2_ec;family_hex;variant;cpu_raw;gpu_raw;cpu_step;gpu_step;cpu_request;gpu_request;target;spinup;cooldown;rpm1;rpm2;startup;power_wait;gpu_misses;gpu_skip;cpu_code_hex;gpu_code_hex;limit_code_hex;cap1;cap2";

fn uptime_ms(input: &str) -> Option<u64> {
    let (a, b) = input.split_ascii_whitespace().next()?.split_once('.')?;
    if b.len() != 2 || !b.bytes().all(|n| n.is_ascii_digit()) {
        return None;
    }
    a.parse::<u64>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(b.parse::<u64>().ok()? * 10)
}

fn csv_context(
    uptime: Option<u64>,
    before: Option<e20::Limits>,
    after: Option<e20::Limits>,
) -> String {
    let boot = uptime.map_or_else(String::new, |v| v.to_string());
    if let Some(limits) = before.filter(|_| before == after) {
        let (long, short) = limits.microwatts();
        format!("{boot};{long};{short}")
    } else {
        format!("{boot};;")
    }
}

pub fn trace(count: u8) -> bool {
    use std::io::Write;
    let mut stdout = io::stdout().lock();
    let start = Instant::now();
    if writeln!(stdout, "{CSV_HEADER}").is_err() {
        return false;
    }
    let mut ok = true;
    for n in 0..count {
        if n > 0 {
            std::thread::sleep(Duration::from_secs(3));
        }
        let at = start.elapsed().as_millis();
        let uptime = std::fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|v| uptime_ms(&v));
        let before = e20::Limits::read();
        match Sample::read() {
            Ok(row) => {
                if writeln!(
                    stdout,
                    "{at};{};{};{}",
                    start.elapsed().as_millis(),
                    csv_context(uptime, before, e20::Limits::read()),
                    row.values()
                )
                .and_then(|_| stdout.flush())
                .is_err()
                {
                    return false;
                }
            }
            Err(error) => {
                eprintln!("{at} ms    {}", error.label());
                ok = false;
                if !matches!(error, Error::Changed | Error::Busy) {
                    break;
                }
            }
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    const IDLE:&str="v1 mode=b0 ac=1 flags=00 pl1=35 pl2=60 family=5b9f variant=2 cpu=53 gpu=35 cpu_step=1 gpu_step=0 cpu_request=60 gpu_request=0 target=60 spinup=0 cooldown=180 rpm1=2069 rpm2=0 startup=0 power_wait=0 gpu_misses=0 gpu_skip=0 cpu_code=00 gpu_code=00 limit_code=00 cap1=0 cap2=0";

    #[test]
    fn secondary_limits_do_not_override_the_profile_or_the_actual_limits() {
        let s = Sample::parse(IDLE).unwrap();
        assert_eq!(s.candidate_cap(), Some(0));
        for code in 0..=u8::MAX {
            let cap = [0, 45, 40, 35, 30, 25, 20, 10][(code % 8) as usize];
            let constrained = Sample {
                limit_code: code,
                caps: [cap, cap],
                ..s
            };
            assert_eq!(constrained.candidate_cap(), Some(cap));
            assert_eq!(constrained.mode(), s.mode());
            assert_eq!(constrained.pl, [35, 60]);
            assert!(Sample {
                caps: [cap, cap + 1],
                ..constrained
            }
            .candidate_cap()
            .is_none());
            assert!(Sample {
                caps: [cap + 1, cap + 1],
                ..constrained
            }
            .candidate_cap()
            .is_none());
        }
        let c = Sample::parse(&IDLE.replace(
            "limit_code=00 cap1=0 cap2=0",
            "limit_code=c1 cap1=45 cap2=45",
        ))
        .unwrap();
        assert_eq!(c.candidate_cap(), Some(45));
        assert!(c.limit_detail().contains("45 W"));
        assert!(c.values().ends_with(";00;00;c1;45;45"));
        assert!(Sample { pl: [10, 10], ..c }.mode().is_none());
    }

    #[test]
    fn a_real_32_is_distinct_from_a_possible_substitute_or_an_old_reading() {
        let valid = Sample::parse(&IDLE.replace("gpu=35", "gpu=32")).unwrap();
        assert_eq!(valid.degrees(1), Some(32));
        assert_eq!(valid.gpu_note(), None);
        let fallback = Sample {
            gpu_misses: 10,
            ..valid
        };
        assert_eq!(fallback.degrees(1), None);
        assert_eq!(fallback.degrees(0), Some(53));
        assert_eq!(fallback.gpu_note(), Some(tr::ec_gpu_substitute()));
        assert!(fallback.describe().contains("069D=10"));
        assert!(fallback.values().ends_with(";10;0;00;00;00;0;0"));
        for sample in [
            Sample {
                gpu_skip: true,
                ..valid
            },
            Sample {
                gpu_misses: 9,
                ..valid
            },
            Sample {
                gpu_misses: 11,
                ..valid
            },
            Sample {
                temp: [53, 51],
                ..fallback
            },
        ] {
            assert_eq!(sample.degrees(1), None);
            assert_eq!(sample.gpu_note(), Some(tr::ec_gpu_stale()));
        }
    }

    #[test]
    fn all_factory_steps_are_bounded_and_ordered() {
        for family in Family::ALL {
            for mode in Mode::ALL {
                for sensor in [Sensor::Cpu, Sensor::Gpu] {
                    let c = Curve::get(family, mode, sensor);
                    assert_eq!(c.levels.len(), c.up.len() + 1);
                    assert_eq!(c.down.len(), c.up.len());
                    assert!(c.up.windows(2).all(|a| a[0] < a[1]));
                    assert!(c.down.windows(2).all(|a| a[0] < a[1]));
                    assert!(c.levels.windows(2).all(|a| a[0] <= a[1]));
                    for n in 0..c.up.len() {
                        assert_eq!(c.sweep(c.up[n], true), c.levels[n]);
                        assert_eq!(c.sweep(c.up[n] + 1, true), c.levels[n + 1]);
                        assert_eq!(c.sweep(c.down[n], false), c.levels[n + 1]);
                        assert_eq!(c.sweep(c.down[n] - 1, false), c.levels[n]);
                    }
                    assert_eq!(c.sweep(0, true), 0);
                    assert!(c.sweep(125, false) <= 200);
                }
            }
        }
        let fast = |f, m| Curve::get(f, m, Sensor::Cpu);
        for f in [Family::F8f, Family::F9f] {
            assert_eq!(fast(f, Mode::Enthusiast), fast(f, Mode::Overboost));
        }
        assert_eq!(fast(Family::Faf, Mode::Enthusiast).sweep(93, true), 180);
        assert_eq!(fast(Family::Faf, Mode::Overboost).sweep(93, true), 200);
    }

    #[test]
    fn thermal_history_can_change_the_second_fan_at_equal_input_and_request() {
        let s = Sample::parse(IDLE).unwrap();
        for family in Family::ALL {
            for mode in Mode::ALL {
                let c = Curve::get(family, mode, Sensor::Cpu);
                let (rise, fall) = c.second_transition().unwrap();
                assert_eq!(
                    (rise, fall),
                    if family == Family::F8f {
                        (59, 52)
                    } else {
                        (56, 49)
                    }
                );
                assert!(Curve::get(family, mode, Sensor::Gpu)
                    .second_transition()
                    .is_none());
                assert_eq!(c.sweep_index(fall, false), 1);
                assert_eq!(c.sweep_index(rise, true), 2);
                for t in fall + 1..rise {
                    assert_eq!(c.sweep_index(t, true), 1);
                    assert_eq!(c.sweep_index(t, false), 2);
                    assert_eq!(c.sweep(t, true), 60);
                    assert_eq!(c.sweep(t, false), 60);
                }
            }
        }
        let warm = Sample {
            steps: [2, 0],
            rpm: [2067, 2093],
            ..s
        };
        assert_eq!(warm.reason(), tr::ec_fan_both());
        assert_eq!(warm.temp, s.temp);
        assert_eq!(warm.request, s.request);
        assert_eq!(s.reason(), tr::ec_fan_stop());
        assert_eq!(Sample { spinup: 8, ..warm }.reason(), tr::ec_spinup());
        assert_eq!(Sample { flags: 1, ..warm }.reason(), tr::ec_managed());
    }

    #[test]
    fn ec_record_is_strict_and_never_used_as_a_command() {
        let s = Sample::parse(IDLE).unwrap();
        assert_eq!(s.mode(), Some(Mode::Balanced));
        assert_eq!(s.selection(), Some((Family::F9f, Mode::Balanced)));
        assert_eq!(s.reason(), tr::ec_fan_stop());
        assert_eq!(s.rpm, [2069, 0]);
        assert_eq!(
            CSV_HEADER.split(';').count(),
            s.values().split(';').count() + 5
        );
        for (key, bad) in [
            ("mode=b0", "mode=f0"),
            ("v1", "v2"),
            ("ac=1", "ac=2"),
            ("gpu=35", "gpu=256"),
            ("rpm1=2069", "rpm1=12001"),
            ("cpu=53", "gpu=53"),
            ("power_wait=0", ""),
            ("startup=0", "startup=0 extra=1"),
            ("flags=00", "flags=10"),
            ("gpu_skip=0", "gpu_skip=2"),
            ("gpu_misses=0", "gpu_misses=256"),
            ("limit_code=00", "limit_code=1ff"),
            ("cap2=0", "cap2=256"),
        ] {
            assert!(Sample::parse(&IDLE.replace(key, bad)).is_none(), "{key}");
        }
    }

    #[test]
    fn raw_diagnostics_do_not_approve_an_unknown_family_or_boot_limits() {
        let s = Sample::parse(IDLE).unwrap();
        assert!(Sample { pl: [45, 135], ..s }.mode().is_none());
        assert!(Sample {
            family: 0x5b90,
            ..s
        }
        .selection()
        .is_none());
        assert!(Sample { variant: 4, ..s }.selection().is_none());
        assert!(Sample { flags: 1, ..s }.selection().is_none());
        assert_eq!(
            Sample {
                steps: [255, 0],
                ..s
            }
            .reason(),
            tr::ec_unmatched()
        );
        assert_eq!(
            Sample {
                temp: [0, 255],
                ..s
            }
            .degrees(1),
            None
        );
        assert_eq!(
            Sample {
                power_wait: 36,
                ..s
            }
            .reason(),
            tr::ec_waiting()
        );
        assert_eq!(Sample { spinup: 8, ..s }.reason(), tr::ec_spinup());
        assert_eq!(
            Sample {
                steps: [0, 0],
                request: [0, 0],
                ..s
            }
            .reason(),
            tr::ec_hold()
        );
        assert_eq!(Sample { flags: 32, ..s }.reason(), tr::ec_managed());
        assert_eq!(
            Sample {
                rpm: [2069, 2000],
                ..s
            }
            .reason(),
            tr::ec_normal()
        );
    }
    #[test]
    fn preview_uses_both_thermal_inputs_and_retains_the_firmware_endpoints() {
        for family in Family::ALL {
            for input in [Sensor::Cpu, Sensor::Gpu] {
                let c = Curve::get(family, Mode::Balanced, input);
                for rising in [false, true] {
                    for t in 0..=110 {
                        let step = c.sweep_index(t, rising);
                        let raw = [0, 60, 66, 88, 110, 120, 130];
                        assert_eq!(c.preview(t, rising, crate::advanced::HIGH), raw[step]);
                    }
                }
            }
        }
        let c = Curve::get(Family::F9f, Mode::Balanced, Sensor::Gpu);
        assert_eq!(c.sweep(58, true), 80);
        assert_eq!(c.preview(58, true, crate::advanced::DEFAULT), 60);
    }
    #[test]
    fn factory_comparison_covers_both_thermal_paths_and_all_admitted_families() {
        use crate::advanced::{DEFAULT, ENHANCED, HIGH, LOW};
        for family in Family::ALL {
            let cpu = Curve::get(family, Mode::Balanced, Sensor::Cpu);
            let gpu = Curve::get(family, Mode::Balanced, Sensor::Gpu);
            for (i, request) in ENHANCED.into_iter().enumerate() {
                assert!(2 * request >= cpu.levels[i + 1].max(gpu.levels[i + 1]));
            }
            // Each pair counts once on the way up and once on the way down.
            // These are controller requests, never fan speeds or percentages.
            for (points, expected) in [
                (LOW, [1230, 1866, 0]),
                (DEFAULT, [764, 2332, 0]),
                (HIGH, [764, 1466, 866]),
                (ENHANCED, [0, 1516, 1580]),
            ] {
                let mut counts = [0; 3];
                for rising in [false, true] {
                    for c in 32..Sensor::Cpu.trial_stop() {
                        for g in 32..Sensor::Gpu.trial_stop() {
                            let original = cpu.sweep(c, rising).max(gpu.sweep(g, rising));
                            let proposal = cpu
                                .preview(c, rising, points)
                                .max(gpu.preview(g, rising, points));
                            let index = match proposal.cmp(&original) {
                                std::cmp::Ordering::Less => 0,
                                std::cmp::Ordering::Equal => 1,
                                std::cmp::Ordering::Greater => 2,
                            };
                            counts[index] += 1;
                        }
                    }
                }
                if family == Family::F9f {
                    assert_eq!(counts, expected, "{points:?}");
                    assert_eq!(cpu.sweep(60, true).max(gpu.sweep(60, true)), 100);
                    assert_eq!(
                        cpu.preview(60, true, HIGH).max(gpu.preview(60, true, HIGH)),
                        88
                    );
                }
                if points == ENHANCED {
                    assert_eq!(counts[0], 0);
                }
            }
        }
    }

    #[test]
    fn trace_keeps_the_boot_clock_and_leaves_missing_limits_empty() {
        assert_eq!(uptime_ms("46.60 710.11\n"), Some(46600));
        assert_eq!(uptime_ms("12"), None);
        assert_eq!(uptime_ms("46.6 0"), None);
        assert_eq!(uptime_ms("1.xx"), None);
        assert_eq!(csv_context(None, None, None), ";;");
        assert_eq!(csv_context(Some(45170), None, None), "45170;;");
    }
}
