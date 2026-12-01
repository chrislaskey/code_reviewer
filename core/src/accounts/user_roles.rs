//! A person's roles on the server, outside any community: one row of
//! `accounts_users_roles` each, such as `ops_staff`. What each role
//! holds is `core/permissions.toml`'s `user_roles`, see `permissions`.
//! A role is given from the server's command line, by the account's
//! email, never from a page. The table syncs in `own` mode, to its
//! user's devices alone, so a device checks the person's roles as the
//! server does; nobody writes it on a device. Taking a role soft-deletes
//! its row, so the change reaches the devices too, and giving it back
//! revives the row.

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use crate::data::accounts_users::{self, AccountUserError};
use crate::data::accounts_users_roles::{self, TABLE, UserRole};
use crate::data::app_events::Event;
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::permissions;
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::Answer;
use crate::sync::synced_table::{LocalCreate, SyncedTable, SyncedTableServer, TableError};

#[derive(Debug, Error)]
pub enum UserRoleError {
    #[error("only the server gives user roles")]
    ServerOnly,
    #[error("{role} is no user role of core/permissions.toml")]
    UnknownRole { role: String },
    #[error("no account has the email {email}")]
    NoAccount { email: String },
    #[error("{email} has no role {role}")]
    NotHeld { email: String, role: String },
    #[error(transparent)]
    AccountUser(#[from] AccountUserError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// The user's live roles, by name: the server's, or on a device the
/// copy synced to it.
pub async fn list(deployment: &Deployment, user: &User) -> Result<Vec<UserRole>, UserRoleError> {
    // A remote backend keeps no user roles yet: none are in the sample
    if deployment.has_remote_backend() {
        return Ok(Vec::new());
    }
    let mut tx = deployment.begin().await?;
    let roles = accounts_users_roles::list_of_user(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(roles)
}

/// Gives the account with the email the role, or gives it back; one it
/// has stays as it was.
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
    crate::data::app_sync_versions::lock(&mut tx).await?;
    let account = account_with_email(&mut tx, email).await?;
    let now = now();
    let held = match accounts_users_roles::get_by_user_and_role(&mut tx, account.id, role).await? {
        Some(live) if live.deleted_at.is_none() => live,
        Some(taken) => {
            let revived = UserRole {
                updated_at: now,
                version: taken.version + 1,
                deleted_at: None,
                deleted_by_id: None,
                ..taken
            };
            accounts_users_roles::update(&mut tx, Role::Server, revived).await?
        }
        None => {
            let new = UserRole {
                id: Uuid::now_v7(),
                user_id: account.id,
                role: role.to_string(),
                inserted_at: now,
                updated_at: now,
                version: 1,
                global_sync_version: None,
                deleted_at: None,
                deleted_by_id: None,
            };
            accounts_users_roles::create(&mut tx, Role::Server, new).await?
        }
    };
    tx.commit().await?;
    Ok(held)
}

/// Takes the role from the account with the email: a soft delete, which
/// syncs; `NotHeld` when it did not have it.
pub async fn delete(deployment: &Deployment, email: &str, role: &str) -> Result<(), UserRoleError> {
    if deployment.role != Role::Server {
        return Err(UserRoleError::ServerOnly);
    }
    let mut tx = deployment.begin().await?;
    crate::data::app_sync_versions::lock(&mut tx).await?;
    let account = account_with_email(&mut tx, email).await?;
    let Some(live) = accounts_users_roles::get_by_user_and_role(&mut tx, account.id, role)
        .await?
        .filter(|held| held.deleted_at.is_none())
    else {
        return Err(UserRoleError::NotHeld {
            email: email.to_string(),
            role: role.to_string(),
        });
    };
    let now = now();
    let taken = UserRole {
        updated_at: now,
        version: live.version + 1,
        deleted_at: Some(now),
        ..live
    };
    accounts_users_roles::update(&mut tx, Role::Server, taken).await?;
    tx.commit().await?;
    Ok(())
}

/// Deletes every role of the user, with their account.
pub(crate) async fn delete_of_user_in(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    accounts_users_roles::maintenance::delete_of_user(tx, user_id).await?;
    Ok(())
}

/// Deletes the roles of accounts the purge removed; how many.
pub(crate) async fn delete_without_account_in(tx: &mut Transaction) -> Result<u64, sqlx::Error> {
    accounts_users_roles::maintenance::delete_without_account(tx).await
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

/// The role as it travels on the wire.
pub fn table_row(user_role: &UserRole) -> Result<TableRow, serde_json::Error> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(user_role)?,
    })
}

/// User roles as a synced table, see `app::synced_tables`: `own` mode,
/// owned by nobody, so a device holds its user's rows and writes none.
pub struct Synced;

#[async_trait]
impl EventTable for Synced {
    fn table(&self) -> &'static str {
        TABLE
    }

    fn mode(&self) -> Mode {
        Mode::Own
    }

    fn owner(&self) -> Owner {
        Owner::Nobody
    }

    /// Refuses every event: a role is the command line's, never a page's.
    async fn apply_in(
        &self,
        tx: &mut Transaction,
        _role: Role,
        _user: &User,
        event: &Event,
    ) -> Result<Answer, TableError> {
        let row = accounts_users_roles::replication::get(tx, event.row_id).await?;
        let server = row.as_ref().map(table_row).transpose()?;
        Ok(Answer::rejected(
            event.id,
            "set_from_the_command_line",
            server,
        ))
    }
}

#[async_trait]
impl SyncedTable for Synced {
    fn server(&self) -> Option<&dyn SyncedTableServer> {
        Some(self)
    }

    fn maker_column(&self) -> Option<&'static str> {
        None
    }

    fn own_user_column(&self) -> Option<&'static str> {
        Some("user_id")
    }

    async fn apply_server_row(
        &self,
        tx: &mut Transaction,
        _user: &User,
        row: &TableRow,
    ) -> Result<bool, TableError> {
        let user_role: UserRole = serde_json::from_value(row.row.clone())?;
        accounts_users_roles::replication::upsert(tx, &user_role).await?;
        Ok(true)
    }

    async fn delete_row(&self, tx: &mut Transaction, id: Uuid) -> Result<(), TableError> {
        Ok(accounts_users_roles::replication::delete(tx, id).await?)
    }

    /// A local user has no account, so no roles.
    async fn local_user_creates(
        &self,
        _tx: &mut Transaction,
        _user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        Ok(Vec::new())
    }

    async fn label(&self, tx: &mut Transaction, id: Uuid) -> Result<Option<String>, TableError> {
        let row = accounts_users_roles::replication::get(tx, id).await?;
        Ok(row.map(|row| row.role))
    }
}

#[async_trait]
impl SyncedTableServer for Synced {
    async fn list_synced_after(
        &self,
        tx: &mut Transaction,
        user: &User,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<TableRow>, TableError> {
        let rows =
            accounts_users_roles::replication::list_synced_after(tx, user.id, range, limit).await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }

    /// A role points at its user, whose own row a device always has.
    async fn parents(
        &self,
        _tx: &mut Transaction,
        _row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        Ok(Vec::new())
    }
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
    async fn user_roles_sync_to_their_users_devices_alone_and_a_taken_one_goes() {
        with_each_database(|database| async move {
            use crate::accounts::tests::signed_up_for_a_device;
            use crate::app::users::tests::device_of;
            use crate::services::web_server::InProcess;
            use crate::sync;

            let server = Deployment::new(database, Role::Server);
            let alice = signed_up_for_a_device(&server, "alice@example.com").await;
            let bob = signed_up_for_a_device(&server, "bob@example.com").await;
            let laptop = device_of(&alice.user, &alice.token).await;
            let bobs = device_of(&bob.user, &bob.token).await;
            let synced = |device: Deployment| {
                let server = server.clone();
                async move {
                    sync::run(&device, &InProcess { server: &server })
                        .await
                        .expect("a sync")
                }
            };

            create(&server, "alice@example.com", "ops_staff")
                .await
                .expect("a role");
            synced(laptop.clone()).await;
            synced(bobs.clone()).await;
            let held = list(&laptop, &alice.user).await.expect("the roles");
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].role, "ops_staff");
            let mut tx = bobs.begin().await.expect("a transaction");
            assert!(
                accounts_users_roles::list_of_user(&mut tx, alice.user.id)
                    .await
                    .expect("read")
                    .is_empty(),
                "never Bob's"
            );
            tx.commit().await.expect("committed");
            let access = permissions::of_user(&laptop, &alice.user)
                .await
                .expect("access");
            assert!(permissions::enabled_for_user(&access, "ops:app:get"));

            delete(&server, "alice@example.com", "ops_staff")
                .await
                .expect("taken");
            synced(laptop.clone()).await;
            assert!(
                list(&laptop, &alice.user)
                    .await
                    .expect("the roles")
                    .is_empty()
            );
            let access = permissions::of_user(&laptop, &alice.user)
                .await
                .expect("access");
            assert!(!permissions::enabled_for_user(&access, "ops:app:get"));

            let pushed = Event::update(
                TABLE,
                held[0].id,
                held[0].version,
                crate::helpers::json::object_fields(serde_json::json!({ "deleted_at": null })),
                crate::helpers::json::object_fields(serde_json::json!({ "deleted_at": now() })),
                now(),
            );
            let mut tx = server.begin().await.expect("a transaction");
            let answer = Synced
                .apply_in(&mut tx, Role::Server, &alice.user, &pushed)
                .await
                .expect("answered");
            tx.commit().await.expect("committed");
            assert_eq!(answer.reason.as_deref(), Some("set_from_the_command_line"));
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
