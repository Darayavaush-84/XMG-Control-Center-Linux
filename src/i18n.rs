//! The desktop and the optional per-app override share one set of catalogs.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{LazyLock, RwLock};
mod messages;
pub use messages::*;

#[derive(Deserialize, Serialize)]
pub struct Catalog {
    name: String,
    flag: String,
    aliases: Vec<String>,
    messages: BTreeMap<String, String>,
}

pub fn catalogs() -> &'static BTreeMap<String, Catalog> {
    static ALL: LazyLock<BTreeMap<String, Catalog>> = LazyLock::new(|| {
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/catalogs.json"))).unwrap()
    });
    &ALL
}

fn match_code(raw: &str) -> Option<&'static str> {
    let code = raw
        .trim()
        .split(['.', '@', '_', '-'])
        .next()?
        .to_ascii_lowercase();
    if matches!(code.as_str(), "c" | "posix") {
        return Some("en");
    }
    catalogs()
        .iter()
        .find(|(id, item)| **id == code || item.aliases.contains(&code))
        .map(|(id, _)| id.as_str())
}

fn detect(get: impl Fn(&str) -> Option<String>) -> &'static str {
    for key in ["LC_ALL", "LANGUAGE", "LC_MESSAGES", "LANG"] {
        if let Some(value) = get(key).filter(|s| !s.trim().is_empty()) {
            return value.split(':').find_map(match_code).unwrap_or("en");
        }
    }
    "en"
}

pub fn desktop_language() -> &'static str {
    static SESSION: LazyLock<&'static str> = LazyLock::new(|| detect(|k| std::env::var(k).ok()));
    *SESSION
}

static PREFERENCE: RwLock<Option<&'static str>> = RwLock::new(None);

pub fn set_language(choice: &str) {
    let selected = if choice == "system" {
        None
    } else {
        Some(match_code(choice).unwrap_or("en"))
    };
    *PREFERENCE.write().unwrap() = selected;
}

fn language() -> &'static str {
    (*PREFERENCE.read().unwrap()).unwrap_or_else(desktop_language)
}

fn text(key: &'static str) -> &'static str {
    let all = catalogs();
    all[language()]
        .messages
        .get(key)
        .or_else(|| all["en"].messages.get(key))
        .map(String::as_str)
        .unwrap_or(key)
}

pub fn number(raw: String) -> String {
    if language() == "en" {
        raw
    } else {
        raw.replace('.', ",")
    }
}

pub fn fan_label(raw: &str) -> &str {
    match raw {
        "Ventola 1" => fan_one(),
        "Ventola 2" => fan_two(),
        _ => raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn locale(vars: &[(&str, &str)]) -> &'static str {
        detect(|name| vars.iter().find(|(k, _)| *k == name).map(|p| p.1.into()))
    }

    #[test]
    fn locales_and_regional_variants() {
        for (code, want) in [
            ("it_IT.UTF-8", "it"),
            ("it-CH", "it"),
            ("IT_it@euro", "it"),
            ("en_US.UTF-8", "en"),
            ("fr_CA.UTF-8", "fr"),
            ("de-AT", "de"),
            ("es_MX", "es"),
            ("pl_PL", "pl"),
            ("sv_FI", "sv"),
            ("no_NO", "nb"),
            ("nn-NO", "nb"),
            ("nb_NO", "nb"),
            ("C.UTF-8", "en"),
            ("POSIX", "en"),
            ("ja_JP", "en"),
            ("italiano", "en"),
            ("", "en"),
        ] {
            assert_eq!(locale(&[("LANG", code)]), want);
        }
        assert_eq!(locale(&[]), "en");
        for code in catalogs().keys() {
            assert_eq!(match_code(code), Some(code.as_str()));
        }
    }

    #[test]
    fn ordered_desktop_preferences() {
        assert_eq!(locale(&[("LANG", "it"), ("LANGUAGE", "ja:fr:it")]), "fr");
        assert_eq!(locale(&[("LANGUAGE", "es:de"), ("LC_ALL", "C")]), "en");
        assert_eq!(
            locale(&[("LANGUAGE", ""), ("LC_MESSAGES", "de"), ("LANG", "it")]),
            "de"
        );
        assert_eq!(locale(&[("LANGUAGE", "pl"), ("LC_ALL", "it_IT")]), "it");
        assert_eq!(locale(&[("LANG", "it"), ("LANGUAGE", "ja:fi")]), "en");
    }

    #[test]
    fn only_known_sensor_labels_are_translated() {
        assert_eq!(fan_label("Ventola 1"), fan_one());
        assert_eq!(fan_label("Ventola 2"), fan_two());
        assert_eq!(fan_label("External fan"), "External fan");
    }
}
