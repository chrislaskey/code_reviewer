// The `migrate!` macro reads the migration files at compile time, and a new
// file alone would not make Cargo compile again, so this tells it to.
//
// The app's version is `tauri/tauri.conf.json`'s, the one every release
// takes, see `app_core::version`; it reaches the code as `APP_VERSION`.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=migrations");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let config_path = manifest_dir.join("../tauri/tauri.conf.json");
    println!("cargo:rerun-if-changed={}", config_path.display());
    let config = read_json(&config_path);
    let version = config["version"]
        .as_str()
        .expect("tauri/tauri.conf.json needs a \"version\"");
    println!("cargo:rustc-env=APP_VERSION={version}");
}

fn read_json(path: &PathBuf) -> serde_json::Value {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("could not parse {}: {error}", path.display()))
}
