//! Named, unprivileged presets. Only the same bounded actions exposed in the
//! individual pages can be selected. Applying one never edits login settings.
use super::commands::{allow_bar, linux_profile};
use crate::{
    config,
    e20::{self, Controller, Fan, Mode, Request},
    i18n as tr,
    platform::{Action, State},
    turbo,
};
use serde::{Deserialize, Serialize};
const FILE: &str = "profiles.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Preset {
    pub name: String,
    xmg: Option<Mode>,
    linux: Option<String>,
    turbo: Option<u16>,
    screen: Option<u8>,
    keyboard: Option<u8>,
    bar: Option<bool>,
}
fn valid(list: &[Preset]) -> bool {
    list.len() <= 24
        && list.iter().enumerate().all(|(i, p)| {
            !p.name.trim().is_empty()
                && p.name.trim() == p.name
                && p.name.chars().count() <= 40
                && !p.name.chars().any(char::is_control)
                && !list[..i]
                    .iter()
                    .any(|q| q.name.to_lowercase() == p.name.to_lowercase())
                && p.linux.as_ref().is_none_or(|v| linux_profile(v).is_ok())
                && p.turbo.is_none_or(|v| turbo::LEVELS.contains(&v))
                && p.screen.is_none_or(|v| (5..=100).contains(&v))
                && p.keyboard.is_none_or(|v| v <= 50)
                && (p.xmg.is_some()
                    || p.linux.is_some()
                    || p.turbo.is_some()
                    || p.screen.is_some()
                    || p.keyboard.is_some()
                    || p.bar.is_some())
        })
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    pub id: u32,
    pub preset: Preset,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct List {
    version: u8,
    next_id: u32,
    serial: u64,
    items: Vec<Item>,
}

impl List {
    fn decode(raw: Option<&[u8]>) -> Result<Self, &'static str> {
        let bytes = raw.unwrap_or(b"[]");
        let list = if let Ok(legacy) = serde_json::from_slice::<Vec<Preset>>(bytes) {
            if !valid(&legacy) {
                return Err(tr::invalid_settings());
            }
            let items = legacy
                .into_iter()
                .enumerate()
                .map(|(i, preset)| Item {
                    id: i as u32 + 1,
                    preset,
                })
                .collect::<Vec<_>>();
            Self {
                version: 1,
                next_id: items.len() as u32 + 1,
                serial: 0,
                items,
            }
        } else {
            serde_json::from_slice::<Self>(bytes).map_err(|_| tr::invalid_settings())?
        };
        list.validate()?;
        Ok(list)
    }
    fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1
            || self.next_id == 0
            || self.items.len() > 24
            || self.items.iter().enumerate().any(|(i, p)| {
                p.id == 0 || p.id >= self.next_id || self.items[..i].iter().any(|q| q.id == p.id)
            })
            || !valid(
                &self
                    .items
                    .iter()
                    .map(|i| i.preset.clone())
                    .collect::<Vec<_>>(),
            )
        {
            return Err(tr::invalid_settings());
        }
        Ok(())
    }
    fn edit(mut self, id: Option<u32>, value: Option<Preset>) -> Result<Self, &'static str> {
        if let Some(id) = id {
            let i = self
                .items
                .iter()
                .position(|p| p.id == id)
                .ok_or_else(tr::state_changed)?;
            if let Some(preset) = value {
                self.items[i].preset = preset;
            } else {
                self.items.remove(i);
            }
        } else {
            self.items.push(Item {
                id: self.next_id,
                preset: value.ok_or_else(tr::invalid_settings)?,
            });
            self.next_id = self
                .next_id
                .checked_add(1)
                .ok_or_else(tr::invalid_settings)?;
        }
        self.serial = self
            .serial
            .checked_add(1)
            .ok_or_else(tr::invalid_settings)?;
        self.validate()?;
        Ok(self)
    }
}

fn current(revision: &str, raw: Option<&[u8]>) -> Result<List, &'static str> {
    if config::revision(raw) != revision {
        return Err(tr::state_changed());
    }
    List::decode(raw)
}

pub(super) fn read() -> Result<(String, Vec<Item>), &'static str> {
    let raw = config::source(FILE)?;
    Ok((
        config::revision(raw.as_deref()),
        List::decode(raw.as_deref())?.items,
    ))
}
pub(super) fn edit(
    revision: &str,
    id: Option<u32>,
    value: Option<Preset>,
) -> Result<(), &'static str> {
    let list = current(revision, config::source(FILE)?.as_deref())?.edit(id, value)?;
    config::replace(
        FILE,
        revision,
        &serde_json::to_vec(&list).map_err(|_| tr::invalid_settings())?,
    )?;
    Ok(())
}
pub(super) fn get(revision: &str, id: u32) -> Result<Preset, &'static str> {
    current(revision, config::source(FILE)?.as_deref())?
        .items
        .into_iter()
        .find(|i| i.id == id)
        .map(|p| p.preset)
        .ok_or_else(tr::state_changed)
}

pub(super) struct Applied {
    pub manual: bool,
    pub result: Result<(), String>,
}

// The field is identified before translation. This report lives only for
// the failed command; a later sample cannot tell which actions ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Xmg,
    Linux,
    Turbo,
    Bar,
    Keyboard,
    Screen,
}

impl Field {
    fn from_action(action: &Action) -> Self {
        match action {
            Action::Xmg(..) => Self::Xmg,
            Action::Mode(_) => Self::Linux,
            Action::Turbo(..) => Self::Turbo,
            Action::Lightbar(_) => Self::Bar,
            Action::Keys(_) | Action::Power(_) => Self::Keyboard,
            Action::Display(_) => Self::Screen,
            _ => unreachable!("not part of a personal profile"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Xmg => tr::hardware_profile(),
            Self::Linux => tr::linux_profile(),
            Self::Turbo => "Turbo Boost",
            Self::Bar => tr::bar(),
            Self::Keyboard => tr::keyboard(),
            Self::Screen => tr::screen(),
        }
    }
}

impl Preset {
    fn failure(&self, actions: &[Action], failed: usize, reason: &str) -> String {
        let planned: Vec<_> = actions.iter().map(Field::from_action).collect();
        let unchanged: Vec<_> = [
            (Field::Xmg, self.xmg.is_some()),
            (Field::Linux, self.linux.is_some()),
            (Field::Turbo, self.turbo.is_some()),
            (Field::Bar, self.bar.is_some()),
            (Field::Keyboard, self.keyboard.is_some()),
            (Field::Screen, self.screen.is_some()),
        ]
        .into_iter()
        .filter_map(|(field, used)| (used && !planned.contains(&field)).then_some(field))
        .collect();
        let mut lines = vec![];
        if failed > 0 {
            lines.push(tr::preset_partial().to_owned());
        }
        lines.push(format!("{} · {reason}", planned[failed].label()));
        for (label, group) in [
            (tr::preset_done(), &planned[..failed]),
            (tr::preset_unchanged(), unchanged.as_slice()),
            (tr::preset_not_attempted(), &planned[failed + 1..]),
        ] {
            if !group.is_empty() {
                let names = group
                    .iter()
                    .map(|f| f.label())
                    .collect::<Vec<_>>()
                    .join(", ");
                lines.push(format!("{label} · {names}"));
            }
        }
        lines.join("\n")
    }
}

impl Preset {
    fn prepare(&self, s: &State) -> Result<Vec<Action>, &'static str> {
        let p = self;
        let mut actions = vec![];
        if let Some(target) = p.xmg {
            let c = Controller::read();
            let r = c.reading().ok_or_else(tr::controller_missing)?;
            if e20::on_ac() != Some(true) {
                return Err(tr::ac_only());
            }
            if r.fan != Fan::Auto
                || !r.writable
                || e20::current_estimate(Some(true)) != Some(r.mode)
            {
                return Err(tr::xmg_changed());
            }
            if target != r.mode {
                actions.push(Action::Xmg(Request::Profile(target), r.mode));
            }
        }
        if let Some(v) = p.linux.as_deref() {
            actions.push(Action::Mode(linux_profile(v)?))
        }
        if let Some(v) = p.turbo {
            let prev = s.turbo.ok_or_else(tr::turbo_unsupported)?;
            if v != prev {
                actions.push(Action::Turbo(v, prev))
            }
        }
        if let Some(v) = p.bar {
            allow_bar(false)?;
            if s.lightbar != Some(v) {
                actions.push(Action::Lightbar(v))
            }
        }
        if let Some(v) = p.keyboard {
            if v > 0 {
                actions.push(Action::Keys(v))
            } else if s.ite_on || s.ite_level.is_none() {
                actions.push(Action::Power(false))
            }
        }
        if let Some(v) = p.screen {
            actions.push(Action::Display(v))
        }
        for a in &actions {
            if !matches!(a, Action::Xmg(..) | Action::Turbo(..) | Action::Lightbar(_))
                && !a.permitted(s)
            {
                return Err(tr::command_missing());
            }
        }
        Ok(actions)
    }

    fn perform(
        &self,
        actions: &[Action],
        mut execute: impl FnMut(&Action) -> Result<(), &'static str>,
    ) -> Applied {
        // An explicitly selected profile already active is still a manual choice.
        let mut manual =
            self.xmg.is_some() && !actions.iter().any(|a| matches!(a, Action::Xmg(..)));
        for (i, action) in actions.iter().enumerate() {
            if let Err(e) = execute(action) {
                return Applied {
                    manual,
                    result: Err(self.failure(actions, i, e)),
                };
            }
            manual |= matches!(action, Action::Mode(_) | Action::Xmg(..));
        }
        Applied {
            manual,
            result: Ok(()),
        }
    }

    pub fn apply(
        &self,
        queue: &super::queue::Queue,
        screen_revision: u64,
    ) -> Result<Applied, &'static str> {
        let state = State::read();
        let actions = self.prepare(&state)?;
        if state.ite_on {
            queue.observe_light(state.ite_level);
        }
        let applied = self.perform(&actions, |a| {
            match a {
                Action::Xmg(req, prev) if self.linux.is_some() => e20::apply_paired(*req, *prev),
                Action::Mode(target) => crate::platform::apply_profile_if(target, &state.active),
                Action::Display(level) => queue
                    .display
                    .if_current(screen_revision, || super::screen::final_level(*level)),
                _ => a.apply(false),
            }?;
            match a {
                Action::Xmg(Request::Profile(target), prev) => {
                    queue.scheduler.switched(*prev, *target)
                }
                Action::Keys(level) => {
                    queue.light.confirmed(a);
                    queue.observe_light(Some(*level));
                }
                Action::Power(false) => queue.light.confirmed(a),
                _ => {}
            }
            Ok(())
        });
        if applied.result.is_ok() && self.keyboard == Some(0) {
            queue.light.confirmed(&Action::Power(false));
        }
        Ok(applied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_and_unique() {
        let mut p:Preset=serde_json::from_str(r#"{"name":"Studio","xmg":"Balanced","keyboard":0,"turbo":4500,"screen":5,"linux":"power-saver"}"#).unwrap();
        assert!(valid(std::slice::from_ref(&p)));
        assert!(!valid(&[p.clone(), p.clone()]));
        p.keyboard = Some(51);
        assert!(!valid(std::slice::from_ref(&p)));
        p.keyboard = None;
        p.linux = Some("unknown".into());
        assert!(!valid(&[p]));
    }
    fn screen() -> Preset {
        serde_json::from_str(r#"{"name":"Studio","screen":52}"#).unwrap()
    }
    #[test]
    fn current_id_survives_deletion_and_old_edits_never_overwrite_another_profile() {
        let legacy = br#"[{"name":"A","keyboard":0},{"name":"B","linux":"balanced"}]"#;
        let old = config::revision(Some(legacy));
        let list = current(&old, Some(legacy))
            .unwrap()
            .edit(Some(1), None)
            .unwrap();
        assert_eq!(list.items[0].id, 2);
        let list = list.edit(None, Some(screen())).unwrap();
        assert_eq!(list.items[1].id, 3);
        let bytes = serde_json::to_vec(&list).unwrap();
        assert!(current(&old, Some(&bytes)).is_err());
        assert_eq!(List::decode(Some(&bytes)).unwrap(), list);
        assert!(list.edit(Some(1), Some(screen())).is_err());
        assert!(List::decode(Some(b"{bad")).is_err());
    }
    #[test]
    fn no_reused_ids_invalid_fields_or_twenty_fifth_preset() {
        let mut list = List::decode(None).unwrap();
        for n in 0..24 {
            list = list
                .edit(
                    None,
                    Some(Preset {
                        name: n.to_string(),
                        ..screen()
                    }),
                )
                .unwrap();
        }
        assert!(list.clone().edit(None, Some(screen())).is_err());
        list.items[1].id = list.items[0].id;
        assert!(list.validate().is_err());
        for v in [0, 4, 101, 255] {
            assert!(!valid(&[Preset {
                screen: Some(v),
                ..screen()
            }]));
        }
    }
    #[test]
    fn preset_without_power_choice_does_not_cancel_automatic() {
        for n in 0..3 {
            let p = screen();
            let a = [Action::Keys(32), Action::Display(52)];
            let mut k = 0;
            let outcome = p.perform(&a, |_| {
                k += 1;
                if k == n {
                    Err("device")
                } else {
                    Ok(())
                }
            });
            assert!(!outcome.manual);
            assert_eq!(
                outcome.result,
                match n {
                    0 => Ok(()),
                    1 => Err(format!(
                        "{} · device\n{} · {}",
                        tr::keyboard(),
                        tr::preset_not_attempted(),
                        tr::screen()
                    )),
                    _ => Err(format!(
                        "{}\n{} · device\n{} · {}",
                        tr::preset_partial(),
                        tr::screen(),
                        tr::preset_done(),
                        tr::keyboard()
                    )),
                }
            );
        }
    }
    #[test]
    fn failed_first_command_is_different_from_a_confirmed_profile_followed_by_an_error() {
        let p = Preset {
            xmg: Some(Mode::Balanced),
            ..screen()
        };
        let ops = [
            Action::Xmg(Request::Profile(Mode::Balanced), Mode::Enthusiast),
            Action::Display(30),
        ];
        let denied = p.perform(&ops, |_| Err("denied"));
        assert!(!denied.manual);
        let mut called = vec![];
        let partial = p.perform(&ops, |a| {
            called.push(matches!(a, Action::Xmg(..)));
            if called.len() == 2 {
                Err("error")
            } else {
                Ok(())
            }
        });
        assert_eq!(called, [true, false]);
        assert!(partial.manual);
        assert_eq!(
            partial.result,
            Err(format!(
                "{}\n{} · error\n{} · {}",
                tr::preset_partial(),
                tr::screen(),
                tr::preset_done(),
                tr::hardware_profile()
            ))
        );
        assert!(p.perform(&[], |_| unreachable!()).manual);
    }

    #[test]
    fn each_failed_step_names_the_correct_fields_and_stops_the_sequence() {
        let p = Preset {
            name: "Edit".into(),
            xmg: Some(Mode::Balanced),
            linux: Some("performance".into()),
            turbo: Some(4500),
            bar: Some(true),
            keyboard: Some(36),
            screen: Some(64),
        };
        let actions = [
            Action::Xmg(Request::Profile(Mode::Balanced), Mode::Enthusiast),
            Action::Mode("performance"),
            Action::Turbo(4500, 4000),
            Action::Lightbar(true),
            Action::Keys(36),
            Action::Display(64),
        ];
        let names = [
            tr::hardware_profile(),
            tr::linux_profile(),
            "Turbo Boost",
            tr::bar(),
            tr::keyboard(),
            tr::screen(),
        ];
        for i in 0..actions.len() {
            let mut calls = 0;
            let out = p.perform(&actions, |_| {
                calls += 1;
                if calls == i + 1 {
                    Err("rejected")
                } else {
                    Ok(())
                }
            });
            assert_eq!(calls, i + 1);
            assert_eq!(out.manual, i > 0);
            let text = out.result.unwrap_err();
            assert!(text.contains(&format!("{} · rejected", names[i])));
            assert!(!text.contains(tr::preset_unchanged()));
            if i > 0 {
                assert!(text.contains(&format!(
                    "{} · {}",
                    tr::preset_done(),
                    names[..i].join(", ")
                )));
            } else {
                assert!(!text.contains(tr::preset_done()));
            }
            if i + 1 < names.len() {
                assert!(text.contains(&format!(
                    "{} · {}",
                    tr::preset_not_attempted(),
                    names[i + 1..].join(", ")
                )));
            } else {
                assert!(!text.contains(tr::preset_not_attempted()));
            }
        }
        let error = p
            .perform(&actions[4..], |_| Err("readback"))
            .result
            .unwrap_err();
        assert!(error.contains(&format!(
            "{} · {}",
            tr::preset_unchanged(),
            names[..4].join(", ")
        )));
        assert!(!error.contains(tr::preset_done()));
    }
}
