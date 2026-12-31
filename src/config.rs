//! Paths and language-independent profile sync preference shared with the OSD.
use crate::i18n as tr;
use std::path::{Path, PathBuf};

pub(crate) fn directory() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(root.join("xmg-control-center"))
}
/// Read a bounded regular file. Only a genuinely missing file has defaults.
pub(crate) fn document(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::{Error, ErrorKind, Read};
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > 65536 {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(65537)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 65536 {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    Ok(Some(bytes))
}

pub(crate) fn source(file: &str) -> Result<Option<Vec<u8>>, &'static str> {
    document(&directory().ok_or_else(tr::no_config)?.join(file)).map_err(|_| tr::read_failed())
}

// An opaque change token for UI drafts, never used to authorize an action.
pub(crate) fn revision(bytes: Option<&[u8]>) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// A single owner normally writes these files. Lock the parent too so two
/// sessions cannot both commit from the same revision. Never create lock files.
pub(crate) fn replace(file: &str, expected: &str, bytes: &[u8]) -> Result<String, &'static str> {
    replace_at(
        &directory().ok_or_else(tr::no_config)?.join(file),
        expected,
        bytes,
    )
}

pub(crate) fn replace_at(
    path: &Path,
    expected: &str,
    bytes: &[u8],
) -> Result<String, &'static str> {
    let dir = path.parent().ok_or_else(tr::no_config)?;
    std::fs::create_dir_all(dir).map_err(|_| tr::save_failed())?;
    let guard = std::fs::File::open(dir).map_err(|_| tr::save_failed())?;
    guard.try_lock().map_err(|_| tr::wait())?;
    let old = document(path).map_err(|_| tr::read_failed())?;
    if revision(old.as_deref()) != expected {
        return Err(tr::state_changed());
    }
    save_at(path, bytes).map_err(|_| tr::save_failed())?;
    Ok(revision(Some(bytes)))
}

pub(crate) fn sync_setting() -> bool {
    source("sync-profiles").ok().flatten().as_deref() == Some(b"1\n")
}
pub(crate) fn save_sync(on: bool) -> std::io::Result<()> {
    save("sync-profiles", if on { b"1\n" } else { b"0\n" })
}

pub(crate) fn save(file: &str, data: &[u8]) -> std::io::Result<()> {
    let path = directory()
        .map(|dir| dir.join(file))
        .ok_or_else(|| std::io::Error::other(tr::no_config()))?;
    save_at(&path, data)
}

pub(crate) fn save_at(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::ErrorKind;
    if data.len() > 65536 {
        return Err(ErrorKind::InvalidInput.into());
    }
    match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() => return Err(ErrorKind::InvalidData.into()),
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    std::fs::create_dir_all(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = std::io::Write::write_all(&mut f, data)
        .and_then(|_| f.sync_all())
        .and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Supply {
    pub enabled: bool,
    pub plugged: &'static str,
    pub battery: &'static str,
}

impl Default for Supply {
    fn default() -> Self {
        Self {
            enabled: false,
            plugged: "balanced",
            battery: "power-saver",
        }
    }
}

impl Supply {
    fn parse(raw: &str) -> Option<Self> {
        let mut fields = raw.strip_suffix('\n')?.split(' ');
        if fields.next()? != "v1" {
            return None;
        }
        let enabled = match fields.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let key = |s: &str| {
            crate::platform::PROFILES
                .iter()
                .map(|p| p.0)
                .find(|&k| k == s)
        };
        let plugged = key(fields.next()?)?;
        let battery = key(fields.next()?)?;
        fields.next().is_none().then_some(Self {
            enabled,
            plugged,
            battery,
        })
    }
    pub fn read() -> Self {
        let read = || {
            let file = directory()?.join("supply-profiles");
            let meta = file.symlink_metadata().ok()?;
            if !meta.is_file() || meta.len() > 48 {
                return None;
            }
            Self::parse(&std::fs::read_to_string(file).ok()?)
        };
        read().unwrap_or_default()
    }
    pub fn target(self, ac: Option<bool>) -> Option<&'static str> {
        self.enabled
            .then_some(if ac? { self.plugged } else { self.battery })
    }
    pub fn save(self) -> std::io::Result<()> {
        let data = format!(
            "v1 {} {} {}\n",
            u8::from(self.enabled),
            self.plugged,
            self.battery
        );
        if Self::parse(&data) != Some(self) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        save("supply-profiles", data.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_writer_can_commit_the_same_configuration_revision() {
        use std::{fs, sync::Barrier, thread};
        let dir = std::env::temp_dir().join(format!("xmg-commit-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("login.json");
        let mut token = revision(None);
        for sequence in 0..24 {
            let barrier = Barrier::new(2);
            let submit = |name| {
                let value = format!("{name}-{sequence}");
                barrier.wait();
                replace_at(&path, &token, value.as_bytes()).map(|r| (r, value))
            };
            let (a, b) = thread::scope(|scope| {
                let cli = scope.spawn(|| submit("cli"));
                let ui = submit("ui");
                (cli.join().unwrap(), ui)
            });
            assert_ne!(a.is_ok(), b.is_ok());
            let (next, written) = a.or(b).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), written);
            assert_eq!(next, revision(Some(written.as_bytes())));
            token = next;
        }
        let bytes = fs::read(&path).unwrap();
        assert!(replace_at(&path, &token, &vec![1; 65537]).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn document_errors_and_existing_temp_files_never_replace_the_original() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("xmg-revision-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("login.json");
        let tmp = file.with_extension(format!("tmp-{}", std::process::id()));
        let link = dir.join("linked.json");
        let token = replace_at(&file, &revision(None), b"first").unwrap();
        fs::write(&tmp, "occupied").unwrap();
        assert!(replace_at(&file, &token, b"second").is_err());
        assert_eq!(fs::read_to_string(&tmp).unwrap(), "occupied");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(document(&link).is_err());
        assert!(replace_at(&link, &token, b"unwanted").is_err());
        assert!(save_at(&link, b"unwanted").is_err());
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&file).unwrap(), "first");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn profiles_match_the_osd_format() {
        let conf = Supply::parse("v1 1 performance power-saver\n").unwrap();
        assert_eq!(conf.target(Some(true)), Some("performance"));
        assert_eq!(conf.target(Some(false)), Some("power-saver"));
        assert_eq!(conf.target(None), None);
        assert_eq!(Supply::default().target(Some(false)), None);
        for bad in [
            "",
            "v1 1 turbo balanced\n",
            "v1 1 balanced  performance\n",
            "v1 0 balanced power-saver",
            "v2 1 performance balanced\n",
            "v1 2 balanced balanced\n",
            "v1 1 performance balanced\n\n",
        ] {
            assert!(Supply::parse(bad).is_none());
        }
    }
}
