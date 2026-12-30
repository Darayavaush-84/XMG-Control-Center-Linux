//! Explicit diagnosis only. A matching startup failure is evidence for one
//! service invocation. Silence from the journal never proves Dynamic Boost.
use crate::platform::read_trim;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

const SERVICE: &str = "nvidia-powerd.service";
const STATUS: &[&str] = &[
    "/usr/bin/systemctl",
    "show",
    "--no-pager",
    "--property=LoadState,ActiveState,InvocationID",
    SERVICE,
];
const MAX_BYTES: u64 = 4096;

fn bounded(args: &[&str]) -> Option<String> {
    let mut child = Command::new("/usr/bin/timeout")
        .args(["--kill-after=0.25s", "1s"])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut output = String::new();
    let result = child
        .stdout
        .take()
        .map(|stream| stream.take(MAX_BYTES + 1).read_to_string(&mut output));
    let status = child.wait().ok()?;
    (status.success() && result?.ok()? as u64 <= MAX_BYTES).then_some(output)
}

fn id(value: &str) -> bool {
    value.len() == 32
        && value.bytes().all(|c| c.is_ascii_hexdigit())
        && value.bytes().any(|c| c != b'0')
}

fn invocation(summary: &str) -> Option<&str> {
    let mut lines = summary.lines();
    if lines.clone().count() != 3
        || !lines.clone().any(|v| v == "LoadState=loaded")
        || !lines.clone().any(|v| v == "ActiveState=active")
    {
        return None;
    }
    lines
        .find_map(|v| v.strip_prefix("InvocationID="))
        .filter(|v| id(v))
}

fn diagnose(boot: &str, mut run: impl FnMut(&[&str]) -> Option<String>) -> Option<bool> {
    if !id(boot) {
        return None;
    }
    let current = run(STATUS)?;
    let instance = invocation(&current)?;
    let row = run(&[
        "/usr/bin/journalctl",
        "--system",
        "--boot=0",
        "--quiet",
        "--no-pager",
        "--lines=1",
        "--output=json",
        "--output-fields=_SYSTEMD_INVOCATION_ID,_SYSTEMD_UNIT",
        "--grep=^ERROR! Failed to create AutoFL core: no dynamic boost$",
        &format!("_SYSTEMD_UNIT={SERVICE}"),
        &format!("_SYSTEMD_INVOCATION_ID={instance}"),
    ])?;
    let record: serde_json::Value = serde_json::from_str(&row).ok()?;
    if record["_SYSTEMD_UNIT"] != SERVICE
        || record["_SYSTEMD_INVOCATION_ID"] != instance
        || record["_BOOT_ID"] != boot
    {
        return None;
    }
    (invocation(&run(STATUS)?)? == instance).then_some(true)
}

pub(crate) fn powerd_failure() -> Option<bool> {
    let boot = read_trim(Path::new("/proc/sys/kernel/random/boot_id"))?.replace('-', "");
    diagnose(&boot, bounded)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOOT: &str = "11111111111111111111111111111111";
    const FIRST: &str = "22222222222222222222222222222222";
    const SECOND: &str = "33333333333333333333333333333333";
    fn status(id: &str) -> String {
        format!("LoadState=loaded\nActiveState=active\nInvocationID={id}\n")
    }
    fn row(boot: &str, service: &str, invocation: &str) -> String {
        serde_json::json!({"_BOOT_ID":boot,"_SYSTEMD_UNIT":service,"_SYSTEMD_INVOCATION_ID":invocation}).to_string()
    }
    fn evaluate(before: String, journal: Option<String>, after: String) -> Option<bool> {
        let mut responses = [Some(before), journal, Some(after)].into_iter();
        diagnose(BOOT, |args| {
            if args != STATUS {
                assert!(args.contains(&"--boot=0") && args.contains(&"--lines=1"));
                assert!(args
                    .contains(&"--grep=^ERROR! Failed to create AutoFL core: no dynamic boost$"));
                assert!(args.contains(&"_SYSTEMD_UNIT=nvidia-powerd.service"));
                assert!(args.contains(&format!("_SYSTEMD_INVOCATION_ID={FIRST}").as_str()));
                assert!(args.contains(&"--output-fields=_SYSTEMD_INVOCATION_ID,_SYSTEMD_UNIT"));
            }
            responses.next().unwrap()
        })
    }

    #[test]
    fn only_a_matching_failure_for_the_live_service_is_reported() {
        let valid = row(BOOT, SERVICE, FIRST);
        assert_eq!(
            evaluate(status(FIRST), Some(valid.clone()), status(FIRST)),
            Some(true)
        );
        for record in [
            None,
            Some(String::new()),
            Some("{} ".into()),
            Some(format!("{valid}\n{valid}")),
            Some(row(SECOND, SERVICE, FIRST)),
            Some(row(BOOT, "different.service", FIRST)),
            Some(row(BOOT, SERVICE, SECOND)),
        ] {
            assert_eq!(evaluate(status(FIRST), record, status(FIRST)), None);
        }
        assert_eq!(
            evaluate(status(FIRST), Some(valid.clone()), status(SECOND)),
            None
        );
        assert_eq!(
            evaluate(
                status(FIRST),
                Some(valid),
                status(FIRST).replace("=active", "=inactive")
            ),
            None
        );
    }

    #[test]
    fn absent_inactive_or_ambiguous_service_never_starts_a_journal_reader() {
        for text in [
            String::new(),
            status(""),
            status("00000000000000000000000000000000"),
            status("broken"),
            status(FIRST).replace("=loaded", "=not-found"),
            status(FIRST).replace("=active", "=activating"),
            format!("{}InvocationID={SECOND}\n", status(FIRST)),
        ] {
            assert!(diagnose(BOOT, |args| {
                assert_eq!(args, STATUS);
                Some(text.clone())
            })
            .is_none());
        }
        assert!(diagnose("", |_| panic!()).is_none());
    }
}
