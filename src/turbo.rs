//! CPU ceilings are separate from the firmware power limits and the Linux profile.
use crate::{
    e20::{self, Mode},
    i18n as tr,
    platform::read_trim,
};
use std::path::Path;

pub const LEVELS: [u16; 6] = [4000, 4200, 4500, 4700, 4900, 5100];
const TURBO: &str = "/usr/lib/xmg-control-center/e20-turbo";
const BOOT: &str = "/usr/lib/xmg-control-center/e20-boot";
const POLICY: &str = "/usr/share/polkit-1/actions/local.xmg.e20.turbo.policy";
const CONFIG: &str = "/etc/xmg-e20-boot.conf";
const LINK: &str = "/etc/systemd/system/multi-user.target.wants/xmg-e20-boot.service";
const UNIT: &str = "/usr/lib/systemd/system/xmg-e20-boot.service";

pub fn label(mhz: u16) -> String {
    format!(
        "{} GHz",
        tr::number(format!("{:.1}", f32::from(mhz) / 1000.))
    )
}

#[derive(serde::Deserialize, serde::Serialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Boot {
    pub profile: Option<Mode>,
    pub limit: Option<u16>,
}

impl Boot {
    pub fn enabled(self) -> bool {
        self.profile.is_some() || self.limit.is_some()
    }
    fn parse(raw: &str) -> Option<Self> {
        let mut words = raw.strip_suffix('\n')?.split(' ');
        if words.next()? != "v1" {
            return None;
        }
        let profile = match words.next()? {
            "keep" => None,
            key => Some(Mode::ALL.into_iter().find(|m| m.key() == key)?),
        };
        let limit = match words.next()? {
            "keep" => None,
            key => Some(LEVELS.into_iter().find(|m| m.to_string() == key)?),
        };
        let value = Self { profile, limit };
        (words.next().is_none() && value.enabled()).then_some(value)
    }

    pub fn read() -> Self {
        if !e20::trusted_file(CONFIG, false)
            || Path::new(LINK).canonicalize().ok().as_deref() != Some(Path::new(UNIT))
        {
            return Self::default();
        }
        std::fs::read_to_string(CONFIG)
            .ok()
            .and_then(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn description(self) -> String {
        match (self.profile, self.limit) {
            (Some(p), Some(n)) => format!("{}  ·  {}", p.label(), label(n)),
            (Some(p), None) => p.label().into(),
            (None, Some(n)) => label(n),
            _ => tr::no_restore().into(),
        }
    }

    pub fn save(self) -> Result<(), &'static str> {
        if !e20::trusted_file(BOOT, true) || self.limit.is_some_and(|v| !LEVELS.contains(&v)) {
            return Err(tr::turbo_unsupported());
        }
        if self.enabled() {
            let mode = self.profile.map_or("keep", Mode::key);
            let limit = self.limit.map_or_else(|| "keep".into(), |v| v.to_string());
            invoke(BOOT, &["save", mode, &limit])?;
        } else {
            invoke(BOOT, &["disable"])?;
        }
        if Self::read() == self {
            Ok(())
        } else {
            Err(tr::boot_failed())
        }
    }
}

fn invoke(helper: &str, args: &[&str]) -> Result<(), &'static str> {
    let code = std::process::Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", helper])
        .args(args)
        .status()
        .map_err(|_| tr::auth_failed())?
        .code();
    match code {
        Some(0) => Ok(()),
        Some(126 | 127) => Err(tr::auth_failed()),
        _ if helper == BOOT => Err(tr::boot_failed()),
        _ => Err(tr::turbo_failed()),
    }
}

pub fn current() -> Option<u16> {
    let cpu = Path::new("/sys/devices/system/cpu");
    if !e20::authorized_user()
        || !e20::trusted_file(TURBO, true)
        || !e20::trusted_file(POLICY, false)
        || !e20::local_profiles()
        || !Path::new("/usr/bin/pkexec").is_file()
        || !read_trim(Path::new("/proc/cpuinfo"))?.contains("i7-10875H ")
        || read_trim(&cpu.join("online"))? != "0-15"
        || read_trim(&cpu.join("intel_pstate/status"))? != "active"
        || read_trim(&cpu.join("intel_pstate/no_turbo"))? != "0"
    {
        return None;
    }
    read_policies(&cpu.join("cpufreq"))
}

fn read_policies(root: &Path) -> Option<u16> {
    let mut limit = None;
    for i in 0..16 {
        let policy = root.join(format!("policy{i}"));
        let get = |key: &str| read_trim(&policy.join(key));
        let raw = get("scaling_max_freq")?;
        let mhz = raw.strip_suffix("000")?.parse::<u16>().ok()?;
        if !LEVELS.contains(&mhz)
            || limit.is_some_and(|old| old != mhz)
            || get("scaling_driver")? != "intel_pstate"
            || get("cpuinfo_max_freq")? != "5100000"
            || get("scaling_min_freq")?.parse::<u32>().ok()? > 4_000_000
        {
            return None;
        }
        limit = Some(mhz);
    }
    limit
}

pub fn set(mhz: u16, previous: u16) -> Result<(), &'static str> {
    if !LEVELS.contains(&mhz) || current() != Some(previous) {
        return Err(tr::turbo_failed());
    }
    invoke(TURBO, &[&mhz.to_string(), &previous.to_string()])?;
    if current() == Some(mhz) {
        Ok(())
    } else {
        Err(tr::turbo_failed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boot_format_is_strict() {
        for n in LEVELS {
            assert_eq!(
                Boot::parse(&format!("v1 balanced {n}\n")),
                Some(Boot {
                    profile: Some(Mode::Balanced),
                    limit: Some(n)
                })
            );
        }
        assert_eq!(Boot::parse("v1 keep 4500\n").unwrap().profile, None);
        assert_eq!(Boot::parse("v1 overboost keep\n").unwrap().limit, None);
        for bad in [
            "v2 balanced 4500\n",
            "v1 keep keep\n",
            "v1 other 4500\n",
            "v1 balanced 4201\n",
            "v1 keep 4500 1\n",
            "v1 balanced 4500",
        ] {
            assert_eq!(Boot::parse(bad), None);
        }
    }

    #[test]
    fn require_complete_uniform_policies() {
        let dir = std::env::temp_dir().join(format!("xmg-policies-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for i in 0..16 {
            let p = dir.join(format!("policy{i}"));
            std::fs::create_dir(&p).unwrap();
            for (file, value) in [
                ("scaling_driver", "intel_pstate"),
                ("cpuinfo_max_freq", "5100000"),
                ("scaling_min_freq", "800000"),
                ("scaling_max_freq", "4500000"),
            ] {
                std::fs::write(p.join(file), value).unwrap();
            }
            if i < 15 {
                assert_eq!(read_policies(&dir), None);
            }
        }
        assert_eq!(read_policies(&dir), Some(4500));
        std::fs::write(dir.join("policy7/scaling_max_freq"), "4700000").unwrap();
        assert_eq!(read_policies(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
