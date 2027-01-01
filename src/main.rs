#![forbid(unsafe_code)]
mod advanced;
mod app;
mod battery;
mod config;
mod cooling;
mod diagnostics;
mod driver_stats;
mod e20;
mod effects;
mod gpu;
mod i18n;
mod keyboard;
mod keyboard_boot;
mod metrics;
mod monitor;
mod pack;
mod platform;
mod session;
mod startup;
mod thermal;
mod turbo;

use crate::i18n as tr;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--trace-ec") {
        let count = args
            .get(2)
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| (1..=60).contains(n));
        let Some(count) = count.filter(|_| args.len() == 3 && args[1] == "--trace-ec") else {
            eprintln!("xmg-control-center --trace-ec <1..60>");
            std::process::exit(2)
        };
        if !cooling::trace(count) {
            std::process::exit(1);
        }
        return;
    }
    if args.len() == 2 && args[1] == "--sync-keyboard-boot" {
        if !keyboard_boot::system() || !e20::authorized_user() {
            eprintln!("{}", tr::boot_failed());
            std::process::exit(1);
        }
        if let Err(e) = keyboard_boot::sync() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if args.len() == 2 && args[1] == "--save-session" {
        if let Err(e) = startup::save_current() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if args.len() == 2 && matches!(args[1].as_str(), "--restore-session" | "--check-restore") {
        if !startup::restore(args[1] == "--check-restore") {
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--version") {
        println!("XMG Control Center {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--diagnose") {
        diagnostics::report();
        return;
    }
    if args.iter().any(|a| a == "--helper") {
        eprintln!("{}", tr::no_privileges());
        std::process::exit(2)
    }
    app::run(&args[1..]);
}
