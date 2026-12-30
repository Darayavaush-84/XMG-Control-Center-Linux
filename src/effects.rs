//! Device IDs and localized names for the keyboard effects.
use crate::i18n as tr;
static EFFECTS: std::sync::LazyLock<[(u8, &str); 10]> = std::sync::LazyLock::new(|| {
    [
        (51, tr::uniform()),
        (2, tr::breathing()),
        (3, tr::wave()),
        (5, tr::rainbow()),
        (6, tr::ripple()),
        (9, tr::marquee()),
        (10, tr::raindrops()),
        (4, tr::random()),
        (14, "Aurora"),
        (17, tr::fireworks()),
    ]
});

pub fn directions() -> [&'static str; 4] {
    [tr::right(), tr::left(), tr::up(), tr::down()]
}
pub fn colors() -> [&'static str; 8] {
    [
        tr::red(),
        tr::orange(),
        tr::yellow(),
        tr::green(),
        tr::blue(),
        tr::cyan(),
        tr::purple(),
        tr::random(),
    ]
}

pub fn describe(mode: u8, level: u8, speed: u8, color: u8, direction: u8) -> String {
    let name = EFFECTS
        .iter()
        .find(|e| e.0 == mode)
        .map_or(tr::unknown(), |e| e.1);
    let mut parts = vec![name.to_string(), format!("{} {level}/50", tr::brightness())];
    if mode != 5 {
        parts.push(format!("{} {speed}", tr::speed()));
    }
    for (index, names) in [(color, &colors()[..]), (direction, &directions()[..])] {
        if let Some(name) = index.checked_sub(1).and_then(|i| names.get(usize::from(i))) {
            parts.push(name.to_string());
        }
    }
    parts.join(", ")
}
