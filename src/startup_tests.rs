use super::*;
use crate::e20::{Controller, Reading};
fn state() -> State {
    State {
        ite_mode: Some(3),
        ite_effect: Some([5, 0, 1]),
        ite_on: true,
        ite_level: Some(36),
        key_dim: true,
        key_power: true,
        key_max: 50,
        lightbar: Some(true),
        lightbar_access: true,
        active: "performance".into(),
        profiles: vec!["balanced".into(), "performance".into()],
        screen: Some(platform::Panel {
            path: "internal".into(),
            percent: 100,
            max: 10000,
        }),
        ..State::default()
    }
}
fn saved() -> Saved {
    let mut data = Saved::default();
    data.configure(Options::all(true), &state(), Some(Mode::Balanced));
    data
}
#[test]
fn session_can_seed_colour_only_from_an_enabled_matching_lit_login() {
    let mut login = saved();
    let mut current = state();
    login.remember(&Action::Color([255; 3], 50), &current);
    assert_eq!(login.observed_uniform(&current), None);
    current.ite_mode = Some(51);
    assert_eq!(login.observed_uniform(&current), None);
    current.ite_level = Some(50);
    assert_eq!(
        login.observed_uniform(&current),
        Some(Keyboard::Uniform([255; 3], 50))
    );
    current.ite_on = false;
    assert_eq!(login.observed_uniform(&current), None);
    current.ite_on = true;
    login.options.enabled = false;
    assert_eq!(login.observed_uniform(&current), None);
    login.options.enabled = true;
    login.options.keyboard = false;
    assert_eq!(login.observed_uniform(&current), None);
    login.options.keyboard = true;
    login.remember(&Action::Power(false), &current);
    assert_eq!(login.observed_uniform(&current), None);
}
fn observed(state: &State) -> Observed<'_> {
    Observed {
        state,
        ac: true,
        local_profiles: true,
        estimate: Some(Mode::Balanced),
        controller: Controller::Ready(Reading {
            mode: Mode::Balanced,
            fan: Fan::Auto,
            writable: true,
        }),
    }
}
const ALL: [Part; 6] = [
    Part::Turbo,
    Part::Profile,
    Part::Linux,
    Part::Keyboard,
    Part::Bar,
    Part::Screen,
];
#[test]
fn supply_profile_is_scoped_to_an_authorized_linux_restore() {
    let mut data = saved();
    let mut s = state();
    let policy = crate::config::Supply {
        enabled: true,
        ..Default::default()
    };
    assert!(data.for_supply(policy, &s, Some(false)).linux.is_none());
    s.supply_supported = true;
    s.profiles.push("power-saver".into());
    let battery = data.for_supply(policy, &s, Some(false));
    let mut now = observed(&s);
    now.ac = false;
    assert!(matches!(
        battery.plan(Part::Linux, &now),
        Step::Apply(Action::Mode("power-saver"))
    ));
    assert!(matches!(battery.plan(Part::Profile, &now), Step::Skip));
    assert!(matches!(
        data.for_supply(policy, &s, None).plan(Part::Linux, &now),
        Step::Skip
    ));
    assert!(matches!(
        data.for_supply(policy, &s, Some(true))
            .plan(Part::Linux, &now),
        Step::Apply(Action::Mode("balanced"))
    ));
    assert_eq!(data.linux.as_deref(), Some("performance"));
    assert_eq!(data.for_supply(Default::default(), &s, Some(false)), data);
    data.options.linux = false;
    assert!(matches!(
        data.for_supply(policy, &s, Some(false))
            .plan(Part::Linux, &now),
        Step::Skip
    ));
    data.options.enabled = false;
    data.options.linux = true;
    assert!(matches!(
        data.for_supply(policy, &s, Some(false))
            .plan(Part::Linux, &now),
        Step::Skip
    ));
}

#[test]
fn no_trial_or_rgb_payload_enters_login_settings() {
    use crate::advanced::{Bar, Command, DEFAULT};
    let mut data = saved();
    let s = state();
    let before = data.clone();
    for request in [
        Command::Trial(DEFAULT),
        Command::Restore,
        Command::Bar(Bar::default()),
    ] {
        data.remember(&Action::Advanced(request), &s);
        assert_eq!(before, data);
    }
    data.bar = Some(false);
    data.remember(&Action::Advanced(Command::Bar(Bar::default())), &s);
    assert_eq!(before, data);
}

#[test]
fn early_login_restores_independent_settings_once_and_resumes_at_46s() {
    let mut data = saved();
    data.xmg = Some(Mode::Enthusiast);
    let mut s = state();
    s.ite_level = Some(0);
    s.screen.as_mut().unwrap().percent = 20;
    s.lightbar = Some(false);
    s.active = "balanced".into();
    let mut run = Restore::new(&data.options, false, false);
    let mut writes = Vec::new();
    for sec in 12..=46 {
        let mut now = observed(&s);
        if sec < 46 {
            now.controller = Controller::Initializing;
            now.estimate = None;
        }
        run.observe(&now);
        let mut next = Vec::new();
        for &part in &run.pending {
            match run.step(&data, part, &now, next.contains(&Part::Profile)) {
                Step::Skip => {}
                Step::Wait => next.push(part),
                Step::Apply(_) => writes.push((sec, part)),
            }
        }
        run.pending = next;
        if sec < 46 {
            assert_eq!(run.pending, [Part::Profile, Part::Linux, Part::Bar]);
            assert_eq!(
                run.delay(Duration::from_secs(sec - 12)),
                Some(Duration::from_secs(1))
            );
        }
    }
    assert!(run.pending.is_empty());
    assert_eq!(
        writes,
        [
            (12, Part::Keyboard),
            (12, Part::Screen),
            (46, Part::Profile),
            (46, Part::Linux),
            (46, Part::Bar)
        ]
    );
}

#[test]
fn login_discards_time_in_suspend_or_an_invalid_uptime_clock() {
    let elapsed = Duration::from_secs(8);
    assert!(!interrupted(Some(100), Some(108), elapsed));
    assert!(!interrupted(Some(100), Some(109), elapsed));
    assert!(interrupted(Some(100), Some(165), elapsed));
    assert!(interrupted(Some(100), Some(99), elapsed));
}

#[test]
fn deadline_is_elapsed_time_not_attempt_count() {
    let mut run = Restore::new(&saved().options, false, false);
    assert_eq!(
        run.delay(Duration::from_secs(46)),
        Some(Duration::from_secs(1))
    );
    assert_eq!(
        run.delay(Duration::from_millis(89_750)),
        Some(Duration::from_millis(250))
    );
    assert_eq!(run.delay(Duration::from_secs(90)), None);
    assert_eq!(run.delay(Duration::from_secs(91)), None);
    run.pending.clear();
    assert_eq!(run.delay(Duration::ZERO), None);
}

#[test]
fn wait_for_consistent_limits_and_do_not_repeat_a_manual_selection() {
    let mut data = saved();
    data.xmg = Some(Mode::Overboost);
    let s = state();
    let mut now = observed(&s);
    now.estimate = None;
    assert!(matches!(data.plan(Part::Profile, &now), Step::Wait));
    now.estimate = Some(Mode::Enthusiast);
    assert!(matches!(data.plan(Part::Profile, &now), Step::Wait));
    for hardware_key in [true, false] {
        let mut run = Restore::new(&data.options, false, false);
        let mut initial = observed(&s);
        initial.controller = Controller::Initializing;
        run.observe(&initial);
        let mut other = state();
        if !hardware_key {
            other.active = "balanced".into();
        }
        let mut changed = observed(&other);
        if hardware_key {
            changed.controller = Controller::Ready(Reading {
                mode: Mode::Enthusiast,
                fan: Fan::Auto,
                writable: true,
            });
            changed.estimate = Some(Mode::Enthusiast);
        }
        run.observe(&changed);
        for part in [Part::Profile, Part::Linux] {
            assert!(matches!(run.step(&data, part, &changed, false), Step::Skip));
        }
    }
}

#[test]
fn linux_alone_does_not_depend_on_the_hardware_driver() {
    let mut data = saved();
    data.options.xmg = false;
    let mut s = state();
    s.active = "balanced".into();
    let mut now = observed(&s);
    now.controller = Controller::Absent;
    now.local_profiles = false;
    let run = Restore::new(&data.options, false, false);
    assert!(!run.pending.contains(&Part::Profile));
    assert!(matches!(
        run.step(&data, Part::Linux, &now, false),
        Step::Apply(Action::Mode("performance"))
    ));
}

#[test]
fn current_values_require_no_writes() {
    let s = state();
    let data = saved();
    assert!(!data.missing());
    for part in ALL {
        assert!(matches!(data.plan(part, &observed(&s)), Step::Skip))
    }
}
#[test]
fn restores_the_five_values_after_reset() {
    let mut s = state();
    s.ite_effect = Some([4, 0, 2]);
    s.screen.as_mut().unwrap().percent = 30;
    s.lightbar = Some(false);
    s.active = "balanced".into();
    let mut now = observed(&s);
    now.estimate = Some(Mode::Enthusiast);
    now.controller = Controller::Ready(Reading {
        mode: Mode::Enthusiast,
        fan: Fan::Auto,
        writable: true,
    });
    let data = saved();
    assert!(matches!(
        data.plan(Part::Keyboard, &now),
        Step::Apply(Action::Effect {
            mode: 3,
            level: 36,
            color: 0,
            speed: 5,
            direction: 1
        })
    ));
    assert!(matches!(
        data.plan(Part::Screen, &now),
        Step::Apply(Action::Display(100))
    ));
    assert!(matches!(
        data.plan(Part::Bar, &now),
        Step::Apply(Action::Lightbar(true))
    ));
    assert!(matches!(
        data.plan(Part::Linux, &now),
        Step::Apply(Action::Mode("performance"))
    ));
    assert!(matches!(
        data.plan(Part::Profile, &now),
        Step::Apply(Action::Xmg(
            Request::Profile(Mode::Balanced),
            Mode::Enthusiast
        ))
    ));
}
#[test]
fn battery_readonly_and_fan_boost_do_not_trigger_writes() {
    let mut data = saved();
    data.xmg = Some(Mode::Overboost);
    data.bar = Some(false);
    let s = state();
    let mut now = observed(&s);
    now.ac = false;
    for p in [Part::Bar, Part::Profile] {
        assert!(matches!(data.plan(p, &now), Step::Skip));
    }
    now.ac = true;
    for (fan, writable) in [
        (Fan::Boost, true),
        (Fan::External, true),
        (Fan::Auto, false),
    ] {
        now.controller = Controller::Ready(Reading {
            mode: Mode::Balanced,
            fan,
            writable,
        });
        for p in [Part::Bar, Part::Profile] {
            assert!(matches!(data.plan(p, &now), Step::Skip));
        }
    }
    let clone = data.clone();
    data.remember(&Action::Xmg(Request::Auto, Mode::Enthusiast), &s);
    assert_eq!(data, clone);
}
#[test]
fn disabled_and_excluded_components() {
    let mut data = saved();
    data.options.enabled = false;
    let s = State::default();
    let clone = data.clone();
    data.remember(&Action::Display(20), &s);
    assert_eq!(data, clone);
    for p in ALL {
        assert!(matches!(data.plan(p, &observed(&s)), Step::Skip))
    }
    data.options.enabled = true;
    data.options.screen = false;
    data.remember(&Action::Display(30), &s);
    assert_eq!(data.screen, Some(100));
    assert!(matches!(data.plan(Part::Screen, &observed(&s)), Step::Skip));
    assert!(matches!(
        data.plan(Part::Keyboard, &observed(&s)),
        Step::Wait
    ));
}
#[test]
fn screen_setting_leaves_keyboard_and_other_restore_values_intact() {
    let mut data = saved();
    data.keyboard = Some(Keyboard::Uniform([255; 3], 36));
    let mut expected = data.clone();
    expected.screen = Some(64);
    data.remember(&Action::Display(64), &State::default());
    assert_eq!(data, expected);
}
#[test]
fn remembers_confirmed_color_without_treating_preview_as_hardware() {
    let mut s = state();
    s.ite_mode = Some(51);
    let mut data = Saved::default();
    data.configure(Options::all(true), &s, None);
    assert!(data.level_only());
    data.remember(&Action::Color([14, 57, 223], 21), &s);
    data.remember(&Action::Keys(7), &s);
    assert_eq!(data.keyboard, Some(Keyboard::Uniform([14, 57, 223], 7)));
    data.remember(&Action::Power(false), &s);
    assert!(matches!(
        data.plan(Part::Keyboard, &observed(&s)),
        Step::Apply(Action::Power(false))
    ));
}
#[test]
fn off_survives_login_without_throwing_away_a_confirmed_style() {
    let mut s = state();
    s.ite_mode = Some(51);
    let mut data = saved();
    data.remember(&Action::Color([14, 57, 223], 36), &s);
    data.remember(&Action::Power(false), &s);
    s.ite_level = Some(0);
    s.ite_on = false;
    data.configure(Options::all(true), &s, None);
    let mut next = Saved::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(next.last_level(), Some(36));
    assert_eq!(next.uniform(), Some([14, 57, 223]));
    assert!(matches!(
        next.plan(Part::Keyboard, &observed(&s)),
        Step::Skip
    ));
    s.ite_on = true;
    s.ite_level = Some(17);
    assert!(matches!(
        next.plan(Part::Keyboard, &observed(&s)),
        Step::Apply(Action::Power(false))
    ));
    next.remember(&Action::Keys(17), &s);
    assert!(!next.keyboard_off);
    assert!(matches!(
        next.plan(Part::Keyboard, &observed(&s)),
        Step::Apply(Action::Color([14, 57, 223], 17))
    ));
}
#[test]
fn old_off_state_does_not_invent_a_color_or_a_brightness() {
    let mut data = saved();
    data.keyboard = Some(Keyboard::Level(0));
    let next = Saved::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(next.uniform(), None);
    assert_eq!(next.last_level(), None);
    assert!(matches!(
        next.plan(Part::Keyboard, &observed(&state())),
        Step::Apply(Action::Power(false))
    ));
}
#[test]
fn missing_ite_reading_does_not_erase_a_saved_effect() {
    let mut data = saved();
    let k = data.keyboard.clone();
    let mut missing = state();
    missing.ite_level = None;
    data.remember(&Action::Power(false), &missing);
    data.configure(Options::all(true), &missing, None);
    assert!(matches!(
        data.plan(Part::Keyboard, &observed(&missing)),
        Step::Wait
    ));
    data.remember(&Action::Keys(23), &missing);
    assert_eq!(data.keyboard, k.map(|k| k.with_level(23)));
}
#[test]
fn hardware_changes_never_invent_an_unconfirmed_linux_value() {
    let mut data = saved();
    let mut s = state();
    s.active.clear();
    data.linux = Some("power-saver".into());
    for mode in Mode::ALL {
        data.remember(&Action::Xmg(Request::Profile(mode), Mode::Balanced), &s);
        assert_eq!(data.linux.as_deref(), Some("power-saver"));
        assert_eq!(data.xmg, Some(mode));
    }
    data.linux = None;
    data.remember(
        &Action::Xmg(Request::Profile(Mode::Overboost), Mode::Balanced),
        &s,
    );
    assert!(data.linux.is_none());
    data.remember(&Action::Mode("balanced"), &s);
    assert_eq!(data.linux.as_deref(), Some("balanced"));
}

#[test]
fn login_does_not_replace_a_choice_after_a_missing_or_mismatched_reading() {
    let mut data = saved();
    data.xmg = Some(Mode::Enthusiast);
    let s = state();
    for first in [
        Controller::Unavailable,
        Controller::Absent,
        Controller::Initializing,
        observed(&s).controller,
    ] {
        for next in Mode::ALL {
            let mut run = Restore::new(&data.options, false, false);
            let mut now = observed(&s);
            now.controller = first;
            now.estimate = None;
            run.observe(&now);
            assert!(matches!(
                run.step(&data, Part::Profile, &now, false),
                Step::Wait
            ));
            now.controller = Controller::Ready(Reading {
                mode: next,
                fan: Fan::Auto,
                writable: true,
            });
            now.estimate = Some(next);
            run.observe(&now);
            let should_apply = matches!(first, Controller::Initializing | Controller::Ready(_))
                && next == Mode::Balanced;
            assert_eq!(
                matches!(run.step(&data, Part::Profile, &now, false), Step::Apply(_)),
                should_apply
            );
            if !should_apply {
                assert!(matches!(
                    run.step(&data, Part::Linux, &now, false),
                    Step::Skip
                ));
            }
        }
    }
}

#[test]
fn xmg_only_restore_yields_to_a_linux_change_and_does_not_hold_other_settings() {
    let mut data = saved();
    data.options.linux = false;
    data.xmg = Some(Mode::Overboost);
    let mut s = state();
    let mut run = Restore::new(&data.options, false, false);
    assert!(run.needs_energy());
    run.observe(&observed(&s));
    s.active = "balanced".into();
    run.observe(&observed(&s));
    assert!(matches!(
        run.step(&data, Part::Profile, &observed(&s), false),
        Step::Skip
    ));
    run.pending = vec![Part::Keyboard, Part::Screen, Part::Bar];
    assert!(!run.needs_energy());
}

#[test]
fn late_linux_service_cannot_replace_a_new_physical_choice_after_profile_restore() {
    let data = saved();
    let mut s = state();
    s.active = "balanced".into();
    for next in [
        Controller::Unavailable,
        Controller::Ready(Reading {
            mode: Mode::Overboost,
            fan: Fan::Auto,
            writable: true,
        }),
    ] {
        let mut run = Restore::new(&data.options, false, false);
        run.baseline = Baseline::Ready(Mode::Balanced);
        run.pending = vec![Part::Linux];
        assert!(run.watches_profile());
        let mut now = observed(&s);
        now.controller = next;
        run.observe(&now);
        assert!(matches!(
            run.step(&data, Part::Linux, &now, false),
            Step::Skip
        ));
    }
}

#[test]
fn login_writes_reject_a_stale_revision_and_preserve_unrelated_values() {
    let dir = std::env::temp_dir().join(format!("xmg-login-order-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("login.json");
    let mut first = saved();
    let mut stale = first.clone();
    first.store(&path).unwrap();
    assert!(stale.store(&path).is_err());
    let mut cli = Saved::load(&path).unwrap();
    first.remember(&Action::Display(71), &state());
    first.store(&path).unwrap();
    cli.remember(&Action::Mode("balanced"), &state());
    assert!(cli.store(&path).is_err());
    assert_eq!(Saved::load(&path).unwrap().screen, Some(71));
    let mut fresh = Saved::load(&path).unwrap();
    fresh.remember(&Action::Mode("balanced"), &state());
    fresh.store(&path).unwrap();
    let latest = Saved::load(&path).unwrap();
    assert_eq!(latest.screen, Some(71));
    assert_eq!(latest.linux.as_deref(), Some("balanced"));
    assert!(!fs::read_to_string(&path).unwrap().contains("revision"));
    assert!(serde_json::to_value(&latest)
        .unwrap()
        .get("revision")
        .is_none());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn corrupt_or_unknown_login_settings_are_not_overwritten() {
    let path = std::env::temp_dir().join(format!("xmg-invalid-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let file = path.join("login.json");
    let link = path.join("symlink.json");
    for bad in [
        b"invalid".to_vec(),
        b"{\"version\":999}".to_vec(),
        vec![b'x'; 4097],
    ] {
        fs::write(&file, &bad).unwrap();
        assert!(Saved::load(&file).is_err());
        assert!(saved().store(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), bad);
    }
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(saved().store(&link).is_err());
    assert!(link.is_symlink());
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn linux_profile_waits_for_an_actual_readable_source_value() {
    let mut s = state();
    s.active.clear();
    assert!(matches!(
        saved().plan(Part::Linux, &observed(&s)),
        Step::Wait
    ));
}

#[test]
fn turbo_opt_in_and_boot_precedence() {
    let mut old = serde_json::to_value(saved()).unwrap();
    old.as_object_mut().unwrap().remove("turbo");
    old["options"].as_object_mut().unwrap().remove("turbo");
    let mut data = Saved::decode(&serde_json::to_vec(&old).unwrap()).unwrap();
    let mut s = state();
    s.turbo = Some(4500);
    assert!(matches!(data.plan(Part::Turbo, &observed(&s)), Step::Skip));
    let mut opts = data.options.clone();
    opts.turbo = true;
    data.configure(opts, &s, Some(Mode::Overboost));
    assert_eq!(data.turbo_limit(), Some(4500));
    s.turbo = Some(5100);
    assert!(matches!(
        data.plan(Part::Turbo, &observed(&s)),
        Step::Apply(Action::Turbo(4500, 5100))
    ));
    s.boot.profile = Some(Mode::Balanced);
    s.boot.limit = Some(4700);
    assert!(matches!(data.plan(Part::Turbo, &observed(&s)), Step::Skip));
    assert!(matches!(
        data.plan(Part::Profile, &observed(&s)),
        Step::Skip
    ));
    s.turbo = Some(4700);
    data.remember(&Action::Turbo(4700, 5100), &s);
    assert_eq!(data.turbo_limit(), Some(4700));
}
#[test]
fn malformed_settings_rejected() {
    let good = serde_json::to_value(saved()).unwrap();
    for (field, val) in [
        ("turbo", serde_json::json!(4701)),
        ("screen", serde_json::json!(0)),
        ("screen", serde_json::json!(101)),
        ("linux", serde_json::json!("turbo")),
        ("xmg", serde_json::json!("boost")),
        ("fan", serde_json::json!(true)),
        ("revision", serde_json::json!("untrusted")),
        ("keyboard", serde_json::json!({"Level":51})),
        ("keyboard", serde_json::json!({"Uniform":[[255,0,0],0]})),
    ] {
        let mut bad = good.clone();
        bad[field] = val;
        assert!(Saved::decode(&serde_json::to_vec(&bad).unwrap()).is_none());
    }
}
#[test]
fn roundtrip_and_partial_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("xmg-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let p = dir.join("login.json");
    let mut s = saved();
    s.store(&p).unwrap();
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(Saved::load(&p), Ok(s));
    fs::write(&p, b"{").unwrap();
    assert!(Saved::load(&p).is_err());
    fs::remove_file(p).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn system_keyboard_is_never_replayed_by_kde_even_when_the_ite_is_dark() {
    for dry in [false, true] {
        let options = Options::all(true);
        let run = Restore::new(&options, dry, true);
        assert!(!run.pending.contains(&Part::Keyboard));
        assert!(run.pending.contains(&Part::Bar));
        assert!(run.pending.contains(&Part::Screen));
        assert!(Restore::new(&options, dry, false)
            .pending
            .contains(&Part::Keyboard));
    }
}

#[test]
fn explicit_turn_on_reuses_only_an_enabled_style_at_the_requested_level() {
    let mut s = saved();
    s.keyboard = Some(Keyboard::Uniform([255; 3], 50));
    s.keyboard_off = true;
    assert_eq!(s.boot_keyboard(), Some(Keyboard::Level(0)));
    assert_eq!(s.manual_keyboard(23), Keyboard::Uniform([255; 3], 23));
    s.options.keyboard = false;
    assert_eq!(s.manual_keyboard(23), Keyboard::Level(23));
    s.options.keyboard = true;
    s.options.enabled = false;
    assert_eq!(s.manual_keyboard(23), Keyboard::Level(23));
}
