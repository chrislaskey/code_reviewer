//! The app's version, `app_core::version`.

/// The app's version, such as `0.1.0`.
#[tauri::command]
pub fn version_get() -> &'static str {
    app_core::version::VERSION
}
