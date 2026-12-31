//! Passive counters only. A missing or malformed record grants no capability.
use crate::{e20, platform::read_trim};

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub(crate) struct DriverStats {
    pub reads: u64,
    pub writes: u64,
    pub errors: u64,
    pub wire_ms: Option<[f64; 2]>,
    pub wait_ms: Option<[f64; 2]>,
    pub retries: u64,
    pub recoveries: u64,
}

fn timing(count: u64, total: u64, peak: u64) -> Option<Option<[f64; 2]>> {
    if count == 0 {
        return (total == 0 && peak == 0).then_some(None);
    }
    if peak > total || total > peak.saturating_mul(count) {
        return None;
    }
    Some(Some([total as f64 / count as f64 / 1e6, peak as f64 / 1e6]))
}

impl DriverStats {
    pub fn read() -> Option<Self> {
        if !matches!(
            e20::loaded_version().as_deref(),
            Some("0.3.1" | e20::DRIVER_VERSION)
        ) {
            return None;
        }
        Self::parse(&read_trim(&e20::device_path()?.join("xmg_stats"))?)
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.strip_prefix("v1 ")?.split(' ');
        let mut next = |key: &str| {
            let (name, value) = fields.next()?.split_once('=')?;
            let n = value.parse::<u64>().ok()?;
            (key == name && n.to_string() == value).then_some(n)
        };
        let reads = next("reads")?;
        let writes = next("writes")?;
        let calls = reads.checked_add(writes)?;
        let errors = next("errors")?;
        let wire_ms = timing(calls, next("wire_ns")?, next("wire_peak_ns")?)?;
        let wait_ms = timing(next("locks")?, next("wait_ns")?, next("wait_peak_ns")?)?;
        let retries = next("retries")?;
        let recoveries = next("recoveries")?;
        if fields.next().is_some() || errors > calls || recoveries > retries {
            return None;
        }
        Some(Self {
            reads,
            writes,
            errors,
            wire_ms,
            wait_ms,
            retries,
            recoveries,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "v1 reads=3 writes=1 errors=1 wire_ns=6000000 wire_peak_ns=3000000 locks=2 wait_ns=8000000 wait_peak_ns=5000000 retries=4 recoveries=2";

    #[test]
    fn timings_separate_wait_from_transactions() {
        let s = DriverStats::parse(SAMPLE).unwrap();
        assert_eq!(s.wire_ms, Some([1.5, 3.0]));
        assert_eq!(s.wait_ms, Some([4.0, 5.0]));
        assert_eq!(timing(0, 0, 0), Some(None));
        assert_eq!(timing(0, 1, 0), None);
    }

    #[test]
    fn rejects_inconsistent_or_unversioned_counters() {
        for (old, new) in [
            ("v1", "v2"),
            ("reads=3", "reads=18446744073709551615"),
            ("writes=1", "reads=1"),
            ("errors=1", "errors=5"),
            ("locks=2", "locks=1"),
            ("reads=3", "reads=03"),
            ("recoveries=2", "recoveries=5"),
            ("recoveries=2", "recoveries=2 x=1"),
            ("wire_peak_ns=3000000", "wire_peak_ns=7000000"),
        ] {
            assert!(DriverStats::parse(&SAMPLE.replace(old, new)).is_none());
        }
    }
}
