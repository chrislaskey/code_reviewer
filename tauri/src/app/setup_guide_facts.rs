//! The app's native questions for its setup guide, see
//! `app_core::setup_guide::DeviceFacts`: each answered here, by its name,
//! before core decides the steps. A step's check reads the answer by the
//! same name. With no questions, every name reads as not applicable.

use tauri::AppHandle;

use app_core::setup_guide::DeviceFacts;

/// The answer to each of the app's native questions.
pub async fn get(_app: &AppHandle) -> DeviceFacts {
    DeviceFacts::default()
}
