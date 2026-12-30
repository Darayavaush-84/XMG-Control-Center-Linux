use super::*;
use Mode::*;

fn load(n: u8) -> Load {
    Load {
        cpu: Some(n),
        cpu_temp: Some(70.),
        ..Load::default()
    }
}
fn series(
    p: &mut Policy,
    start: Mode,
    values: impl IntoIterator<Item = Load>,
    step: u64,
) -> Vec<(usize, Mode)> {
    let mut m = start;
    let mut result = vec![];
    for (i, s) in values.into_iter().enumerate() {
        let d = p.choose(Rules::default(), m, s, step);
        if let Some(t) = d.target {
            assert_ne!(t, m);
            m = t;
            result.push((i + 1, t));
        }
    }
    result
}
#[test]
fn hour_of_oscillation_never_pins_the_wrong_profile() {
    for pair in [[11, 13], [13, 11]] {
        assert_eq!(
            series(
                &mut Policy::default(),
                Overboost,
                pair.into_iter().cycle().take(900).map(load),
                4000
            ),
            [(10, Enthusiast)]
        );
    }
    for pair in [[64, 66], [66, 64]] {
        assert_eq!(
            series(
                &mut Policy::default(),
                Balanced,
                pair.into_iter().cycle().take(900).map(load),
                4000
            ),
            [(2, Enthusiast)]
        );
    }
}
#[test]
fn all_low_and_medium_runs_keep_their_release_time() {
    for quiet in 1..=11 {
        for active in 1..=7 {
            for middle in [12, 22, 34] {
                let pattern: Vec<_> = std::iter::repeat_n(11, quiet)
                    .chain(std::iter::repeat_n(middle, active))
                    .collect();
                for shift in 0..pattern.len() {
                    let result = series(
                        &mut Policy::default(),
                        Overboost,
                        pattern
                            .iter()
                            .copied()
                            .cycle()
                            .skip(shift)
                            .take(100)
                            .map(load),
                        4000,
                    );
                    assert_eq!(result.len(), 1, "{quiet}, {active}, {middle}, {shift}");
                    assert!(result[0].0 <= 15 && result[0].1 == Enthusiast);
                }
            }
        }
    }
}
#[test]
fn no_spikes_no_extra_writes_no_frequency_requirement() {
    for (from, values, expected) in [
        (Balanced, [90, 95, 5].repeat(60), vec![]),
        (Balanced, vec![100; 70], vec![(3, Overboost)]),
        (Balanced, vec![20; 20], vec![(2, Enthusiast)]),
        (Overboost, vec![11; 30], vec![(15, Balanced)]),
        (Overboost, vec![13; 30], vec![(10, Enthusiast)]),
        (
            Balanced,
            [vec![70; 4], vec![33; 11], vec![6; 16]].concat(),
            vec![(3, Overboost), (14, Enthusiast), (30, Balanced)],
        ),
    ] {
        assert_eq!(
            series(
                &mut Policy::default(),
                from,
                values.into_iter().map(load),
                4000
            ),
            expected
        );
    }
}
#[test]
fn durable_relative_frequency_is_distinct_from_a_high_clock_at_idle() {
    let fast = |n| Load {
        frequency: Some(88),
        ..load(n)
    };
    for (cpu, expect) in [
        (5, vec![]),
        (39, vec![(2, Enthusiast)]),
        (40, vec![(2, Enthusiast)]),
        (52, vec![(2, Enthusiast)]),
    ] {
        assert_eq!(
            series(&mut Policy::default(), Balanced, [fast(cpu); 20], 4000),
            expect
        );
    }
    let thread = Load {
        thread: Some(92),
        cpu_w: Some(24.),
        ..fast(8)
    };
    assert_eq!(
        series(&mut Policy::default(), Balanced, [thread; 60], 2000),
        [(3, Enthusiast)]
    );
    assert!(series(
        &mut Policy::default(),
        Balanced,
        [Load {
            cpu_w: None,
            ..thread
        }; 60],
        2000
    )
    .is_empty());
}
#[test]
fn all_1818_steady_cases_converge_without_chatter() {
    for current in Mode::ALL {
        for cpu in 0..=100 {
            for percent in [20, 45, 65, 79, 80, 100] {
                let target = if cpu >= 65
                    || (cpu >= 52 && percent >= 80)
                    || (current == Overboost && cpu >= 35)
                {
                    Overboost
                } else if cpu >= 20 || (cpu >= 12 && current != Balanced) {
                    Enthusiast
                } else {
                    Balanced
                };
                let got = series(
                    &mut Policy::default(),
                    current,
                    [Load {
                        frequency: Some(percent),
                        cpu_w: Some(35.0),
                        ..load(cpu)
                    }; 120],
                    2000,
                );
                assert!(got.len() <= 1, "{got:?}");
                assert_eq!(
                    got.last().map_or(current, |v| v.1),
                    target,
                    "{current:?} cpu {cpu}, frequency {percent}%"
                );
            }
        }
    }
}
#[test]
fn irregular_clock_discards_gaps_missing_or_impossible_data() {
    for (bad, dt) in [
        (load(101), 3000),
        (Load::default(), 1000),
        (load(100), 7200000),
        (load(100), 0),
    ] {
        let mut p = Policy::default();
        for step in [2100, 1800, 3900, 4100] {
            assert!(p
                .choose(Rules::default(), Balanced, load(94), step)
                .target
                .is_none());
        }
        let d = p.choose(Rules::default(), Balanced, bad, dt);
        assert!(d.target.is_none());
        assert_eq!(d.reason, Reason::Missing);
        for step in [2600, 2900, 4400, 2099] {
            assert!(p
                .choose(Rules::default(), Balanced, load(98), step)
                .target
                .is_none());
        }
        assert_eq!(
            p.choose(Rules::default(), Balanced, load(98), 1990).target,
            Some(Overboost)
        );
    }
}
#[test]
fn gpu_alone_reaches_only_the_middle_mode() {
    let gpu = Load {
        gpu: Some(70),
        gpu_w: Some(114.),
        gpu_limit_w: Some(115.),
        ..load(7)
    };
    let mut p = Policy::default();
    let mut current = Balanced;
    for i in 1..=60 {
        let s = p.choose(Rules::default(), current, gpu, 2000);
        assert_eq!(s.gpu_busy, i >= 3);
        assert_eq!(s.target, (i == 4).then_some(Enthusiast));
        current = s.target.unwrap_or(current);
    }
    assert_eq!(current, Enthusiast);
    for invalid in [
        Load { gpu: None, ..gpu },
        Load {
            gpu_w: Some(f32::NAN),
            ..gpu
        },
        Load {
            gpu: Some(0),
            ..gpu
        },
        Load {
            gpu_asleep: true,
            ..gpu
        },
        Load {
            gpu_limit_w: None,
            ..gpu
        },
        Load {
            gpu_w: Some(10.),
            ..gpu
        },
    ] {
        assert!(!p.choose(Rules::default(), Balanced, invalid, 4000).gpu_busy);
    }
    let mixed = Load {
        cpu: Some(15),
        cpu_w: Some(25.),
        ..gpu
    };
    assert_eq!(
        series(&mut Policy::default(), Balanced, [mixed; 50], 2000),
        [(4, Enthusiast)]
    );
    assert_eq!(
        series(
            &mut Policy::default(),
            Balanced,
            [Load {
                cpu: Some(44),
                cpu_w: Some(32.),
                ..gpu
            }; 50],
            2000
        ),
        [(3, Enthusiast)]
    );
}
#[test]
fn validate_custom_timing_and_bands_including_overflow_attempts() {
    let normal = Rules::default();
    for r in [
        Rules { low: 17, ..normal },
        Rules {
            boost: 10,
            rise: 12,
            ..normal
        },
        Rules {
            medium: 255,
            ..normal
        },
        Rules {
            release: 56,
            ..normal
        },
        Rules { gpu: 0, ..normal },
        Rules {
            idle: 30,
            fall: 35,
            ..normal
        },
        Rules { high: 49, ..normal },
    ] {
        assert!(!r.valid());
    }
    let slow = Rules {
        high: 80,
        boost: 22,
        medium: 30,
        ..normal
    };
    assert!(slow.valid());
    let mut p = Policy::default();
    for _ in 0..10 {
        assert!(p.choose(slow, Balanced, load(90), 2000).target.is_none());
    }
    assert_eq!(
        p.choose(slow, Balanced, load(90), 2000).target,
        Some(Overboost)
    );
}

#[test]
fn a_single_gpu_point_never_earns_the_whole_previous_interval() {
    let mixed = Load {
        gpu: Some(70),
        gpu_w: Some(114.),
        gpu_limit_w: Some(115.),
        cpu_w: Some(25.),
        ..load(15)
    };
    let mut p = Policy::default();
    for dt in [6300, 1700, 2200] {
        let d = p.choose(Rules::default(), Balanced, mixed, dt);
        assert_eq!(d.target, None);
        assert!(!d.gpu_busy);
    }
    assert!(p.choose(Rules::default(), Balanced, mixed, 1100).gpu_busy);
    assert!(!p.choose(Rules::default(), Balanced, mixed, 6300).gpu_busy);
}

#[test]
fn sustained_load_ignores_each_thermal_input_and_missing_temperatures() {
    for s in [
        Load {
            cpu_temp: Some(99.),
            ..load(90)
        },
        Load {
            gpu_temp: Some(88.),
            ..load(90)
        },
        Load {
            gpu_thermal: Some(true),
            ..load(90)
        },
        Load {
            throttle_ms: Some(1500),
            ..load(90)
        },
        Load {
            events: Some(500),
            ..load(90)
        },
        Load {
            cpu_temp: None,
            gpu_temp: None,
            ..load(90)
        },
    ] {
        for initial in Mode::ALL {
            let got = series(&mut Policy::default(), initial, [s; 120], 2000);
            if initial == Overboost {
                assert!(got.is_empty());
            } else {
                assert_eq!(
                    got,
                    [(if initial == Enthusiast { 4 } else { 6 }, Overboost)]
                );
            }
        }
    }
}

#[test]
fn recorded_mixed_load_reaches_enthusiast_after_six_seconds() {
    // Two-second intervals from the E20. Thermal events accumulated while
    // package_throttle_total_time_ms was unchanged. Watts rounded to 0.1 W.
    // CPU %, busiest %, relative clock %, W, °C, events, GPU %, W, °C.
    let samples = [
        (26, 46, 64, 26.9, 79.0, 292, 99, 112.4, 68.0),
        (28, 33, 71, 28.5, 79.0, 361, 99, 113.6, 68.0),
        (35, 88, 59, 28.2, 80.0, 317, 98, 112.0, 69.0),
        (32, 100, 67, 25.3, 79.0, 220, 82, 139.7, 69.0),
        (35, 68, 66, 27.6, 79.0, 348, 99, 112.7, 69.0),
        (33, 64, 60, 27.0, 80.0, 438, 93, 112.3, 69.0),
        (24, 39, 73, 26.2, 81.0, 415, 68, 112.9, 70.0),
        (22, 28, 73, 26.9, 79.0, 444, 88, 113.1, 70.0),
        (24, 27, 71, 26.4, 80.0, 419, 87, 111.1, 70.0),
        (23, 27, 71, 25.8, 80.0, 481, 96, 112.8, 70.0),
        (37, 63, 61, 24.5, 80.0, 345, 86, 112.9, 71.0),
        (23, 34, 75, 24.2, 79.0, 474, 75, 111.4, 71.0),
        (18, 22, 72, 24.4, 80.0, 484, 69, 113.7, 71.0),
        (22, 48, 60, 22.6, 80.0, 381, 59, 75.5, 70.0),
        (18, 28, 73, 22.6, 84.0, 275, 50, 112.6, 71.0),
        (17, 23, 82, 23.5, 80.0, 396, 80, 115.0, 71.0),
        (25, 53, 68, 21.8, 80.0, 266, 86, 113.1, 71.0),
        (21, 29, 71, 23.4, 81.0, 349, 90, 111.9, 71.0),
        (20, 28, 68, 23.5, 79.0, 495, 87, 114.0, 71.0),
        (22, 28, 73, 23.4, 80.0, 431, 88, 109.5, 71.0),
        (26, 60, 71, 19.9, 80.0, 202, 76, 110.4, 71.0),
        (19, 26, 75, 23.0, 79.0, 413, 71, 109.5, 72.0),
        (19, 22, 73, 23.4, 79.0, 476, 69, 111.4, 72.0),
        (24, 43, 57, 22.7, 80.0, 440, 65, 113.9, 72.0),
        (22, 32, 66, 22.0, 79.0, 373, 56, 112.5, 72.0),
        (21, 29, 69, 22.2, 81.0, 531, 62, 111.9, 72.0),
        (21, 27, 65, 22.7, 80.0, 507, 68, 110.7, 72.0),
        (21, 26, 71, 21.7, 81.0, 432, 55, 110.3, 73.0),
        (20, 28, 72, 22.0, 79.0, 462, 76, 112.0, 73.0),
        (20, 23, 53, 21.3, 80.0, 454, 70, 110.7, 73.0),
        (26, 55, 68, 19.4, 81.0, 296, 82, 109.4, 73.0),
        (21, 29, 71, 21.2, 79.0, 480, 84, 111.7, 73.0),
    ];
    let frames = samples.map(
        |(cpu, thread, frequency, watts, temp, events, gpu, gpu_w, gpu_temp)| Load {
            cpu: Some(cpu),
            thread: Some(thread),
            frequency: Some(frequency),
            cpu_w: Some(watts),
            cpu_temp: Some(temp),
            events: Some(events),
            throttle_ms: Some(0),
            gpu: Some(gpu),
            gpu_w: Some(gpu_w),
            gpu_limit_w: Some(115.),
            gpu_temp: Some(gpu_temp),
            gpu_thermal: Some(false),
            ..Load::default()
        },
    );
    let mut p = Policy::default();
    let mut current = Balanced;
    let mut busy = 0;
    for (i, frame) in frames.into_iter().enumerate() {
        let d = p.choose(Rules::default(), current, frame, 2000);
        busy += usize::from(d.gpu_busy);
        assert_eq!(d.target, (i == 2).then_some(Enthusiast), "sample {i}");
        current = d.target.unwrap_or(current);
    }
    assert_eq!(busy, 27);
    assert_eq!(current, Enthusiast);
}

#[test]
fn thermal_data_never_changes_decisions_or_timing() {
    // Compare complete trajectories, including missing demand, gaps,
    // interrupted rises, graphics-only demand and idle.
    for initial in Mode::ALL {
        let mut a = Policy::default();
        let mut b = Policy::default();
        let mut current = initial;
        for i in 0..3600 {
            let base = Load {
                cpu: match i % 120 {
                    0..=19 => Some(24),
                    20..=39 => Some(80),
                    40..=59 => Some(22),
                    60..=65 => None,
                    _ => Some(4),
                },
                gpu: Some(if i % 120 < 80 { 90 } else { 0 }),
                gpu_w: Some(110.),
                gpu_limit_w: Some(115.),
                cpu_w: Some(26.),
                ..Load::default()
            };
            let altered = Load {
                cpu_temp: Some(99.),
                gpu_temp: Some(89.),
                throttle_ms: Some(if i % 2 == 0 { 900 } else { 0 }),
                events: Some(u64::MAX),
                gpu_thermal: Some(true),
                ..base
            };
            let ms = if i % 271 == 0 { MAX_INTERVAL + 1 } else { 2000 };
            let x = a.choose(Rules::default(), current, base, ms);
            let y = b.choose(Rules::default(), current, altered, ms);
            assert_eq!(
                (x.target, x.reason, x.gpu_busy),
                (y.target, y.reason, y.gpu_busy)
            );
            current = x.target.unwrap_or(current);
        }
    }
}

#[test]
fn no_thermal_delay_after_a_gap_or_rule_change() {
    let mut p = Policy::default();
    let hot = Load {
        cpu_temp: Some(99.),
        events: Some(100),
        ..load(90)
    };
    for _ in 0..2 {
        p.choose(Rules::default(), Balanced, hot, 2000);
    }
    p.reset();
    let rules = Rules {
        boost: 8,
        ..Default::default()
    };
    for ms in [1500, 6499] {
        assert!(p.choose(rules, Balanced, hot, ms).target.is_none());
    }
    assert_eq!(p.choose(rules, Balanced, hot, 1).target, Some(Overboost));
}

#[test]
fn missing_cpu_utilization_cannot_trigger_a_thermal_demotion() {
    let missing = Load {
        cpu_temp: Some(99.),
        events: Some(400),
        ..Load::default()
    };
    for current in Mode::ALL {
        let mut p = Policy::default();
        for _ in 0..30 {
            let d = p.choose(Rules::default(), current, missing, 2000);
            assert_eq!((d.reason, d.target), (Reason::Missing, None));
        }
        assert_eq!(
            series(&mut p, Balanced, [load(90); 10], 2000),
            [(6, Overboost)]
        );
    }
}
#[test]
fn missing_load_is_neither_idle_nor_evidence_of_heat() {
    let hot = Load {
        cpu_temp: Some(99.),
        ..Load::default()
    };
    let mut p = Policy::default();
    assert!(series(&mut p, Overboost, [hot, Load::default()].repeat(60), 2000).is_empty());
    for ms in [0, MAX_INTERVAL + 1, 60000] {
        let d = p.choose(Rules::default(), Overboost, hot, ms);
        assert_eq!(d.reason, Reason::Missing);
        assert_eq!(d.target, None);
    }
    assert!(series(&mut p, Overboost, [Load::default(); 60], 2000).is_empty());
}

#[test]
fn overboost_depends_only_on_cpu_in_all_gpu_scenarios() {
    for gpu in [0, 50, 65, 90, 100] {
        for watts in [0., 50., 58., 105., 115., 140.] {
            for (cpu, clock, power, top) in [
                (45, 95, 43., false),
                (51, 100, 60., false),
                (52, 80, 34.9, false),
                (52, 80, 35., true),
                (55, 79, 43., false),
                (65, 50, 30., true),
            ] {
                let frame = Load {
                    gpu: Some(gpu),
                    gpu_w: Some(watts),
                    gpu_limit_w: Some(115.),
                    frequency: Some(clock),
                    cpu_w: Some(power),
                    ..load(cpu)
                };
                assert_eq!(
                    series(&mut Policy::default(), Balanced, [frame; 60], 2000),
                    if top {
                        vec![(6, Overboost)]
                    } else {
                        vec![(3, Enthusiast)]
                    }
                );
                assert_eq!(
                    series(&mut Policy::default(), Enthusiast, [frame; 60], 2000),
                    if top { vec![(4, Overboost)] } else { vec![] }
                );
            }
        }
    }
}

#[test]
fn cpu_dip_is_tolerated_once_without_ever_rising_on_a_low_sample() {
    for from in [Balanced, Enthusiast] {
        let n = if from == Balanced { 6 } else { 4 };
        for drop in 1..n - 1 {
            let mut work = vec![load(91); n];
            work[drop] = load(15);
            assert_eq!(
                series(&mut Policy::default(), from, work, 2000),
                [(n, Overboost)]
            );
        }
        let mut work = vec![load(91); n];
        work[n - 1] = load(0);
        assert!(series(&mut Policy::default(), from, work, 2000).is_empty());
        // Each four-sample window has two dips, including across cycles.
        let work = [90, 2, 90, 2].into_iter().cycle().take(3600).map(load);
        assert!(series(&mut Policy::default(), from, work, 2000)
            .iter()
            .all(|(_, m)| *m != Overboost));
    }
}

#[test]
fn a_leading_idle_sample_never_counts_as_a_cpu_dip() {
    for (from, n) in [(Balanced, 6), (Enthusiast, 4)] {
        for low in 1..=12 {
            let work = std::iter::repeat_n(load(1), low).chain(std::iter::repeat_n(load(91), n));
            assert_eq!(
                series(&mut Policy::default(), from, work, 2000),
                [(low + n, Overboost)]
            );
        }
    }
    // A real 8 s window may straddle the end of a synthetic pattern.
    let work = [90, 90, 2, 90, 2, 90]
        .into_iter()
        .cycle()
        .take(3600)
        .map(load);
    assert_eq!(
        series(&mut Policy::default(), Enthusiast, work, 2000),
        [(4, Overboost)]
    );
}

#[test]
fn gpu_can_hold_enthusiast_but_never_pins_overboost() {
    let strong = Load {
        gpu: Some(95),
        gpu_w: Some(110.),
        gpu_limit_w: Some(115.),
        ..load(6)
    };
    let quiet = Load {
        gpu_asleep: true,
        ..load(6)
    };
    let values = [strong; 40].into_iter().chain([quiet; 30]);
    assert_eq!(
        series(&mut Policy::default(), Overboost, values, 2000),
        [(20, Enthusiast), (70, Balanced)]
    );
    for invalid in [
        Load {
            gpu_limit_w: Some(0.),
            ..strong
        },
        Load {
            gpu_w: Some(200.),
            ..strong
        },
        Load {
            gpu: Some(101),
            ..strong
        },
        Load {
            gpu_asleep: true,
            ..strong
        },
        Load {
            gpu_w: None,
            ..strong
        },
    ] {
        assert!(series(&mut Policy::default(), Balanced, [invalid; 100], 2000).is_empty());
    }
}

#[test]
fn repeated_short_dips_in_high_cpu_cannot_starve_the_middle_level() {
    for sequence in [[64, 66], [66, 64]] {
        let work = sequence.into_iter().cycle().take(1000).map(load);
        let got = series(&mut Policy::default(), Balanced, work, 2000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, Enthusiast);
        assert!(got[0].0 <= 6);
    }
}

#[test]
fn middle_delay_default_for_saved_legacy_rules_and_custom_bounds() {
    let old = r#"{"medium":20,"high":65,"release":35,"low":12,"gpu":65,"rise":8,"boost":12,"fall":32,"idle":48}"#;
    let r: Rules = serde_json::from_str(old).unwrap();
    assert!(r.valid());
    assert_eq!(
        (r.rise, r.boost_from_middle, r.fall, r.idle),
        (8, 8, 32, 48)
    );
    assert!(!Rules {
        boost_from_middle: 13,
        ..r
    }
    .valid());
    assert!(!Rules {
        boost_from_middle: 5,
        ..r
    }
    .valid());
    let mut p = Policy::default();
    for _ in 0..4 {
        assert_eq!(
            p.choose(
                Rules {
                    boost_from_middle: 10,
                    ..r
                },
                Enthusiast,
                load(85),
                2000
            )
            .target,
            None
        );
    }
    assert_eq!(
        p.choose(
            Rules {
                boost_from_middle: 10,
                ..r
            },
            Enthusiast,
            load(85),
            2000
        )
        .target,
        Some(Overboost)
    );
}

#[test]
fn no_pair_of_writes_for_one_medium_sample_followed_by_high_load() {
    for dt in [2000, 2047, 2250] {
        let work = std::iter::once(load(26)).chain(std::iter::repeat_n(load(87), 12));
        assert_eq!(
            series(&mut Policy::default(), Balanced, work, dt),
            [(7, Overboost)]
        );
        let work = [91, 91, 11, 91].map(load);
        assert_eq!(
            series(&mut Policy::default(), Enthusiast, work, dt),
            [(4, Overboost)]
        );
    }
    let mut p = Policy::default();
    for (cpu, ms) in [(95, 1800), (5, 2300), (95, 3900)] {
        assert_eq!(
            p.choose(Rules::default(), Enthusiast, load(cpu), ms).target,
            None
        );
    }
    assert_eq!(
        p.choose(Rules::default(), Enthusiast, load(95), 300).target,
        Some(Overboost)
    );
}

#[test]
fn renderer_starting_on_the_idle_boundary_avoids_a_round_trip() {
    let point = Load {
        gpu: Some(98),
        gpu_w: Some(113.0),
        gpu_limit_w: Some(115.0),
        ..load(6)
    };
    for from in [Enthusiast, Overboost] {
        let work = std::iter::repeat_n(load(6), 29).chain([point; 120]);
        let result = series(&mut Policy::default(), from, work, 2000);
        if from == Enthusiast {
            assert!(result.is_empty());
        } else {
            assert_eq!(result, [(32, Enthusiast)]);
        }
        let spike = std::iter::repeat_n(load(6), 29).chain([point, load(6)]);
        assert_eq!(
            series(&mut Policy::default(), from, spike, 2000),
            [(31, Balanced)]
        );
    }
}

// Recorded CPU ticks, busiest logical CPU, clock percentage, package power,
// GPU utilization, draw and effective limit during 18 offscreen render runs.
// Play each trace from the same initial state. No machine access in this test.
#[test]
fn measured_e20_render_runs_reach_the_middle_profile_without_a_gpu_boost() {
    type Window = (u64, u8, u8, u8, f32, u8, f32, f32);
    let series: std::collections::BTreeMap<String, Vec<Window>> =
        serde_json::from_str(include_str!("../../tests/load-traces.json")).unwrap();
    assert_eq!(series.len(), 18);
    for (name, trace) in series {
        let mut policy = Policy::default();
        let mut mode = Balanced;
        let mut elapsed = 0;
        let mut changes = vec![];
        for (dt, cpu, thread, clock, watts, gpu, draw, limit) in trace {
            let frame = Load {
                thread: Some(thread),
                frequency: Some(clock),
                cpu_w: Some(watts),
                gpu: Some(gpu),
                gpu_w: Some(draw),
                gpu_limit_w: Some(limit),
                ..load(cpu)
            };
            elapsed += dt;
            let d = policy.choose(Rules::default(), mode, frame, dt);
            if let Some(target) = d.target {
                changes.push((elapsed, target));
                mode = target;
            }
        }
        assert_eq!(mode, Enthusiast, "{name}: {changes:?}");
        assert_eq!(changes.len(), 1, "{name}: {changes:?}");
        assert!(
            (6000..=12500).contains(&changes[0].0),
            "{name}: {changes:?}"
        );
    }
}
