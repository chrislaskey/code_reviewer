//! `app_web accounts suspensions list [<email>]`: the suspensions, newest
//! first, of the email or of everyone, live and ended, see
//! `app_core::accounts::suspensions`. Suspending and ending one are
//! `accounts users suspend` and `accounts users unsuspend`.

use app_core::accounts::suspensions;
use app_core::data::accounts_suspensions::Suspension;
use app_core::deployment::Deployment;

/// `list` and `list <email>`.
pub async fn run(deployment: &Deployment, words: &[&str]) -> Result<(), String> {
    let email = match words {
        ["list"] => None,
        ["list", email] => Some(*email),
        _ => return Err("commands: accounts suspensions list [<email>]".to_string()),
    };
    let listed = suspensions::list(deployment, None, email)
        .await
        .map_err(|error| error.to_string())?;
    if listed.is_empty() {
        println!("no suspensions");
    }
    for suspension in listed {
        println!("{}", line_of(&suspension));
    }
    Ok(())
}

/// One suspension on a line: whose, when, why, and whether it ended.
fn line_of(suspension: &Suspension) -> String {
    let ended = match (suspension.ended_at, suspension.account_deleted_at) {
        (Some(at), _) => format!("ended {}", at.format("%Y-%m-%d %H:%M")),
        (None, Some(_)) => "live, account deleted, email blocked".to_string(),
        (None, None) => "live".to_string(),
    };
    let notes = suspension.notes.as_deref().unwrap_or("");
    format!(
        "{}  {}  {}  {}  {}",
        suspension.inserted_at.format("%Y-%m-%d %H:%M"),
        suspension.email,
        suspension.reason,
        ended,
        notes
    )
}
