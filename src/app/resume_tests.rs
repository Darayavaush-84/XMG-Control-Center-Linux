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
        light.confirmed(desired);
        for current in 1..=50 {
            assert_eq!(plan(light.level(), Some(current), true, true), Plan::Done);
        }
        assert_eq!(plan(desired, Some(0), false, false), Plan::Done);
        light.confirmed(0);
        assert_eq!(plan(light.level(), Some(0), false, true), Plan::Done);
        light.capture(&platform::State::default());
        assert_eq!(plan(light.level(), Some(0), false, true), Plan::Done);
        assert_eq!(
            plan(Light::default().level(), Some(0), false, true),
            Plan::Done
        );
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
    assert_eq!(light.level(), 50);
    light.confirmed(0);
    light.capture(&bright);
    assert_eq!(light.level(), OFF);
    light.confirmed(36);
    assert_eq!(light.level(), 36);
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
                let last = if manual { OFF } else { samples[0].3.unwrap() };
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
