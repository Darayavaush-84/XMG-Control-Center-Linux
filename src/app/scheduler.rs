//! One EC writer and bounded waiting slots. A manual request revokes a
//! background proposal even while its readings are still in flight.
use std::sync::{Condvar, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Priority {
    Recovery,
    Exit,
    Manual,
    Action,
    Background,
}

#[derive(Default)]
struct Slots {
    running: Option<Priority>,
    waiting: [Option<u64>; 4],
    serial: u64,
    closing: bool,
    last_switch: Option<(crate::e20::Mode, crate::e20::Mode)>,
}

#[derive(Default)]
pub(super) struct Scheduler {
    state: Mutex<Slots>,
    ready: Condvar,
}

pub(super) struct Permit<'a> {
    scheduler: &'a Scheduler,
    serial: u64,
    pub previous_switch: Option<(crate::e20::Mode, crate::e20::Mode)>,
}

impl Scheduler {
    pub fn background(&self) -> Option<Permit<'_>> {
        let mut s = self.state.lock().ok()?;
        if s.closing || s.running.is_some() || s.waiting.iter().any(Option::is_some) {
            return None;
        }
        s.running = Some(Priority::Background);
        s.last_switch = None;
        Some(Permit {
            scheduler: self,
            serial: s.serial,
            previous_switch: None,
        })
    }

    pub fn reserve(&self, kind: Priority) -> Option<Permit<'_>> {
        use Priority::*;
        if kind == Background {
            return self.background();
        }
        let mut s = self.state.lock().ok()?;
        let i = kind as usize;
        if s.closing || (kind != Manual && (s.running == Some(kind) || s.waiting[i].is_some())) {
            return None;
        }
        if kind == Exit {
            s.closing = true;
        }
        let queued_behind_change = matches!(s.running, Some(Background | Manual));
        s.serial = s.serial.wrapping_add(1);
        let id = s.serial;
        s.waiting[i] = Some(id);
        self.ready.notify_all();
        loop {
            if s.waiting[i] != Some(id) {
                return None;
            }
            if s.closing && i > Exit as usize {
                s.waiting[i] = None;
                self.ready.notify_all();
                return None;
            }
            if s.running.is_none() && s.waiting[..i].iter().all(Option::is_none) {
                s.waiting[i] = None;
                s.running = Some(kind);
                let previous_switch = if kind == Manual {
                    let prior = s.last_switch.take();
                    if queued_behind_change {
                        prior
                    } else {
                        None
                    }
                } else {
                    None
                };
                return Some(Permit {
                    scheduler: self,
                    serial: id,
                    previous_switch,
                });
            }
            s = self.ready.wait(s).ok()?;
        }
    }
}

impl Permit<'_> {
    pub fn current(&self) -> bool {
        self.scheduler
            .state
            .lock()
            .is_ok_and(|s| s.serial == self.serial && !s.closing)
    }
    pub fn switched(&self, from: crate::e20::Mode, to: crate::e20::Mode) {
        self.scheduler.switched(from, to);
    }
}
impl Scheduler {
    pub fn switched(&self, from: crate::e20::Mode, to: crate::e20::Mode) {
        if let Ok(mut s) = self.state.lock() {
            s.last_switch = Some((from, to));
        }
    }
}
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.scheduler.state.lock() {
            s.running = None;
            self.scheduler.ready.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc::channel,
        thread,
        time::{Duration, Instant},
    };
    use Priority::*;
    fn queued(q: &Scheduler, n: u64) {
        let start = Instant::now();
        while q.state.lock().unwrap().serial < n {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "command failed to enter queue"
            );
            thread::yield_now()
        }
    }
    #[test]
    fn stop_preempts_manual_and_oldest_manual_request_is_invalidated() {
        for _ in 0..50 {
            let q = Scheduler::default();
            let active = q.background().unwrap();
            let (tx, rx) = channel();
            thread::scope(|scope| {
                for (i, p) in [Manual, Action, Manual, Recovery].into_iter().enumerate() {
                    let tx = tx.clone();
                    let q = &q;
                    scope.spawn(move || {
                        if let Some(_p) = q.reserve(p) {
                            tx.send(i).unwrap();
                        }
                    });
                    queued(q, (i + 1) as u64);
                }
                assert!(!active.current());
                assert!(q.background().is_none());
                drop(active);
            });
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), [3, 2, 1]);
            assert!(q.background().is_some());
        }
    }
    #[test]
    fn exit_blocks_late_proposals_and_duplicate_privileged_attempts() {
        let q = Scheduler::default();
        let write = q.reserve(Action).unwrap();
        assert!(q.reserve(Action).is_none());
        assert!(q.background().is_none());
        drop(write);
        let stop = q.reserve(Recovery).unwrap();
        assert!(q.reserve(Recovery).is_none());
        drop(stop);
        drop(q.reserve(Exit).unwrap());
        assert!(q.reserve(Manual).is_none());
        assert!(q.background().is_none());
    }
    #[test]
    fn manual_command_waiting_on_an_already_sent_transition_gets_the_confirmed_pair() {
        use crate::e20::Mode::*;
        let q = Scheduler::default();
        let auto = q.background().unwrap();
        thread::scope(|scope| {
            let task = scope.spawn(|| q.reserve(Manual).unwrap().previous_switch);
            queued(&q, 1);
            auto.switched(Balanced, Enthusiast);
            drop(auto);
            assert_eq!(task.join().unwrap(), Some((Balanced, Enthusiast)));
        });
        assert!(q.reserve(Manual).unwrap().previous_switch.is_none());
    }

    #[test]
    fn only_a_waiting_manual_request_may_follow_a_confirmed_manual_transition() {
        use crate::e20::Mode::*;
        for confirmed in [true, false] {
            let q = Scheduler::default();
            let first = q.reserve(Manual).unwrap();
            thread::scope(|scope| {
                let task = scope.spawn(|| q.reserve(Manual).unwrap().previous_switch);
                queued(&q, 2);
                if confirmed {
                    first.switched(Balanced, Enthusiast);
                }
                drop(first);
                assert_eq!(
                    task.join().unwrap(),
                    confirmed.then_some((Balanced, Enthusiast))
                );
            });
            assert!(q.reserve(Manual).unwrap().previous_switch.is_none());
        }
    }
}
