//! Raw EC capacity ratio. It never replaces the OS's current charge percentage.
use crate::{cooling::Error, e20, i18n as tr};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pack {
    design: u16,
    full: u16,
    counter: Option<u16>,
}

impl Pack {
    fn parse(text: &str) -> Option<Self> {
        let mut items = text.split_ascii_whitespace();
        if items.next()? != "v1" {
            return None;
        }
        let mut number = |prefix: &str| {
            let v = items.next()?.strip_prefix(prefix)?;
            if v.is_empty() || !v.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            v.parse::<u16>().ok()
        };
        let design = number("design=")?;
        let full = number("full=")?;
        let counter = number("cycn=")?;
        if items.next().is_some() || matches!(design, 0 | u16::MAX) || matches!(full, 0 | u16::MAX)
        {
            return None;
        }
        Some(Self {
            design,
            full,
            counter: (counter != u16::MAX).then_some(counter),
        })
    }

    pub fn read() -> Result<Self, Error> {
        let path = e20::device_path()
            .ok_or(Error::Unsupported)?
            .join("xmg_battery_info");
        let text = std::fs::read_to_string(path).map_err(|e| Error::from_read(&e))?;
        Self::parse(&text).ok_or(Error::Invalid)
    }

    pub fn ratio(self) -> f64 {
        100. * self.full as f64 / self.design as f64
    }

    pub fn display(self) -> String {
        let counter = self
            .counter
            .map_or_else(|| tr::na().into(), |n| n.to_string());
        format!(
            "{}  {} / {}   ({})      CYCN  {counter}",
            tr::ec_capacity(),
            self.full,
            self.design,
            tr::number(format!("{:.1}%", self.ratio()))
        )
    }

    pub fn note(self) -> &'static str {
        if self.counter.is_some_and(|c| c < 50) {
            tr::health_hint()
        } else {
            tr::ec_capacity_hint()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counter_is_not_a_charge_threshold_or_a_physical_health_guarantee() {
        let low = Pack::parse("v1 design=6000 full=5400 cycn=49").unwrap();
        assert_eq!(low.ratio(), 90.);
        assert_eq!(low.note(), tr::health_hint());
        assert_eq!(
            Pack {
                counter: Some(50),
                ..low
            }
            .note(),
            tr::ec_capacity_hint()
        );
        assert_eq!(
            Pack::parse("v1 design=6000 full=5400 cycn=65535")
                .unwrap()
                .counter,
            None
        );
        for bad in [
            "v2 design=6000 full=5400 cycn=0",
            "v1 design=0 full=4500 cycn=0",
            "v1 design=6100 full=65535 cycn=0",
            "v1 design=6100 full=-1 cycn=1",
            "v1 design=6100 full=5000 cycn=0 extra",
            "v1 design=6100 full=5200",
        ] {
            assert!(Pack::parse(bad).is_none());
        }
    }
}
