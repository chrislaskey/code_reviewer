//! A person's roles on the server, outside any community: one row of
//! `accounts_users_roles` each, such as `ops_staff`. What each role
//! holds is `core/permissions.toml`'s `user_roles`, see `permissions`.
//! Server only, and never synced. A role is given from the server's
//! command line, by the account's email, never from a page.

use thiserror::Error;

use crate::data::accounts_users::{self, AccountUserError};
use crate::data::accounts_users_roles::{self, UserRole};
use crate::data::app_users::User;
use crate::deployment::{Deployment, Role, now};
use crate::permissions;

#[derive(Debug, Error)]
pub enum UserRoleError {
    #[error("only the server has user roles")]
    ServerOnly,
    #[error("{role} is no user role of core/permissions.toml")]
    UnknownRole { role: String },
    #[error("no account has the email {email}")]
    NoAccount { email: String },
    #[error("{email} has no role {role}")]
    NotHeld { email: String, role: String },
    #[error(transparent)]
    AccountUser(#[from] AccountUserError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// The user's roles, by name; none on a device, which has none.
pub async fn list(deployment: &Deployment, user: &User) -> Result<Vec<UserRole>, UserRoleError> {
    // A remote backend keeps no user roles yet: none are in the sample
    if deployment.role != Role::Server || deployment.has_remote_backend() {
        return Ok(Vec::new());
    }
    let mut tx = deployment.begin().await?;
    let roles = accounts_users_roles::list_of_user(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(roles)
}

/// Gives the account with the email the role; one it has stays as it was.
pub async fn create(
    deployment: &Deployment,
    email: &str,
    role: &str,
) -> Result<UserRole, UserRoleError> {
    if deployment.role != Role::Server {
        return Err(UserRoleError::ServerOnly);
    }
    if !permissions::user_role_exists(role) {
        return Err(UserRoleError::UnknownRole {
            role: role.to_string(),
        });
    }
    let mut tx = deployment.begin().await?;
    let account = account_with_email(&mut tx, email).await?;
    accounts_users_roles::create(
        &mut tx,
        &UserRole {
            user_id: account.id,
            role: role.to_string(),
            inserted_at: now(),
        },
    )
    .await?;
    let roles = accounts_users_roles::list_of_user(&mut tx, account.id).await?;
    tx.commit().await?;
    roles
        .into_iter()
        .find(|held| held.role == role)
        .ok_or_else(|| UserRoleError::NotHeld {
            email: email.to_string(),
            role: role.to_string(),
        })
}

/// Takes the role from the account with the email; `NotHeld` when it
/// did not have it.
pub async fn delete(deployment: &Deployment, email: &str, role: &str) -> Result<(), UserRoleError> {
    if deployment.role != Role::Server {
        return Err(UserRoleError::ServerOnly);
    }
    let mut tx = deployment.begin().await?;
    let account = account_with_email(&mut tx, email).await?;
    let deleted = accounts_users_roles::delete(&mut tx, account.id, role).await?;
    tx.commit().await?;
    if deleted == 0 {
        return Err(UserRoleError::NotHeld {
            email: email.to_string(),
            role: role.to_string(),
        });
    }
    Ok(())
}

async fn account_with_email(
    tx: &mut crate::database::Transaction,
    email: &str,
) -> Result<accounts_users::AccountUser, UserRoleError> {
    accounts_users::get_by_email(tx, email)
        .await?
        .ok_or_else(|| UserRoleError::NoAccount {
            email: email.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::users;
    use crate::database::with_each_database;

    #[tokio::test]
    async fn user_roles_create_then_list_then_delete() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            let alice = users::create(&deployment, "alice@example.com", "Alice")
                .await
                .expect("a user");
            assert!(list(&deployment, &alice).await.expect("none").is_empty());

            let role = create(&deployment, " Alice@Example.com ", "ops_staff")
                .await
                .expect("a role");
            assert_eq!(role.user_id, alice.id);
            let again = create(&deployment, "alice@example.com", "ops_staff")
                .await
                .expect("still held");
            assert_eq!(again, role);
            assert_eq!(list(&deployment, &alice).await.expect("held"), [role]);

            delete(&deployment, "alice@example.com", "ops_staff")
                .await
                .expect("deleted");
            assert!(list(&deployment, &alice).await.expect("none").is_empty());
            let error = delete(&deployment, "alice@example.com", "ops_staff")
                .await
                .expect_err("not held");
            assert!(matches!(error, UserRoleError::NotHeld { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn user_roles_create_needs_a_role_of_the_file_and_an_account() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            users::create(&deployment, "alice@example.com", "Alice")
                .await
                .expect("a user");
            let error = create(&deployment, "alice@example.com", "admin")
                .await
                .expect_err("a community role");
            assert!(matches!(error, UserRoleError::UnknownRole { .. }));
            let error = create(&deployment, "nobody@example.com", "ops_staff")
                .await
                .expect_err("no account");
            assert!(matches!(error, UserRoleError::NoAccount { .. }));
        })
        .await;
    }
}
