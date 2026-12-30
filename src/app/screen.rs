//! The panel has an independent executor. A preset may spend seconds awaiting
//! a profile confirmation, so it must carry the screen revision from admission.
use crate::{
    i18n as tr,
    platform::{Action, State},
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Screen {
    closed: Mutex<bool>,
    revision: AtomicU64,
}

impl Screen {
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
    pub fn manual<T>(
        &self,
        apply: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let id = self.revision.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.if_current(id, apply)
    }
    pub fn if_current<T>(
        &self,
        expected: u64,
        apply: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let closed = self.closed.lock().map_err(|_| tr::wait())?;
        if *closed || expected != self.revision() {
            return Err(tr::state_changed());
        }
        apply()
    }
    pub fn drain(&self) -> Result<(), &'static str> {
        *self.closed.lock().map_err(|_| tr::wait())? = true;
        Ok(())
    }
}

fn verify(target: u8, mut read: impl FnMut() -> Option<u8>, mut pause: impl FnMut()) -> bool {
    let start = Instant::now();
    for i in 0..3 {
        if i > 0 {
            if start.elapsed() > Duration::from_millis(450) {
                return false;
            }
            pause();
        }
        match read() {
            Some(percent) if percent == target => return true,
            None => return false,
            _ => {}
        }
    }
    false
}

pub(super) fn final_level(target: u8) -> Result<(), &'static str> {
    Action::Display(target).apply(false)?;
    if verify(
        target,
        || {
            let mut s = State::default();
            s.read_screen();
            s.screen.map(|v| v.percent)
        },
        || std::thread::sleep(Duration::from_millis(50)),
    ) {
        Ok(())
    } else {
        Err(tr::no_confirmation())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_preset_cannot_overwrite_a_newer_screen_choice() {
        use std::{
            sync::{atomic::AtomicU8, Barrier},
            thread,
        };
        for _ in 0..50 {
            let display = Screen::default();
            let level = AtomicU8::new(45);
            let block = Barrier::new(2);
            thread::scope(|scope| {
                let preset = scope.spawn(|| {
                    let id = display.revision();
                    block.wait();
                    block.wait();
                    display.if_current(id, || {
                        level.store(22, Ordering::Release);
                        Ok(())
                    })
                });
                block.wait();
                display
                    .manual(|| {
                        level.store(88, Ordering::Release);
                        Ok(())
                    })
                    .unwrap();
                block.wait();
                assert_eq!(preset.join().unwrap(), Err(tr::state_changed()));
            });
            assert_eq!(level.load(Ordering::Acquire), 88);
        }
    }
    #[test]
    fn reject_missing_or_unconfirmed_final_readback_without_a_second_write() {
        for (samples, success, expected) in [
            ([None, Some(72), None], false, 1),
            ([Some(22), Some(25), Some(72)], true, 3),
            ([Some(72), None, None], true, 1),
            ([Some(25); 3], false, 3),
        ] {
            let mut reads = 0;
            assert_eq!(
                verify(
                    72,
                    || {
                        reads += 1;
                        samples[reads - 1]
                    },
                    || {}
                ),
                success
            );
            assert_eq!(reads, expected);
        }
    }

    #[test]
    fn closing_the_session_blocks_late_display_requests() {
        let d = Screen::default();
        d.manual(|| Ok(())).unwrap();
        d.drain().unwrap();
        assert!(d.manual::<()>(|| panic!("after exit")).is_err());
        assert!(d
            .if_current::<()>(d.revision(), || panic!("after exit"))
            .is_err());
    }
}
