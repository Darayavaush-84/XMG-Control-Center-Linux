//! Presentation only. Commands always obtain fresh data from xmg_status.
use crate::{
    advanced::{CurveEvent, Trial},
    e20::{self, Controller, Fan, Limits},
};
use std::fs;

pub(super) struct Frame {
    pub controller: Controller,
    pub trial: Option<Trial>,
    pub event: Option<CurveEvent>,
    pub fans: Vec<(String, u32)>,
}

impl Frame {
    fn missing(controller: Controller) -> Self {
        Self {
            controller,
            trial: None,
            event: None,
            fans: vec![],
        }
    }

    fn parse(raw: &str, helper: bool, now: u64) -> Option<Self> {
        let mut fields = raw.strip_suffix('\n').unwrap_or(raw).split('|');
        if fields.next()? != "v1" {
            return None;
        }
        let status = fields.next()?;
        let controller = Controller::parse(status, helper);
        let reading = controller.reading()?;
        let mut rpm = fields.next()?.split(' ');
        let mut fans = Vec::with_capacity(2);
        for n in 1..=2 {
            let text = rpm.next()?;
            let value = text.parse::<u32>().ok()?;
            if value > 12000 || text != value.to_string() {
                return None;
            }
            fans.push((format!("Ventola {n}"), value));
        }
        let trial = Trial::parse(fields.next()?)?;
        // The 0.3.0 protocol cannot own a forced fan boost. An external
        // override is display-only, just like an active curve.
        if rpm.next().is_some()
            || reading.fan == Fan::Boost
            || (reading.fan == Fan::Curve) != (trial != Trial::Idle)
        {
            return None;
        }
        let event = match fields.next()? {
            "v1 none" => None,
            raw => Some(CurveEvent::parse(raw).filter(|e| e.consistent(now, trial))?),
        };
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            controller,
            trial: Some(trial),
            event,
            fans,
        })
    }

    fn legacy(
        before: Controller,
        after: Controller,
        trial: Option<Trial>,
        event: Option<CurveEvent>,
        fans: Vec<(String, u32)>,
    ) -> Self {
        if before != after
            || after
                .reading()
                .zip(trial)
                .is_some_and(|(r, t)| (r.fan == Fan::Curve) != (t != Trial::Idle))
        {
            return Self::missing(Controller::Unavailable);
        }
        Self {
            controller: after,
            trial,
            event,
            fans,
        }
    }

    pub(super) fn read(ac: Option<bool>, limits: Option<Limits>) -> Self {
        if !e20::monitor_protocol(e20::loaded_version().as_deref()) {
            let before = Controller::read();
            let fans = super::read_fans(false);
            let trial = Trial::read();
            let event = CurveEvent::read();
            let after = if before.reading().is_some() {
                Controller::read()
            } else {
                before
            };
            return Self::legacy(before, after, trial, event, fans);
        }
        let Some(node) = e20::device_path() else {
            return Self::missing(Controller::Unavailable);
        };
        // A bad frame must not silently switch to a second, less strict
        // read path. Preserve the observed E20 boot signature on EPROTO.
        let mut frame = match fs::read_to_string(node.join("xmg_monitor")) {
            Ok(raw) => e20::uptime_seconds()
                .and_then(|now| Self::parse(&raw, e20::control_available(), now))
                .unwrap_or_else(|| Self::missing(Controller::Unavailable)),
            Err(error) => Self::missing(Controller::read_failure(
                error.raw_os_error(),
                e20::uptime_seconds(),
                ac,
                limits,
            )),
        };
        frame.fans.extend(super::read_fans(true));
        frame
    }

    // The WMI sensor path may fail during a rollback. xmg_curve is a
    // separate in-memory read. Preserve only the ability to request a
    // release, never fabricate a mode, fan pair or completed release.
    pub(super) fn retain_recovery(&mut self, read: impl FnOnce() -> Option<Trial>) {
        if self.controller == Controller::Unavailable && self.trial.is_none() {
            self.trial = read().filter(|t| !matches!(t, Trial::Idle));
        }
    }

    pub(super) fn validate_power(
        &mut self,
        before: (Option<bool>, Option<Limits>),
        after: (Option<bool>, Option<Limits>),
    ) -> Option<Limits> {
        if before != after {
            *self = Self::missing(Controller::Unavailable);
            None
        } else {
            after.1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use e20::Mode;

    #[test]
    fn one_record_for_both_speeds_trial_and_event() {
        let active = "v1|balanced curve rw|2691 2059|active 29 35 40 50 60 65|v1 none\n";
        let f = Frame::parse(active, true, 422).unwrap();
        assert_eq!(f.trial, Some(Trial::Active(29, [35, 40, 50, 60, 65])));
        assert_eq!(
            f.fans,
            vec![("Ventola 1".into(), 2691), ("Ventola 2".into(), 2059)]
        );
        assert!(f.event.is_none());
        let rollback = "v1|balanced curve ro|0 12000|recovering|v1 cpu 422 1 1";
        let f = Frame::parse(rollback, true, 422).unwrap();
        assert!(!f.controller.reading().unwrap().writable);
        assert!(f.event.is_some());
        let end = "v1|balanced auto rw|2067 2055|idle|v1 cpu 422 1 0";
        let f = Frame::parse(end, false, 424).unwrap();
        assert_eq!(f.trial, Some(Trial::Idle));
        assert_eq!(f.controller.reading().unwrap().mode, Mode::Balanced);
        assert!(!f.controller.reading().unwrap().writable);
        assert!(f.event.is_some());
    }

    #[test]
    fn reject_corrupt_transitional_or_future_samples() {
        let good = "v1|balanced auto rw|2067 2055|idle|v1 cpu 422 1 0";
        for (from, to) in [
            ("v1|", "v2|"),
            ("rw", "rr"),
            ("auto", "curve"),
            ("auto", "boost"),
            ("auto", "auto rw"),
            ("2067", "-2"),
            ("2067", "+1"),
            ("2067", "0005"),
            ("2055", "12001"),
            ("2067 ", ""),
            ("2055", "2055 1"),
            ("idle", "recovering"),
            ("cpu", "unknown"),
            ("422", "425"),
            ("1 0", "1 1"),
            ("1 0", "0 0"),
            ("1 0", "1 0|extra"),
            ("cpu 422 1 0", ""),
        ] {
            let bad = good.replacen(from, to, 1);
            assert!(Frame::parse(&bad, true, 424).is_none(), "{bad}");
        }
        assert!(Frame::parse(
            "v1|balanced curve rw|0 0|active 2 35 40 50 60 65|v1 cpu 422 1 0",
            true,
            424
        )
        .is_none());
    }

    #[test]
    fn missing_sensors_preserve_only_emergency_release() {
        use crate::advanced::Command;
        for value in [
            None,
            Some(Trial::Idle),
            Some(Trial::Recovering),
            Some(Trial::Active(3, [35, 40, 50, 60, 65])),
        ] {
            let mut f = Frame::missing(Controller::Unavailable);
            f.retain_recovery(|| value);
            assert!(f.event.is_none() && f.fans.is_empty());
            assert_eq!(
                Command::Restore.allowed(f.controller, None, f.trial, false),
                matches!(value, Some(Trial::Active(..) | Trial::Recovering))
            );
            assert!(!Command::Trial([35, 40, 50, 60, 65]).allowed(
                f.controller,
                Some(Mode::Balanced),
                f.trial,
                true
            ));
        }
        let mut good = Frame::parse("v1|balanced auto rw|1111 2222|idle|v1 none", true, 1).unwrap();
        good.retain_recovery(|| panic!("no second read for a valid sample"));
    }

    #[test]
    fn incompatible_legacy_reads_never_form_one_display_sample() {
        let balanced = Controller::parse("balanced auto rw", true);
        let curve = Controller::parse("balanced curve rw", true);
        let other = Controller::parse("enthusiast auto rw", true);
        for (before, after) in [(balanced, curve), (curve, curve), (balanced, other)] {
            let frame = Frame::legacy(
                before,
                after,
                Some(Trial::Idle),
                None,
                vec![("Ventola 1".into(), 123)],
            );
            assert_eq!(frame.controller, Controller::Unavailable);
            assert!(frame.fans.is_empty() && frame.trial.is_none());
        }
        let mut f = Frame::legacy(balanced, balanced, Some(Trial::Idle), None, vec![]);
        f.validate_power((Some(true), None), (Some(false), None));
        assert_eq!(f.controller, Controller::Unavailable);
    }
}
