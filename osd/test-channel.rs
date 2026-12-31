//! Isolated Rust client used by the CTest interoperability check.
#![forbid(unsafe_code)]
#[path = "../src/session.rs"]
mod session;

fn main() {
    // The test runner supplies a private, freshly created runtime directory.
    let path = std::env::var("XDG_RUNTIME_DIR").unwrap();
    assert!(path.starts_with("/tmp/xmg-ipc-"));
    // The test runner advances a simulated boot clock during authentication.
    if std::env::args().nth(1).as_deref() == Some("paired") {
        let choice = session::Choice::Xmg {
            target: "enthusiast",
            paired: true,
        };
        session::coordinate(choice, "unconfirmed", || {
            use std::io::Write;
            println!("reserved");
            std::io::stdout().flush().unwrap();
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer).unwrap();
            if answer == "finish\n" {
                Ok(())
            } else {
                Err("cancelled")
            }
        })
        .unwrap();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("locked") {
        assert!(session::restoring());
        assert!(session::reserve(false).is_none());
        return;
    }
    assert!(!session::restoring());
    let login = session::reserve(true).unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("locked")
        .status()
        .unwrap();
    assert!(result.success());
    drop(login);
    let _auto = session::reserve(false).unwrap();
    session::switching_notice(Some("Overboost"));
    session::switching_notice(None);
    let mut sends = 0;
    for (choice, expected) in [
        (
            session::Choice::Xmg {
                target: "enthusiast",
                paired: false,
            },
            Ok(()),
        ),
        (
            session::Choice::Xmg {
                target: "overboost",
                paired: true,
            },
            Err("cancelled"),
        ),
        (session::Choice::Linux, Ok(())),
    ] {
        let result = session::coordinate(choice, "unconfirmed", || {
            sends += 1;
            expected
        });
        assert_eq!(result, expected);
    }
    assert_eq!(sends, 3);
}
