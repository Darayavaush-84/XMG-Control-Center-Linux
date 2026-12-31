//! One file, two input formats. A read never creates or migrates a preference.
use super::policy::Rules;
use crate::{config, i18n as tr};
use serde::{Deserialize, Serialize};

const FILE: &str = "gaming.json"; // Keep the 0.3 path to avoid conflicting sources.

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    enabled: bool,
    games: Vec<String>,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    version: u8,
    serial: u64,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub battery: bool,
    pub rules: Rules,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            serial: 0,
            enabled: false,
            battery: false,
            rules: Rules::default(),
        }
    }
}

impl Settings {
    // Older versions reject unknown fields. Keep their on-disk field set
    // until the user actually chooses a different delay for the second rise.
    // The UI always receives the full set of controls.
    fn encode(self) -> Result<Vec<u8>, &'static str> {
        let mut data = serde_json::to_value(self).map_err(|_| tr::invalid_settings())?;
        let defaults =
            serde_json::to_value(Rules::default()).map_err(|_| tr::invalid_settings())?;
        let fields = data["rules"]
            .as_object_mut()
            .ok_or_else(tr::invalid_settings)?;
        if fields.get("boostFromMiddle") == defaults.get("boostFromMiddle") {
            fields.remove("boostFromMiddle");
        }
        serde_json::to_vec(&data).map_err(|_| tr::invalid_settings())
    }

    fn decode(bytes: Option<&[u8]>) -> Option<Self> {
        let Some(bytes) = bytes else {
            return Some(Self::default());
        };
        if let Ok(data) = serde_json::from_slice::<Self>(bytes) {
            return (data.version == 1 && data.rules.valid()).then_some(data);
        }
        let old = serde_json::from_slice::<Legacy>(bytes).ok()?;
        if old.games.len() > 64
            || !old.games.iter().all(|s| {
                !s.trim().is_empty()
                    && s.len() <= 128
                    && !s.contains(['/', '\\', ','])
                    && !s.chars().any(char::is_control)
            })
        {
            return None;
        }
        Some(Self {
            enabled: old.enabled,
            ..Self::default()
        })
    }
}

#[derive(Debug)]
pub(super) struct Preferences {
    pub settings: Settings,
    pub revision: String,
    disk_revision: String,
    failed_commits: u64,
    // Order independently delivered telemetry and controls within this process.
    pub generation: u64,
    pub persisted: Option<bool>,
    pub save_error: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::from_bytes(config::source(FILE).as_ref().map(|b| b.as_deref()).ok())
    }
}

impl Preferences {
    pub fn from_bytes(raw: Option<Option<&[u8]>>) -> Self {
        let data = raw.and_then(Settings::decode);
        Self {
            settings: data.unwrap_or_default(),
            revision: config::revision(raw.flatten()),
            disk_revision: config::revision(raw.flatten()),
            failed_commits: 0,
            generation: 0,
            persisted: data.map(|s| s.enabled),
            save_error: false,
        }
    }
    pub fn check(&self, revision: &str) -> Result<(), &'static str> {
        if self.persisted.is_none() {
            return Err(tr::invalid_settings());
        }
        if self.revision != revision {
            return Err(tr::state_changed());
        }
        Ok(())
    }
    pub fn change(
        &mut self,
        enabled: Option<bool>,
        rules: Option<Rules>,
    ) -> Result<(), &'static str> {
        self.commit(enabled, rules, |revision, bytes| {
            config::replace(FILE, revision, bytes)
        })
    }
    pub fn battery(&mut self, enabled: bool) -> Result<(), &'static str> {
        let old = self.settings.battery;
        self.settings.battery = enabled;
        if let Err(e) = self.change(None, None) {
            self.settings.battery = old;
            return Err(e);
        }
        Ok(())
    }
    fn commit(
        &mut self,
        enabled: Option<bool>,
        rules: Option<Rules>,
        write: impl FnOnce(&str, &[u8]) -> Result<String, &'static str>,
    ) -> Result<(), &'static str> {
        if enabled == Some(false) {
            self.settings.enabled = false;
        }
        if self.persisted.is_none() || rules.is_some_and(|r| !r.valid()) {
            return Err(tr::invalid_settings());
        }
        let mut next = self.settings;
        if let Some(b) = enabled {
            next.enabled = b;
        }
        if let Some(r) = rules {
            next.rules = r;
        }
        next.serial = next.serial.wrapping_add(1);
        let bytes = next.encode()?;
        self.generation = self.generation.saturating_add(1);
        match write(&self.disk_revision, &bytes) {
            Ok(revision) => {
                self.disk_revision = revision.clone();
                self.revision = revision;
                self.settings = next;
                self.persisted = Some(next.enabled);
                self.save_error = false;
                Ok(())
            }
            Err(e) => {
                // A failed manual override changes the runtime state even
                // though its on-disk compare-and-swap token is unchanged.
                self.failed_commits = self.failed_commits.wrapping_add(1);
                self.revision = format!("{}-{}", self.disk_revision, self.failed_commits);
                self.save_error = true;
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn second_delay_is_lossless_and_default_writes_remain_backward_readable() {
        let mut raw = serde_json::to_value(Settings::default()).unwrap();
        for delay in 6..=12 {
            raw["rules"]["boostFromMiddle"] = delay.into();
            let value: Settings = serde_json::from_value(raw.clone()).unwrap();
            let bytes = value.encode().unwrap();
            let stored: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(stored["rules"].get("boostFromMiddle").is_some(), delay != 8);
            assert_eq!(Settings::decode(Some(&bytes)), Some(value));
            assert_eq!(
                serde_json::to_value(value.rules).unwrap()["boostFromMiddle"],
                delay
            );
        }
    }

    #[test]
    fn legacy_migration_is_lazy_and_drops_trigger_names() {
        for enabled in [false, true] {
            let bytes = serde_json::to_vec(
                &serde_json::json!({"enabled":enabled,"games":["a.exe","render"]}),
            )
            .unwrap();
            let mut p = Preferences::from_bytes(Some(Some(&bytes)));
            assert_eq!(p.settings.enabled, enabled);
            let mut saved = vec![];
            for _ in 0..2 {
                let old = p.revision.clone();
                p.commit(None, Some(Rules::default()), |rev, b| {
                    assert_eq!(rev, old);
                    saved = b.to_vec();
                    Ok(config::revision(Some(b)))
                })
                .unwrap();
                assert_ne!(p.revision, old);
                let text = std::str::from_utf8(&saved).unwrap();
                assert!(!text.contains("games") && !text.contains("a.exe"));
                assert!(serde_json::from_slice::<Legacy>(&saved).is_err());
                assert_eq!(Settings::decode(Some(&saved)), Some(p.settings));
                assert_eq!(p.settings.enabled, enabled);
            }
        }
    }
    #[test]
    fn missing_means_off_but_unreadable_or_unknown_is_never_overwritten() {
        let new = Preferences::from_bytes(Some(None));
        assert_eq!(new.persisted, Some(false));
        for raw in [
            None,
            Some(Some(&b"{broken"[..])),
            Some(Some(br#"{"enabled":true,"games":["../x"]}"#)),
            Some(Some(br#"{"enabled":true,"games":[],"version":2}"#)),
        ] {
            let mut p = Preferences::from_bytes(raw);
            assert!(!p.settings.enabled);
            assert_eq!(p.persisted, None);
            assert!(p
                .commit(Some(true), None, |_, _| panic!("overwrote invalid file"))
                .is_err());
        }
        let mut data = serde_json::to_value(Settings::default()).unwrap();
        data["version"] = 2.into();
        assert_eq!(
            Settings::decode(Some(&serde_json::to_vec(&data).unwrap())),
            None
        );
        data["version"] = 1.into();
        data["rules"]["idle"] = 0.into();
        assert_eq!(
            Settings::decode(Some(&serde_json::to_vec(&data).unwrap())),
            None
        );
    }
    #[test]
    fn off_takes_effect_even_if_persistence_fails_and_stale_draft_cannot_reenable() {
        let mut p = Preferences::from_bytes(Some(Some(br#"{"enabled":true,"games":[]}"#)));
        let old = p.revision.clone();
        assert!(p
            .commit(Some(false), None, |_, _| Err("read only"))
            .is_err());
        assert_eq!(
            (p.settings.enabled, p.persisted, p.save_error),
            (false, Some(true), true)
        );
        assert!(p.check(&old).is_err());
        p.commit(None, Some(Rules::default()), |token, b| {
            assert_eq!(token, old);
            assert!(!Settings::decode(Some(b)).unwrap().enabled);
            Ok(config::revision(Some(b)))
        })
        .unwrap();
        assert!(p.check(&old).is_err());
        assert_eq!(p.persisted, Some(false));
        assert!(!p.save_error);
        assert!(p.commit(Some(true), None, |_, _| Err("disk full")).is_err());
        assert!(!p.settings.enabled);
    }

    #[test]
    fn battery_is_opt_in_and_does_not_change_old_files_by_default() {
        let mut settings = Settings::default();
        for battery in [false, true, false] {
            settings.battery = battery;
            let data = settings.encode().unwrap();
            let raw = serde_json::from_slice::<serde_json::Value>(&data).unwrap();
            assert_eq!(raw.get("battery").is_some(), battery);
            assert_eq!(Settings::decode(Some(&data)), Some(settings));
        }
    }

    #[test]
    fn serial_rollover_cannot_prevent_turning_off() {
        let mut p = Preferences::from_bytes(Some(None));
        p.settings = Settings {
            enabled: true,
            serial: u64::MAX,
            ..Default::default()
        };
        p.persisted = Some(true);
        p.commit(Some(false), None, |_, b| Ok(config::revision(Some(b))))
            .unwrap();
        assert_eq!(p.settings.serial, 0);
        assert_eq!(p.persisted, Some(false));
        assert!(!p.settings.enabled);
    }
}
