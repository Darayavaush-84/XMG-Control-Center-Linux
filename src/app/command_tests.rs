use super::*;
#[test]
fn all_interface_choices_round_trip() {
    let automatic = Appearance::default();
    assert_eq!(automatic.language.0, "system");
    for code in tr::catalogs().keys().map(String::as_str).chain(["system"]) {
        let input = json!({"theme":"light","language":code});
        let choice: Appearance = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(choice).unwrap(), input);
    }
    let missing: Appearance = serde_json::from_value(json!({"theme":"dark"})).unwrap();
    assert_eq!(missing.language.0, "system");
    for invalid in ["missing", "../../en", "de_CH", ""] {
        assert!(
            serde_json::from_value::<Appearance>(json!({"theme":"light","language":invalid}))
                .is_err()
        );
    }
}

#[test]
fn keyboard_timer_requires_a_boolean_and_writable_session() {
    let parse = |raw: &str| serde_json::from_str::<Change>(raw);
    let change = parse(r#"{"kind":"keyboardKeepawake","enabled":true}"#).unwrap();
    assert_eq!(
        Queue::default().write(change, false),
        Err(tr::preview_readonly().into())
    );
    assert!(parse(r#"{"kind":"keyboardKeepawake","enabled":1}"#).is_err());
    assert!(parse(r#"{"kind":"keyboardKeepawake","enabled":true,"addr":0}"#).is_err());
}
#[test]
fn separate_throttles_and_no_duplicate_writes() {
    let q = Queue::default();
    let now = Instant::now();
    q.read(Inspection::Ec, now, || Ok(json!(1))).unwrap();
    assert_eq!(
        q.read(Inspection::Ec, now, || unreachable!()),
        Err(tr::wait())
    );
    assert!(q.read(Inspection::Battery, now, || Ok(json!(2))).is_ok());
    assert!(q
        .read(Inspection::Ec, now + Duration::from_secs(4), || Ok(json!(
            3
        )))
        .is_ok());
    let writing = q.scheduler.background().unwrap();
    assert_eq!(
        q.write(Change::StopCurve, false),
        Err(tr::preview_readonly().into())
    );
    // Display is independent of the EC permit, including in the real command path.
    assert!(q
        .write(
            Change::Display {
                percent: 42,
                adjusting: true
            },
            true
        )
        .is_ok());
    assert_eq!(
        q.write(
            Change::Display {
                percent: 42,
                adjusting: true
            },
            false
        ),
        Err(tr::preview_readonly().into())
    );
    assert!(writing.current());
    drop(writing);
    assert_eq!(
        q.write(Change::StopCurve, false),
        Err(tr::preview_readonly().into())
    );
}
#[test]
fn dragging_applies_each_requested_level_only_to_the_internal_panel() {
    let q = Queue::default();
    for percent in [5, 65, 100, 4, 101] {
        let change: Change = serde_json::from_value(json!({
            "kind":"display", "percent":percent, "adjusting":true
        }))
        .unwrap();
        let result = q.write(change, true);
        let mut observed = State::default();
        observed.read_screen();
        if (5..=100).contains(&percent) {
            assert!(result.is_ok());
            assert_eq!(observed.screen.unwrap().percent, percent);
        } else {
            assert!(result.is_err());
            assert_eq!(observed.screen.unwrap().percent, 100);
        }
    }
}

#[test]
fn read_only_windows_never_dispatch_profile_or_restart_requests() {
    let q = Queue::default();
    for change in [
        Change::Bios { confirmed: true },
        Change::EditPreset {
            revision: String::new(),
            id: None,
            value: None,
        },
        Change::Preset {
            revision: String::new(),
            id: 1,
        },
        Change::ToggleAutomatic {
            revision: String::new(),
            enabled: true,
        },
        Change::RetryRestore {
            revision: String::new(),
        },
        Change::AutomaticRules {
            revision: String::new(),
            rules: Rules::default(),
        },
        Change::ToggleKeyboard,
    ] {
        assert_eq!(q.write(change, false), Err(tr::preview_readonly().into()));
    }
    assert_eq!(
        q.write(Change::Bios { confirmed: false }, true),
        Err(tr::invalid_settings().into())
    );
}
#[test]
fn input_is_not_an_open_command_or_a_path() {
    for bad in [
        json!({"kind":"run","command":"whoami"}),
        json!({"kind":"quickProfile","target":"Overboost"}),
        json!({"kind":"gaming","value":{"enabled":true,"games":[]}}),
        json!({"kind":"preset","index":1}),
        json!({"kind":"profiles","items":[]}),
        json!({"kind":"editPreset","revision":"123","id":1}),
        json!({"kind":"editPreset","revision":"123","value":null}),
        json!({"kind":"automaticRules","revision":"123","enabled":true,"rules":Rules::default()}),
        json!({"kind":"saveCurve","curve":Curve::default()}),
        json!({"kind":"storeFanPreset","curve":Curve::default()}),
        json!({"kind":"storeFanPreset","curve":Curve::default(),"revision":"r","apply":true}),
        json!({"kind":"storeFanPreset","revision":"r","curve":{"preset":"Custom","custom":[30,30,35,60,65]}}),
        json!({"kind":"saveBar","bar":Bar::default()}),
        json!({"kind":"display","percent":50,"path":"/tmp/a"}),
        json!({"kind":"display","percent":50,"adjusting":"false"}),
        json!({"kind":"profile","target":"boost","previous":"Balanced"}),
        json!({"kind":"boost","previous":"Enthusiast"}),
        json!({"kind":"color","level":20,"rgb":[0,1,256]}),
        json!({"kind":"appearance","value":{"theme":"custom","language":"it"}}),
        json!({"kind":"testCurve","curve":{"preset":"Custom","custom":[30,30]}}),
    ] {
        assert!(serde_json::from_value::<Change>(bad).is_err())
    }
    assert!(linux_profile("turbo").is_err());
}
#[test]
fn capture_blocks_local_changes_as_well_as_hardware() {
    for raw in [
        json!({"kind":"automaticBattery","revision":"r1","enabled":true}),
        json!({"kind":"profile","target":"Overboost","previous":"Balanced"}),
        json!({"kind":"display","percent":60}),
        json!({"kind":"display","percent":60,"adjusting":true}),
        json!({"kind":"stopCurve"}),
        json!({"kind":"storeFanPreset","revision":"r","curve":Curve::default()}),
        json!({"kind":"keyboardBattery","enabled":true}),
        json!({"kind":"testCurve","curve":Curve::default()}),
        json!({"kind":"barPower","on":false}),
        json!({"kind":"sync","enabled":true}),
        json!({"kind":"login","options":Options::all(true)}),
        json!({"kind":"supply","enabled":false,"plugged":"balanced","battery":"power-saver"}),
        json!({"kind":"boot","profile":null,"limit":4500,"previous":Boot::default()}),
        json!({"kind":"appearance","value":Appearance::default()}),
    ] {
        let change: Change = serde_json::from_value(raw).unwrap();
        assert_eq!(
            Queue::default().write(change, false),
            Err(tr::preview_readonly().into())
        );
    }
}

#[test]
fn an_explicit_null_is_required_to_remove_a_profile() {
    let v = json!({"kind":"editPreset","revision":"123","id":1,"value":null});
    assert!(matches!(
        serde_json::from_value::<Change>(v),
        Ok(Change::EditPreset {
            id: Some(1),
            value: None,
            ..
        })
    ));
}
#[test]
fn keyboard_shortcut_remembers_the_last_confirmed_brightness_in_this_session() {
    let q = Queue::default();
    assert_eq!(q.last_level(Some(36)), Some(36));
    for n in [Some(18), Some(0), None, Some(255)] {
        q.observe_light(n);
    }
    assert_eq!(q.last_level(Some(36)), Some(18));
}
