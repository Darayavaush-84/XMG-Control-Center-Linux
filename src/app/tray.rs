//! One KDE session owner. The tray can start before any WebKit window exists.
use super::{
    automatic::Automatic,
    commands::{Change, Queue},
    profiles,
    telemetry::Sensors,
};
use super::{commands::Appearance, route, Launch};
use crate::e20::{Controller, Mode};
use crate::i18n as tr;
use gtk::prelude::*;
use libappindicator::{AppIndicator, AppIndicatorStatus};
use std::cell::RefCell;
use std::sync::Arc;
use tauri::{AppHandle, Manager, WebviewWindowBuilder};
use webkit2gtk::gio::{self, glib::variant::ToVariant};

const NAME: &str = "local.xmg.ControlCenter";
const PATH: &str = "/local/xmg/ControlCenter";
const ICON: &str = "xmg-control-center";
const XML: &str = r#"<node><interface name="local.xmg.ControlCenter">
<method name="Show"><arg type="s" direction="in"/></method>
<method name="Refresh"/>
<method name="IdleStarted"/>
<method name="ActivityResumed"/>
</interface></node>"#;

struct Tray {
    _indicator: AppIndicator,
    open: gtk::MenuItem,
    quit: gtk::MenuItem,
    linux: gtk::MenuItem,
    custom: gtk::MenuItem,
    auto: gtk::MenuItem,
    keyboard: gtk::MenuItem,
    modes: Vec<gtk::MenuItem>,
    performance: gtk::MenuItem,
    handle: AppHandle,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

fn selected(label: &str, active: bool) -> String {
    if active {
        format!("✓  {label}")
    } else {
        label.to_string()
    }
}

struct Snapshot {
    mode: Option<Mode>,
    writable: bool,
    initializing: bool,
    linux: String,
    supported: Vec<String>,
    auto: bool,
    can_toggle: bool,
    profiles: Option<(String, Vec<profiles::Item>)>,
}

impl Snapshot {
    fn read(q: &Queue) -> Self {
        let v = q.automatic.view();
        let auto = v["enabled"] == true;
        let controller = Controller::read();
        let mut state = crate::platform::State::default();
        state.read_profiles();
        Self {
            mode: controller.reading().map(|r| r.mode),
            writable: controller.reading().is_some_and(|r| {
                r.writable
                    && (crate::e20::on_ac() == Some(true)
                        || crate::e20::profile_evidence(controller, crate::e20::on_ac())
                            == Some(r.mode))
            }),
            initializing: controller == Controller::Initializing,
            linux: state.active,
            supported: state.profiles,
            auto,
            can_toggle: v["persisted"].is_boolean() && (auto || crate::e20::local_profiles()),
            profiles: profiles::read().ok(),
        }
    }
}

// GTK updates run on the main thread. State reads can block on a busy
// controller, so never do those in an AppIndicator callback.
pub(super) fn refresh(handle: &AppHandle, update_window: bool) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let app = handle.clone();
    if update_window {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.eval("window.dispatchEvent(new Event('xmg-update'))");
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        // A tray launched before the EC is ready still gets immediate
        // access to display, Linux and preferences. Retry only the recognized
        // boot signature and stop as soon as the controller stabilizes.
        for attempt in 0..=45 {
            if attempt != 0 {
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            if LAST.load(Ordering::Relaxed) != id {
                return;
            }
            let snapshot = Snapshot::read(&app.state::<Arc<Queue>>());
            let again = snapshot.initializing;
            let _ = app.run_on_main_thread(move || {
                if LAST.load(Ordering::Relaxed) != id {
                    return;
                }
                TRAY.with_borrow(|slot| {
                    if let Some(tray) = slot {
                        tray.open.set_label(tr::tray_open());
                        tray.quit.set_label(tr::tray_quit());
                        tray.keyboard.set_label(tr::tray_keyboard());
                        tray.auto
                            .set_label(&selected(tr::ui_automatic_switching(), snapshot.auto));
                        tray.auto.set_sensitive(snapshot.can_toggle);
                        for (target, item) in Mode::ALL.into_iter().zip(&tray.modes) {
                            item.set_label(&selected(
                                target.label(),
                                snapshot.mode == Some(target),
                            ));
                            item.set_sensitive(
                                snapshot.writable
                                    && (snapshot.auto || snapshot.mode != Some(target)),
                            );
                        }
                        submenus(tray, snapshot);
                    }
                });
            });
            if !again {
                break;
            }
        }
    });
}

fn show(app: &AppHandle, page: Option<&'static str>) -> tauri::Result<()> {
    if app.try_state::<gio::DBusConnection>().is_some() {
        refresh(app, false);
    }
    if let Some(window) = app.get_webview_window("main") {
        window.show()?;
        app.state::<Arc<Sensors>>().resume();
        window.unminimize()?;
        window.set_focus()?;
        window.eval("window.dispatchEvent(new Event('xmg-show'))")?;
        if let Some(page) = page {
            // Only fixed route names from route() can reach the webview.
            window.eval(format!(
                "if (typeof navigate === 'function') navigate('{page}')"
            ))?;
        }
    } else {
        if let Some(page) = page {
            let _ = app.state::<Launch>().first_page.set(page);
        }
        WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?.build()?;
    }
    Ok(())
}

pub(super) fn feedback(result: Result<&str, &str>) {
    let text = result.unwrap_or_else(|e| e);
    let _ = std::process::Command::new("/usr/bin/notify-send")
        .args([
            "-a",
            "XMG Control Center",
            "-t",
            "3000",
            "XMG Control Center",
            text,
        ])
        .status();
}

fn quick(
    app: &AppHandle,
    menu: &gtk::Menu,
    label: &str,
    choice: impl Fn() -> Result<Change, &'static str> + Send + Sync + 'static,
) -> gtk::MenuItem {
    let item = gtk::MenuItem::with_label(label);
    let handle = app.clone();
    let choice = Arc::new(choice);
    item.connect_activate(move |_| {
        let app = handle.clone();
        let f = choice.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let queue = app.state::<Arc<Queue>>();
            let outcome = f()
                .map_err(str::to_owned)
                .and_then(|change| queue.write(change, true));
            refresh(&app, true);
            feedback(outcome.as_deref().map_err(String::as_str));
        });
    });
    menu.append(&item);
    item
}

fn submenus(tray: &Tray, data: Snapshot) {
    tray.performance.set_label(tr::performance());
    tray.linux.set_label(tr::linux_profile());
    tray.custom.set_label(tr::custom_profiles());
    let linux = gtk::Menu::new();
    for (key, label) in [
        ("power-saver", tr::power_saver()),
        ("balanced", tr::balanced()),
        ("performance", tr::performance()),
    ] {
        quick(
            &tray.handle,
            &linux,
            &selected(label, data.linux == key),
            move || {
                Ok(Change::Linux {
                    profile: key.into(),
                })
            },
        )
        .set_sensitive(!data.linux.is_empty() && data.supported.iter().any(|p| p == key));
    }
    linux.show_all();
    tray.linux.set_submenu(Some(&linux));
    tray.linux
        .set_sensitive(!data.supported.is_empty() && !data.linux.is_empty());
    let custom = gtk::Menu::new();
    let (revision, items) = data.profiles.unwrap_or_default();
    for item in &items {
        let id = item.id;
        let revision = revision.clone();
        quick(&tray.handle, &custom, &item.preset.name, move || {
            Ok(Change::Preset {
                id,
                revision: revision.clone(),
            })
        });
    }
    custom.show_all();
    tray.custom.set_submenu(Some(&custom));
    tray.custom.set_sensitive(!items.is_empty());
}

fn install(app: &AppHandle) {
    Appearance::read().activate();
    let mut menu = gtk::Menu::new();
    let open = gtk::MenuItem::with_label(tr::tray_open());
    let quit = gtk::MenuItem::with_label(tr::tray_quit());
    let performance = gtk::MenuItem::new();
    let linux = gtk::MenuItem::new();
    let custom = gtk::MenuItem::new();
    for (item, page) in [(&open, None), (&performance, Some("performance"))] {
        let handle = app.clone();
        item.connect_activate(move |_| {
            if let Err(e) = show(&handle, page) {
                eprintln!("{}: {e}", tr::error())
            }
        });
    }
    let handle = app.clone();
    quit.connect_activate(move |_| {
        if handle
            .state::<Arc<Queue>>()
            .upgrade_gate
            .try_lock()
            .is_err()
        {
            feedback(Err(tr::wait()));
            return;
        }
        let app = handle.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = app.state::<Arc<Queue>>().stop() {
                feedback(Err(e))
            }
            app.exit(0);
        });
    });
    menu.append(&open);
    menu.append(&gtk::SeparatorMenuItem::new());
    let mut modes = Vec::new();
    for target in Mode::ALL {
        let item = quick(app, &menu, target.label(), move || {
            Ok(Change::QuickProfile { target })
        });
        item.set_sensitive(false);
        modes.push(item);
    }
    let h = app.clone();
    let auto = quick(app, &menu, tr::ui_automatic_switching(), move || {
        let status = h.state::<Arc<Queue>>().automatic.view();
        Ok(Change::ToggleAutomatic {
            revision: status["revision"]
                .as_str()
                .ok_or_else(tr::state_changed)?
                .into(),
            enabled: status["enabled"] != true,
        })
    });
    auto.set_sensitive(false);
    menu.append(&linux);
    menu.append(&custom);
    menu.append(&performance);
    let keyboard = quick(app, &menu, tr::tray_keyboard(), || {
        Ok(Change::ToggleKeyboard)
    });
    menu.append(&gtk::SeparatorMenuItem::new());
    menu.append(&quit);
    let mut tray = Tray {
        _indicator: AppIndicator::new(ICON, ICON),
        open,
        quit,
        linux,
        custom,
        auto,
        keyboard,
        modes,
        performance,
        handle: app.clone(),
    };
    tray.performance.set_label(tr::performance());
    tray.linux.set_label(tr::linux_profile());
    tray.custom.set_label(tr::custom_profiles());
    menu.show_all();
    tray._indicator.set_title("XMG Control Center");
    tray._indicator.set_menu(&mut menu);
    tray._indicator.set_status(AppIndicatorStatus::Active);
    TRAY.with_borrow_mut(|slot| *slot = Some(tray));
    refresh(app, false);
}

// Export before claiming the name so two simultaneous launches cannot race
// between an ownership check and registration of the Show handler.
fn primary(app: &AppHandle) -> Result<bool, Box<dyn std::error::Error>> {
    let bus = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)?;
    let interface = gio::DBusNodeInfo::for_xml(XML)?
        .lookup_interface(NAME)
        .unwrap();
    let handle = app.clone();
    bus.register_object(PATH, &interface)
        .method_call(move |_, _, _, _, method, params, invocation| {
            if matches!(method, "IdleStarted" | "ActivityResumed") {
                handle
                    .state::<Arc<Queue>>()
                    .idle
                    .signal(method == "IdleStarted");
                invocation.return_value(None);
                return;
            }
            if method == "Refresh" {
                refresh(&handle, true);
                invocation.return_value(None);
                return;
            }
            let (name,) = params.get::<(String,)>().unwrap_or_default();
            let page = if name.is_empty() {
                None
            } else if let Some(known) = route(&name) {
                Some(known)
            } else {
                invocation
                    .return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", "Unknown page");
                return;
            };
            match show(&handle, page) {
                Ok(()) => invocation.return_value(None),
                Err(e) => invocation
                    .return_dbus_error("org.freedesktop.DBus.Error.Failed", &e.to_string()),
            }
        })
        .build()?;
    let reply = bus.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        Some(&(NAME, 4u32).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        2000,
        None::<&gio::Cancellable>,
    )?;
    if reply.get::<(u32,)>() == Some((1,)) {
        app.manage(bus);
        return Ok(true);
    }
    let launch = app.state::<Launch>();
    if !launch.tray {
        let page = if launch.explicit_page {
            launch.route
        } else {
            ""
        };
        bus.call_sync(
            Some(NAME),
            PATH,
            NAME,
            "Show",
            Some(&(page,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            8000,
            None::<&gio::Cancellable>,
        )?;
    }
    Ok(false)
}

pub(super) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let launch = app.state::<Launch>();
    if !launch.writable() {
        show(app.handle(), None)?;
        return Ok(());
    }
    match primary(app.handle()) {
        Ok(true) => {}
        Ok(false) => {
            app.handle().exit(0);
            return Ok(());
        }
        Err(err) => {
            eprintln!("{}: {err}", tr::error());
            if launch.tray {
                app.handle().exit(1);
            } else {
                show(app.handle(), None)?;
            }
            return Ok(());
        }
    }
    let handle = app.handle().clone();
    app.state::<Arc<Queue>>().automatic.claim();
    install(app.handle());
    super::updates::Updates::start(&app.state::<Arc<super::updates::Updates>>());
    let queue = app.state::<Arc<Queue>>().inner().clone();
    let observer = Arc::downgrade(&queue);
    std::thread::Builder::new()
        .name("xmg-light".into())
        .spawn(move || super::resume::watch(observer))?;
    std::thread::Builder::new()
        .name("xmg-profiles".into())
        .spawn(move || Automatic::run(queue, move || refresh(&handle, true)))?;
    if !launch.tray {
        show(app.handle(), None)?;
    }
    Ok(())
}

pub(super) fn window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window
            .state::<Arc<Queue>>()
            .upgrade_gate
            .try_lock()
            .is_err()
        {
            api.prevent_close();
            feedback(Err(tr::wait()));
            return;
        }
        if window.try_state::<gio::DBusConnection>().is_some()
            && crate::platform::tray_available()
            && window.hide().is_ok()
        {
            api.prevent_close();
            window.state::<Arc<Sensors>>().inner().pause();
            if let Some(view) = window.get_webview_window("main") {
                let _ = view.eval("window.dispatchEvent(new Event('xmg-hide'))");
            }
        } else if window.try_state::<gio::DBusConnection>().is_some() {
            api.prevent_close();
            let app = window.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = app.state::<Arc<Queue>>().stop() {
                    feedback(Err(e));
                }
                app.exit(0);
            });
        }
    }
}
