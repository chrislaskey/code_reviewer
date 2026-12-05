//! The app's version, one for every release and release type: the
//! `version` in `tauri/tauri.conf.json`, which `bin/build` takes too,
//! read when core is built, see `build.rs`. The workspace's
//! `Cargo.toml` and `svelte/package.json` keep the same number, which a
//! test checks.

/// The app's version, such as `0.1.0`.
pub const VERSION: &str = env!("APP_VERSION");

#[cfg(test)]
mod tests {
    use std::fs;

    use super::VERSION;

    fn read_from_root(path: &str) -> String {
        let path = format!("{}/../{path}", env!("CARGO_MANIFEST_DIR"));
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("could not read {path}: {error}"))
    }

    #[test]
    fn version_is_the_workspaces() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn version_is_the_pages_package() {
        let package: serde_json::Value =
            serde_json::from_str(&read_from_root("svelte/package.json")).expect("valid JSON");
        assert_eq!(package["version"], VERSION);
    }
}
