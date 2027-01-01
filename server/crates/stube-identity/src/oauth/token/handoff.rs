//! The webview handoff (client-architecture amendment I7, design D28): the
//! General app's refresh family begets a `stube-web` family of its own, so
//! the webview holds a session without ever seeing the app's refresh token,
//! and signing the app out ends the web session. The families of `by_hub`
//! begin the same way.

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
pub(super) struct Parent {
    pub(super) id: Uuid,
    client_id: String,
    account_id: AccountId,
    household_id: Option<HouseholdId>,
    resource: String,
    pub(super) scopes: Vec<String>,
    auth_time: OffsetDateTime,
    absolute_expires_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
    retried_at: Option<OffsetDateTime>,
    /// How the person signed in; the child's too, unless changed before it begins.
    pub(super) amr: Vec<String>,
}

impl Parent {
    async fn lock(tx: &mut InstanceTx, sid: Uuid) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, client_id, account_id, household_id, resource, scopes, auth_time, \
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
    /// at most the `requested` scopes. `instance:admin` is never handed down,
    /// and `core:admin` follows the live role.
    pub(crate) async fn handoff_grant(
        &self,
        client: &Client,
        parent: Uuid,
        binding: (AccountId, HouseholdId),
        requested: &[String],
        token_answered_at: OffsetDateTime,
    ) -> Result<Granted, Failure> {
        may_use(client, GRANT_TOKEN_EXCHANGE)?;
        let mut tx = self.0.db.instance_tx().await?;
        let held = self
            .live_parent(&mut tx, parent, binding, token_answered_at)
            .await?;
        let mut scopes: Vec<String> = Vec::new();
        for scope in requested.iter().filter(|s| *s != INSTANCE_ADMIN_SCOPE) {
            if !held.scopes.contains(scope) {
                return Err(invalid_grant("scope exceeds the app session's"));
            }
            if !scopes.contains(scope) {
                scopes.push(scope.clone());
            }
        }
        let granted = self.begin_child(&mut tx, client, held, scopes).await?;
        tx.commit().await?;
        Ok(granted)
    }

    /// The `stube-app` family `sid`, locked, if it lives and is still bound to
    /// `account` and `household`. A handoff asked for with an access token
    /// answered (`token_answered_at`) before the app's last refresh retry is
    /// refused, as that token is, whenever it was asked for.
    pub(super) async fn live_parent(
        &self,
        tx: &mut InstanceTx,
        sid: Uuid,
        (account, household): (AccountId, HouseholdId),
        token_answered_at: OffsetDateTime,
    ) -> Result<Parent, Failure> {
        let held = Parent::lock(tx, sid).await?.ok_or_else(not_valid)?;
        if held.client_id != APP_CLIENT_ID
            || held.account_id != account
            || held.household_id != Some(household)
            || held.resource != self.api_resource()
            || held.revoked_at.is_some()
            || held.absolute_expires_at <= self.0.clock.now()
            || held.retried_at.is_some_and(|at| token_answered_at < at)
        {
            return Err(not_valid());
        }
        Ok(held)
    }

    /// Begins a family of `client` with `scopes`, linked to `parent`. It
    /// inherits the parent's `auth_time` and absolute expiry. The parent's row
    /// stays locked until the child is stored, so a concurrent revocation of
    /// the parent finds the child and revokes it too.
    pub(super) async fn begin_child(
        &self,
        tx: &mut InstanceTx,
        client: &Client,
        parent: Parent,
        scopes: Vec<String>,
    ) -> Result<Granted, Failure> {
        let (account, household) = (parent.account_id, parent.household_id);
        let now = self.0.clock.now();
        let Some(standing) = standing_since(tx, account, household, Some(parent.auth_time)).await?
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
        .bind(&parent.resource)
        .bind(&scopes)
        .bind(parent.auth_time)
        .bind(now)
        .bind(parent.absolute_expires_at)
        .bind(&parent.amr)
        .bind(parent.id)
        .execute(tx.conn())
        .await?;
        let refresh = insert_refresh(tx, family, now, parent.absolute_expires_at).await?;
        mark_used(tx, &client.id, now).await?;
        self.sign_tokens(
            tx,
            client,
            Issued {
                account,
                household,
                resource: parent.resource,
                scopes,
                family,
                auth_time: parent.auth_time,
                amr: parent.amr,
                nonce: None,
                at: now,
                answered_at: now,
                refresh: Some(refresh),
                standing,
            },
            false,
        )
        .await
    }
}
