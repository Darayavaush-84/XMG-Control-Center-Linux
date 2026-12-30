//! Optional NVIDIA telemetry. No process per sample. Query only the PCI device
//! currently bound to NVIDIA and awake, without enumerating GPUs through NVML.
#[path = "gpu_powerd.rs"]
mod powerd;
pub(crate) use powerd::powerd_failure;

use crate::{
    metrics::{uptime, Series},
    platform::read_trim,
};
use nvml_wrapper::{
    bitmasks::device::ThrottleReasons,
    enum_wrappers::device::{Clock, TemperatureSensor},
    Nvml,
};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender};
use std::time::Duration;

const REFRESH: Duration = Duration::from_millis(1500);
const TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    Active,
    Asleep,
    #[default]
    Unknown,
    Unavailable,
}

#[derive(Clone, Default, Debug, serde::Serialize)]
pub(crate) struct Info {
    pub state: State,
    pub asleep: bool,
    pub name: String,
    pub temp: Option<f32>,
    pub util: Option<u8>,
    pub clock_core: Option<u32>,
    pub clock_mem: Option<u32>,
    pub power: Option<f32>,
    pub limit: Option<f32>,
    pub thermal: Option<bool>,
    pub rtd3: Option<&'static str>,
    #[serde(rename = "dynamicBoostSupported")]
    pub dynamic_boost_supported: Option<bool>,
    #[serde(rename = "average5s")]
    pub average_5s: Option<f32>,
    pub peak: Option<f32>,
    #[serde(rename = "powerAverage5s")]
    pub power_average_5s: Option<f32>,
    #[serde(rename = "powerPeak")]
    pub power_peak: Option<f32>,
}

impl Info {
    fn inactive(state: State) -> Self {
        Self {
            state,
            asleep: state == State::Asleep,
            ..Default::default()
        }
    }

    fn capabilities(&mut self, data: &str) {
        for (key, value) in data.lines().filter_map(|line| line.split_once(':')) {
            match key.trim() {
                "Runtime D3 status" => {
                    self.rtd3 = match value.trim() {
                        "Disabled" | "Disabled by default" => Some("disabled"),
                        "Enabled" | "Enabled (fine-grained)" | "Enabled (coarse-grained)" => {
                            Some("enabled")
                        }
                        _ => None,
                    }
                }
                // A capability is not an indication of powerd operation or an
                // observed transfer of watts between the CPU and the GPU.
                "Notebook Dynamic Boost" => {
                    self.dynamic_boost_supported = match value.trim() {
                        "Supported" => Some(true),
                        "Not Supported" => Some(false),
                        _ => None,
                    }
                }
                _ => {}
            }
        }
    }
}

fn status(text: Option<&str>) -> State {
    match text {
        Some("active") => State::Active,
        Some("suspended") => State::Asleep,
        _ => State::Unknown,
    }
}

fn pci_state(path: &Path) -> State {
    status(read_trim(&path.join("power/runtime_status")).as_deref())
}

fn display(path: &Path) -> Result<bool, ()> {
    let vendor = read_trim(&path.join("vendor")).ok_or(())?;
    if vendor != "0x10de" {
        return Ok(false);
    }
    let class = read_trim(&path.join("class")).ok_or(())?;
    Ok(class.starts_with("0x03"))
}

fn discover() -> Result<Option<PathBuf>, ()> {
    let mut device = None;
    for entry in std::fs::read_dir("/sys/bus/pci/devices").map_err(|_| ())? {
        let path = entry.map_err(|_| ())?.path();
        if display(&path)? && device.replace(path).is_some() {
            // No implicit selection if more than one NVIDIA GPU is present.
            return Err(());
        }
    }
    Ok(device)
}

fn watts(mw: u32) -> Option<f32> {
    (mw <= 1_000_000).then_some(mw as f32 / 1000.0)
}

fn thermal(flags: ThrottleReasons) -> bool {
    flags.intersects(ThrottleReasons::SW_THERMAL_SLOWDOWN | ThrottleReasons::HW_THERMAL_SLOWDOWN)
}

#[derive(Default)]
struct Session {
    library: Option<Nvml>,
    name: Option<String>,
}
impl Session {
    fn query(&mut self, path: &Path) -> Option<Info> {
        if pci_state(path) != State::Active {
            return None;
        }
        let bus = path.file_name()?.to_str()?;
        let mut info = Info::inactive(State::Unavailable);
        if path.join("driver").read_link().ok()?.file_name()? != "nvidia" {
            return None;
        }
        if let Some(data) = read_trim(
            &Path::new("/proc/driver/nvidia/gpus")
                .join(bus)
                .join("power"),
        ) {
            info.capabilities(&data);
        }
        if self.library.is_none() {
            self.library = Nvml::builder()
                .lib_path(OsStr::new("libnvidia-ml.so.1"))
                .init()
                .ok();
        }
        if pci_state(path) != State::Active {
            return None;
        }
        let Some(gpu) = self
            .library
            .as_ref()
            .and_then(|lib| lib.device_by_pci_bus_id(bus).ok())
        else {
            return Some(info);
        };
        if self.name.is_none() {
            self.name = gpu.name().ok();
        }
        info.name = self.name.clone().unwrap_or_default();
        info.util = gpu
            .utilization_rates()
            .ok()
            .filter(|v| v.gpu <= 100)
            .map(|v| v.gpu as u8);
        info.temp = gpu
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .filter(|n| (1..=125).contains(n))
            .map(|n| n as f32);
        let clock = |kind| {
            gpu.clock_info(kind)
                .ok()
                .filter(|n| (1..=20_000).contains(n))
        };
        info.clock_core = clock(Clock::Graphics);
        info.clock_mem = clock(Clock::Memory);
        info.power = gpu.power_usage().ok().and_then(watts);
        info.limit = gpu
            .enforced_power_limit()
            .ok()
            .filter(|n| *n > 0)
            .and_then(watts);
        info.thermal = gpu.current_throttle_reasons().ok().map(thermal);
        if info.util.is_some() || info.temp.is_some() || info.power.is_some() {
            info.state = State::Active;
        }
        Some(info)
    }
}

struct Request {
    time: Duration,
    reply: SyncSender<Option<Info>>,
}

fn worker(path: PathBuf) -> Option<SyncSender<Request>> {
    let (sender, jobs) = mpsc::sync_channel::<Request>(1);
    std::thread::Builder::new()
        .name("xmg-gpu".into())
        .spawn(move || {
            let mut session = Session::default();
            while let Ok(job) = jobs.recv() {
                if uptime()
                    .and_then(|t| t.checked_sub(job.time))
                    .is_none_or(|d| d > TIMEOUT)
                {
                    continue;
                }
                let data = session.query(&path);
                // Keeping an NVML client open may delay runtime suspend. Reuse
                // only when the driver explicitly reports runtime D3 disabled.
                if !data
                    .as_ref()
                    .is_some_and(|v| v.state == State::Active && v.rtd3 == Some("disabled"))
                {
                    session = Session::default();
                }
                let _ = job.reply.send(data);
            }
        })
        .ok()?;
    Some(sender)
}

trait Probe {
    fn state(&self) -> State;
    fn query(&mut self, time: Duration) -> Option<Info>;
    fn release(&mut self);
}

struct Device {
    path: PathBuf,
    sender: Option<SyncSender<Request>>,
}
impl Probe for Device {
    fn state(&self) -> State {
        pci_state(&self.path)
    }
    fn query(&mut self, time: Duration) -> Option<Info> {
        if self.sender.is_none() {
            self.sender = worker(self.path.clone());
        }
        let (reply, rx) = mpsc::sync_channel(1);
        match self.sender.as_ref()?.try_send(Request { time, reply }) {
            Ok(()) => rx.recv_timeout(TIMEOUT).ok().flatten(),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.release();
                None
            }
            Err(mpsc::TrySendError::Full(_)) => None,
        }
    }
    fn release(&mut self) {
        self.sender = None;
    }
}

#[derive(Default)]
struct Cache {
    last: Option<(Duration, Info)>,
    temperatures: Series,
    watts: Series,
}
impl Cache {
    fn observe(&mut self, device: &mut impl Probe, time: Duration) -> Info {
        let state = device.state();
        if state != State::Active {
            *self = Self::default();
            device.release();
            return Info::inactive(state);
        }
        if let Some((_, info)) = self
            .last
            .as_ref()
            .filter(|(t, _)| time.checked_sub(*t).is_some_and(|age| age < REFRESH))
        {
            return info.clone();
        }
        let mut info = device
            .query(time)
            .unwrap_or_else(|| Info::inactive(State::Unavailable));
        let state = device.state();
        if state != State::Active {
            *self = Self::default();
            device.release();
            return Info::inactive(state);
        }
        if info.state == State::Active {
            (info.average_5s, info.peak) = self.temperatures.push(time, Duration::ZERO, info.temp);
            (info.power_average_5s, info.power_peak) =
                self.watts.push(time, Duration::ZERO, info.power);
        } else {
            *self = Self::default();
        }
        self.last = Some((time, info.clone()));
        info
    }
}

#[derive(Default)]
pub(crate) struct Reader {
    device: Option<Device>,
    cache: Cache,
}
impl Reader {
    pub(crate) fn read(&mut self) -> Option<Info> {
        if self
            .device
            .as_ref()
            .is_none_or(|v| display(&v.path) != Ok(true))
        {
            *self = Self::default();
            let Ok(path) = discover() else {
                return Some(Info::inactive(State::Unknown));
            };
            self.device = Some(Device {
                path: path?,
                sender: None,
            });
        }
        let device = self.device.as_mut()?;
        let now = uptime()?;
        let status = self.cache.observe(device, now);
        if uptime()
            .and_then(|t| t.checked_sub(now))
            .is_none_or(|age| age > TIMEOUT * 2)
        {
            self.cache = Cache::default();
            return Some(Info::inactive(State::Unavailable));
        }
        Some(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    struct Fake {
        state: State,
        after: Option<State>,
        replies: VecDeque<Option<Info>>,
        queries: usize,
        releases: usize,
    }
    impl Probe for Fake {
        fn state(&self) -> State {
            self.state
        }
        fn query(&mut self, _: Duration) -> Option<Info> {
            self.queries += 1;
            if let Some(after) = self.after.take() {
                self.state = after;
            }
            self.replies
                .pop_front()
                .expect("query without a scheduled reply")
        }
        fn release(&mut self) {
            self.releases += 1;
        }
    }
    fn active(util: u8, watts: f32, temp: f32) -> Info {
        Info {
            state: State::Active,
            util: Some(util),
            power: Some(watts),
            temp: Some(temp),
            ..Default::default()
        }
    }
    fn device(replies: Vec<Option<Info>>) -> Fake {
        Fake {
            state: State::Active,
            after: None,
            replies: replies.into(),
            queries: 0,
            releases: 0,
        }
    }

    #[test]
    fn pci_state_never_assumes_unknown_or_suspended_is_awake() {
        let mut reader = Cache::default();
        let mut card = device(vec![]);
        for text in [
            None,
            Some(""),
            Some("resuming"),
            Some("unsupported"),
            Some("suspending"),
            Some("suspended"),
        ] {
            card.state = status(text);
            let d = reader.observe(&mut card, Duration::ZERO);
            assert_eq!(d.asleep, text == Some("suspended"));
            assert!(d.power.is_none() && d.util.is_none() && d.temp.is_none());
            assert_ne!(d.state, State::Active);
        }
        assert_eq!(card.queries, 0);
        assert_eq!(card.releases, 6);
        assert_eq!(status(Some("active")), State::Active);
    }

    #[test]
    fn signal_is_invalidated_on_empty_failure_partial_or_suspend_then_returns_live() {
        let mut reader = Cache::default();
        let mut card = device(vec![
            Some(active(93, 112., 69.)),
            None,
            Some(active(93, 110., 65.)),
            Some(Info::inactive(State::Unavailable)),
            Some(active(93, 109., 64.)),
            Some(Info {
                state: State::Active,
                temp: Some(50.),
                ..Default::default()
            }),
            Some(active(0, 8., 45.)),
        ]);
        for i in 0..6 {
            let time = Duration::from_secs(i * 2);
            let gpu = reader.observe(&mut card, time);
            if i % 2 == 0 {
                assert_eq!(gpu.util, Some(93));
                assert_eq!(
                    reader
                        .observe(&mut card, time + Duration::from_millis(500))
                        .util,
                    Some(93)
                );
            } else {
                assert!(gpu.power.is_none() && gpu.util.is_none() && gpu.power_peak.is_none());
            }
        }
        assert_eq!(card.queries, 6);
        card.state = State::Asleep;
        assert!(reader.observe(&mut card, Duration::from_secs(11)).asleep);
        assert_eq!(card.queries, 6);
        card.state = State::Active;
        let new = reader.observe(&mut card, Duration::from_secs(12));
        assert_eq!(new.util, Some(0));
        assert_eq!(new.peak, Some(45.));
        assert_eq!(new.power_average_5s, Some(8.));
    }

    #[test]
    fn state_change_during_query_discards_result_and_closes_session() {
        let mut reader = Cache::default();
        let mut card = device(vec![Some(active(90, 110., 80.))]);
        card.after = Some(State::Asleep);
        let sample = reader.observe(&mut card, Duration::ZERO);
        assert!(sample.asleep && sample.temp.is_none() && sample.power.is_none());
        assert_eq!(card.releases, 1);
        assert!(reader.last.is_none());
    }

    #[test]
    fn stale_pci_measurement_cannot_reappear_after_clock_regresses() {
        let mut reader = Cache::default();
        let mut card = device(vec![Some(active(93, 110., 70.)), Some(active(0, 8., 45.))]);
        reader.observe(&mut card, Duration::from_secs(6));
        let sample = reader.observe(&mut card, Duration::from_secs(1));
        assert_eq!(sample.util, Some(0));
        assert_eq!(sample.power_peak, Some(8.));
        assert_eq!(sample.average_5s, Some(45.));
    }

    #[test]
    fn thermal_flags_are_distinct_from_power_policy_and_unsupported_values() {
        assert!(!thermal(ThrottleReasons::from_bits_truncate(0x4)));
        assert!(!thermal(ThrottleReasons::from_bits_truncate(0x400)));
        assert!(thermal(ThrottleReasons::HW_THERMAL_SLOWDOWN));
        assert!(thermal(ThrottleReasons::SW_THERMAL_SLOWDOWN));
        assert!(watts(u32::MAX).is_none());
        assert_eq!(watts(0), Some(0.));
        assert_eq!(watts(115_000), Some(115.));
        assert!((watts(114_190).unwrap() - 114.19).abs() < 0.001);
    }

    #[test]
    fn reports_driver_capability_separately_and_preserves_existing_json_keys() {
        let mut gpu = active(70, 114.2, 54.);
        gpu.capabilities("Runtime D3 status:          Disabled by default\nNotebook Dynamic Boost:     Supported\n");
        assert_eq!(gpu.rtd3, Some("disabled"));
        assert_eq!(gpu.dynamic_boost_supported, Some(true));
        let json = serde_json::to_value(gpu.clone()).unwrap();
        assert_eq!(json["state"], "active");
        assert!(json.get("clock_core").is_some() && json.get("clock_mem").is_some());
        assert_eq!(json["dynamicBoostSupported"], true);
        assert!(json.get("dynamicBoostActive").is_none());
        gpu.capabilities(
            "Runtime D3 status: Enabled (fine-grained)\nNotebook Dynamic Boost: Not Supported\n",
        );
        assert_eq!(gpu.rtd3, Some("enabled"));
        assert_eq!(gpu.dynamic_boost_supported, Some(false));
        gpu.capabilities("Runtime D3 status: Unknown\nNotebook Dynamic Boost: -\n");
        assert_eq!(gpu.rtd3, None);
        assert_eq!(gpu.dynamic_boost_supported, None);
    }

    #[test]
    fn disconnected_worker_never_blocks_or_preserves_a_sample() {
        let (sender, jobs) = mpsc::sync_channel(1);
        drop(jobs);
        let mut device = Device {
            path: PathBuf::new(),
            sender: Some(sender),
        };
        assert!(device.query(Duration::ZERO).is_none());
        assert!(device.sender.is_none());
    }

    #[test]
    fn prolonged_loss_does_not_keep_a_busy_gpu_or_its_power_peak() {
        let mut reader = Cache::default();
        let mut card = device(vec![Some(active(93, 112., 69.))]);
        card.replies.extend((0..120).map(|_| None));
        card.replies.push_back(Some(active(0, 8., 45.)));
        assert_eq!(reader.observe(&mut card, Duration::ZERO).util, Some(93));
        for n in 1..=120 {
            let v = reader.observe(&mut card, Duration::from_secs(n * 2));
            assert_eq!(v.state, State::Unavailable);
            assert!(v.util.is_none() && v.peak.is_none() && v.power_peak.is_none());
        }
        let v = reader.observe(&mut card, Duration::from_secs(242));
        assert_eq!(v.util, Some(0));
        assert_eq!(v.power_peak, Some(8.));
    }

    #[test]
    fn stalled_query_expires_and_cannot_create_an_unbounded_queue() {
        let (sender, jobs) = mpsc::sync_channel(1);
        let mut gpu = Device {
            path: PathBuf::new(),
            sender: Some(sender),
        };
        // The channel is open, but the worker will not answer this request.
        assert!(gpu.query(Duration::ZERO).is_none());
        for i in 1..=100 {
            assert!(gpu.query(Duration::from_secs(i)).is_none());
        }
        let old = jobs.try_recv().unwrap();
        assert_eq!(old.time, Duration::ZERO);
        assert!(old.reply.send(Some(active(93, 110., 65.))).is_err());
        assert!(jobs.try_recv().is_err());
        gpu.release();
        assert!(jobs.recv().is_err());
    }
}
