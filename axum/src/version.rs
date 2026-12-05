//! `GET /api/version`: the app's version, `app_core::version`. It needs
//! no user.

use axum::Json;

pub async fn get() -> Json<&'static str> {
    Json(app_core::version::VERSION)
}
