use super::*;
fn at(s: u64) -> Duration {
    Duration::from_secs(s)
}
#[test]
fn recorded_battery_sleep_reconnect_retries_only_missing_reads() {
    let mut state = Edges::default();
    for (elapsed, boot, ac) in [
        (0, 700, true),
        (48, 748, false),
        (49, 800, false),
        (155, 906, true),
    ] {
        assert!(!state.observe(at(elapsed), Some(at(boot)), Some(ac)));
    }
    assert!(state.observe(at(157), Some(at(908)), Some(true)));
    assert_eq!(plan(50, None, false, false), Plan::Wait);
    assert!(state.observe(at(165), Some(at(916)), Some(true)));
    assert_eq!(plan(50, Some(0), false, true), Plan::Restore(50));
    state.pending = None;
    assert!(!state.observe(at(167), Some(at(918)), Some(true)));
}
#[test]
fn ac_only_wake_expires_and_missing_ac_is_not_a_reconnect() {
    let mut s = Edges::default();
    for i in [0, 1, 80, 81, 144] {
        assert!(!s.observe(at(i), Some(at(i + 900)), (i != 81).then_some(true)));
    }
    assert!(!s.observe(at(145), Some(at(1096)), Some(true)));
    assert!(s.observe(at(147), Some(at(1098)), Some(true)));
    assert!(!s.observe(at(236), Some(at(1187)), Some(true)));
}
#[test]
fn unplug_and_battery_wake_are_distinct_and_require_consent() {
    let mut s = Edges::default();
    for (now, boot, ac, want) in [
        (0, 1000, true, false),
        (34, 1034, false, false),
        (36, 1036, false, true),
        (40, 1040, false, false),
        (69, 1148, false, false),
        (71, 1150, false, true),
        (99, 1178, true, false),
        (101, 1180, true, true),
    ] {
        assert_eq!(s.observe(at(now), Some(at(boot)), Some(ac)), want);
        if want {
            s.pending = None;
        }
    }
    for timer in [Some("on"), Some("off"), Some("error"), None] {
        for setting in [Some(true), Some(false), None] {
            assert_eq!(opted_in(true, timer, setting), timer == Some("on"));
            assert_eq!(
                opted_in(false, timer, setting),
                matches!(timer, Some("on" | "off")) && setting == Some(true)
            );
        }
    }
    assert_eq!(decode(None), Some(false));
    assert_eq!(
        decode(Some(
            b"1
"
        )),
        Some(true)
    );
    assert_eq!(
        decode(Some(
            b"0
"
        )),
        Some(false)
    );
    for raw in [
        "1", "true", "1
0
", " 1
", "",
    ] {
        assert_eq!(decode(Some(raw.as_bytes())), None);
    }
}
#[test]
fn fast_replug_replaces_the_pending_battery_event() {
    let mut s = Edges::default();
    for (now, ac) in [
        (0, Some(true)),
        (1, Some(false)),
        (2, Some(true)),
        (3, None),
        (4, None),
    ] {
        assert!(!s.observe(at(now), Some(at(now + 300)), ac));
    }
    assert!(s.observe(at(5), Some(at(305)), Some(true)));
    assert_eq!(s.ac, Some(true));
}
#[test]
fn manual_off_or_already_lit_always_wins() {
    let light = Light::default();
    for desired in 1..=50 {
        light.confirmed(&Action::Keys(desired));
        for current in 1..=50 {
            assert_eq!(
                plan(light.last().unwrap().level(), Some(current), true, true),
                Plan::Done
            );
        }
        assert_eq!(plan(desired, Some(0), false, false), Plan::Done);
        light.confirmed(&Action::Power(false));
        assert_eq!(
            plan(light.last().unwrap().level(), Some(0), false, true),
            Plan::Done
        );
        light.capture(&platform::State::default());
        assert_eq!(light.last(), Some(Keyboard::Level(0)));
        assert_eq!(Light::default().last(), None);
    }
}

#[test]
fn manual_off_is_not_cancelled_by_a_late_observation() {
    let light = Light::default();
    let bright = platform::State {
        ite_level: Some(50),
        ite_on: true,
        ..platform::State::default()
    };
    light.capture(&bright);
    assert_eq!(light.last(), Some(Keyboard::Level(50)));
    light.confirmed(&Action::Power(false));
    light.capture(&bright);
    assert_eq!(light.last(), Some(Keyboard::Level(0)));
    light.confirmed(&Action::Keys(36));
    assert_eq!(light.last(), Some(Keyboard::Level(36)));
}

#[test]
fn short_deep_wake_keeps_the_last_confirmed_style_and_level() {
    let light = Light::default();
    let mut edges = Edges::default();
    light.confirmed(&Action::Color([255; 3], 25));
    light.confirmed(&Action::Keys(50));
    assert!(!edges.observe(at(0), Some(at(5200)), Some(true)));
    // Recorded CLOCK_BOOTTIME minus CLOCK_MONOTONIC after one S3 cycle.
    let gap = Duration::from_millis(7583);
    assert!(!edges.observe(at(2), Some(at(5202) + gap), Some(true)));
    assert!(edges.observe(at(4), Some(at(5204) + gap), Some(true)));
    let dark = platform::State {
        ite_on: false,
        ite_level: Some(0),
        ite_mode: Some(5),
        ite_effect: Some([5, 8, 1]),
        key_dim: true,
        ..Default::default()
    };
    light.capture(&dark);
    assert_eq!(light.last(), Some(Keyboard::Uniform([255; 3], 50)));
    let decide = || {
        plan(
            light.last().unwrap().level(),
            dark.ite_level,
            dark.ite_on,
            dark.key_dim,
        )
    };
    assert_eq!(decide(), Plan::Restore(50));
    light.confirmed(&Action::Power(false));
    assert_eq!(decide(), Plan::Done);
    light.confirmed(&Action::Keys(16));
    assert_eq!(light.last(), Some(Keyboard::Uniform([255; 3], 16)));
    assert_eq!(decide(), Plan::Restore(16));
}

#[test]
fn observed_effect_replaces_an_older_colour_and_survives_zero() {
    let light = Light::default();
    light.confirmed(&Action::Color([11, 22, 33], 34));
    let mut effect = platform::State {
        ite_on: true,
        ite_level: Some(18),
        ite_mode: Some(3),
        ite_effect: Some([4, 0, 2]),
        ..Default::default()
    };
    light.capture(&effect);
    effect.ite_level = Some(0);
    effect.ite_on = false;
    light.capture(&effect);
    assert_eq!(
        light.last(),
        Some(Keyboard::Effect {
            mode: 3,
            level: 18,
            speed: 4,
            color: 0,
            direction: 2,
        })
    );
}

// Real monotonic elapsed ms, sleep ms, AC0 and sparse ITE readings from two
// E20 battery/suspend/replug cycles. Replay the decision, never issue I/O.
#[test]
fn replay_measured_power_cycles_with_battery_setting_on_off_and_manual_off() {
    type Row = (u64, u64, u8, Option<u8>);
    let traces: Vec<Vec<Row>> =
        serde_json::from_str(include_str!("../../tests/power-cycles.json")).unwrap();
    assert_eq!((traces[0].len(), traces[1].len()), (91, 65));
    for (cycle, samples) in traces.iter().enumerate() {
        for battery in [false, true] {
            for manual in [false, true] {
                let mut edges = Edges::default();
                let mut writes = vec![];
                let last = if manual { 0 } else { samples[0].3.unwrap() };
                for &(elapsed, sleep, online, sample) in samples {
                    let ac = online == 1;
                    if !edges.observe(
                        Duration::from_millis(elapsed),
                        Some(Duration::from_millis(elapsed + sleep)),
                        Some(ac),
                    ) {
                        continue;
                    }
                    if opted_in(ac, Some("on"), Some(battery)) {
                        match plan(
                            last,
                            sample,
                            sample.is_some_and(|v| v > 0),
                            sample.is_some(),
                        ) {
                            Plan::Wait => continue,
                            Plan::Done => (),
                            Plan::Restore(n) => writes.push((ac, n)),
                        }
                    }
                    edges.pending = None;
                }
                let mut expected = vec![];
                if battery && !manual {
                    expected.extend([(false, 50), (false, 50)]);
                }
                // On the second replay the next observed AC level was already 50.
                if cycle == 0 && !manual {
                    expected.push((true, 50));
                }
                assert_eq!(
                    writes, expected,
                    "cycle {cycle}, battery {battery}, manual {manual}"
                );
            }
        }
    }
}

#[test]
fn idle_recovery_requires_positive_entry_and_consumes_one_return() {
    let events = Idle::default();
    let mut edges = Edges::default();
    for ac in [false, true] {
        edges.ac = Some(ac);
        for lit in [false, true] {
            events.signal(true);
            edges.activity(events.take().unwrap(), at(60));
            assert!(edges.capture_idle);
            edges.armed = lit;
            events.signal(false);
            edges.activity(events.take().unwrap(), at(1200));
            assert_eq!(edges.observe(at(1200), None, Some(ac)), lit);
            assert!(!edges.capture_idle && events.take().is_none());
            edges.pending = None;
            edges.activity(false, at(1202));
            assert!(!edges.observe(at(1202), None, Some(ac)));
        }
    }
}

#[test]
fn idle_does_not_duplicate_suspend_or_cross_supplies() {
    for ac in [false, true] {
        let mut edges = Edges::default();
        edges.observe(at(60), Some(at(100)), Some(false));
        edges.armed = true;
        edges.activity(false, at(90));
        assert!(!edges.observe(at(90), Some(at(1000)), Some(ac)));
        assert!(!edges.after_idle);
        assert!(edges.observe(at(92), Some(at(1002)), Some(ac)));
        edges.pending = None;
        edges.activity(false, at(94));
        assert!(!edges.observe(at(94), Some(at(1004)), Some(ac)));
    }
}
