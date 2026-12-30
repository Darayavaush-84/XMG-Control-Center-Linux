//! One user-defined Balanced preset. Only the five controller requests
//! survive a restart. No trial, status, timer or command can be persisted.
use crate::{advanced::Curve, config, i18n as tr};
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "fan-profile.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    #[serde(deserialize_with = "crate::advanced::read_points")]
    points: [u8; 5],
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub(super) struct Stored {
    revision: String,
    points: Option<[u8; 5]>,
}

fn read_at(path: &Path) -> Result<Stored, &'static str> {
    let source = config::document(path).map_err(|_| tr::read_failed())?;
    let points = match &source {
        None => None,
        Some(raw) => {
            let doc: Document = serde_json::from_slice(raw).map_err(|_| tr::invalid_settings())?;
            if doc.version != 1 {
                return Err(tr::invalid_settings());
            }
            Some(doc.points)
        }
    };
    Ok(Stored {
        revision: config::revision(source.as_deref()),
        points,
    })
}

fn store_at(path: &Path, revision: &str, curve: Curve) -> Result<(), &'static str> {
    let saved = read_at(path)?;
    if saved.revision != revision {
        return Err(tr::state_changed());
    }
    let data = Document {
        version: 1,
        points: curve.points(),
    };
    let bytes = serde_json::to_vec(&data).map_err(|_| tr::invalid_settings())?;
    config::replace_at(path, revision, &bytes)?;
    Ok(())
}

pub(super) fn read() -> Option<Stored> {
    read_at(&config::directory()?.join(FILE)).ok()
}

pub(super) fn store(revision: &str, curve: Curve) -> Result<(), &'static str> {
    store_at(
        &config::directory().ok_or_else(tr::no_config)?.join(FILE),
        revision,
        curve,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advanced::{Preset, ENHANCED};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_values_survive_restart_and_old_editors_cannot_overwrite() {
        let dir = std::env::temp_dir().join(format!("xmg-fan-preset-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join(FILE);
        let empty = read_at(&file).unwrap();
        assert_eq!(empty.points, None);
        let mut curve = Curve::default();
        for preset in Preset::ALL {
            curve.preset = preset;
            if preset == Preset::Custom {
                curve.edit(2, 53);
            }
            let rev = read_at(&file).unwrap().revision;
            store_at(&file, &rev, curve).unwrap();
            let saved = read_at(&file).unwrap();
            assert_eq!(saved.points, Some(curve.points()));
            assert!(store_at(&file, &empty.revision, Curve::default()).is_err());
            assert_eq!(read_at(&file).unwrap(), saved);
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_ne!(curve.points(), ENHANCED);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            r#"{"version":1,"points":[35,40,53,60,65]}"#
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn malformed_or_unsupported_profiles_are_preserved_even_if_revision_matches() {
        let dir = std::env::temp_dir().join(format!("xmg-bad-fans-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join(FILE);
        for bad in [
            "",
            r#"{"version":2,"points":[35,40,50,60,65]}"#,
            r#"{"version":1,"points":[35,40,50,60,65],"apply":true}"#,
            r#"{"version":1,"points":[29,40,50,60,65]}"#,
            r#"{"version":1,"points":[35,40,50,60,66]}"#,
            r#"{"version":1,"points":[35,40,39,60,65]}"#,
            r#"{"version":1,"points":[35,40,50,60]}"#,
        ] {
            fs::write(&file, bad).unwrap();
            let revision = config::revision(Some(bad.as_bytes()));
            assert!(read_at(&file).is_err());
            assert!(store_at(&file, &revision, Curve::default()).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), bad);
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
