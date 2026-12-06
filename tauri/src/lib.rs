//! The desktop and mobile app: one window showing the Svelte pages
//! (`../svelte`), and a Tauri command per `app_core` function the pages
//! call, one module per resource at the path of the core module it
//! calls, `app::posts`, each command named resource first, `posts_list`,
//! since the commands are one namespace, see
//! `docs/design/code-organization-axum-tauri-svelte.md`. The app keeps a
//! SQLite file per account signed in on it and one of them active, see
//! `device_accounts`; the other commands read and write the active one
//! as its user, see `user_auth` and `accounts`, and it syncs with the web
//! server, see `sync`. A sign-in happens in the system browser, see
//! `accounts`. On iOS the bar above the keyboard is
//! hidden, see `keyboard_accessory_bar`, and the web view is shortened
//! to above the keyboard, see `web_view_keyboard_resize`. With the
//! `server` feature the desktop runs the web server while it is open,
//! see `web_server`, and closing its window hides it: the app and the
//! server stop when it quits. A link in the app's scheme opens a phone's
//! app with a server's address, see `server_links`.

mod accounts;
mod app;
mod command_error;
#[cfg(all(debug_assertions, desktop))]
mod dev_directories;
mod device_accounts;
mod feature_flags;
#[cfg(target_os = "ios")]
mod keyboard_accessory_bar;
mod notifications_settings;
mod public_pages;
mod server_links;
mod server_urls;
mod servers;
mod setup_guide;
mod sync;
mod updates;
mod user_auth;
mod version;
#[cfg(all(feature = "server", desktop))]
mod web_server;
mod web_server_phone_sign_in;
#[cfg(target_os = "ios")]
mod web_view_keyboard_resize;

use tauri::{Manager, WindowEvent};

pub(crate) const MAIN_WINDOW: &str = "main";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg_attr(not(all(debug_assertions, desktop)), allow(unused_mut))]
    let mut context = tauri::generate_context!();
    #[cfg(all(debug_assertions, desktop))]
    dev_directories::apply(&mut context);
    let builder = tauri::Builder::default();
    // First, so a second copy of the app shows this one's window and quits
    #[cfg(all(feature = "server", desktop))]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(
            |app, _arguments, _cwd| {
                show_main_window(app);
            },
        ))
        .plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "ios")]
    let builder = builder
        .plugin(tauri_plugin_storekit::init())
        .plugin(tauri_plugin_web_auth_session::init())
        .plugin(tauri_plugin_notifications::init())
        .plugin(tauri_plugin_deep_link::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Before the sync, which reaches the server
            #[cfg(all(feature = "server", desktop))]
            web_server::start(app);
            #[cfg(target_os = "ios")]
            keyboard_accessory_bar::hide();
            #[cfg(target_os = "ios")]
            web_view_keyboard_resize::start(app)?;
            device_accounts::open_and_manage(app)?;
            app.manage(server_links::ServerLinks::default());
            #[cfg(target_os = "ios")]
            server_links::start(app);
            #[cfg(desktop)]
            app.manage(accounts::sign_in_loopback::AccountsLoopback::default());
            // Before the sync, whose timer reads whether the stream is open
            updates::setup(app);
            sync::setup(app)?;
            accounts::store_transactions::spawn_send_unfinished(app.handle().clone());
            #[cfg(desktop)]
            app::session_notifications::spawn(app.handle().clone());
            accounts::push_tokens::spawn_send_if_allowed(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == MAIN_WINDOW && came_to_foreground(event) {
                sync::spawn_on_foreground(window.app_handle());
            }
            // The server keeps running for the phone until the app quits
            #[cfg(all(feature = "server", desktop))]
            if window.label() == MAIN_WINDOW
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            app::current_user::current_user_get,
            app::current_user::current_user_update,
            app::current_community::current_community_get,
            app::current_community::current_community_update,
            app::last_visited_page::last_visited_page_get,
            app::last_visited_page::last_visited_page_update,
            app::avatars::uploads::avatars_uploads_create,
            app::avatars::avatars_update,
            accounts::accounts_sign_in_start,
            accounts::accounts_sign_in_pending,
            accounts::accounts_sign_in_finish,
            accounts::accounts_sign_in_cancel,
            accounts::accounts_sign_out,
            accounts::password::accounts_password_get,
            accounts::password::accounts_password_update,
            accounts::preferences::accounts_preferences_get,
            accounts::preferences::accounts_preferences_update,
            accounts::push_tokens::accounts_push_tokens_available,
            accounts::push_tokens::accounts_push_tokens_update,
            accounts::deletions::code::accounts_deletions_code_create,
            accounts::deletions::accounts_deletions_create,
            accounts::deletions::accounts_deletions_preview,
            app::communities::communities_list,
            app::communities::communities_get,
            app::communities::communities_create,
            app::communities::communities_update,
            app::communities::communities_settings_update,
            app::communities::communities_delete,
            app::invites::invites_create,
            app::invites::invites_list,
            app::invites::invites_get_by_code,
            app::invites::invites_accept_by_code,
            app::invites::invites_accept,
            app::invites::invites_decline,
            app::join_requests::join_requests_create,
            app::join_requests::join_requests_list,
            app::join_requests::join_requests_cancel,
            app::join_requests::join_requests_list_of_community,
            app::join_requests::join_requests_approve,
            app::join_requests::join_requests_decline,
            app::memberships::memberships_create,
            app::memberships::memberships_list,
            app::memberships::memberships_delete,
            app::memberships::memberships_update,
            public_pages::public_pages_open,
            app::communities_feed::communities_feed_get,
            app::communities_feed::communities_feed_unseen_count,
            app::personal_feed::personal_feed_get,
            app::personal_feed::personal_feed_unseen_count,
            app::feeds_viewed::feeds_viewed_update,
            sync::sync_run,
            sync::sync_status,
            sync::sync_modes_list,
            sync::sync_set_offline,
            sync::conflicts::conflicts_list,
            sync::conflicts::conflicts_reapply,
            sync::conflicts::conflicts_try_again,
            sync::conflicts::conflicts_delete,
            sync::pending_changes::pending_changes_list,
            device_accounts::device_accounts_list,
            device_accounts::device_accounts_switch,
            device_accounts::device_accounts_switch_next,
            device_accounts::device_accounts_deactivate,
            device_accounts::device_accounts_remove,
            device_accounts::servers::device_servers_create,
            servers::multi_server_get,
            servers::servers_current_get,
            feature_flags::feature_flags_current_list,
            servers::servers_get,
            version::version_get,
            notifications_settings::notifications_settings_open,
            setup_guide::setup_guide_get,
            setup_guide::setup_guide_steps_update,
            app::first_account::first_account_create,
            app::local_users::local_users_can_create,
            app::local_users::local_users_create,
            app::local_users::local_users_move,
            app::local_users::local_users_keep_separate,
            accounts::products::accounts_products_list,
            accounts::products::accounts_products_get,
            accounts::checkouts::accounts_checkouts_create,
            accounts::checkouts::accounts_checkouts_get,
            accounts::purchases::accounts_purchases_list,
            accounts::purchases::accounts_purchases_get,
            accounts::subscriptions::accounts_subscriptions_list,
            accounts::subscriptions::accounts_subscriptions_get,
            accounts::subscriptions::accounts_subscriptions_update,
            accounts::subscriptions::portal::accounts_subscriptions_portal_create,
            accounts::store_transactions::accounts_store_get,
            accounts::store_transactions::accounts_store_transactions_create,
            accounts::store_transactions::accounts_store_transactions_restore,
            accounts::subscriptions::accounts_subscriptions_manage_open,
            app::reviews::reviews_branches_list,
            app::reviews::reviews_file_changes_list,
            app::reviews::reviews_function_diffs_list,
            app::reviews::reviews_file_diffs_list,
            app::traces::traces_tests_list,
            app::traces::traces_call_stacks_get,
            app::sessions::sessions_settings_get,
            app::sessions::sessions_directories_get,
            app::sessions::sessions_directories_update,
            app::sessions::sessions_default_port_get,
            app::sessions::sessions_list,
            app::sessions::sessions_create,
            app::sessions::sessions_get,
            app::sessions::sessions_delete,
            app::sessions::sessions_chat_get,
            app::sessions::sessions_prompts_create,
            app::sessions::sessions_prompt_images_create,
            app::sessions::sessions_continuations_create,
            app::sessions::sessions_commits_create,
            app::sessions::sessions_rebases_create,
            app::sessions::sessions_merges_create,
            app::sessions::sessions_terminal_windows_create,
            app::sessions::sessions_browser_open,
            app::sessions::sessions_artifacts_open,
            app::sessions::sessions_bell_get,
            app::sessions::sessions_bell_update,
            web_server_phone_sign_in::web_server_phone_sign_in_get,
            server_links::server_links_take
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|_app, _event| match _event {
            #[cfg(all(feature = "server", desktop))]
            tauri::RunEvent::Exit => web_server::stop(_app),
            // A click on the Dock icon shows the window closed before
            #[cfg(all(feature = "server", target_os = "macos"))]
            tauri::RunEvent::Reopen { .. } => show_main_window(_app),
            _ => {}
        });
}

/// Shows the main window and brings it to the front.
#[cfg(all(feature = "server", desktop))]
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The window gained focus, or the app resumed on a phone, which Tauri
/// only reports on mobile builds.
fn came_to_foreground(event: &WindowEvent) -> bool {
    #[cfg(mobile)]
    if matches!(event, WindowEvent::Resumed) {
        return true;
    }
    matches!(event, WindowEvent::Focused(true))
}
