//! Local coordination of login, profile changes and the KDE notifier.
//! A datagram can coordinate a transition or display a notice, never set a profile.
use std::{
    fs::{self, File},
    io,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        net::UnixDatagram,
    },
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

pub(crate) fn runtime() -> io::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    let st = dir.symlink_metadata()?;
    if !st.is_dir() || st.uid() != fs::metadata("/proc/self")?.uid() || st.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(dir)
}

// Display only. Unlike a hardware write this never reserves a transition or
// waits for an acknowledgement. Missing or older indicators are harmless.
pub(crate) fn switching_notice(manual: Option<&str>) {
    let Ok(dir) = runtime() else { return };
    let text = match manual {
        Some(mode) => format!("auto-off {}", mode.to_ascii_lowercase()),
        None => "auto-on -".to_owned(),
    };
    let peer = dir.join("xmg-profile-osd.sock");
    if !peer
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_socket())
    {
        return;
    }
    if let Ok(socket) = UnixDatagram::unbound() {
        if socket.set_nonblocking(true).is_ok() {
            let _ = socket.send_to(text.as_bytes(), peer);
        }
    }
}

fn private_file(dir: &Path, name: &str) -> io::Result<File> {
    let path = dir.join(name);
    match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() || meta.mode() & 0o077 != 0 => {
            return Err(io::ErrorKind::InvalidData.into())
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(path)
}

const LOGIN_LOCK: &str = "xmg-restore-energy.lock";

// The login process holds an exclusive lock only while power options remain.
// The file can outlive a process, its advisory lock cannot.
fn reserve_at(dir: &Path, login: bool) -> Option<File> {
    let file = private_file(dir, LOGIN_LOCK).ok()?;
    if login {
        file.try_lock().ok()?;
    } else {
        file.try_lock_shared().ok()?;
    }
    Some(file)
}

// A routine status check never creates a file, and the final lock acquisition
// before an automatic command closes the race with a late desktop login.
fn restoring_at(dir: &Path) -> bool {
    let path = dir.join(LOGIN_LOCK);
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Ok(st) if st.is_file() && st.mode() & 0o077 == 0 => {
            !File::open(path).is_ok_and(|f| f.try_lock_shared().is_ok())
        }
        _ => true,
    }
}

pub(crate) fn restoring() -> bool {
    match runtime() {
        Ok(dir) => restoring_at(&dir),
        Err(_) => true,
    }
}

pub(crate) fn reserve(login: bool) -> Option<File> {
    reserve_at(&runtime().ok()?, login)
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Choice {
    Xmg { target: &'static str, paired: bool },
    Linux,
}

impl Choice {
    fn request(self) -> (&'static str, &'static str) {
        match self {
            Self::Xmg { target, paired } => (if paired { "paired" } else { "begin" }, target),
            Self::Linux => ("linux", "-"),
        }
    }
}

struct Channel {
    socket: UnixDatagram,
    address: PathBuf,
    id: String,
    target: &'static str,
}

impl Drop for Channel {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.address);
    }
}

impl Channel {
    fn open(dir: &Path, choice: Choice) -> io::Result<Option<Self>> {
        let peer = dir.join("xmg-profile-osd.sock");
        match peer.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // Starting or a different version still present? Do not race it.
                if !dir.join("xmg-profile-osd.lock").try_exists()? {
                    return Ok(None);
                }
                return Err(e);
            }
            Ok(m) if m.file_type().is_socket() && m.uid() == dir.metadata()?.uid() => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        let stamp = SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_nanos() as u64;
        let id = format!("{:016x}", stamp ^ (u64::from(std::process::id()) << 32));
        let address = dir.join(format!(".xmgr-{id}"));
        let (verb, target) = choice.request();
        let channel = Self {
            socket: UnixDatagram::bind(&address)?,
            address,
            id,
            target,
        };
        channel.socket.connect(peer)?;
        channel
            .socket
            .set_write_timeout(Some(Duration::from_millis(150)))?;
        channel
            .socket
            .set_read_timeout(Some(Duration::from_millis(1100)))?;
        channel.exchange(verb)?;
        Ok(Some(channel))
    }

    fn exchange(&self, verb: &str) -> io::Result<()> {
        let request = format!("v2 {} {verb} {}", self.id, self.target);
        let expected = format!("ack {} {verb}", self.id);
        let mut reply = [0; 64];
        if self.socket.send(request.as_bytes())? != request.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        let n = self.socket.recv(&mut reply)?;
        if reply[..n] != *expected.as_bytes() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

fn coordinate_at<T>(
    dir: &Path,
    choice: Choice,
    unavailable: &'static str,
    run: impl FnOnce() -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    let _writer = private_file(dir, "xmg-profile-write.lock")
        .and_then(|f| {
            f.try_lock()?;
            Ok(f)
        })
        .map_err(|_| unavailable)?;
    let channel = Channel::open(dir, choice).map_err(|_| unavailable)?;
    let result = run();
    if let Some(channel) = channel {
        let end = if result.is_ok() { "ok" } else { "cancel" };
        if channel.exchange(end).is_err() {
            // A lost completion is not grounds to repeat a confirmed command.
            eprintln!("xmg-profile-osd: {unavailable}");
        }
    }
    result
}

pub(crate) fn coordinate<T>(
    choice: Choice,
    unavailable: &'static str,
    run: impl FnOnce() -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    // Unit tests of the UI/platform use a fake bus. Never contact an actual OSD.
    if cfg!(test) {
        return run();
    }
    coordinate_at(
        &runtime().map_err(|_| unavailable)?,
        choice,
        unavailable,
        run,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, os::unix::fs::DirBuilderExt, thread};

    const PAIRED: Choice = Choice::Xmg {
        target: "overboost",
        paired: true,
    };
    const UNKNOWN: &str = "unconfirmed";

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            // The Unix datagram path must fit even in deeply nested package builds.
            let path = Path::new("/tmp").join(format!(
                "xmg-ipc-{}-{}",
                std::process::id(),
                SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos()
            ));
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn login_blocks_only_competing_energy_work_until_the_owner_exits() {
        let dir = Directory::new();
        assert!(!restoring_at(&dir.0));
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
        let pending = reserve_at(&dir.0, true).unwrap();
        assert!(restoring_at(&dir.0));
        assert!(reserve_at(&dir.0, true).is_none());
        assert!(reserve_at(&dir.0, false).is_none());
        drop(pending);
        assert!(!restoring_at(&dir.0));
        let lease = reserve_at(&dir.0, false).unwrap();
        assert!(reserve_at(&dir.0, true).is_none());
        drop(lease);
        assert!(reserve_at(&dir.0, true).is_some());
    }

    #[test]
    fn session_without_osd_can_set_explicitly_but_never_while_another_writer_is_active() {
        let dir = Directory::new();
        let sent = Cell::new(0);
        let actual = coordinate_at(&dir.0, Choice::Linux, UNKNOWN, || {
            sent.set(sent.get() + 1);
            let second = coordinate_at(&dir.0, PAIRED, UNKNOWN, || -> Result<(), _> { panic!() });
            assert_eq!(second, Err(UNKNOWN));
            Ok("balanced")
        });
        assert_eq!(actual, Ok("balanced"));
        assert_eq!(sent.get(), 1);
        File::create_new(dir.0.join("xmg-profile-osd.lock")).unwrap();
        assert_eq!(
            coordinate_at(&dir.0, PAIRED, UNKNOWN, || -> Result<(), _> { panic!() }),
            Err(UNKNOWN)
        );
    }

    #[test]
    fn lost_wrong_and_legacy_handshakes_never_send_the_command() {
        for reply in [
            None,
            Some("ok"),
            Some("ack 0000000000000000 paired"),
            Some("ack id linux"),
        ] {
            let dir = Directory::new();
            let listener = UnixDatagram::bind(dir.0.join("xmg-profile-osd.sock")).unwrap();
            listener
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let responder = thread::spawn(move || {
                let mut buf = [0; 64];
                let (_, address) = listener.recv_from(&mut buf).unwrap();
                if let Some(ack) = reply {
                    listener
                        .send_to(ack.as_bytes(), address.as_pathname().unwrap())
                        .unwrap();
                }
            });
            assert_eq!(
                coordinate_at(&dir.0, PAIRED, UNKNOWN, || -> Result<(), _> { panic!() }),
                Err(UNKNOWN)
            );
            responder.join().unwrap();
            assert!(fs::read_dir(&dir.0).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".xmgr-")));
        }
    }

    #[test]
    fn result_ack_failure_does_not_repeat_a_verified_change() {
        let dir = Directory::new();
        let listener = UnixDatagram::bind(dir.0.join("xmg-profile-osd.sock")).unwrap();
        listener
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let responder = thread::spawn(move || {
            for verb in ["paired", "ok"] {
                let mut buf = [0; 64];
                let (n, address) = listener.recv_from(&mut buf).unwrap();
                let msg = std::str::from_utf8(&buf[..n]).unwrap();
                let id = msg.split(' ').nth(1).unwrap();
                assert_eq!(msg, format!("v2 {id} {verb} overboost"));
                let echo = if verb == "paired" { verb } else { "cancel" };
                let ack = format!("ack {id} {echo}");
                listener
                    .send_to(ack.as_bytes(), address.as_pathname().unwrap())
                    .unwrap();
            }
        });
        let mut writes = 0;
        assert_eq!(
            coordinate_at(&dir.0, PAIRED, UNKNOWN, || {
                writes += 1;
                Ok(())
            }),
            Ok(())
        );
        assert_eq!(writes, 1);
        responder.join().unwrap();
    }
}
