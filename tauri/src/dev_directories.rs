//! Where a debug build keeps what it writes, apart from the installed
//! app's, which a developer may also run on the same Mac. On macOS it is
//! the `dev` folder of the app's own, so deleting `<identifier>` in
//! Application Support removes both.
//!
//! - **Data, cache and logs**: Tauri's `appDirectoriesOverride`, so the
//!   app data directory is `<identifier>/dev`, the cache `dev/caches` and
//!   the logs `dev/logs`. `DATA_DIR` still wins for the databases.
//! - **The webview's storage** (localStorage: signed in, theme, language):
//!   a data store of its own, `webview_data_store`, for every window.
//!
//! `bin/lib/dev_data.sh` names the same folder for `bin/dev` and
//! `bin/reset`; a test keeps them equal. `dev` is reserved: the release
//! build never writes an entry of that name in its data directory.

use sha2::{Digest, Sha256};
use tauri::utils::config::AppDirectoriesOverride;

/// The folder of the debug build inside the app's own.
pub const DEV_FOLDER: &str = "dev";

/// The override's root, `$DATA/<identifier>/dev`: Tauri resolves `$DATA`
/// to Application Support on macOS.
pub fn root_for(identifier: &str) -> std::path::PathBuf {
    std::path::Path::new("$DATA")
        .join(identifier)
        .join(DEV_FOLDER)
}

/// The id of the debug webview's data store: the first 16 bytes of the
/// SHA-256 of `<identifier>.dev`, the same on every run.
pub fn webview_data_store(identifier: &str) -> [u8; 16] {
    let digest = Sha256::digest(format!("{identifier}.{DEV_FOLDER}"));
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    id
}

/// Points a debug build's directories and webview storage at the dev
/// ones, before the app is built.
pub fn apply(context: &mut tauri::Context<tauri::Wry>) {
    let config = context.config_mut();
    let identifier = config.identifier.clone();
    config.app.app_directories_override = Some(AppDirectoriesOverride::Root(root_for(&identifier)));
    for window in &mut config.app.windows {
        window.data_store_identifier = Some(webview_data_store(&identifier));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_is_the_dev_folder_of_the_identifier() {
        assert_eq!(
            root_for("com.example.app"),
            std::path::Path::new("$DATA/com.example.app/dev")
        );
    }

    #[test]
    fn data_store_differs_by_identifier_and_repeats() {
        assert_eq!(webview_data_store("a.b"), webview_data_store("a.b"));
        assert_ne!(webview_data_store("a.b"), webview_data_store("a.c"));
    }

    /// `bin/dev` and `bin/reset` name the folder in shell; it is the same.
    #[cfg(target_os = "macos")]
    #[test]
    fn shell_helper_names_the_same_folder() {
        let identifier = app_core::app::identity::APP_IDENTIFIER;
        let home = std::env::var("HOME").unwrap();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../bin/lib/dev_data.sh");
        let output = std::process::Command::new("bash")
            .args([script, "root"])
            .env_remove("DATA_DIR")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let expected = format!("{home}/Library/Application Support/{identifier}/dev");
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), expected);
    }
}
