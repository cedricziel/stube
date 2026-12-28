//! The webview handoff (client-architecture amendment I7, design D28): the
//! General app's refresh family begets a `stube-web` family of its own, so
//! the webview holds a session without ever seeing the app's refresh token,
//! and signing the app out ends the web session.

use stube_db::InstanceTx;
use stube_sdk::principal::INSTANCE_ADMIN_SCOPE;
use stube_sdk::{AccountId, HouseholdId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    Failure, Granted, Issued, TokenEndpoint, insert_refresh, invalid_grant, mark_used, may_use,
    standing_since,
};
use crate::oauth::clients::{APP_CLIENT_ID, Client, GRANT_TOKEN_EXCHANGE};

/// The app family a handoff continues, read under a row lock.
#[derive(sqlx::FromRow)]
struct Parent {
    client_id: String,
    account_id: AccountId,
    household_id: Option<HouseholdId>,
    resource: String,
    scopes: Vec<String>,
    auth_time: OffsetDateTime,
    absolute_expires_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
    retried_at: Option<OffsetDateTime>,
    amr: Vec<String>,
}

impl Parent {
    async fn lock(tx: &mut InstanceTx, sid: Uuid) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(
            "SELECT client_id, account_id, household_id, resource, scopes, auth_time, \
               absolute_expires_at, revoked_at, retried_at, amr \
             FROM core.refresh_families WHERE id = $1 FOR UPDATE",
        )
        .bind(sid)
        .fetch_optional(tx.conn())
        .await
    }
}

fn not_valid() -> Failure {
    invalid_grant("the app session is not valid")
}

impl TokenEndpoint {
    /// Begins a `stube-web` refresh family linked to the live `stube-app`
    /// family `parent`, for the `account` and `household` it is bound to and
    /// at most the `requested` scopes. The family inherits the parent's
    /// `auth_time` and absolute expiry; a handoff asked for with an access
    /// token answered (`token_answered_at`) before the app's last refresh
    /// retry is refused, as that token is, whenever it was asked for;
    /// `instance:admin` is never handed down, and `core:admin` follows the
    /// live role. The parent's row stays locked until the child is stored, so
    /// a concurrent revocation of the parent finds the child and revokes it
    /// too.
    pub(crate) async fn handoff_grant(
        &self,
        client: &Client,
        parent: Uuid,
        (account, household): (AccountId, HouseholdId),
        requested: &[String],
        token_answered_at: OffsetDateTime,
    ) -> Result<Granted, Failure> {
        may_use(client, GRANT_TOKEN_EXCHANGE)?;
        let mut tx = self.0.db.instance_tx().await?;
        let Some(held) = Parent::lock(&mut tx, parent).await? else {
            return Err(not_valid());
        };
        let now = self.0.clock.now();
        if held.client_id != APP_CLIENT_ID
            || held.account_id != account
            || held.household_id != Some(household)
            || held.resource != self.api_resource()
            || held.revoked_at.is_some()
            || held.absolute_expires_at <= now
            || held.retried_at.is_some_and(|at| token_answered_at < at)
        {
            return Err(not_valid());
        }
        let mut scopes: Vec<String> = Vec::new();
        for scope in requested.iter().filter(|s| *s != INSTANCE_ADMIN_SCOPE) {
            if !held.scopes.contains(scope) {
                return Err(invalid_grant("scope exceeds the app session's"));
            }
            if !scopes.contains(scope) {
                scopes.push(scope.clone());
            }
        }
        let Some(standing) =
            standing_since(&mut tx, account, Some(household), Some(held.auth_time)).await?
        else {
            return Err(invalid_grant("the account may no longer use this grant"));
        };
        let scopes = standing.allowed(scopes);
        if scopes.is_empty() {
            return Err(invalid_grant("the handoff grants no scope"));
        }
        let family = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO core.refresh_families (id, client_id, account_id, household_id, \
               resource, scopes, auth_time, created_at, absolute_expires_at, amr, parent_sid) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(family)
        .bind(&client.id)
        .bind(account)
        .bind(household)
        .bind(&held.resource)
        .bind(&scopes)
        .bind(held.auth_time)
        .bind(now)
        .bind(held.absolute_expires_at)
        .bind(&held.amr)
        .bind(parent)
        .execute(tx.conn())
        .await?;
        let refresh = insert_refresh(&mut tx, family, now, held.absolute_expires_at).await?;
        mark_used(&mut tx, &client.id, now).await?;
        let granted = self
            .sign_tokens(
                client,
                Issued {
                    account,
                    household: Some(household),
                    resource: held.resource,
                    scopes,
                    family,
                    auth_time: held.auth_time,
                    amr: held.amr,
                    nonce: None,
                    at: now,
                    answered_at: now,
                    refresh: Some(refresh),
                    standing,
                },
                false,
            )
            .await?;
        tx.commit().await?;
        Ok(granted)
    }
}
