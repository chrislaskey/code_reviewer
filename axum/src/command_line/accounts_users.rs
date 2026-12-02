//! `app_web accounts users ...`: accounts made, their passwords reset,
//! deleted, suspended, unsuspended, and deleted with their email
//! blocked from the server's command line,
//! see `app_core::accounts::users::create`,
//! `accounts::password::update_from_command_line`,
//! `accounts::deletions::create_from_command_line` and
//! `accounts::suspensions`. Nothing is mailed. A
//! password is asked for twice without echo at a terminal, or read as one
//! line from standard input, so it never sits in the shell's history; a
//! delete asks first at a terminal.

use std::io::{self, BufRead, IsTerminal, Write};

use app_core::accounts::suspensions::{self, SuspensionEnd, SuspensionNew};
use app_core::accounts::{deletions, password, users};
use app_core::deployment::Deployment;

const COMMANDS: &str = "commands: accounts users create <email>, accounts users password <email>, \
                        accounts users delete <email>, \
                        accounts users suspend <email> <reason> [<notes>], \
                        accounts users unsuspend <email> [<notes>], \
                        accounts users delete_and_block <email>";

/// `create <email>`, `password <email>`, `delete <email>`,
/// `suspend <email> <reason> [<notes>]`, `unsuspend <email> [<notes>]`
/// and `delete_and_block <email>`.
pub async fn run(deployment: &Deployment, words: &[&str]) -> Result<(), String> {
    match words {
        ["create", email] => {
            let password = password_read().await?;
            let account = users::create(deployment, email, &password)
                .await
                .map_err(|error| error.to_string())?;
            println!("{} can sign in", account.email);
            Ok(())
        }
        ["password", email] => {
            let new_password = password_read().await?;
            password::update_from_command_line(deployment, email, &new_password)
                .await
                .map_err(|error| error.to_string())?;
            println!("{email} has a new password");
            Ok(())
        }
        ["delete", email] => {
            let question = format!("Delete {email} and everything of theirs? Type yes: ");
            if !confirmed(question).await? {
                return Err("nothing deleted".to_string());
            }
            deletions::create_from_command_line(deployment, email)
                .await
                .map_err(|error| error.to_string())?;
            println!("{email} is deleted");
            Ok(())
        }
        ["suspend", email, reason, notes @ ..] if notes.len() <= 1 => {
            let new = SuspensionNew {
                email: email.to_string(),
                reason: reason.to_string(),
                notes: notes.first().map(|notes| notes.to_string()),
            };
            let suspension = suspensions::create(deployment, None, &new)
                .await
                .map_err(|error| error.to_string())?;
            println!("{} is suspended: {}", suspension.email, suspension.reason);
            Ok(())
        }
        ["unsuspend", email, notes @ ..] if notes.len() <= 1 => {
            let end = SuspensionEnd {
                email: email.to_string(),
                notes: notes.first().map(|notes| notes.to_string()),
            };
            let suspension = suspensions::end(deployment, None, &end)
                .await
                .map_err(|error| error.to_string())?;
            println!("{} is suspended no longer", suspension.email);
            Ok(())
        }
        ["delete_and_block", email] => {
            let question = format!(
                "Delete suspended {email} and block the email until the suspension ends? Type yes: "
            );
            if !confirmed(question).await? {
                return Err("nothing deleted".to_string());
            }
            suspensions::delete_account_and_block_email(deployment, None, email)
                .await
                .map_err(|error| error.to_string())?;
            println!("{email} is deleted and blocked; unsuspend it to unblock");
            Ok(())
        }
        _ => Err(COMMANDS.to_string()),
    }
}

async fn password_read() -> Result<String, String> {
    tokio::task::spawn_blocking(password_read_blocking)
        .await
        .map_err(|error| error.to_string())?
}

/// The new password: typed twice, hidden, at a terminal; else the first
/// line of standard input.
fn password_read_blocking() -> Result<String, String> {
    if !io::stdin().is_terminal() {
        return line_read();
    }
    let password = rpassword::prompt_password("Password: ")
        .map_err(|error| format!("could not read the password: {error}"))?;
    let again = rpassword::prompt_password("Password again: ")
        .map_err(|error| format!("could not read the password: {error}"))?;
    if password != again {
        return Err("the two passwords differ".to_string());
    }
    Ok(password)
}

/// Whether the person typed yes at a terminal; true with no terminal.
async fn confirmed(question: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        if !io::stdin().is_terminal() {
            return Ok(true);
        }
        print!("{question}");
        io::stdout().flush().map_err(|error| error.to_string())?;
        Ok(line_read()?.trim() == "yes")
    })
    .await
    .map_err(|error| error.to_string())?
}

fn line_read() -> Result<String, String> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| format!("could not read standard input: {error}"))?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}
