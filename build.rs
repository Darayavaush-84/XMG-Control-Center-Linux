use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=assets/icon.png");
    let mut catalogs = BTreeMap::new();
    for entry in fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|v| v.to_str()) != Some("json") {
            continue;
        }
        let code = path.file_stem().unwrap().to_str().unwrap().to_owned();
        assert!(code.len() == 2 && code.bytes().all(|c| c.is_ascii_lowercase()));
        let catalog: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let flag = catalog["flag"].as_str().unwrap();
        assert!(flag.len() == 2 && flag.bytes().all(|c| c.is_ascii_lowercase()));
        assert!(
            PathBuf::from(format!("ui/flags/{flag}.svg")).is_file(),
            "{code}: missing flag"
        );
        assert!(!catalog["name"].as_str().unwrap().trim().is_empty());
        catalogs.insert(code, catalog);
    }
    let base = catalogs["en"]["messages"].as_object().unwrap();
    for (code, catalog) in &catalogs {
        let messages = catalog["messages"].as_object().unwrap();
        assert_eq!(
            messages.len(),
            base.len(),
            "{code}: different message count"
        );
        for key in base.keys() {
            assert!(
                messages
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty()),
                "{code}: missing {key}"
            );
        }
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catalogs.json"),
        serde_json::to_vec(&catalogs).unwrap(),
    )
    .unwrap();
    tauri_build::build();
}
