//! `app_web accounts users roles ...`: a person's user roles, such as
//! `ops_staff` for the ops app, said from the server's command line and
//! never from a page, see `app_core::accounts::user_roles` and
//! `docs/design/permissions.md`.

use app_core::accounts::user_roles;
use app_core::deployment::Deployment;

/// `create <email> <role>` and `delete <email> <role>`.
pub async fn run(deployment: &Deployment, words: &[&str]) -> Result<(), String> {
    match words {
        ["create", email, role] => {
            user_roles::create(deployment, email, role)
                .await
                .map_err(|error| error.to_string())?;
            println!("{email} has the role {role}");
            Ok(())
        }
        ["delete", email, role] => {
            user_roles::delete(deployment, email, role)
                .await
                .map_err(|error| error.to_string())?;
            println!("{email} has the role {role} no longer");
            Ok(())
        }
        _ => Err("commands: accounts users roles create <email> <role>, \
             accounts users roles delete <email> <role>"
            .to_string()),
    }
}
