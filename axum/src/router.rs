//! Every route: the JSON API under `/api`, grouped by app as core is,
//! with the ops app's under `/api/ops`, see `ops`, what the server says
//! it is under `/api/servers`, see `servers`, the public website's
//! pages, see `public_pages`, the ops app's pages, then the Svelte pages.
//! A path none of them and the built files don't know gets `index.html`,
//! so the pages' router (`svelte/src/lib/router.js`) shows the page at
//! that path, and every page is reloadable and linkable.

use std::path::Path;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{Method, StatusCode, Uri};
use axum::middleware;
use axum::routing::{any, delete, get, post, put};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::accounts::{
    app_store_notifications, checkouts, deletions, password, preferences, products, purchases,
    push_tokens, store_transactions, stripe_events, subscriptions, trial_users, unsubscribes,
};
use crate::api_error::ApiError;
use crate::app::{
    avatars, communities, communities_feed, current_community, current_user, feeds_viewed, invites,
    join_requests, memberships, personal_feed, reviews, sessions, traces,
};
use crate::state::AppState;
use crate::sync;
use crate::updates;
use crate::{
    accounts, feature_flags, ops, public_pages, rate_limits, servers, setup_guide, version,
};

pub fn router(svelte_dist: &Path, ops_dist: &Path, state: AppState) -> Router {
    let pages = ServeDir::new(svelte_dist).fallback(ServeFile::new(svelte_dist.join("index.html")));
    Router::new()
        .merge(app_api())
        .merge(sync_api(&state))
        .merge(accounts_api(&state))
        .route("/api/version", get(version::get))
        .route("/api/setup-guide", get(setup_guide::get))
        .merge(servers_api(&state))
        .merge(ops::api(state.clone()))
        .route("/api", any(api_not_found))
        .route("/api/{*path}", any(api_not_found))
        .with_state(state.clone())
        .merge(public_pages::router(svelte_dist))
        .merge(ops::pages(ops_dist, state.clone()))
        .fallback_service(pages)
        .layer(TraceLayer::new_for_http())
}

/// The app's API, `app`.
fn app_api() -> Router<AppState> {
    Router::new()
        .route(
            "/api/users/current",
            get(current_user::get).put(current_user::update),
        )
        .route(
            "/api/communities/current",
            get(current_community::get).put(current_community::update),
        )
        .route(
            "/api/feature-flags/current",
            get(feature_flags::list_current),
        )
        .route("/api/users/current/feed", get(personal_feed::get))
        .route(
            "/api/users/current/feed/unseen",
            get(personal_feed::unseen_count),
        )
        .route(
            "/api/users/current/feed/viewed",
            put(feeds_viewed::personal_update),
        )
        .route("/api/users/current/updates", get(updates::get))
        .route("/api/users/current/avatar", put(avatars::update))
        .route(
            "/api/users/current/avatar/uploads",
            post(avatars::uploads::create),
        )
        .route(
            "/api/communities",
            get(communities::list).post(communities::create),
        )
        .route(
            "/api/communities/{id}",
            get(communities::get)
                .put(communities::update)
                .delete(communities::delete),
        )
        .route(
            "/api/communities/{community_id}/feed",
            get(communities_feed::get),
        )
        .route(
            "/api/communities/{community_id}/feed/unseen",
            get(communities_feed::unseen_count),
        )
        .route(
            "/api/communities/{community_id}/feed/viewed",
            put(feeds_viewed::community_update),
        )
        .route(
            "/api/communities/{id}/settings",
            put(communities::settings_update),
        )
        .route(
            "/api/communities/{community_id}/membership",
            post(memberships::create).delete(memberships::delete),
        )
        .route("/api/reviews/branches", get(reviews::branches_list))
        .route(
            "/api/reviews/file-changes",
            post(reviews::file_changes_list),
        )
        .route(
            "/api/reviews/function-diffs",
            post(reviews::function_diffs_list),
        )
        .route("/api/reviews/file-diffs", post(reviews::file_diffs_list))
        .route("/api/traces/tests", post(traces::tests_list))
        .route("/api/traces/call-stacks", post(traces::call_stacks_get))
        .route("/api/sessions", get(sessions::list).post(sessions::create))
        .route("/api/sessions/settings", get(sessions::settings_get))
        .route(
            "/api/sessions/directories",
            get(sessions::directories_get).put(sessions::directories_update),
        )
        .route(
            "/api/sessions/default-port",
            get(sessions::default_port_get),
        )
        .route(
            "/api/sessions/{name}",
            get(sessions::get).delete(sessions::delete),
        )
        .route("/api/sessions/{name}/chat", get(sessions::chat_get))
        .route(
            "/api/sessions/{name}/prompts",
            post(sessions::prompts_create),
        )
        .route(
            "/api/sessions/{name}/prompt-images",
            post(sessions::prompt_images_create)
                .layer(DefaultBodyLimit::max(sessions::PROMPT_IMAGE_MAX_BYTES)),
        )
        .route(
            "/api/sessions/{name}/continuation",
            post(sessions::continuations_create),
        )
        .route(
            "/api/sessions/{name}/commit",
            post(sessions::commits_create),
        )
        .route(
            "/api/sessions/{name}/rebase",
            post(sessions::rebases_create),
        )
        .route("/api/sessions/{name}/merge", post(sessions::merges_create))
        .route(
            "/api/sessions/{name}/terminal-window",
            post(sessions::terminal_windows_create),
        )
        .route(
            "/api/sessions/{name}/browser-url",
            get(sessions::browser_url_get),
        )
        .route(
            "/api/sessions/{name}/artifacts-url",
            get(sessions::artifacts_url_get),
        )
        .route(
            "/api/sessions/{name}/bell",
            get(sessions::bell_get).put(sessions::bell_update),
        )
        .route(
            "/api/notifications/waiting",
            get(sessions::notifications_waiting_list),
        )
        .route("/artifacts", get(sessions::artifacts::index))
        .route("/artifacts/", get(sessions::artifacts::index))
        .route("/artifacts/{*path}", get(sessions::artifacts::get))
        .route(
            "/api/communities/{community_id}/memberships",
            get(memberships::list),
        )
        .route("/api/memberships/{id}", put(memberships::update))
        .route(
            "/api/communities/{community_id}/invites",
            post(invites::create),
        )
        .route("/api/invites", get(invites::list))
        .route("/api/invites/{id}", delete(invites::decline))
        .route("/api/invites/{id}/accept", post(invites::accept))
        .route("/api/invites/codes/{code}", get(invites::get_by_code))
        .route(
            "/api/invites/codes/{code}/accept",
            post(invites::accept_by_code),
        )
        .route(
            "/api/communities/{community_id}/join-requests",
            get(join_requests::list_of_community).post(join_requests::create),
        )
        .route("/api/join-requests", get(join_requests::list))
        .route("/api/join-requests/{id}", delete(join_requests::cancel))
        .route(
            "/api/join-requests/{id}/approve",
            post(join_requests::approve),
        )
        .route(
            "/api/join-requests/{id}/decline",
            post(join_requests::decline),
        )
}

/// The sync API, `sync`, for the devices: every route requires the
/// device's protocol version to be this server's, and every answer
/// carries this server's settings version.
fn sync_api(state: &AppState) -> Router<AppState> {
    Router::new()
        .route(
            "/api/sync/push",
            post(sync::push).layer(DefaultBodyLimit::max(app_core::sync::MAX_PUSH_BYTES)),
        )
        .route("/api/sync/pull", post(sync::pull))
        .route(
            "/api/sync/bytes/{table}/uploads",
            post(sync::bytes::uploads::create),
        )
        .route(
            "/api/sync/bytes/{table}/{id}/content",
            get(sync::bytes::content),
        )
        .route("/api/sync/backfill", post(sync::backfill))
        .route_layer(middleware::from_fn(sync::protocol_version_required))
        .layer(middleware::from_fn_with_state(
            state.server_settings.clone(),
            sync::settings_version_sent,
        ))
}

/// What this server says it is, and the servers it lists, rate limited
/// per client IP so names cannot be guessed quickly, see `servers`.
fn servers_api(state: &AppState) -> Router<AppState> {
    let listed = Router::new()
        .route("/api/servers/{name}", get(servers::get))
        .layer(rate_limits::per_ip_layer(state.trust_proxy_headers));
    Router::new()
        .route("/api/servers/current", get(servers::current::get))
        .route("/api/servers/current/settings", get(servers::settings::get))
        .merge(listed)
}

/// The accounts app's API, `accounts`: signing in and out, rate limited
/// per client IP, then the account and what it buys, refused when the
/// server's settings turn purchasing off.
fn accounts_api(state: &AppState) -> Router<AppState> {
    let sign_in = Router::new()
        .route("/api/accounts/sign-in", post(accounts::sign_in))
        .route("/api/accounts/code", post(accounts::code))
        .route("/api/accounts/code/resend", post(accounts::code_resend))
        .route(
            "/api/accounts/sign-in/confirm",
            post(accounts::sign_in_confirm),
        )
        .route(
            "/api/accounts/sign-in/password",
            post(accounts::sign_in_password),
        )
        .route(
            "/api/accounts/current/password",
            get(password::get).put(password::update),
        )
        .route(
            "/api/accounts/current/preferences",
            get(preferences::get).put(preferences::update),
        )
        .route("/api/accounts/current/push-token", put(push_tokens::update))
        .route("/api/accounts/device-token", post(accounts::device_token))
        .route("/api/accounts/sign-out", delete(accounts::sign_out))
        .route(
            "/api/accounts/deletions/code",
            post(deletions::code::create),
        )
        .route("/api/accounts/deletions", post(deletions::create))
        .route("/api/accounts/deletions/preview", get(deletions::preview))
        .route(
            "/api/accounts/trial",
            get(trial_users::get).post(trial_users::create),
        )
        .route("/api/accounts/unsubscribes", post(unsubscribes::create))
        .layer(rate_limits::per_ip_layer(state.trust_proxy_headers));
    let purchasing = Router::new()
        .route("/api/accounts/webhooks/stripe", post(stripe_events::create))
        .route(
            "/api/accounts/webhooks/app-store",
            post(app_store_notifications::create),
        )
        .route(
            "/api/accounts/store-transactions",
            post(store_transactions::create),
        )
        .route("/api/accounts/products", get(products::list))
        .route("/api/accounts/products/{id}", get(products::get))
        .route("/api/accounts/checkouts", post(checkouts::create))
        .route("/api/accounts/checkouts/{id}", get(checkouts::get))
        .route("/api/accounts/purchases", get(purchases::list))
        .route("/api/accounts/purchases/{id}", get(purchases::get))
        .route("/api/accounts/subscriptions", get(subscriptions::list))
        .route(
            "/api/accounts/subscriptions/{id}",
            get(subscriptions::get).put(subscriptions::update),
        )
        .route(
            "/api/accounts/subscriptions/{id}/portal",
            post(subscriptions::portal::create),
        )
        .route_layer(middleware::from_fn_with_state(
            state.server_settings.clone(),
            accounts::purchasing_enabled,
        ));
    Router::new().merge(sign_in).merge(purchasing)
}

/// An API path no route has: a JSON 404, so a page asking a server that
/// lacks the route sees an error and not the pages' HTML.
pub(crate) async fn api_not_found(method: Method, uri: Uri) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        format!("The server has no API route {method} {}", uri.path()),
    )
}
