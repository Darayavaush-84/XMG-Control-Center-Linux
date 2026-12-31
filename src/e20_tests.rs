use super::*;
use std::cell::Cell;
const MODEL: &str = "XMG NEO (CML/E20)";
const BOARD: &str = "GMxMPxW";
const BIOS: &str = "N.1.06";
const AC: Option<bool> = Some(true);

fn fixture(name: &str) -> Option<String> {
    Some(
        match name {
            "name" => "package-0",
            "enabled" => "1",
            "constraint_0_name" => "long_term",
            "constraint_1_name" => "short_term",
            "constraint_0_power_limit_uw" => "35000000",
            "constraint_1_power_limit_uw" => "60000000",
            _ => return None,
        }
        .to_owned(),
    )
}

#[test]
fn lightbar_protocol() {
    assert_eq!(parse_lightbar("on"), Some(true));
    assert_eq!(parse_lightbar("off"), Some(false));
    for other in ["", "off on", "1", "active", "unknown", "balanced", "boost"] {
        assert_eq!(parse_lightbar(other), None);
    }
}

#[test]
fn observed_cycle() {
    for (long_uw, short_uw, mode) in [
        (35_000_000, 60_000_000, Mode::Balanced),
        (120_000_000, 120_000_000, Mode::Overboost),
        (55_000_000, 80_000_000, Mode::Enthusiast),
        (35_000_000, 60_000_000, Mode::Balanced),
    ] {
        let limits = Limits { long_uw, short_uw };
        assert_eq!(limits.estimate(AC, MODEL, BOARD, BIOS), Some(mode));
    }
}

#[test]
fn exact_match_only() {
    let l = Limits::from_reader(fixture).unwrap();
    assert_eq!(l.watts(), ("35 W".into(), "60 W".into()));
    for (ac, model, board, bios) in [
        (Some(false), MODEL, BOARD, BIOS),
        (None, MODEL, BOARD, BIOS),
        (AC, "Altro", BOARD, BIOS),
        (AC, MODEL, "Altro", BIOS),
        (AC, MODEL, BOARD, "N.1.07"),
    ] {
        assert_eq!(l.estimate(ac, model, board, bios), None)
    }
    for (long_uw, short_uw) in [
        (35_000_001, 60_000_000),
        (55_000_000, 60_000_000),
        (120_000_000, 80_000_000),
    ] {
        assert_eq!(
            Limits { long_uw, short_uw }.estimate(AC, MODEL, BOARD, BIOS),
            None
        );
    }
}

#[test]
fn invalid_or_missing_data() {
    assert!(Limits::from_reader(|_| None).is_none());
    for (key, value) in [
        ("name", "package-1"),
        ("enabled", "0"),
        ("constraint_0_name", "short_term"),
        ("constraint_1_name", "long_term"),
        ("constraint_0_power_limit_uw", "0"),
        ("constraint_1_power_limit_uw", "-1"),
        ("constraint_1_power_limit_uw", "N/D"),
    ] {
        assert!(Limits::from_reader(|k| if k == key {
            Some(value.to_owned())
        } else {
            fixture(k)
        })
        .is_none());
    }
}

#[test]
fn inconsistent_pair_is_discarded() {
    let read = Cell::new(false);
    let sample = Limits::from_reader(|key| {
        if key == "constraint_0_power_limit_uw" && read.replace(true) {
            Some("55000000".into())
        } else {
            fixture(key)
        }
    });
    assert!(sample.is_none());
}

#[test]
fn only_observed_boot_state_is_initializing_and_never_actionable() {
    let limits = Limits {
        long_uw: 45_000_000,
        short_uw: 135_000_000,
    };
    let classify = |err, t, ac, pair| Controller::read_failure(err, t, ac, pair);
    let boot = classify(Some(71), Some(45), Some(true), Some(limits));
    assert_eq!(boot, Controller::Initializing);
    assert!(boot.reading().is_none());
    assert!(boot.display(Some(Mode::Balanced)).is_none());
    for request in [Request::Auto, Request::Profile(Mode::Overboost)] {
        assert!(!boot.allows(request, Some(Mode::Balanced)));
    }
    assert_eq!(
        limits.estimate(Some(true), "XMG NEO (CML/E20)", "GMxMPxW", "N.1.06"),
        None
    );
    for (errno, seconds, power, watts) in [
        (Some(71), Some(90), Some(true), Some(limits)),
        (Some(71), None, Some(true), Some(limits)),
        (Some(71), Some(30), Some(false), Some(limits)),
        (Some(5), Some(30), Some(true), Some(limits)),
        (Some(71), Some(30), Some(true), None),
        (
            Some(71),
            Some(30),
            Some(true),
            Some(Limits {
                short_uw: 60_000_000,
                ..limits
            }),
        ),
    ] {
        assert_eq!(
            classify(errno, seconds, power, watts),
            Controller::Unavailable
        );
    }
}

#[test]
fn missing_and_unreadable_are_different() {
    let estimate = Some(Mode::Balanced);
    assert_eq!(Controller::Absent.display(estimate), estimate);
    assert_eq!(Controller::Unavailable.display(estimate), None);
    for bad in [
        "",
        "balanced",
        "unknown auto rw",
        "balanced manual rw",
        "enthusiast auto admin",
        "overboost auto rw extra",
    ] {
        assert_eq!(Controller::parse(bad, true), Controller::Unavailable);
    }
}

#[test]
fn fresh_firmware_read_has_priority_and_disagreement_blocks_commands() {
    let state = Controller::parse("overboost auto rw\n", true);
    assert_eq!(state.display(Some(Mode::Balanced)), Some(Mode::Overboost));
    for estimate in [None, Some(Mode::Balanced), Some(Mode::Enthusiast)] {
        assert!(!state.allows(Request::Profile(Mode::Balanced), estimate));
        assert!(!state.allows(Request::Auto, estimate));
    }
}

#[test]
fn controls_require_verified_helper_and_matching_limits() {
    use Mode::*;
    for mode in Mode::ALL {
        let state = Controller::parse(&format!("{} auto rw", mode.key()), true);
        for target in Mode::ALL {
            assert_eq!(
                state.allows(Request::Profile(target), Some(mode)),
                mode != target
            );
        }
        assert!(!state.allows(Request::Auto, Some(mode)));
    }
    for state in [
        Controller::Absent,
        Controller::Unavailable,
        Controller::parse("enthusiast auto ro", true),
        Controller::parse("enthusiast auto rw", false),
        Controller::parse("enthusiast external rw", true),
    ] {
        for request in [Request::Auto, Request::Profile(Balanced)] {
            assert!(!state.allows(request, Some(Enthusiast)));
        }
    }
}

#[test]
fn boost_can_be_cancelled_after_disconnect() {
    let state = Controller::parse("enthusiast boost rw", true);
    assert!(state.allows(Request::Auto, None));
    for target in Mode::ALL {
        assert!(!state.allows(Request::Profile(target), Some(Mode::Enthusiast)));
    }
}

#[test]
fn privileged_exit_codes_are_not_success() {
    assert_eq!(result(Some(0)), Ok(()));
    for status in [
        None,
        Some(2),
        Some(3),
        Some(4),
        Some(5),
        Some(6),
        Some(126),
        Some(127),
    ] {
        assert!(result(status).is_err());
    }
}

#[test]
fn only_profiles_use_local_authorization() {
    for mode in Mode::ALL {
        assert_eq!(Request::Profile(mode).helper(true), PROFILE);
        assert_eq!(Request::Profile(mode).helper(false), HELPER);
    }
    assert_ne!(PROFILE, HELPER);
    for local in [true, false] {
        assert_eq!(Request::Auto.helper(local), HELPER);
    }
}

#[test]
fn osd_events_are_scoped_to_the_hardware_profiles() {
    for source in [
        Origin::Manual,
        Origin::Paired,
        Origin::Automatic,
        Origin::Login,
    ] {
        assert!(source.choice(Request::Auto).is_none());
        for mode in Mode::ALL {
            let Some(crate::session::Choice::Xmg { target, paired }) =
                source.choice(Request::Profile(mode))
            else {
                panic!()
            };
            assert_eq!(target, mode.key());
            assert_eq!(paired, matches!(source, Origin::Paired | Origin::Login));
        }
    }
}

#[test]
fn a_revoked_automatic_proposal_fails_even_after_all_device_checks_passed() {
    let current = Mode::Balanced;
    let observed = Controller::Ready(Reading {
        mode: current,
        fan: Fan::Auto,
        writable: true,
    });
    let request = Request::Profile(Mode::Overboost);
    let mut checks = 0;
    assert!(
        validate_request(request, current, observed, Some(current), || {
            checks += 1;
            false
        })
        .is_err()
    );
    assert_eq!(checks, 1);
    assert!(validate_request(request, current, observed, Some(current), || true).is_ok());
    assert!(validate_request(
        request,
        Mode::Enthusiast,
        observed,
        Some(current),
        || panic!()
    )
    .is_err());
    assert!(validate_request(request, current, observed, None, || panic!()).is_err());
}

#[test]
fn automatic_requests_never_fall_back_to_interactive_authentication() {
    for source in [Origin::Automatic, Origin::Login] {
        for mode in Mode::ALL {
            let request = Request::Profile(mode);
            assert_eq!(source.helper(request, false, || panic!()), None);
            assert_eq!(source.helper(request, true, || false), None);
            assert_eq!(source.helper(request, true, || true), Some(PROFILE));
            assert_eq!(source.helper(Request::Auto, true, || panic!()), None);
        }
    }
    assert_eq!(
        Origin::Manual.helper(Request::Auto, false, || panic!()),
        Some(HELPER)
    );
    assert_eq!(
        start_ticks("1 (proc) name) S 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 23456 23"),
        Some(23456)
    );
    assert_eq!(start_ticks("1 (proc) S 0"), None);
}

#[test]
fn extended_bar_status_is_not_an_extra_command() {
    assert_eq!(
        parse_bar_info("sequence"),
        (Some(true), Some(BarEffect::Sequence))
    );
    assert_eq!(parse_bar_info("off"), (Some(false), None));
    assert_eq!(
        parse_bar_info("fixed"),
        (Some(true), Some(BarEffect::Fixed))
    );
    assert_eq!(
        parse_bar_info("conditional"),
        (Some(true), Some(BarEffect::Conditional))
    );
    for bad in ["on", "on sequence", "sequence extra", "0x89", ""] {
        assert_eq!(parse_bar_info(bad), (None, None));
    }
}

#[test]
fn keyboard_hints_are_idempotent_and_cannot_enable_keepawake() {
    assert_eq!(
        keyboard_advice("on", "normal", false),
        Some("keyboard:dark")
    );
    assert_eq!(keyboard_advice("on", "dark", true), Some("keyboard:normal"));
    for enabled in ["off", "error", "readonly", ""] {
        assert_eq!(keyboard_advice(enabled, "normal", false), None);
        assert_eq!(keyboard_advice(enabled, "dark", true), None);
    }
    assert_eq!(keyboard_advice("on", "dark", false), None);
    assert_eq!(keyboard_advice("on", "normal", true), None);
    assert_eq!(keyboard_advice("on", "unknown", true), None);
}

#[test]
fn battery_power_is_never_an_estimate_and_only_enables_the_new_protocol() {
    let limits = Limits {
        long_uw: 50_000_000,
        short_uw: 50_000_000,
    };
    for version in [None, Some("0.3.1"), Some("0.4.0"), Some("0.4.1")] {
        assert_eq!(
            battery_limits(Some(limits), version),
            version == Some("0.4.0")
        );
        assert!(!battery_limits(None, version));
        assert!(!battery_limits(
            Some(Limits {
                short_uw: 60_000_000,
                ..limits
            }),
            version
        ));
    }
    assert_eq!(
        limits.estimate(Some(false), "XMG NEO (CML/E20)", "GMxMPxW", "N.1.06"),
        None
    );
}
