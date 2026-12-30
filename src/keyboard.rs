//! Only the confirmed keyboard style can accompany a saved brightness.
//! A report from the ITE does not include per-key colors.
use crate::platform::{Action, State};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Keyboard {
    Level(u8),
    Uniform([u8; 3], u8),
    Effect {
        mode: u8,
        level: u8,
        speed: u8,
        color: u8,
        direction: u8,
    },
}
impl Keyboard {
    pub(crate) fn level(&self) -> u8 {
        match *self {
            Self::Level(n) | Self::Uniform(_, n) | Self::Effect { level: n, .. } => n,
        }
    }

    pub(crate) fn with_level(self, n: u8) -> Self {
        match self {
            Self::Uniform(rgb, _) => Self::Uniform(rgb, n),
            Self::Effect {
                mode,
                speed,
                color,
                direction,
                ..
            } => Self::Effect {
                mode,
                level: n,
                speed,
                color,
                direction,
            },
            Self::Level(_) => Self::Level(n),
        }
    }
    pub(crate) fn action(&self) -> Action {
        match *self {
            Self::Level(0) => Action::Power(false),
            Self::Level(n) => Action::Keys(n),
            Self::Uniform(rgb, n) => Action::Color(rgb, n),
            Self::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            } => Action::Effect {
                mode,
                level,
                speed,
                color,
                direction,
            },
        }
    }
    pub(crate) fn capture(s: &State, previous: Option<Self>) -> Option<Self> {
        let level = s.ite_level?;
        if level > 50 {
            return None;
        }
        if level == 0 || !s.ite_on {
            return Some(Self::Level(0));
        }
        // The ITE reports mode 51 but cannot read back individual RGB values.
        if s.ite_mode == Some(51) {
            return Some(match previous {
                Some(Self::Uniform(rgb, _)) => Self::Uniform(rgb, level),
                _ => Self::Level(level),
            });
        }
        if let (Some(mode), Some([speed, color, direction])) = (s.ite_mode, s.ite_effect) {
            let effect = Self::Effect {
                mode,
                level,
                speed: if mode == 5 { 0 } else { speed },
                color: if matches!(mode, 3 | 5 | 9) { 0 } else { color },
                direction: if mode == 3 { direction } else { 0 },
            };
            if effect.action().permitted(s) {
                return Some(effect);
            }
        }
        Some(Self::Level(level))
    }
}
