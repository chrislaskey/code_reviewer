//! The grants of the products a person holds: one row of
//! `accounts_users_product_grants` each, such as
//! `single_user_subscription`. What each grant gives is
//! `core/entitlements.toml`'s, see `entitlements` and
//! `docs/design/entitlements.md`. The server writes them from its copy of
//! the stores, `recompute_in`, whenever a subscription or a purchase is
//! written. The table syncs in `own` mode, to its user's devices alone,
//! so a device checks entitlements as the server does; nobody writes it
//! on a device. A grant no longer held soft-deletes its row, so the
//! change reaches the devices too, and holding it again revives the row.

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use crate::data::accounts_users_product_grants::{self, TABLE, UserProductGrant};
use crate::data::app_events::Event;
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role};
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::Answer;
use crate::sync::synced_table::{LocalCreate, SyncedTable, SyncedTableServer, TableError};

#[derive(Debug, Error)]
pub enum UserProductGrantError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// The user's live grants: the server's, or on a device the copy synced
/// to it, whose `ends_at` may have passed since.
pub async fn list(
    deployment: &Deployment,
    user: &User,
) -> Result<Vec<UserProductGrant>, UserProductGrantError> {
    // A remote backend sells nothing yet: commerce is not in the sample
    if deployment.has_remote_backend() {
        return Ok(Vec::new());
    }
    let mut tx = deployment.begin().await?;
    let grants = accounts_users_product_grants::list_of_user(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(grants)
}

/// Writes the user's grants to match their subscriptions that give a
/// plan and their purchases not refunded: a grant newly held is
/// inserted or revived, one held with another end is updated, and one no
/// longer held is soft-deleted. A grant held twice ends with the later.
#[cfg(feature = "stripe")]
pub(crate) async fn recompute_in(tx: &mut Transaction, user_id: Uuid) -> Result<(), sqlx::Error> {
    use std::collections::BTreeMap;

    use chrono::{DateTime, Utc};

    use crate::accounts::product_grants::Grant;
    use crate::data::{accounts_prices, accounts_purchases, accounts_subscriptions};
    use crate::deployment::now;

    crate::data::app_sync_versions::lock(tx).await?;
    let mut held: Vec<(Uuid, Option<DateTime<Utc>>)> = Vec::new();
    for (subscription, _) in accounts_subscriptions::list(tx, user_id).await? {
        if subscription.status.gives_plan() {
            held.push((subscription.price_id, subscription.current_period_end));
        }
    }
    for shown in accounts_purchases::list(tx, user_id).await? {
        if shown.purchase.refunded_at.is_none() {
            held.push((shown.purchase.price_id, None));
        }
    }
    let mut wanted: BTreeMap<&'static str, Option<DateTime<Utc>>> = BTreeMap::new();
    for (price_id, ends_at) in held {
        let Some(grant) = accounts_prices::get(tx, price_id)
            .await?
            .and_then(|price| price.lookup_key)
            .and_then(|lookup_key| Grant::from_lookup_key(&lookup_key))
        else {
            continue;
        };
        wanted
            .entry(grant.key())
            .and_modify(|end| *end = later_end(*end, ends_at))
            .or_insert(ends_at);
    }

    let now = now();
    for (key, ends_at) in &wanted {
        let stored =
            accounts_users_product_grants::get_by_user_and_product_grant(tx, user_id, key).await?;
        match stored {
            Some(live) if live.deleted_at.is_none() && live.ends_at == *ends_at => {}
            Some(stored) => {
                let changed = UserProductGrant {
                    ends_at: *ends_at,
                    updated_at: now,
                    version: stored.version + 1,
                    deleted_at: None,
                    deleted_by_id: None,
                    ..stored
                };
                accounts_users_product_grants::update(tx, Role::Server, changed).await?;
            }
            None => {
                let new = UserProductGrant {
                    id: Uuid::now_v7(),
                    user_id,
                    product_grant: key.to_string(),
                    ends_at: *ends_at,
                    inserted_at: now,
                    updated_at: now,
                    version: 1,
                    global_sync_version: None,
                    deleted_at: None,
                    deleted_by_id: None,
                };
                accounts_users_product_grants::create(tx, Role::Server, new).await?;
            }
        }
    }
    for live in accounts_users_product_grants::list_of_user(tx, user_id).await? {
        if wanted.contains_key(live.product_grant.as_str()) {
            continue;
        }
        let ended = UserProductGrant {
            updated_at: now,
            version: live.version + 1,
            deleted_at: Some(now),
            ..live
        };
        accounts_users_product_grants::update(tx, Role::Server, ended).await?;
    }
    Ok(())
}

/// The later of two ends, where none is never.
#[cfg(feature = "stripe")]
fn later_end(
    a: Option<chrono::DateTime<chrono::Utc>>,
    b: Option<chrono::DateTime<chrono::Utc>>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    a.zip(b).map(|(a, b)| a.max(b))
}

/// Deletes every grant of the user, with their account.
pub(crate) async fn delete_of_user_in(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    accounts_users_product_grants::maintenance::delete_of_user(tx, user_id).await?;
    Ok(())
}

/// Deletes the grants of accounts the purge removed; how many.
pub(crate) async fn delete_without_account_in(tx: &mut Transaction) -> Result<u64, sqlx::Error> {
    accounts_users_product_grants::maintenance::delete_without_account(tx).await
}

/// The grant as it travels on the wire.
pub fn table_row(user_product_grant: &UserProductGrant) -> Result<TableRow, serde_json::Error> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(user_product_grant)?,
    })
}

/// Product grants as a synced table, see `app::synced_tables`: `own`
/// mode, owned by nobody, so a device holds its user's rows and writes
/// none.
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

    /// Refuses every event: a grant is the stores', never a page's.
    async fn apply_in(
        &self,
        tx: &mut Transaction,
        _role: Role,
        _user: &User,
        event: &Event,
    ) -> Result<Answer, TableError> {
        let row = accounts_users_product_grants::replication::get(tx, event.row_id).await?;
        let server = row.as_ref().map(table_row).transpose()?;
        Ok(Answer::rejected(event.id, "set_from_the_stores", server))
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
        let user_product_grant: UserProductGrant = serde_json::from_value(row.row.clone())?;
        accounts_users_product_grants::replication::upsert(tx, &user_product_grant).await?;
        Ok(true)
    }

    async fn delete_row(&self, tx: &mut Transaction, id: Uuid) -> Result<(), TableError> {
        Ok(accounts_users_product_grants::replication::delete(tx, id).await?)
    }

    /// A local user has no account, so no purchases.
    async fn local_user_creates(
        &self,
        _tx: &mut Transaction,
        _user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        Ok(Vec::new())
    }

    async fn label(&self, tx: &mut Transaction, id: Uuid) -> Result<Option<String>, TableError> {
        let row = accounts_users_product_grants::replication::get(tx, id).await?;
        Ok(row.map(|row| row.product_grant))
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
        let rows = accounts_users_product_grants::replication::list_synced_after(
            tx, user.id, range, limit,
        )
        .await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }

    /// A grant points at its user, whose own row a device always has.
    async fn parents(
        &self,
        _tx: &mut Transaction,
        _row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        Ok(Vec::new())
    }
}

#[cfg(all(test, feature = "stripe"))]
mod tests {
    use chrono::{DateTime, Duration, Utc};

    use super::*;
    use crate::accounts::product_grants::Grant;
    use crate::accounts::{purchases, subscriptions};
    use crate::app::users::{self, Kind};
    use crate::data::accounts_prices::{self, Price, PriceInterval};
    use crate::data::accounts_products::{self, Product};
    use crate::data::accounts_purchases::{Purchase, Store};
    use crate::data::accounts_subscriptions::{Subscription, SubscriptionStatus};
    use crate::database::with_each_database;
    use crate::deployment::now;
    use crate::entitlements;

    /// A product with one price per lookup key; the prices' ids.
    async fn catalog(deployment: &Deployment) -> (Uuid, Uuid) {
        let now = now();
        let mut tx = deployment.begin().await.expect("a transaction");
        let mut ids = Vec::new();
        for (lookup_key, interval) in [
            ("single_user_monthly", Some(PriceInterval::Month)),
            ("license", None),
        ] {
            let product = Product {
                id: Uuid::now_v7(),
                stripe_id: format!("prod_{lookup_key}"),
                name: lookup_key.to_string(),
                description: None,
                active: true,
                inserted_at: now,
                updated_at: now,
            };
            accounts_products::upsert(&mut tx, &product)
                .await
                .expect("a product");
            let price = Price {
                id: Uuid::now_v7(),
                product_id: product.id,
                stripe_id: format!("price_{lookup_key}"),
                lookup_key: Some(lookup_key.to_string()),
                amount: 900,
                currency: "usd".to_string(),
                interval,
                active: true,
                inserted_at: now,
                updated_at: now,
            };
            accounts_prices::upsert(&mut tx, &price)
                .await
                .expect("a price");
            ids.push(price.id);
        }
        tx.commit().await.expect("committed");
        (ids[0], ids[1])
    }

    async fn price_product(deployment: &Deployment, price_id: Uuid) -> Uuid {
        let mut tx = deployment.begin().await.expect("a transaction");
        let price = accounts_prices::get(&mut tx, price_id)
            .await
            .expect("read")
            .expect("a price");
        tx.commit().await.expect("committed");
        price.product_id
    }

    async fn subscription_put(
        deployment: &Deployment,
        user_id: Uuid,
        price_id: Uuid,
        status: SubscriptionStatus,
        current_period_end: DateTime<Utc>,
    ) {
        let now = now();
        let product_id = price_product(deployment, price_id).await;
        let mut tx = deployment.begin().await.expect("a transaction");
        let subscription = Subscription {
            id: Uuid::now_v7(),
            user_id,
            product_id,
            price_id,
            store: Store::Stripe,
            store_id: "sub_1".to_string(),
            status,
            current_period_end: Some(current_period_end),
            cancel_at_period_end: false,
            ended_at: None,
            scheduled_price_id: None,
            scheduled_at: None,
            inserted_at: now,
            updated_at: now,
        };
        subscriptions::upsert_in(&mut tx, &subscription)
            .await
            .expect("a subscription");
        tx.commit().await.expect("committed");
    }

    fn keys(rows: &[UserProductGrant]) -> Vec<(&str, Option<DateTime<Utc>>)> {
        rows.iter()
            .map(|row| (row.product_grant.as_str(), row.ends_at))
            .collect()
    }

    #[tokio::test]
    async fn user_product_grants_follow_subscriptions_and_purchases() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            let (monthly, license) = catalog(&deployment).await;
            let alice = users::create(&deployment, "alice@example.com", "Alice")
                .await
                .expect("a user");
            assert!(list(&deployment, &alice).await.expect("none").is_empty());

            let period_end = now() + Duration::days(30);
            subscription_put(
                &deployment,
                alice.id,
                monthly,
                SubscriptionStatus::Active,
                period_end,
            )
            .await;
            let held = list(&deployment, &alice).await.expect("held");
            assert_eq!(
                keys(&held),
                [(Grant::SingleUserSubscription.key(), Some(period_end))]
            );

            let renewed = period_end + Duration::days(30);
            subscription_put(
                &deployment,
                alice.id,
                monthly,
                SubscriptionStatus::Active,
                renewed,
            )
            .await;
            let again = list(&deployment, &alice).await.expect("held");
            assert_eq!(again[0].id, held[0].id, "the same row");
            assert_eq!(again[0].ends_at, Some(renewed));

            let product_id = price_product(&deployment, license).await;
            let mut tx = deployment.begin().await.expect("a transaction");
            let purchase = Purchase {
                id: Uuid::now_v7(),
                user_id: alice.id,
                product_id,
                price_id: license,
                checkout_id: None,
                store: Store::Stripe,
                store_id: "pi_1".to_string(),
                amount: 900,
                currency: "usd".to_string(),
                refunded_at: None,
                inserted_at: now(),
                updated_at: now(),
            };
            purchases::insert_if_missing_in(&mut tx, &purchase)
                .await
                .expect("a purchase");
            tx.commit().await.expect("committed");
            let both = list(&deployment, &alice).await.expect("held");
            assert_eq!(
                keys(&both),
                [
                    (Grant::License.key(), None),
                    (Grant::SingleUserSubscription.key(), Some(renewed)),
                ]
            );

            subscription_put(
                &deployment,
                alice.id,
                monthly,
                SubscriptionStatus::PastDue,
                renewed,
            )
            .await;
            let mut tx = deployment.begin().await.expect("a transaction");
            purchases::refund_in(&mut tx, Store::Stripe, "pi_1", now())
                .await
                .expect("refunded");
            tx.commit().await.expect("committed");
            assert!(list(&deployment, &alice).await.expect("none").is_empty());

            subscription_put(
                &deployment,
                alice.id,
                monthly,
                SubscriptionStatus::Active,
                renewed,
            )
            .await;
            let revived = list(&deployment, &alice).await.expect("held");
            assert_eq!(revived[0].id, held[0].id, "the row revived");
        })
        .await;
    }

    #[tokio::test]
    async fn user_product_grants_sync_to_their_users_devices_alone_until_their_end() {
        with_each_database(|database| async move {
            use crate::accounts::tests::signed_up_for_a_device;
            use crate::app::users::tests::device_of;
            use crate::services::web_server::InProcess;
            use crate::sync;

            let server = Deployment::new(database, Role::Server);
            let (monthly, _) = catalog(&server).await;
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

            subscription_put(
                &server,
                alice.user.id,
                monthly,
                SubscriptionStatus::Active,
                now() + Duration::days(30),
            )
            .await;
            synced(laptop.clone()).await;
            synced(bobs.clone()).await;
            assert_eq!(list(&laptop, &alice.user).await.expect("held").len(), 1);
            let mut tx = bobs.begin().await.expect("a transaction");
            assert!(
                accounts_users_product_grants::list_of_user(&mut tx, alice.user.id)
                    .await
                    .expect("read")
                    .is_empty(),
                "never Bob's"
            );
            tx.commit().await.expect("committed");
            let held = entitlements::of_user(&laptop, &alice.user, Kind::Full)
                .await
                .expect("entitlements");
            assert_eq!(
                held,
                entitlements::of_grants(Kind::Full, &[Grant::SingleUserSubscription])
            );

            // The period ended without a renewal the device has heard of
            subscription_put(
                &server,
                alice.user.id,
                monthly,
                SubscriptionStatus::Active,
                now() - Duration::minutes(1),
            )
            .await;
            synced(laptop.clone()).await;
            let ended = entitlements::of_user(&laptop, &alice.user, Kind::Full)
                .await
                .expect("entitlements");
            assert_eq!(ended, entitlements::of_grants(Kind::Full, &[]));
            let on_server = entitlements::of_user(&server, &alice.user, Kind::Full)
                .await
                .expect("entitlements");
            assert_eq!(
                on_server,
                entitlements::of_grants(Kind::Full, &[Grant::SingleUserSubscription]),
                "the server follows the store's status"
            );

            let row = &list(&laptop, &alice.user).await.expect("held")[0];
            let pushed = Event::update(
                TABLE,
                row.id,
                row.version,
                crate::helpers::json::object_fields(serde_json::json!({ "ends_at": null })),
                crate::helpers::json::object_fields(serde_json::json!({ "ends_at": null })),
                now(),
            );
            let mut tx = server.begin().await.expect("a transaction");
            let answer = Synced
                .apply_in(&mut tx, Role::Server, &alice.user, &pushed)
                .await
                .expect("answered");
            tx.commit().await.expect("committed");
            assert_eq!(answer.reason.as_deref(), Some("set_from_the_stores"));
        })
        .await;
    }
}
