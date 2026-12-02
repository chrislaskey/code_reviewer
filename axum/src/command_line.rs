//! `app_web <command>`: a command on the database, run instead of the
//! server, one module per command.

pub mod accounts_products;
pub mod accounts_suspensions;
pub mod accounts_users;
pub mod accounts_users_roles;
pub mod jobs;
pub mod sync_feed;

use app_core::deployment::Deployment;
use app_core::services::stripe::Stripe;

/// Runs the command the arguments name.
pub async fn run(
    deployment: &Deployment,
    stripe: Option<&Stripe>,
    arguments: &[String],
) -> Result<(), String> {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["jobs", rest @ ..] => jobs::run(deployment, rest).await,
        ["accounts", "products", rest @ ..] => accounts_products::run(deployment, stripe, rest).await,
        ["accounts", "suspensions", rest @ ..] => accounts_suspensions::run(deployment, rest).await,
        ["accounts", "users", "roles", rest @ ..] => {
            accounts_users_roles::run(deployment, rest).await
        }
        ["accounts", "users", rest @ ..] => accounts_users::run(deployment, rest).await,
        ["sync", "feed", rest @ ..] => sync_feed::run(deployment, rest).await,
        _ => Err(
            "commands: jobs run, jobs run <name>, accounts products sync, accounts users create <email>, \
             accounts users password <email>, accounts users delete <email>, \
             accounts users suspend <email> <reason> [<notes>], accounts users unsuspend <email> [<notes>], \
             accounts users delete_and_block <email>, \
             accounts suspensions list [<email>], \
             accounts users roles create <email> <role>, accounts users roles delete <email> <role>, \
             sync feed renew"
                .to_string(),
        ),
    }
}
