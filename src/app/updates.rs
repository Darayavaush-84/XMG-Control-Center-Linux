//! No network on the GTK thread or the hardware queue. The webview never
//! supplies an address, file path, version to download or expected digest.
use super::{queue::Queue, Launch};
use crate::{config, i18n as tr};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::ipc::Channel;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const INTERVAL: u64 = 24 * 3600;
const ENABLED: &str = "check-updates";

#[derive(Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(super) enum Action {
    Check,
    Enable,
    Disable,
    Install,
    Arch,
    Source,
    Notes,
}

#[derive(Default)]
struct State {
    busy: bool,
    installing: bool,
    result: Value,
    saved: Option<&'static str>,
    error: Option<String>,
    last: u64,
}

#[derive(Default)]
pub(super) struct Updates(Mutex<State>);

fn enabled() -> bool {
    match config::source(ENABLED) {
        Ok(None) => true,
        Ok(Some(bytes)) => bytes == b"1\n",
        Err(_) => false,
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn due(time: u64, previous: u64) -> bool {
    previous == 0 || time < previous || time - previous >= INTERVAL
}

fn read_record(file: &str) -> String {
    config::source(file)
        .ok()
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default()
}

fn read_worker(input: impl BufRead, mut notify: impl FnMut(&str)) -> Option<Value> {
    let mut result = None;
    for line in input.lines() {
        let line = line.ok()?;
        if let Some(stage) = line.strip_prefix("stage:") {
            if matches!(
                stage,
                "download"
                    | "verify"
                    | "authorize"
                    | "application"
                    | "packages"
                    | "driver"
                    | "boot"
                    | "validate"
            ) {
                notify(stage);
            }
        } else {
            result = serde_json::from_str(&line).ok();
        }
    }
    result
}

fn run(args: &[&str], progress: Option<&Channel<String>>) -> Value {
    let failed = || json!({"status":"failed"});
    let Ok(mut child) = Command::new("/usr/bin/python3")
        .args(["-IBS", "-c", include_str!("../release_check.py"), CURRENT])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return failed();
    };
    let result = read_worker(BufReader::new(child.stdout.take().unwrap()), |stage| {
        if let Some(channel) = progress {
            let _ = channel.send(stage.to_owned());
        }
    });
    if child.wait().is_ok_and(|s| s.success()) {
        result.unwrap_or_else(failed)
    } else {
        failed()
    }
}

impl Updates {
    pub(super) fn view(&self) -> Value {
        let state = self.0.lock().unwrap();
        json!({"busy":state.busy,"installing":state.installing,"status":state.result["status"],
            "native":state.result["native"],
            "version":state.result["version"],"saved":state.saved,"error":state.error})
    }

    fn perform(
        &self,
        action: Action,
        automatic: bool,
        progress: Option<&Channel<String>>,
    ) -> Result<Value, &'static str> {
        // Background work may only look for releases, regardless of throttling.
        if automatic && action != Action::Check {
            return Err(tr::state_changed());
        }
        let mut state = self.0.lock().unwrap();
        if state.busy {
            return Err(tr::wait());
        }
        if matches!(action, Action::Enable | Action::Disable) {
            let on = action == Action::Enable;
            config::save(ENABLED, if on { b"1\n" } else { b"0\n" })
                .map_err(|_| tr::save_failed())?;
            return Ok(json!({"enabled":on}));
        }
        if matches!(
            state.result["status"].as_str(),
            Some("installed" | "app_installed" | "dkms")
        ) {
            drop(state);
            return Ok(self.view());
        }
        if automatic
            && (!enabled()
                || !due(
                    now(),
                    state
                        .last
                        .max(read_record("update-time").parse().unwrap_or(0)),
                ))
        {
            return Ok(Value::Null);
        }
        let release = state.result.clone();
        if action != Action::Check && release["status"] != "available" {
            return Err(tr::state_changed());
        }
        if action == Action::Install
            && (automatic
                || release["native"] != true
                || !release["arch"].is_string()
                || !release["version"].is_string())
        {
            return Err(tr::state_changed());
        }
        let version = release["version"].as_str().unwrap_or_default();
        state.installing = action == Action::Install;
        state.busy = true;
        state.error = None;
        drop(state);
        let mut notify = false;
        match action {
            Action::Check => {
                let found = run(&["check"], None);
                if matches!(
                    found["status"].as_str(),
                    Some("current" | "missing" | "limited" | "older")
                ) {
                    let _ = config::save("update-time", now().to_string().as_bytes());
                }
                if let Some(v) = found["version"]
                    .as_str()
                    .filter(|_| found["status"] == "available")
                {
                    // Revalidate an outstanding offer on the next launch.
                    // Never treat editable preferences as signed metadata.
                    let _ = config::save("update-time", b"0");
                    notify = automatic && read_record("update-notified") != v;
                    let _ = config::save("update-notified", v.as_bytes());
                }
                let mut state = self.0.lock().unwrap();
                if matches!(
                    found["status"].as_str(),
                    Some("available" | "current" | "missing" | "limited" | "older")
                ) {
                    state.last = now();
                }
                state.result = found;
                state.saved = None;
            }
            Action::Notes => {
                let url = format!("https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/tag/v{version}");
                if !Command::new("/usr/bin/xdg-open")
                    .arg(url)
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    self.0.lock().unwrap().error = Some("failed".into());
                }
            }
            Action::Install => {
                let result = run(
                    &[
                        "install",
                        version,
                        release["arch"].as_str().unwrap_or_default(),
                    ],
                    progress,
                );
                let mut state = self.0.lock().unwrap();
                state.saved = None;
                match result["status"].as_str() {
                    Some(status @ ("installed" | "app_installed" | "dkms")) => {
                        state.result = json!({"status":status, "version":version});
                        let _ = config::save("update-time", b"0");
                    }
                    other => state.error = Some(other.unwrap_or("failed").into()),
                }
            }
            Action::Arch | Action::Source => {
                let kind = if action == Action::Arch {
                    "arch"
                } else {
                    "source"
                };
                let result = run(
                    &[kind, version, release[kind].as_str().unwrap_or_default()],
                    None,
                );
                let mut state = self.0.lock().unwrap();
                if result["status"] == "saved" {
                    state.saved = Some(kind);
                } else {
                    state.error = Some(result["status"].as_str().unwrap_or("failed").into());
                }
            }
            Action::Enable | Action::Disable => unreachable!(),
        }
        {
            let mut state = self.0.lock().unwrap();
            state.busy = false;
            state.installing = false;
        }
        let view = self.view();
        if notify && enabled() {
            if let Some(v) = view["version"].as_str() {
                super::tray::feedback(Ok(&format!(
                    "{} {v} · {}",
                    tr::update_available(),
                    tr::ui_update_path()
                )));
            }
        }
        Ok(view)
    }

    pub(super) fn start(this: &Arc<Self>) {
        let weak = Arc::downgrade(this);
        let _ = std::thread::Builder::new()
            .name("xmg-updates".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(60));
                while let Some(updates) = weak.upgrade() {
                    let _ = updates.perform(Action::Check, true, None);
                    drop(updates);
                    std::thread::sleep(Duration::from_secs(3600));
                }
            });
    }
}

pub(super) fn preference() -> bool {
    enabled()
}

#[tauri::command]
pub(super) async fn update(
    launch: tauri::State<'_, Launch>,
    updates: tauri::State<'_, Arc<Updates>>,
    queue: tauri::State<'_, Arc<Queue>>,
    action: Action,
    progress: Channel<String>,
) -> Result<Value, String> {
    if !launch.writable() {
        return Err(tr::preview_readonly().to_owned());
    }
    let updates = Arc::clone(&updates);
    let queue = Arc::clone(&queue);
    tauri::async_runtime::spawn_blocking(move || {
        if action != Action::Install {
            return updates.perform(action, false, None);
        }
        let _gate = queue.upgrade_gate.try_lock().map_err(|_| tr::wait())?;
        if queue
            .fan_uncertain
            .load(std::sync::atomic::Ordering::Acquire)
            || (crate::e20::loaded_version().is_some()
                && crate::advanced::Trial::read() != Some(crate::advanced::Trial::Idle))
        {
            return Err(tr::ui_update_trial());
        }
        updates.perform(action, false, Some(&progress))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_stages_are_forwarded_and_the_final_result_stays_private() {
        let worker = b"stage:download\nstage:unexpected text\nstage:driver\nstage:boot\n{\"status\":\"installed\"}\n";
        let mut stages = Vec::new();
        let result = read_worker(&worker[..], |stage| stages.push(stage.to_owned())).unwrap();
        assert_eq!(stages, ["download", "driver", "boot"]);
        assert_eq!(result, json!({"status":"installed"}));
        assert!(read_worker(&b"stage:download\n"[..], |_| {}).is_none());
        assert!(read_worker(&b"invalid\n"[..], |_| {}).is_none());
    }

    #[test]
    fn checks_are_throttled_and_tolerate_clock_changes() {
        assert!(due(100, 0) && due(50, 100) && due(100 + INTERVAL, 100));
        assert!(!due(100 + INTERVAL - 1, 100));
    }
    #[test]
    fn install_requires_native_offer_and_explicit_request() {
        let updates = Updates::default();
        for native in [false, true] {
            updates.0.lock().unwrap().result = json!({"status":"available",
                "version":"9.9.9", "arch":"0".repeat(64), "native":native});
            if !native {
                assert!(updates.perform(Action::Install, false, None).is_err());
            }
            assert!(updates.perform(Action::Install, true, None).is_err());
        }
        assert!(updates.view().get("arch").is_none());
    }
    #[test]
    fn installed_result_survives_another_check_until_restart() {
        let updates = Updates::default();
        updates.0.lock().unwrap().result = json!({"status":"installed","version":"9.9.9"});
        assert_eq!(
            updates.perform(Action::Check, false, None).unwrap()["status"],
            "installed"
        );
    }
    #[test]
    fn downloads_require_a_verified_release_in_memory() {
        let updates = Updates::default();
        for action in [Action::Arch, Action::Source, Action::Notes, Action::Install] {
            assert!(updates.perform(action, false, None).is_err());
        }
        assert!(serde_json::from_str::<Action>(r#"{"url":"file:///tmp/file"}"#).is_err());
    }
}
