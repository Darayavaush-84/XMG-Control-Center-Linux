//! Native entry points. Only the CLI can request read-only PNG capture.
mod automatic;
mod commands;
mod fan_profile;
mod firmware;
mod policy;
mod preferences;
mod profiles;
mod queue;
pub(crate) mod resume;
mod scheduler;
mod screen;
mod telemetry;
mod tray;
mod updates;
use crate::i18n as tr;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

#[derive(Default)]
struct Launch {
    route: &'static str,
    capture: Option<PathBuf>,
    tray: bool,
    explicit_page: bool,
    first_page: std::sync::OnceLock<&'static str>,
}

fn route(name: &str) -> Option<&'static str> {
    Some(match name {
        "overview" | "panoramica" => "overview",
        "settings" | "impostazioni" => "settings",
        "language" | "lingua" => "language",
        "lighting" | "illuminazione" => "lighting",
        "performance" | "prestazioni" => "performance",
        "profiles" | "profili" => "profiles",
        "gaming" => "performance",
        "turbo" | "turbo boost" | "turbo boost e avvio" | "turbo boost and startup" => "turbo",
        "cooling" | "raffreddamento" | "ventole" => "cooling",
        "curve" | "curves" | "fan curves" | "curve ventole" => "curves",
        "system" | "stato" | "system status" | "stato sistema" | "sistema" => "system",
        "battery" | "batteria" => "battery",
        "fan editor" | "editor ventole" | "editor" => "editor",
        "chassis light bar" | "barra led" | "barra" | "bar" => "bar",
        "power sources" | "alimentazione" | "energia" | "energy" => "energy",
        "battery details" | "dettagli batteria" | "diagnostics" | "diagnosi" => "diagnostics",
        "avvio" | "startup" => "startup",
        "ec" => "ec",
        _ => return None,
    })
}

impl Launch {
    fn parse(args: &[String]) -> Option<Self> {
        let mut launch = Self {
            route: "overview",
            ..Self::default()
        };
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--tray" if args.len() == 1 => launch.tray = true,
                "--page" => {
                    launch.explicit_page = true;
                    launch.route = route(&iter.next()?.to_lowercase())?;
                }
                "--screenshot" => {
                    let path = PathBuf::from(iter.next()?);
                    if path.extension()?.to_str()?.to_lowercase() != "png" {
                        return None;
                    }
                    launch.capture = Some(path);
                }
                _ => return None,
            }
        }
        Some(launch)
    }

    fn writable(&self) -> bool {
        self.capture.is_none()
    }
}

#[tauri::command]
fn initialize(launch: tauri::State<'_, Launch>) -> Value {
    let appearance = commands::Appearance::read();
    appearance.activate();
    json!({
        "biosAvailable":firmware::bios_available(), "page": launch.first_page.get().copied().unwrap_or(launch.route), "capture": launch.capture.is_some(),
        "updateAuto":updates::preference(), "version": env!("CARGO_PKG_VERSION"), "appearance": appearance,
        "catalogs": tr::catalogs(), "locale": tr::desktop_language(), "tables": telemetry::tables(),
    })
}

#[tauri::command]
fn screenshot(
    window: tauri::WebviewWindow,
    launch: tauri::State<'_, Launch>,
) -> Result<(), String> {
    // No pathname from the webview. A regular session cannot create a file.
    let path = launch
        .capture
        .clone()
        .ok_or_else(|| tr::command_missing().to_owned())?;
    let app = tauri::Manager::app_handle(&window).clone();
    window
        .with_webview(move |webview| {
            webview.inner().snapshot(
                SnapshotRegion::Visible,
                SnapshotOptions::empty(),
                None::<&webkit2gtk::gio::Cancellable>,
                move |result| {
                    let save = || -> Result<(), Box<dyn std::error::Error>> {
                        let mut png = Vec::new();
                        result?.write_to_png(&mut png)?;
                        if let Some(dir) = path.parent() {
                            std::fs::create_dir_all(dir)?;
                        }
                        std::fs::write(&path, png)?;
                        eprintln!("{} {}", tr::screenshot_saved(), path.display());
                        Ok(())
                    };
                    match save() {
                        Ok(()) => app.exit(0),
                        Err(e) => {
                            eprintln!("{}: {e}", tr::screenshot_error());
                            app.exit(1);
                        }
                    }
                },
            );
        })
        .map_err(|e| e.to_string())
}

pub fn run(args: &[String]) {
    let Some(launch) = Launch::parse(args) else {
        eprintln!("xmg-control-center [--page <page>] [--screenshot <file.png>]");
        std::process::exit(2)
    };
    let result = tauri::Builder::default()
        .manage(launch)
        .manage(Arc::new(updates::Updates::default()))
        .setup(tray::setup)
        .on_window_event(tray::window_event)
        .manage(Arc::new(telemetry::Sensors::default()))
        .manage(Arc::new(commands::Queue::default()))
        .invoke_handler(tauri::generate_handler![
            initialize,
            updates::update,
            telemetry::sample,
            commands::controls,
            commands::apply,
            commands::inspect,
            screenshot
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("{}: {e}", tr::error());
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_sessions_are_fixed_before_the_window_opens() {
        let parse =
            |s: &str| Launch::parse(&s.split_whitespace().map(str::to_string).collect::<Vec<_>>());
        assert_eq!(parse("").unwrap().route, "overview");
        assert!(parse("").unwrap().writable());
        assert!(!parse("").unwrap().tray);
        assert!(parse("--tray").unwrap().tray);
        assert!(parse("--page lighting").unwrap().explicit_page);
        assert!(parse("--tray --page lighting").is_none());
        assert!(parse("--screenshot view.png --tray").is_none());
        for command in [
            "--screenshot view.png",
            "--page turbo --screenshot sample.png",
        ] {
            assert!(!parse(command).unwrap().writable());
        }
        for command in [
            "--page",
            "--page x",
            "--screenshot",
            "--screenshot --demo",
            "--demo",
        ] {
            assert!(parse(command).is_none());
        }
    }

    #[test]
    fn previous_page_names_still_open_their_controls() {
        for pair in [
            ["impostazioni", "settings"],
            ["lingua", "language"],
            ["illuminazione", "lighting"],
            ["prestazioni", "performance"],
            ["gaming", "performance"],
            ["turbo boost e avvio", "turbo"],
            ["curve ventole", "curves"],
            ["stato sistema", "system"],
            ["batteria", "battery"],
            ["editor ventole", "editor"],
            ["barra led", "bar"],
            ["alimentazione", "energy"],
            ["dettagli batteria", "diagnostics"],
        ] {
            assert_eq!(route(pair[0]), Some(pair[1]));
        }
    }
}
