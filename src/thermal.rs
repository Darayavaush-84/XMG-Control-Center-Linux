//! Package temperature and hardware counters. The visible window samples short
//! peaks separately. Automatic switching reuses them or reads on demand.
use crate::{metrics::uptime, platform::read_trim};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

pub(crate) const WINDOW: Duration = Duration::from_secs(60);
pub(crate) const AVERAGE_WINDOW: Duration = Duration::from_secs(5);
const STALE: Duration = Duration::from_secs(2);
const PERIOD: Duration = Duration::from_millis(150);
const COUNTERS: &str = "/sys/devices/system/cpu/cpu0/thermal_throttle";

#[derive(Clone, Copy, Default, Debug)]
pub struct Summary {
    pub current: Option<f32>,
    pub average_5s: Option<f32>,
    pub peak: Option<f32>,
    pub events: Option<u64>,
    pub throttle_ms: Option<u64>,
    pub window_ms: Option<u64>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Point {
    pub time: Duration,
    pub temperature: Option<f32>,
    pub counter: Option<u64>,
    pub total_ms: Option<u64>,
}

fn temperature(value: Option<&str>) -> Option<f32> {
    let v = value?.parse::<u32>().ok()?;
    (1_000..=125_000).contains(&v).then_some(v as f32 / 1000.0)
}

fn sensor_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(zones) = std::fs::read_dir("/sys/class/thermal") {
        if let Some(path) = zones
            .flatten()
            .map(|e| e.path())
            .find(|p| read_trim(&p.join("type")).as_deref() == Some("x86_pkg_temp"))
        {
            paths.push(path.join("temp"));
        }
    }
    if let Ok(chips) = std::fs::read_dir("/sys/class/hwmon") {
        if let Some(path) = chips.flatten().map(|e| e.path()).find(|p| {
            matches!(
                read_trim(&p.join("name")).as_deref(),
                Some("coretemp" | "k10temp" | "zenpower")
            )
        }) {
            paths.push(path.join("temp1_input"));
        }
    }
    paths
}

#[derive(Default)]
struct Sensors {
    paths: Vec<PathBuf>,
    scan: Option<Duration>,
}
impl Sensors {
    fn read(
        &mut self,
        time: Duration,
        discover: impl FnOnce() -> Vec<PathBuf>,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Option<f32> {
        // Drivers may appear after login or be reloaded across suspend.
        let retry = Duration::from_secs(if self.paths.is_empty() { 5 } else { 60 });
        if self
            .scan
            .and_then(|t| time.checked_sub(t))
            .is_none_or(|age| age >= retry)
        {
            self.paths = discover();
            self.scan = Some(time);
        }
        let value = self
            .paths
            .iter()
            .find_map(|p| temperature(read(p).as_deref()));
        if value.is_none() {
            self.paths.clear();
        }
        value
    }
}

fn sample(time: Duration) -> Point {
    static SENSORS: Mutex<Sensors> = Mutex::new(Sensors {
        paths: Vec::new(),
        scan: None,
    });
    let temperature = SENSORS
        .lock()
        .ok()
        .and_then(|mut s| s.read(time, sensor_paths, read_trim));
    let counter = |file: &str| read_trim(&Path::new(COUNTERS).join(file))?.parse().ok();
    Point {
        time,
        temperature,
        counter: counter("package_throttle_count"),
        total_ms: counter("package_throttle_total_time_ms"),
    }
}

#[derive(Default)]
struct Window(VecDeque<Point>);
impl Window {
    fn push(&mut self, point: Point) {
        if let Some(last) = self.0.back() {
            let reset = point.counter.is_some_and(|n| {
                self.0
                    .iter()
                    .rev()
                    .find_map(|p| p.counter)
                    .is_some_and(|old| n < old)
            }) || point.total_ms.is_some_and(|n| {
                self.0
                    .iter()
                    .rev()
                    .find_map(|p| p.total_ms)
                    .is_some_and(|old| n < old)
            });
            if reset
                || point
                    .time
                    .checked_sub(last.time)
                    .is_none_or(|age| age > STALE)
            {
                self.0.clear();
            }
        }
        self.0.push_back(point);
        while self
            .0
            .front()
            .is_some_and(|p| point.time.saturating_sub(p.time) > WINDOW)
        {
            self.0.pop_front();
        }
    }

    fn summary(&self, now: Duration) -> Summary {
        let Some(last) = self
            .0
            .back()
            .filter(|v| now.checked_sub(v.time).is_some_and(|age| age <= STALE))
        else {
            return Summary::default();
        };
        let valid = self
            .0
            .iter()
            .filter(|v| now.saturating_sub(v.time) <= WINDOW);
        let first = valid.clone().find_map(|v| v.counter);
        let events = last
            .counter
            .zip(first)
            .and_then(|(end, begin)| end.checked_sub(begin));
        // The duration is a separate package counter. It can change without
        // another event increment. Never infer milliseconds from an event count.
        let elapsed = valid
            .clone()
            .find_map(|v| {
                let start = v.total_ms?;
                Some((v.time, start))
            })
            .filter(|(t, _)| *t < last.time)
            .and_then(|(t, start)| {
                Some((
                    last.total_ms?.checked_sub(start)?,
                    (last.time - t).as_millis() as u64,
                ))
            });
        let average_5s = last.temperature.and_then(|_| {
            let (sum, count) = valid
                .clone()
                .filter(|p| now.saturating_sub(p.time) < AVERAGE_WINDOW)
                .filter_map(|p| p.temperature)
                .fold((0.0, 0u32), |(sum, n), v| (sum + v, n + 1));
            (count > 0).then(|| sum / count as f32)
        });
        let peak = valid.filter_map(|point| point.temperature).reduce(f32::max);
        Summary {
            current: last.temperature,
            average_5s,
            peak,
            events,
            throttle_ms: elapsed.map(|v| v.0),
            window_ms: elapsed.map(|v| v.1),
        }
    }
}

static VISIBLE: Mutex<Weak<Mutex<Window>>> = Mutex::new(Weak::new());

pub(crate) fn latest(now: Duration) -> Point {
    let point = VISIBLE
        .lock()
        .ok()
        .and_then(|slot| slot.upgrade())
        .and_then(|slot| slot.lock().ok()?.0.back().copied());
    point
        .filter(|p| now.checked_sub(p.time).is_some_and(|age| age <= PERIOD * 2))
        .unwrap_or_else(|| sample(now))
}

pub struct Watch(Arc<Mutex<Window>>);
impl Watch {
    pub fn start() -> Option<Self> {
        let mut visible = VISIBLE.lock().ok()?;
        if let Some(slot) = visible.upgrade() {
            return Some(Self(slot));
        }
        let mut initial = Window::default();
        initial.push(sample(uptime()?));
        let slot = Arc::new(Mutex::new(initial));
        let weak = Arc::downgrade(&slot);
        *visible = weak.clone();
        std::thread::Builder::new()
            .name("xmg-temperature".into())
            .spawn(move || loop {
                std::thread::sleep(PERIOD);
                let Some(state) = weak.upgrade() else { break };
                let Some(now) = uptime() else { continue };
                let point = sample(now);
                let Ok(mut window) = state.lock() else { break };
                window.push(point);
            })
            .ok()?;
        Some(Self(slot))
    }

    pub fn summary(&self) -> Summary {
        self.0
            .lock()
            .ok()
            .and_then(|w| Some(w.summary(uptime()?)))
            .unwrap_or_default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_valid_millidegrees() {
        for value in [None, Some("0"), Some("wrong"), Some("-400"), Some("999000")] {
            assert_eq!(temperature(value), None);
        }
        assert_eq!(temperature(Some("87000")), Some(87.0));
    }
    #[test]
    fn transient_peak_does_not_replace_current_or_infer_events() {
        let start = Duration::ZERO;
        let mut w = Window::default();
        for n in 0..=60 {
            w.push(Point {
                time: start + Duration::from_secs(n),
                temperature: Some(if n == 0 { 87.0 } else { 48.0 }),
                counter: Some(642),
                total_ms: None,
            });
        }
        let v = w.summary(start + WINDOW);
        assert_eq!(v.peak, Some(87.0));
        assert_eq!(v.current, Some(48.0));
        assert_eq!(v.events, Some(0));
        let end = start + WINDOW + PERIOD;
        w.push(Point {
            time: end,
            temperature: Some(47.0),
            counter: Some(644),
            total_ms: None,
        });
        let v = w.summary(end);
        assert_eq!(v.peak, Some(48.0));
        assert_eq!(v.events, Some(2));
    }
    #[test]
    fn overview_uses_only_valid_samples_inside_the_last_five_seconds() {
        let start = Duration::ZERO;
        let mut w = Window::default();
        for (i, temp) in [Some(92.), Some(50.), None, Some(90.), Some(50.), Some(50.)]
            .into_iter()
            .enumerate()
        {
            w.push(Point {
                time: start + Duration::from_secs(i as u64),
                temperature: temp,
                counter: Some(10 + i as u64),
                total_ms: None,
            });
            if i == 1 {
                assert_eq!(
                    w.summary(start + Duration::from_secs(1)).average_5s,
                    Some(71.)
                );
            }
        }
        let v = w.summary(start + AVERAGE_WINDOW);
        assert_eq!(v.average_5s, Some(60.));
        assert_eq!(v.current, Some(50.));
        assert_eq!(v.peak, Some(92.));
        assert_eq!(v.events, Some(5));
        assert_eq!(
            w.summary(start + AVERAGE_WINDOW + STALE + PERIOD)
                .average_5s,
            None
        );
    }

    #[test]
    fn short_spike_stays_in_peak_but_is_smoothed_on_overview() {
        let start = Duration::ZERO;
        let mut w = Window::default();
        for n in 0..34 {
            w.push(Point {
                time: start + PERIOD * n,
                temperature: Some(if n == 33 { 84. } else { 50. }),
                counter: Some(9),
                total_ms: None,
            });
        }
        let summary = w.summary(start + PERIOD * 33);
        assert_eq!(summary.current, Some(84.));
        assert_eq!(summary.average_5s, Some(51.));
        assert_eq!(summary.peak, Some(84.));
        assert_eq!(summary.events, Some(0));
    }

    #[test]
    fn no_stale_data_after_a_gap_or_counter_reset() {
        let t = Duration::ZERO;
        let mut w = Window::default();
        w.push(Point {
            time: t,
            temperature: Some(93.0),
            counter: Some(900),
            total_ms: None,
        });
        assert!(w.summary(t + STALE + PERIOD).peak.is_none());
        let next = t + STALE + PERIOD;
        w.push(Point {
            time: next,
            temperature: Some(50.0),
            counter: Some(903),
            total_ms: None,
        });
        assert_eq!(w.summary(next).peak, Some(50.0));
        assert_eq!(w.summary(next).average_5s, Some(50.0));
        assert_eq!(w.summary(next).events, Some(0));
        w.push(Point {
            time: next + PERIOD,
            temperature: Some(45.0),
            counter: Some(1),
            total_ms: None,
        });
        assert_eq!(w.summary(next + PERIOD).events, Some(0));
        assert_eq!(w.summary(next + PERIOD).average_5s, Some(45.0));
        w.push(Point {
            time: next + PERIOD * 2,
            temperature: None,
            counter: None,
            total_ms: None,
        });
        let v = w.summary(next + PERIOD * 2);
        assert!(v.current.is_none() && v.events.is_none() && v.average_5s.is_none());
    }

    #[test]
    fn elapsed_throttle_is_independent_from_event_count_missing_or_reset() {
        let mut window = Window::default();
        let reading = |ms, counter, total_ms| Point {
            time: Duration::from_millis(ms),
            temperature: Some(51.),
            counter,
            total_ms,
        };
        window.push(reading(0, Some(8), Some(91)));
        let view = |w: &Window, ms| w.summary(Duration::from_millis(ms));
        assert_eq!(view(&window, 0).throttle_ms, None);
        window.push(reading(275, Some(8), Some(112)));
        assert_eq!(view(&window, 275).events, Some(0));
        assert_eq!(view(&window, 275).throttle_ms, Some(21));
        assert_eq!(view(&window, 275).window_ms, Some(275));
        window.push(reading(500, Some(9), None));
        assert_eq!(view(&window, 500).throttle_ms, None);
        assert_eq!(view(&window, 500).window_ms, None);
        window.push(reading(900, None, Some(180)));
        assert_eq!(view(&window, 900).events, None);
        assert_eq!(view(&window, 900).throttle_ms, Some(89));
        window.push(reading(1000, Some(10), Some(1)));
        assert_eq!(view(&window, 1000).throttle_ms, None);
        window.push(reading(1, Some(10), Some(2)));
        assert_eq!(view(&window, 1).throttle_ms, None);
        assert_eq!(view(&window, 0).current, None);
    }

    #[test]
    fn a_sensor_missing_at_log_in_can_reappear_without_restarting() {
        let mut sensors = Sensors::default();
        let t = Duration::from_secs;
        let paths = || vec![PathBuf::from("zone"), PathBuf::from("core")];
        assert_eq!(sensors.read(t(0), Vec::new, |_| panic!()), None);
        assert_eq!(sensors.read(t(1), || panic!(), |_| panic!()), None);
        assert_eq!(
            sensors.read(t(5), paths, |p| (p == Path::new("core"))
                .then(|| "51000".into())),
            Some(51.)
        );
        assert_eq!(sensors.read(t(6), || panic!(), |_| Some("0".into())), None);
        assert_eq!(
            sensors.read(t(10), paths, |_| Some("69000".into())),
            Some(69.)
        );
    }

    #[test]
    fn intermittent_counter_read_does_not_hide_a_reset() {
        let mut w = Window::default();
        for (n, total) in [Some(1_000), None, Some(3), Some(8)]
            .into_iter()
            .enumerate()
        {
            w.push(Point {
                time: Duration::from_secs(n as u64),
                total_ms: total,
                ..Default::default()
            });
        }
        let value = w.summary(Duration::from_secs(3));
        assert_eq!(value.throttle_ms, Some(5));
        assert_eq!(value.window_ms, Some(1000));
    }
}
