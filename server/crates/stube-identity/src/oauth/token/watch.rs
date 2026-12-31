//! The sign-in of Hub on Apple Watch (hub-watch-direct-connection design.md): Hub asks for
//! a code and passes it to the paired Watch, which redeems it with the device grant for a
//! refresh family of its own, linked to Hub's.
//!
//! `stube-watch` cannot start a device request, so nobody can send a member a link that
//! lets a Watch change their lists.

use stube_sdk::{AccountId, HouseholdId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::device::DeviceGrants;
use super::{Failure, Granted, TokenEndpoint, internal, invalid_grant};
use crate::authn::throttle::Bucket;
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::oauth::clients::{APP_CLIENT_ID, Client, WATCH_CLIENT_ID};
use crate::tokens::jwt::AMR_DEVICE;
use crate::tokens::verify::Resource;

/// All the Watch may ever get.
const WATCH_SCOPES: [&str; 3] = ["tasks:read", "tasks:write", "calendar:read"];
/// How long the Watch has to redeem a code.
pub(crate) const CODE_LIFETIME: Duration = Duration::seconds(60);

/// The sign-in of Hub that asks for a code.
pub(crate) struct Hub<'a> {
    pub account: AccountId,
    pub household: HouseholdId,
    pub sid: Uuid,
    /// The access token of the request.
    pub access_token: &'a str,
}

impl DeviceGrants {
    /// A code that signs the Watch in; `None` when `hub` has ended or can hand nothing on.
    pub(crate) async fn watch_code(&self, hub: &Hub<'_>) -> Result<Option<OpaqueToken>, Failure> {
        let inner = &self.endpoint.0;
        let now = inner.clock.now();
        // Every code counts, used or not.
        let _counted = inner
            .throttle
            .reserve(Bucket::WatchSignIn, &hub.account.to_string(), now)
            .await?;
        let claims = inner
            .verifiers
            .decode(hub.access_token, &[Resource::Api])
            .await?;
        let Some(claims) = claims else {
            return Ok(None);
        };
        // The token may have been narrowed to less than Hub's sign-in has.
        let offered: Vec<&str> = WATCH_SCOPES
            .into_iter()
            .filter(|scope| claims.scope.split(' ').any(|held| held == *scope))
            .filter(|scope| self.has_module_of(scope))
            .collect();
        let code = OpaqueToken::generate(OpaqueKind::Bare).map_err(|e| internal(&e))?;
        let mut tx = inner.db.instance_tx().await?;
        let stored = sqlx::query(
            "INSERT INTO core.device_authorizations (device_code_hash, client_id, scopes, \
               resource, interval_s, expires_at, status, account_id, household_id, auth_time, \
               parent_sid, token_answered_at) \
             SELECT $1, $2, $3, f.resource, 0, $4, 'approved', f.account_id, f.household_id, \
               f.auth_time, f.id, $5 \
             FROM core.refresh_families f \
             WHERE f.id = $6 AND f.client_id = $7 AND f.account_id = $8 \
               AND f.household_id = $9 AND f.revoked_at IS NULL AND f.scopes && $3",
        )
        .bind(code.hash().as_bytes().as_slice())
        .bind(WATCH_CLIENT_ID)
        .bind(&offered)
        .bind(now + CODE_LIFETIME)
        .bind(claims.answered_at())
        .bind(hub.sid)
        .bind(APP_CLIENT_ID)
        .bind(hub.account)
        .bind(hub.household)
        .execute(tx.conn())
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok((stored == 1).then_some(code))
    }
}

/// What a code stands for.
#[derive(sqlx::FromRow)]
struct Handed {
    scopes: Vec<String>,
    account_id: AccountId,
    household_id: HouseholdId,
    parent_sid: Uuid,
    token_answered_at: OffsetDateTime,
}

impl TokenEndpoint {
    /// Redeems the code `presented` by the Watch's `client`, if Hub's sign-in still lives
    /// in the same household.
    pub(super) async fn watch_grant(
        &self,
        client: &Client,
        presented: &str,
    ) -> Result<Granted, Failure> {
        let not_valid = || invalid_grant("the code is not valid");
        let code = OpaqueToken::parse(OpaqueKind::Bare, presented).ok_or_else(not_valid)?;
        let now = self.0.clock.now();
        let mut tx = self.0.db.instance_tx().await?;
        // Of two attempts the second waits here and then finds the code used.
        let handed: Option<Handed> = sqlx::query_as(
            "UPDATE core.device_authorizations SET status = 'consumed' \
             WHERE device_code_hash = $1 AND client_id = $2 AND parent_sid IS NOT NULL \
               AND status = 'approved' AND expires_at > $3 \
             RETURNING scopes, account_id, household_id, parent_sid, token_answered_at",
        )
        .bind(code.hash().as_bytes().as_slice())
        .bind(&client.id)
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        let handed = handed.ok_or_else(not_valid)?;
        let mut parent = self
            .live_parent(
                &mut tx,
                handed.parent_sid,
                (handed.account_id, handed.household_id),
                handed.token_answered_at,
            )
            .await?;
        let mut scopes = handed.scopes;
        scopes.retain(|scope| parent.scopes.contains(scope));
        // Nobody authenticated on the Watch.
        parent.amr = vec![AMR_DEVICE.to_owned()];
        let granted = self.begin_child(&mut tx, client, parent, scopes).await?;
        tx.commit().await?;
        tracing::info!(sid = %granted.issued.family, "a Watch signed in");
        Ok(granted)
    }
}
