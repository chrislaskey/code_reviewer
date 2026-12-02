//! The staff member the request is from, for the ops pages.

use axum::{Extension, Json};
use serde::Serialize;
use uuid::Uuid;

/// A staff member: whose request it is, and what their user roles hold.
#[derive(Clone, Debug, Serialize)]
pub struct CurrentStaff {
    pub user_id: Uuid,
    pub permissions: Vec<&'static str>,
}

/// `GET /api/ops/current-staff`: the request's staff member.
pub async fn get(Extension(staff): Extension<CurrentStaff>) -> Json<CurrentStaff> {
    Json(staff)
}
