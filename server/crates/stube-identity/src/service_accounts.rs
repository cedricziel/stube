//! Household service accounts (the `accounts` spec, "Service accounts"): a non-interactive
//! account with role `member` or `guest`, an OAuth client and a secret shown once. Deleting
//! the account removes its client and membership.

use stube_db::Db;
use stube_sdk::{AccountId, HouseholdId, Role};

use crate::accounts::{AccountError, AccountKind, Accounts, NewAccount};
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::events;

/// A created service account and its one-time secret.
#[derive(Debug)]
#[non_exhaustive]
pub struct CreatedServiceAccount {
    /// The account's global id.
    pub id: AccountId,
    /// The OAuth client id.
    pub client_id: String,
    /// The secret, shown only in this response.
    pub secret: String,
}

/// A rotated secret.
#[derive(Debug)]
#[non_exhaustive]
pub struct RotatedSecret {
    /// The OAuth client id.
    pub client_id: String,
    /// The new secret, shown only in this response.
    pub secret: String,
}

/// Creates, rotates and deletes a household's service accounts.
#[derive(Debug, Clone)]
pub struct ServiceAccounts {
    db: Db,
}

impl ServiceAccounts {
    /// The service on `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Creates a service account in `household` with `role`.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for a household that is gone; [`AccountError::Db`] when
    /// the database fails; [`AccountError::Random`] without randomness.
    pub async fn create(
        &self,
        household: HouseholdId,
        role: Role,
    ) -> Result<CreatedServiceAccount, AccountError> {
        let secret = OpaqueToken::generate(OpaqueKind::ClientSecret)?;
        let id = AccountId::new();
        let short = id.uuid().simple().to_string();
        let username = format!("service-{}", &short[..24]);
        let displayed = format!("Service account {}", &short[..8]);
        let client_id = format!("stube-sa-{short}");
        let mut tx = self.db.instance_tx().await?;
        let household_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.households WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(household)
        .fetch_one(tx.conn())
        .await?;
        if !household_exists {
            return Err(AccountError::NotFound);
        }
        let account = Accounts::create_in(
            &mut tx,
            NewAccount {
                kind: AccountKind::Service,
                username,
                display_name: displayed,
                email: None,
                email_verified: false,
                instance_admin: false,
            },
        )
        .await?;
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(household)
        .bind(account.id)
        .bind(role_str(role))
        .execute(tx.conn())
        .await?;
        events::publish(
            &mut tx,
            household,
            events::MEMBERSHIP_CREATED,
            account.id,
            role,
        )
        .await?;
        sqlx::query(
            "INSERT INTO core.oauth_clients \
               (id, kind, name, redirect_uris, grant_types, auth_method, secret_hash, \
                service_account_id, allowed_scopes, created_at) \
             VALUES ($1, 'service', $2, '{}', '{client_credentials}', 'client_secret_basic', $3, $4, '{}', now())",
        )
        .bind(&client_id)
        .bind(&account.display_name)
        .bind(secret.hash().as_bytes().as_slice())
        .bind(account.id)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(CreatedServiceAccount {
            id: account.id,
            client_id,
            secret: secret.expose().to_owned(),
        })
    }

    /// Replaces the secret of the service account `id` of `household`.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an account of another household or none.
    pub async fn rotate(
        &self,
        household: HouseholdId,
        id: AccountId,
    ) -> Result<RotatedSecret, AccountError> {
        let secret = OpaqueToken::generate(OpaqueKind::ClientSecret)?;
        let mut tx = self.db.instance_tx().await?;
        let client_id: Option<String> = sqlx::query_scalar(
            "UPDATE core.oauth_clients c SET secret_hash = $3 \
             FROM core.memberships m \
             WHERE m.household_id = $1 AND m.account_id = $2 \
               AND c.service_account_id = m.account_id \
             RETURNING c.id",
        )
        .bind(household)
        .bind(id)
        .bind(secret.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        let Some(client_id) = client_id else {
            return Err(AccountError::NotFound);
        };
        Ok(RotatedSecret {
            client_id,
            secret: secret.expose().to_owned(),
        })
    }

    /// Deletes the service account `id` of `household`; its client and membership go with
    /// it.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an account of another household or none.
    pub async fn delete(&self, household: HouseholdId, id: AccountId) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let memberships = crate::accounts::memberships_of(&mut tx, id).await?;
        let households_known = crate::accounts::households_of(&mut tx, id).await?;
        let deleted = sqlx::query(
            "DELETE FROM core.accounts a USING core.memberships m \
             WHERE a.id = $2 AND a.kind = 'service' AND m.account_id = a.id \
               AND m.household_id = $1",
        )
        .bind(household)
        .bind(id)
        .execute(tx.conn())
        .await?;
        if deleted.rows_affected() == 0 {
            return Err(AccountError::NotFound);
        }
        for (household, role) in memberships {
            events::publish(&mut tx, household, events::MEMBERSHIP_REMOVED, id, role).await?;
        }
        for household in households_known {
            events::publish_deleted(&mut tx, household, id).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

/// The stored spelling of a service account's role.
const fn role_str(role: Role) -> &'static str {
    match role {
        Role::Guest => "guest",
        _ => "member",
    }
}
