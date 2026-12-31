use super::*;
use std::cell::{Cell, RefCell};
use Mode::*;

fn busy() -> Load {
    Load {
        cpu: Some(93),
        cpu_temp: Some(63.),
        ..Load::default()
    }
}
fn owned() -> Session {
    Session {
        last: Some(Overboost),
        original: Some(Balanced),
        at: Some(1000),
        ..Default::default()
    }
}

#[test]
fn suspend_unplug_and_manual_have_distinct_outcomes() {
    let mut s = owned();
    assert_eq!(
        s.observe(Enthusiast, 3000, busy(), Rules::default()),
        Err("manual")
    );
    assert_eq!(s.target(), None);
    for pause in ["battery", "boot", "controller", "supply", "fans"] {
        let mut s = owned();
        s.pause(pause);
        assert_eq!(
            s.observe(Enthusiast, 3000, busy(), Rules::default()),
            Ok(None)
        );
        assert_eq!(s.target(), None);
    }
    let mut s = owned();
    assert_eq!(
        s.observe(Enthusiast, 5_000_000, busy(), Rules::default()),
        Ok(None)
    );
    assert_eq!(s.target(), None);
}
#[test]
fn enable_then_wait_for_baseline_and_for_twelve_seconds_of_valid_samples() {
    let mut s = Session::default();
    for at in [0, 2, 4, 6, 8, 10] {
        assert_eq!(
            s.observe(Balanced, at * 1000, busy(), Rules::default()),
            Ok(None)
        );
    }
    assert_eq!(
        s.observe(Balanced, 12000, busy(), Rules::default()),
        Ok(Some(Overboost))
    );
    s.finish(Balanced, Overboost, Some(Overboost), 12000, true);
    assert_eq!(s.target(), Some((Overboost, Balanced)));
    s.finish(Overboost, Enthusiast, Some(Enthusiast), 44000, true);
    assert_eq!(s.target(), Some((Enthusiast, Balanced)));
}
#[test]
fn rejected_restore_retains_target_then_revalidates_exactly_once() {
    let mut s = owned();
    let ops = RefCell::new(Vec::new());
    let current = Cell::new(Overboost);
    assert_eq!(
        s.restore(
            || Ok(current.get()),
            |to, from| {
                ops.borrow_mut().push((to, from));
                Err("denied")
            }
        ),
        Err("denied")
    );
    assert!(s.restore_pending);
    assert_eq!(s.target(), Some((Overboost, Balanced)));
    s.restore(
        || Ok(current.get()),
        |to, from| {
            ops.borrow_mut().push((to, from));
            current.set(to);
            Ok(())
        },
    )
    .unwrap();
    assert!(!s.restore_pending);
    assert_eq!(s.target(), None);
    s.restore(|| panic!(), |_, _| panic!()).unwrap();
    assert_eq!(
        ops.into_inner(),
        [(Balanced, Overboost), (Balanced, Overboost)]
    );
}
#[test]
fn ownership_is_lost_on_a_manual_change_or_ac_loss_between_retries() {
    for current in [
        Ok(Balanced),
        Ok(Enthusiast),
        Err("battery"),
        Err("controller"),
    ] {
        let mut s = owned();
        assert!(s
            .restore(|| Ok(Overboost), |_, _| Err("cancelled"))
            .is_err());
        let outcome = s.restore(|| current, |_, _| panic!("stale retry"));
        assert_eq!(outcome.is_err(), current.is_err());
        if current.is_err() {
            assert_eq!(s.status, "unrestored");
        }
        assert_eq!(s.target(), None);
        assert!(!s.restore_pending);
    }
}
#[test]
fn lost_reply_is_not_a_reason_to_repeat_a_successful_restore() {
    let mut s = owned();
    let current = Cell::new(Overboost);
    s.restore(
        || Ok(current.get()),
        |to, _| {
            current.set(to);
            Err("lost")
        },
    )
    .unwrap();
    assert_eq!(s.target(), None);
    assert!(!s.restore_pending);
    let mut s = owned();
    assert!(s.restore(|| Ok(Overboost), |_, _| Ok(())).is_err());
    assert!(s.restore_pending);
}
#[test]
fn unconfirmed_write_does_not_claim_hardware_and_delays_new_attempts() {
    for actual in [Some(Balanced), None] {
        let mut s = Session::default();
        s.finish(Balanced, Overboost, actual, 1234, true);
        assert_eq!(s.target(), None);
        assert_eq!(s.retry, 61234);
        assert_eq!(s.status, "error");
    }
}

#[test]
fn the_physical_key_wins_during_backoff_and_while_rapl_lags() {
    for reason in ["limits", "fans", "error"] {
        let mut s = Session::default();
        s.observe(Balanced, 100000, busy(), Rules::default())
            .unwrap();
        s.finish(Balanced, Overboost, Some(Balanced), 102000, false);
        for at in (104000..142000).step_by(2000) {
            s.hold(Balanced, at, reason).unwrap();
        }
        assert_eq!(s.hold(Enthusiast, 142000, reason), Err("manual"));
        assert_eq!(s.target(), None);
        assert_eq!(s.status, "manual");
    }
}
#[test]
fn a_rejected_command_cannot_claim_an_external_change_to_the_same_mode() {
    for seen in [Overboost, Enthusiast] {
        let mut s = Session::default();
        s.finish(Balanced, Overboost, Some(seen), 120000, false);
        assert_eq!(s.status, "manual");
        assert_eq!(s.target(), None);
        s.restore(|| panic!(), |_, _| panic!()).unwrap();
    }
}
#[test]
fn never_claim_success_when_the_controller_is_unavailable_for_restore() {
    let mut s = owned();
    assert!(s.restore(|| Err("controller"), |_, _| panic!()).is_err());
    assert_eq!(s.status, "unrestored");
    assert!(s.target().is_none());
}

#[test]
fn retry_deadline_survives_loss_of_ac_sensor_or_elapsed_time() {
    for reason in ["battery", "controller", "supply", "boot", "wait"] {
        let mut s = Session::default();
        s.finish(Balanced, Overboost, Some(Balanced), 12000, false);
        s.pause(reason);
        s.hold(Balanced, 32000, "error").unwrap();
        s.hold(Balanced, 41000, "error").unwrap();
        assert_eq!(s.retry, 72000);
    }
}

#[test]
fn post_write_key_during_limit_settling_prevents_later_restoration() {
    for reason in ["limits", "fans"] {
        for confirmed in [true, false] {
            let mut s = owned();
            let seen = after_command(
                Ok((Enthusiast, Some(reason))),
                Overboost,
                Balanced,
                confirmed,
            );
            s.finish(Overboost, Balanced, seen, 2000, confirmed);
            assert_eq!(s.status, "manual");
            assert!(s.target().is_none());
        }
        let target = Ok((Balanced, Some(reason)));
        assert_eq!(after_command(target, Overboost, Balanced, true), None);
        assert_eq!(
            after_command(target, Overboost, Balanced, false),
            Some(Balanced)
        );
    }
    assert_eq!(
        after_command(Err("controller"), Overboost, Balanced, true),
        None
    );
    assert_eq!(
        after_command(Ok((Balanced, None)), Overboost, Balanced, true),
        Some(Balanced)
    );
}

#[test]
fn external_selection_yields_once_and_can_resume_from_overboost() {
    // Exercise the real preference file and datagrams in a child with private
    // directories. Never change the test runner's environment or the laptop.
    use std::{
        fs,
        os::unix::{fs::DirBuilderExt, net::UnixDatagram},
        process::Command,
    };
    const CHILD: &str = "XMG_SWITCH_TEST_DIR";
    let Some(dir) = std::env::var_os(CHILD) else {
        let path = std::env::temp_dir().join(format!("xmg-switch-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let outcome = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "app::automatic::tests::external_selection_yields_once_and_can_resume_from_overboost"])
            .env(CHILD, &path)
            .env("XDG_CONFIG_HOME", &path)
            .env("XDG_RUNTIME_DIR", &path)
            .status();
        fs::remove_dir_all(path).unwrap();
        assert!(outcome.unwrap().success());
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    assert_eq!(crate::session::runtime().unwrap(), dir);
    assert_eq!(
        crate::config::directory().unwrap(),
        dir.join("xmg-control-center")
    );
    let socket = UnixDatagram::bind(dir.join("xmg-profile-osd.sock")).unwrap();
    socket.set_nonblocking(true).unwrap();
    let notice = || {
        let mut bytes = [0; 64];
        socket.recv(&mut bytes).ok().map(|n| bytes[..n].to_vec())
    };
    let mut d = Data::default();
    d.prefs.change(Some(true), None).unwrap();
    d.session
        .finish(Balanced, Enthusiast, Some(Enthusiast), 1000, true);
    assert!(notice().is_none());
    let old = d.prefs.revision.clone();
    let rules = d.prefs.settings.rules;
    assert_eq!(
        d.session.observe(Overboost, 3000, busy(), rules),
        Err("manual")
    );
    d.external_change(Overboost);
    assert_eq!(notice().unwrap(), b"auto-off overboost");
    assert!(!d.prefs.settings.enabled);
    assert_eq!(Preferences::default().persisted, Some(false));
    assert!(d.prefs.check(&old).is_err());
    assert!(d.session.target().is_none());
    d.external_change(Balanced);
    assert!(notice().is_none());
    d.enable().unwrap();
    assert_eq!(notice().unwrap(), b"auto-on -");
    assert_eq!(Preferences::default().persisted, Some(true));
    assert_eq!(d.prefs.settings.rules, rules);
    assert!(d.session.target().is_none());
    let light = Load {
        cpu: Some(3),
        ..Load::default()
    };
    for second in (0..60).step_by(2) {
        assert_eq!(
            d.session
                .observe(Overboost, 10000 + second * 1000, light, rules),
            Ok(None)
        );
    }
    assert_eq!(
        d.session.observe(Overboost, 70000, light, rules),
        Ok(Some(Balanced))
    );
    assert!(notice().is_none());
}

#[test]
fn battery_pauses_writes_but_preserves_button_priority() {
    let mut s = Session::default();
    assert!(s.supply(true, 100000));
    s.hold(Enthusiast, 100000, "limits").unwrap();
    assert!(!s.supply(false, 102000));
    assert!(!s.supply(false, 104000));
    assert!(s.supply(false, 106000));
    s.hold(Balanced, 106000, "battery").unwrap();
    assert!(s.supply(false, 108000));
    assert_eq!(s.hold(Overboost, 108000, "battery"), Err("manual"));
    assert_eq!(s.target(), None);
}

#[test]
fn unplug_and_replug_cannot_reuse_a_previous_automatic_choice() {
    let mut s = owned();
    s.ac = Some(true);
    assert!(!s.supply(false, 2000));
    assert_eq!(s.target(), None);
    assert!(!s.supply(true, 3000));
    assert!(s.supply(true, 6000));
    assert_eq!(
        s.observe(Enthusiast, 6000, busy(), Rules::default()),
        Ok(None)
    );
    assert_eq!(s.target(), None);
}

#[test]
fn short_suspend_cannot_turn_a_firmware_reset_into_a_manual_choice() {
    let clock = std::time::Instant::now();
    let mut d = Data {
        session: owned(),
        ..Data::default()
    };
    assert!(!d.resumed(1000, clock));
    assert!(d.resumed(5000, clock + Duration::from_secs(2)));
    assert!(d.session.target().is_none());
    assert_eq!(d.session.hold(Balanced, 5000, "battery"), Ok(()));
    assert!(!d.resumed(7000, clock + Duration::from_secs(4)));
    assert_eq!(d.session.hold(Overboost, 7000, "battery"), Err("manual"));
}
