//! Demand-driven signals shared by the automatic policy and the window.
//! Only raw frames are shared. Each consumer owns its own measurement interval.
use crate::{gpu, platform::read_trim, thermal};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

const CPU_CACHE: Duration = Duration::from_millis(250);
const MAX_GAP: Duration = Duration::from_secs(8);

// Unlike Instant on Linux, this clock includes suspend. A missing clock must
// never extend a decision or make an old sample look new after a resume.
pub(crate) fn uptime() -> Option<Duration> {
    let line = std::fs::read_to_string("/proc/uptime").ok()?;
    Duration::try_from_secs_f64(line.split_whitespace().next()?.parse().ok()?).ok()
}

#[derive(Clone, Copy, Default, Debug, serde::Serialize)]
pub(crate) struct Load {
    pub cpu: Option<u8>,
    pub thread: Option<u8>,
    pub mhz: Option<u32>,
    // Clock relative to the configured ceiling of the most occupied CPU.
    pub frequency: Option<u8>,
    pub cpu_w: Option<f32>,
    pub cpu_temp: Option<f32>,
    pub throttle_ms: Option<u64>,
    pub events: Option<u64>,
    pub gpu: Option<u8>,
    pub gpu_w: Option<f32>,
    pub gpu_limit_w: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_thermal: Option<bool>,
    pub gpu_asleep: bool,
}

#[derive(Default)]
pub(crate) struct Sample {
    pub load: Load,
    pub logical_cpus: Option<usize>,
    pub usage: Option<f32>,
    pub gpu: Option<gpu::Info>,
    pub power_average_5s: Option<f32>,
    pub power_peak: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
struct Ticks([u64; 8]);

impl Ticks {
    fn parse<'a>(fields: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut ticks = [0; 8];
        let mut count = 0;
        // Guest/guest_nice are already in user/nice. Never shift fields if a
        // counter is unavailable or malformed.
        for (i, value) in fields.take(8).enumerate() {
            ticks[i] = value.parse().ok()?;
            count += 1;
        }
        (count >= 4).then_some(Self(ticks))
    }

    fn usage(self, previous: Self) -> Option<f32> {
        let mut total = 0u64;
        let mut busy = 0u64;
        for (i, (a, b)) in self.0.into_iter().zip(previous.0).enumerate() {
            let delta = a.checked_sub(b)?;
            total = total.checked_add(delta)?;
            if i != 3 && i != 4 {
                busy = busy.checked_add(delta)?;
            }
        }
        (total != 0).then(|| (busy as f64 * 100.0 / total as f64) as f32)
    }
}

struct Cpu {
    total: Ticks,
    threads: BTreeMap<u32, Ticks>,
}
impl Cpu {
    fn parse(stat: &str) -> Option<Self> {
        let mut lines = stat.lines();
        let mut first = lines.next()?.split_ascii_whitespace();
        if first.next()? != "cpu" {
            return None;
        }
        let total = Ticks::parse(first)?;
        let mut threads = BTreeMap::new();
        for line in lines.take_while(|line| line.starts_with("cpu")) {
            let mut fields = line.split_ascii_whitespace();
            let id = fields.next()?.strip_prefix("cpu")?.parse::<u32>().ok()?;
            if threads.insert(id, Ticks::parse(fields)?).is_some() {
                return None;
            }
        }
        Some(Self { total, threads })
    }

    fn busiest(&self, prev: &Self) -> Option<(u32, u8)> {
        self.threads
            .iter()
            .filter_map(|(&id, ticks)| Some((id, ticks.usage(*prev.threads.get(&id)?)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, value)| (id, value as u8))
    }
}

#[derive(Default)]
struct Clocks {
    mean: Option<u32>,
    relative: BTreeMap<u32, u8>,
}

impl Clocks {
    fn read(cpu: &Cpu, read: impl Fn(u32, &str) -> Option<u32>) -> Self {
        let mut clocks = Self::default();
        let (mut khz, mut n) = (0u64, 0u64);
        for &id in cpu.threads.keys() {
            let valid = |v: &u32| (1_000..=20_000_000).contains(v);
            let Some(cur) = read(id, "scaling_cur_freq").filter(valid) else {
                continue;
            };
            khz += u64::from(cur);
            n += 1;
            if let Some(cap) = read(id, "scaling_max_freq").filter(valid) {
                clocks.relative.insert(id, (100 * cur / cap).min(100) as u8);
            }
        }
        clocks.mean = khz.checked_div(n * 1_000).map(|v| v as u32);
        clocks
    }
}

#[derive(Clone, Copy)]
struct Energy {
    uj: u64,
    range: u64,
}
impl Energy {
    fn read() -> Option<Self> {
        let path = Path::new("/sys/class/powercap/intel-rapl:0");
        if read_trim(&path.join("name"))? != "package-0" {
            return None;
        }
        let read = |file: &str| read_trim(&path.join(file))?.parse::<u64>().ok();
        Some(Self {
            range: read("max_energy_range_uj")?,
            uj: read("energy_uj")?,
        })
    }

    fn watts(self, previous: Self, elapsed: Duration) -> Option<f32> {
        if !(CPU_CACHE..=MAX_GAP).contains(&elapsed)
            || self.range == 0
            || previous.range != self.range
            || self.uj > self.range
            || previous.uj > self.range
        {
            return None;
        }
        // Reject resets and multi-wrap ambiguity. The E20 has a package
        // ceiling of 120 W. This generous sanity bound is not a power limit.
        let max_delta = elapsed.as_micros() as u64 * 300;
        if max_delta >= self.range / 2 {
            return None;
        }
        let delta = match self.uj.checked_sub(previous.uj) {
            Some(delta) => delta,
            None if previous.uj >= self.range - max_delta
                && self.uj > 0
                && self.uj <= max_delta =>
            {
                self.range - previous.uj + self.uj
            }
            None => return None,
        };
        (delta <= max_delta).then(|| (delta as f64 / elapsed.as_secs_f64() / 1e6) as f32)
    }
}

struct Frame {
    time: Duration,
    cpu: Option<Cpu>,
    clocks: Clocks,
    energy: Option<Energy>,
    thermal: thermal::Point,
}
impl Frame {
    fn read(time: Duration) -> Self {
        let energy = Energy::read();
        let cpu = std::fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|s| Cpu::parse(&s));
        let clocks = cpu
            .as_ref()
            .map(|cpu| {
                Clocks::read(cpu, |id, file| {
                    let path = format!("/sys/devices/system/cpu/cpu{id}/cpufreq/{file}");
                    read_trim(Path::new(&path))?.parse().ok()
                })
            })
            .unwrap_or_default();
        Self {
            time,
            cpu,
            clocks,
            energy,
            thermal: thermal::latest(time),
        }
    }

    fn delta(&self, prev: &Self, span: Duration, out: &mut Sample) {
        let load = &mut out.load;
        if let (Some(cpu), Some(old)) = (&self.cpu, &prev.cpu) {
            if cpu.threads.keys().eq(old.threads.keys()) {
                out.usage = cpu.total.usage(old.total);
                load.cpu = out.usage.map(|v| v as u8);
                if let Some((id, pct)) = cpu.busiest(old).filter(|_| load.cpu.is_some()) {
                    load.thread = Some(pct);
                    load.frequency = self.clocks.relative.get(&id).copied();
                }
            }
        }
        load.cpu_w = self.energy.and_then(|e| e.watts(prev.energy?, span));
        let delta = |a: Option<u64>, b: Option<u64>| a?.checked_sub(b?);
        load.throttle_ms = delta(self.thermal.total_ms, prev.thermal.total_ms);
        load.events = delta(self.thermal.counter, prev.thermal.counter);
    }
}

// CPU watts describe an interval. GPU watts and temperature are observations.
// Clip interval contributions at the window boundary and count point samples
// once each. Missing values break continuity rather than becoming zero.
#[derive(Default)]
pub(crate) struct Series(VecDeque<(Duration, Duration, f32)>);
impl Series {
    pub(crate) fn push(
        &mut self,
        time: Duration,
        span: Duration,
        value: Option<f32>,
    ) -> (Option<f32>, Option<f32>) {
        let Some(value) = value.filter(|v| v.is_finite()) else {
            self.0.clear();
            return (None, None);
        };
        if self.0.back().is_some_and(|(t, ..)| {
            time.checked_sub(*t)
                .is_none_or(|d| d.is_zero() || d > MAX_GAP)
        }) {
            self.0.clear();
        }
        self.0.push_back((time, span, value));
        while self.0.front().is_some_and(|v| time - v.0 > thermal::WINDOW) {
            self.0.pop_front();
        }
        let (mut sum, mut weight, mut peak) = (0.0, 0.0, value);
        for &(t, width, v) in &self.0 {
            peak = peak.max(v);
            let age = time - t;
            if age < thermal::AVERAGE_WINDOW {
                let w = if width.is_zero() {
                    1.0
                } else {
                    width.min(thermal::AVERAGE_WINDOW - age).as_secs_f32()
                };
                sum += w * v;
                weight += w;
            }
        }
        (Some(sum / weight), Some(peak))
    }
}

#[derive(Default)]
struct Source {
    frame: Mutex<Option<Arc<Frame>>>,
    gpu: Mutex<gpu::Reader>,
}

impl Source {
    fn shared() -> Arc<Self> {
        static LIVE: Mutex<Weak<Source>> = Mutex::new(Weak::new());
        let mut weak = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = weak.upgrade() {
            return active;
        }
        let source = Arc::new(Self::default());
        *weak = Arc::downgrade(&source);
        source
    }
    fn frame(&self) -> Option<Arc<Frame>> {
        let mut cache = self.frame.lock().ok()?;
        let now = uptime()?;
        if let Some(frame) = cache
            .as_ref()
            .filter(|v| now.checked_sub(v.time).is_some_and(|d| d < CPU_CACHE))
        {
            return Some(Arc::clone(frame));
        }
        let frame = Arc::new(Frame::read(now));
        *cache = Some(Arc::clone(&frame));
        Some(frame)
    }
}

#[derive(Default)]
pub(crate) struct Meter {
    source: Option<Arc<Source>>,
    previous: Option<Arc<Frame>>,
    power: Series,
}
impl Meter {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn sample(&mut self) -> Load {
        self.view().load
    }
    // Timestamp of the frame used for the load delta, including when another
    // consumer acquired it first. Command readiness is timed independently.
    pub fn measured_at_ms(&self) -> Option<u64> {
        self.previous.as_ref()?.time.as_millis().try_into().ok()
    }
    pub(crate) fn view(&mut self) -> Sample {
        let source = self.source.get_or_insert_with(Source::shared);
        let Some(frame) = source.frame() else {
            self.reset();
            return Sample::default();
        };
        let gpu = source.gpu.lock().ok().and_then(|mut reader| reader.read());
        if uptime()
            .and_then(|now| now.checked_sub(frame.time))
            .is_none_or(|age| age > Duration::from_secs(1))
        {
            self.reset();
            return Sample::default();
        }
        self.observe(frame, gpu)
    }
    fn observe(&mut self, frame: Arc<Frame>, gpu: Option<gpu::Info>) -> Sample {
        // Count the online CPUs supplying this system-wide measurement.
        // The process worker budget may be smaller due to a cgroup quota.
        let mut out = Sample {
            logical_cpus: frame
                .cpu
                .as_ref()
                .map(|cpu| cpu.threads.len())
                .filter(|n| *n != 0),
            gpu,
            ..Sample::default()
        };
        out.load.mhz = frame.clocks.mean;
        out.load.cpu_temp = frame.thermal.temperature;
        if let Some(info) = &out.gpu {
            out.load.gpu_asleep = info.asleep;
            out.load.gpu_temp = info.temp;
            out.load.gpu_thermal = info.thermal;
            if let (Some(pct), Some(w)) = (info.util, info.power) {
                out.load.gpu = Some(pct);
                out.load.gpu_w = Some(w);
                out.load.gpu_limit_w = info.limit;
            }
        }
        if let Some(prev) = self.previous.as_ref() {
            match frame.time.checked_sub(prev.time) {
                Some(span) if (CPU_CACHE..=MAX_GAP).contains(&span) => {
                    frame.delta(prev, span, &mut out);
                    (out.power_average_5s, out.power_peak) =
                        self.power.push(frame.time, span, out.load.cpu_w);
                }
                Some(span) if span < CPU_CACHE => return out,
                _ => self.power = Series::default(),
            }
        }
        self.previous = Some(frame);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(ms: u64, stat: Option<&str>, energy: Option<u64>) -> Arc<Frame> {
        Arc::new(Frame {
            time: Duration::from_millis(ms),
            cpu: stat.and_then(Cpu::parse),
            clocks: Clocks::default(),
            energy: energy.map(|uj| Energy {
                uj,
                range: 262_143_328_850,
            }),
            thermal: thermal::Point {
                temperature: Some(40.),
                counter: Some(ms / 100),
                total_ms: Some(ms / 20),
                ..Default::default()
            },
        })
    }

    #[test]
    fn stat_parsing_never_shifts_fields_or_counts_guest_twice() {
        let start = Cpu::parse("cpu  1 1 1 1 1 1 1 1 10 5").unwrap();
        let end = Cpu::parse("cpu  1 2 3 4 5 6 7 8 100 30\nintr 12").unwrap();
        assert_eq!(end.total.usage(start.total), Some(75.));
        for text in [
            "",
            "cpu0 1 2 3 4",
            "cpu 1 2 x 4 5",
            "cpu 1 2 3",
            "cpu 1 2 3 4\ncpuX 1 2 3 4",
            "cpu 1 2 3 4\ncpu2 1 1 1 1\ncpu2 1 1 1 1",
        ] {
            assert!(Cpu::parse(text).is_none(), "{text}");
        }
        let max = Ticks([u64::MAX; 8]);
        assert_eq!(max.usage(Ticks([0; 8])), None);
        assert_eq!(start.total.usage(end.total), None);
        assert_eq!(end.total.usage(end.total), None);
    }

    #[test]
    fn online_cpu_count_uses_the_same_frame_as_usage_and_tracks_hotplug() {
        let mut meter = Meter::default();
        for (i, ids) in [
            (0, (0..16).collect::<Vec<_>>()),
            (1, vec![1, 4, 17]),
            (2, vec![8]),
            (3, vec![]),
        ] {
            let mut rows = format!("cpu {} 0 0 0\n", 50 + i);
            for &id in &ids {
                rows.push_str(&format!("cpu{id} 1 0 0 0\n"));
            }
            rows.push_str("intr 21\n");
            let s = meter.observe(frame(i * 2000, Some(&rows), None), None);
            assert_eq!(s.logical_cpus, (!ids.is_empty()).then_some(ids.len()));
            assert!(
                s.load.cpu.is_none(),
                "new topology requires a fresh baseline"
            );
        }
    }

    #[test]
    fn cpu_inventory_disappears_on_missing_or_incoherent_data() {
        let mut meter = Meter::default();
        let correct = Some("cpu 20 0 2 3\ncpu0 12 0 1 2\ncpu1 8 0 1 1");
        assert_eq!(
            meter.observe(frame(0, correct, None), None).logical_cpus,
            Some(2)
        );
        for (i, input) in [
            None,
            Some("cpu 2 0 0 0"),
            Some("cpu 2 0 0 0\ncpu1 1 0 0 0\ncpu1 1 0 0 0"),
            Some("cpu 2 0 0 0\ncpu0 ? 0 0 0"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                meter
                    .observe(frame(2000 * (i as u64 + 1), input, None), None)
                    .logical_cpus,
                None
            );
        }
        let s = meter.observe(frame(10000, correct, None), None);
        assert_eq!(s.logical_cpus, Some(2));
        assert_eq!(s.usage, None);
    }

    #[test]
    fn busiest_thread_is_matched_by_cpu_id_and_clock_is_optional() {
        let first = frame(0, Some("cpu 1 0 0 0\ncpu0 0 0 0 0\ncpu3 1 0 0 0"), None);
        let mut next = frame(
            4000,
            Some("cpu 101 0 0 100\ncpu3 93 0 0 8\ncpu0 8 0 0 92"),
            None,
        );
        let clocks = Clocks::read(next.cpu.as_ref().unwrap(), |id, key| {
            Some(match (id, key) {
                (0, "scaling_cur_freq") => 900_000,
                (3, "scaling_cur_freq") => 3_600_000,
                _ => 4_500_000,
            })
        });
        let f = Arc::get_mut(&mut next).unwrap();
        f.clocks = clocks;
        let mut meter = Meter::default();
        assert!(meter.observe(first, None).load.cpu.is_none());
        let load = meter.observe(next, None).load;
        assert_eq!(
            (load.cpu, load.thread, load.frequency, load.mhz),
            (Some(50), Some(92), Some(80), Some(2250))
        );
        let f = frame(
            8000,
            Some("cpu 201 0 0 100\ncpu3 143 0 0 8\ncpu0 58 0 0 92"),
            None,
        );
        let load = meter.observe(f, None).load;
        assert_eq!(
            (load.cpu, load.thread, load.frequency, load.mhz),
            (Some(100), Some(100), None, None)
        );
        let f = frame(12000, Some("cpu 301 0 0 100\ncpu0 301 0 0 100"), None);
        assert!(meter.observe(f, None).load.cpu.is_none());
    }

    #[test]
    fn bad_or_absent_clock_cap_cannot_produce_a_ratio() {
        let cpu = Cpu::parse("cpu 0 0 0 1\ncpu0 0 0 0 1").unwrap();
        for bad in [None, Some(0), Some(1), Some(u32::MAX)] {
            let clocks = Clocks::read(&cpu, |_, k| {
                if k == "scaling_cur_freq" {
                    Some(4_000_000)
                } else {
                    bad
                }
            });
            assert_eq!(clocks.mean, Some(4000));
            assert!(clocks.relative.is_empty());
            let clocks = Clocks::read(&cpu, |_, k| {
                if k == "scaling_cur_freq" {
                    bad
                } else {
                    Some(4_000_000)
                }
            });
            assert_eq!(clocks.mean, None);
            assert!(clocks.relative.is_empty());
        }
    }

    #[test]
    fn power_rejects_resets_changed_range_invalid_intervals_and_implausible_wraps() {
        let range = 262_143_328_850;
        let energy = |uj| Energy { uj, range };
        let sec = Duration::from_secs(1);
        assert_eq!(energy(32_000_000).watts(energy(2_000_000), sec), Some(30.));
        assert_eq!(
            energy(18_000_000).watts(energy(range - 12_000_000), sec),
            Some(30.)
        );
        assert_eq!(
            energy(20_000_000).watts(energy(10_000_000), sec * 2),
            Some(5.)
        );
        for (start, end, dt) in [
            (energy(5), energy(10), Duration::ZERO),
            (energy(5), energy(10), Duration::from_millis(100)),
            (energy(5), energy(10), MAX_GAP + sec),
            (energy(5), energy(302_000_000), sec),
            (energy(25_000_000), energy(1), sec),
            (energy(range - 1), energy(0), sec),
            (energy(range + 1), energy(1), sec),
            (
                energy(100),
                Energy {
                    uj: 110,
                    range: range + 1,
                },
                sec,
            ),
            (
                Energy {
                    uj: 100,
                    range: 500,
                },
                Energy {
                    uj: 200,
                    range: 500,
                },
                sec,
            ),
            (energy(range - 290_000_000), energy(100_000_000), sec),
        ] {
            assert!(end.watts(start, dt).is_none());
        }
    }

    #[test]
    fn no_load_credit_across_sleep_missing_stat_repeated_sample_or_reset() {
        let mut meter = Meter::default();
        for (ms, row, want_cpu, want_w) in [
            (0, Some("cpu 0 0 0 1"), None, None),
            (4000, Some("cpu 1 0 0 1"), Some(100), Some(5.)),
            (4000, Some("cpu 1 0 0 1"), None, None),
            (16000, Some("cpu 9 0 0 1"), None, None),
            (20000, None, None, Some(5.)),
            (24000, Some("cpu 10 0 0 1"), None, Some(5.)),
            (28000, Some("cpu 11 0 0 2"), Some(50), Some(5.)),
            (4000, Some("cpu 5 0 0 1"), None, None),
            (8000, Some("cpu 4 0 0 4"), None, Some(5.)),
        ] {
            let data = meter.observe(frame(ms, row, Some(ms * 5000)), None).load;
            assert_eq!((data.cpu, data.cpu_w), (want_cpu, want_w), "{ms}");
            if want_w.is_none() {
                assert!(data.throttle_ms.is_none() && data.events.is_none())
            } else {
                assert_eq!((data.throttle_ms, data.events), (Some(200), Some(40)));
            }
        }
        meter.reset();
        assert!(meter
            .observe(
                frame(12000, Some("cpu 15 0 0 15"), Some(1_000_000_000)),
                None
            )
            .load
            .cpu
            .is_none());
    }

    #[test]
    fn incomplete_gpu_does_not_authorize_busy_decision() {
        let mut meter = Meter::default();
        let status = gpu::Info {
            util: Some(93),
            power: None,
            limit: Some(115.),
            temp: Some(70.),
            thermal: Some(true),
            ..Default::default()
        };
        let view = meter.observe(frame(1000, None, None), Some(status));
        assert!(view.load.gpu.is_none() && view.load.gpu_limit_w.is_none());
        assert_eq!(view.load.gpu_temp, Some(70.));
        assert_eq!(view.load.gpu_thermal, Some(true));
        assert_eq!(view.gpu.unwrap().util, Some(93));
    }

    #[test]
    fn power_average_clips_old_interval_and_never_uses_missing_samples_as_zero() {
        let mut series = Series::default();
        let s = Duration::from_secs;
        series.push(s(4), s(4), Some(100.));
        assert_eq!(series.push(s(7), s(3), Some(20.)), (Some(52.), Some(100.)));
        assert_eq!(series.push(s(10), s(3), None), (None, None));
        assert_eq!(series.push(s(14), s(4), Some(12.)), (Some(12.), Some(12.)));
        assert_eq!(series.push(s(30), s(1), Some(5.)), (Some(5.), Some(5.)));
        for i in 31..=90 {
            series.push(s(i), s(1), Some(2.));
        }
        assert_eq!(series.push(s(91), s(1), Some(2.)), (Some(2.), Some(2.)));
    }

    #[test]
    fn measurement_age_follows_the_frame_and_is_cleared_on_pause() {
        let mut meter = Meter::default();
        assert_eq!(meter.measured_at_ms(), None);
        let baseline = frame(104_000, Some("cpu 0 0 0 1"), None);
        let _ = meter.observe(Arc::clone(&baseline), None);
        let _ = meter.observe(baseline, None);
        assert_eq!(meter.measured_at_ms(), Some(104_000));
        let next = meter.observe(frame(106_000, Some("cpu 9 0 0 2"), None), None);
        assert_eq!(next.load.cpu, Some(90));
        assert_eq!(meter.measured_at_ms(), Some(106_000));
        meter.reset();
        assert_eq!(meter.measured_at_ms(), None);
    }
}
