//! The first account of the server this app runs, see
//! `app_core::app::first_account` and `docs/plans/first-account-desktop.md`.
//! The command calls the server's core in this process, with no route,
//! so only this app's own pages can make it. It then signs this device
//! in to the new account with the same device code a browser sign-in
//! ends in, see `accounts::sign_in_finish`.

use tauri::{AppHandle, State};

use crate::command_error::CommandError;
use crate::device_accounts::{DeviceAccounts, SignInFinished};

/// Makes the server's first account with its email and password, and
/// signs this device in to it. Refused once the server has an account.
#[tauri::command]
pub async fn first_account_create(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    email: String,
    password: String,
    password_again: String,
) -> Result<SignInFinished, CommandError> {
    create(&app, &device, &email, &password, &password_again).await
}

#[cfg(all(feature = "server", desktop))]
async fn create(
    app: &AppHandle,
    device: &DeviceAccounts,
    email: &str,
    password: &str,
    password_again: &str,
) -> Result<SignInFinished, CommandError> {
    use app_core::accounts;
    use app_core::app::first_account;

    let server_deployment =
        crate::web_server::deployment(app).ok_or("This app's server is not running")?;
    first_account::create(&server_deployment, email, password, password_again)
        .await
        .map_err(|error| error.to_string())?;
    let server = device.default_server().await?;
    let (verifier, challenge) = accounts::verifier_and_challenge();
    device
        .sign_in_start(server.id, &verifier, Some(email))
        .await?;
    let code =
        accounts::sign_in_with_password_for_device(&server_deployment, email, password, &challenge)
            .await?;
    Ok(crate::accounts::sign_in_finish(app, &code.code).await?)
}

#[cfg(not(all(feature = "server", desktop)))]
async fn create(
    _app: &AppHandle,
    _device: &DeviceAccounts,
    _email: &str,
    _password: &str,
    _password_again: &str,
) -> Result<SignInFinished, CommandError> {
    Err("This app runs no server of its own".into())
}
