//! RFC 8693 token exchange (design.md, "Token exchange"): a client trades
//! its own access or refresh token for one bound to another household, a
//! narrower scope, or both.
//!
//! The new tokens keep the subject's `sid` and `auth_time`. An exchanged
//! access token never outlives the subject access token; an exchanged
//! refresh token rotates like a refresh and re-binds its whole family to
//! the target household and the issued scopes. Every check runs before the
//! presented refresh token is consumed, so a refused exchange leaves it
//! usable.

use stube_sdk::HouseholdId;
use stube_sdk::principal::INSTANCE_ADMIN_SCOPE;
use time::OffsetDateTime;
use uuid::Uuid;

use super::rotation::rotate;
use super::{
    Caller, Failure, FamilyRow, Form, Granted, Issued, TokenEndpoint, insert_refresh,
    invalid_grant, invalid_request, mark_used, oauth, revoke_children, revoke_family, standing,
    unauthorized_client,
};
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::oauth::clients::{Client, ClientKind, GRANT_TOKEN_EXCHANGE};
use crate::tokens::jwt::TokenKind;
use crate::tokens::verify::Resource;
use stube_db::InstanceTx;
use stube_sdk::{AccountId, ClientId};

/// An access token as subject or issued token (RFC 8693 §3).
pub(crate) const ACCESS_TOKEN_TYPE: &str = "urn:ietf:params:oauth:token-type:access_token";
/// A refresh token as subject token.
pub(crate) const REFRESH_TOKEN_TYPE: &str = "urn:ietf:params:oauth:token-type:refresh_token";

/// The token a client presents for exchange.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Subject<'a> {
    Access(&'a str),
    Refresh(&'a str),
}

/// A token exchange request.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Exchange<'a> {
    pub subject: Subject<'a>,
    /// The household to bind the new tokens to; the subject's if absent.
    pub household: Option<HouseholdId>,
    /// The audience; the subject's if absent.
    pub resource: Option<&'a str>,
    /// The scopes, space-separated; the subject's if absent.
    pub scope: Option<&'a str>,
}

impl<'a> Exchange<'a> {
    /// The exchange request in `form`.
    pub(super) fn from_form(form: &'a Form) -> Result<Self, Failure> {
        if form.get("actor_token")?.is_some() {
            return Err(invalid_request("delegation is not supported"));
        }
        let token = form.require("subject_token", "subject_token is missing")?;
        let subject = match form.require("subject_token_type", "subject_token_type is missing")? {
            ACCESS_TOKEN_TYPE => Subject::Access(token),
            REFRESH_TOKEN_TYPE => Subject::Refresh(token),
            _ => return Err(invalid_request("subject_token_type is not supported")),
        };
        let household = form
            .get("household")?
            .map(str::parse)
            .transpose()
            .map_err(|_| invalid_request("household is not a household ID"))?;
        Ok(Self {
            subject,
            household,
            resource: form.get("resource")?,
            scope: form.get("scope")?,
        })
    }
}

/// Whether `client` may exchange its tokens: clients registered for the
/// grant, and dynamic and metadata-document clients, which cannot register
/// it (the registration rules) but hold user tokens of their own.
pub(super) fn may_exchange(client: &Client) -> bool {
    client.may_use(GRANT_TOKEN_EXCHANGE)
        || matches!(client.kind, ClientKind::Dynamic | ClientKind::Cimd)
}

/// What the subject token carries.
struct Held {
    account: AccountId,
    household: Option<HouseholdId>,
    resource: String,
    scopes: Vec<String>,
    auth_time: OffsetDateTime,
}

impl TokenEndpoint {
    /// Exchanges `request`'s subject token, which must have been issued to
    /// `client`.
    pub(crate) async fn exchange_grant(
        &self,
        client: &Client,
        request: Exchange<'_>,
        caller: Caller,
    ) -> Result<Granted, Failure> {
        if !may_exchange(client) {
            return Err(unauthorized_client());
        }
        match request.subject {
            Subject::Access(token) => self.exchange_access(client, token, request, caller).await,
            Subject::Refresh(token) => self.exchange_refresh(client, token, request, caller).await,
        }
    }

    async fn exchange_access(
        &self,
        client: &Client,
        token: &str,
        request: Exchange<'_>,
        caller: Caller,
    ) -> Result<Granted, Failure> {
        let resources: &[Resource] = match caller {
            Caller::Http => &[Resource::Api, Resource::Mcp],
            Caller::Web => &[Resource::Api],
        };
        // Revoked `jti`s and `sid`s and a lost membership end here.
        let Some(checked) = self.0.verifiers.check(token, resources).await? else {
            return Err(invalid_grant("the subject token is not valid"));
        };
        let claims = &checked.claims;
        let auth_time = claims
            .auth_time
            .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok());
        let Some(auth_time) = auth_time else {
            return Err(invalid_grant("the subject token is not valid"));
        };
        if claims.client_id != client.id
            || !matches!(claims.kind, TokenKind::User | TokenKind::Agent)
        {
            return Err(invalid_grant("the subject token is not valid"));
        }
        let held = Held {
            account: checked.account,
            household: checked.household,
            resource: claims.aud.clone(),
            scopes: checked.scopes(),
            auth_time,
        };
        let now = self.0.clock.now();
        let household = request.household.or(held.household);
        let unapproved = self
            .unapproved(client, held.account, &held.resource, household, &request)
            .await;
        let mut tx = self.0.db.instance_tx().await?;
        let (household, scopes, standing) = decide(
            &mut tx,
            (client, unapproved),
            &held,
            &request,
            self.mcp_resource(),
        )
        .await?;
        mark_used(&mut tx, &client.id, now).await?;
        let granted = self
            .sign_tokens(
                &mut tx,
                client,
                Issued {
                    account: held.account,
                    household,
                    resource: held.resource,
                    scopes,
                    family: claims.sid,
                    auth_time,
                    amr: claims.amr.clone(),
                    nonce: None,
                    at: now,
                    answered_at: claims.answered_at(),
                    refresh: None,
                    standing,
                },
                false,
            )
            .await?;
        tx.commit().await?;
        Ok(granted)
    }

    async fn exchange_refresh(
        &self,
        client: &Client,
        presented: &str,
        request: Exchange<'_>,
        caller: Caller,
    ) -> Result<Granted, Failure> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Refresh, presented) else {
            return Err(invalid_grant("the subject token is not valid"));
        };
        let not_valid = || invalid_grant("the subject token is not valid");
        let (mut tx, family, unapproved) = loop {
            let mut seen = self.0.db.instance_tx().await?;
            let family = FamilyRow::of(&mut seen, &token, client).await?;
            seen.commit().await?;
            let family = family.ok_or_else(not_valid)?;
            let household = request.household.or(family.household_id);
            let unapproved = self
                .unapproved(
                    client,
                    family.account_id,
                    &family.resource,
                    household,
                    &request,
                )
                .await;
            let mut tx = self.0.db.instance_tx().await?;
            let family = FamilyRow::locked(&mut tx, &token, client)
                .await?
                .ok_or_else(not_valid)?;
            // Another exchange may have moved the family meanwhile: ask for where it is now.
            if request.household.or(family.household_id) == household {
                break (tx, family, unapproved);
            }
        };
        let now = self.0.clock.now();
        if caller == Caller::Web && family.resource != self.api_resource() {
            return Err(invalid_grant("the subject token is not for the API"));
        }
        if family.revoked_at.is_some() {
            return Err(invalid_grant("the subject token was revoked"));
        }
        if family.rotated_at.is_none() && family.expires_at() <= now {
            return Err(invalid_grant("the subject token has expired"));
        }
        family.check_clock(now)?;
        let held = Held {
            account: family.account_id,
            household: family.household_id,
            resource: family.resource.clone(),
            scopes: family.scopes.clone(),
            auth_time: family.auth_time,
        };
        let (household, scopes, standing) = decide(
            &mut tx,
            (client, unapproved),
            &held,
            &request,
            self.mcp_resource(),
        )
        .await?;
        // Never a retry: it could move an app into a household whose switch it
        // reported as failed.
        if !rotate(&mut tx, &token, now).await? {
            revoke_family(&mut tx, family.id, now).await?;
            tx.commit().await?;
            tracing::warn!(client = %client.id, sid = %family.id, "refresh token reused in an exchange; family revoked");
            return Err(invalid_grant("the subject token was already used"));
        }
        rebind(&mut tx, family.id, household, &scopes).await?;
        // A handed-off child is valid only in the household its parent was
        // bound to when it began; the parent keeps its own session.
        if household != family.household_id {
            revoke_children(&mut tx, family.id, now).await?;
        }
        let refresh = insert_refresh(&mut tx, family.id, now, family.absolute_expires_at).await?;
        let answered_at = family.answer_time(now);
        mark_used(&mut tx, &client.id, now).await?;
        let granted = self
            .sign_tokens(
                &mut tx,
                client,
                Issued {
                    account: family.account_id,
                    household,
                    resource: family.resource,
                    scopes,
                    family: family.id,
                    auth_time: family.auth_time,
                    amr: family.amr,
                    nonce: None,
                    at: now,
                    answered_at,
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

impl TokenEndpoint {
    /// Whether the exchange asks for a `/mcp` token in `household` without the approval
    /// the consent step records for one, for first-party clients too. Exchange only asks:
    /// the approval is written by the authorize consent transaction, never here. Asked
    /// before the grant's transaction, as the approvals are read on another connection.
    async fn unapproved(
        &self,
        client: &Client,
        account: AccountId,
        resource: &str,
        household: Option<HouseholdId>,
        request: &Exchange<'_>,
    ) -> bool {
        if request.resource.unwrap_or(resource) != self.mcp_resource() {
            return false;
        }
        match household {
            Some(household) => {
                self.0
                    .consent
                    .mcp_needs_consent(account, &ClientId::new(client.id.clone()), household)
                    .await
            }
            None => true,
        }
    }
}

/// The household and scopes an exchange of `held` issues, and the
/// account's standing there.
async fn decide(
    tx: &mut InstanceTx,
    (client, unapproved): (&Client, bool),
    held: &Held,
    request: &Exchange<'_>,
    mcp: &str,
) -> Result<(Option<HouseholdId>, Vec<String>, super::Standing), Failure> {
    let mut scopes: Vec<String> = match request.scope {
        Some(scope) => {
            let mut requested: Vec<String> = Vec::new();
            for s in scope.split(' ').filter(|s| !s.is_empty()) {
                if !held.scopes.iter().any(|h| h == s) {
                    return Err(oauth("invalid_scope", "scope exceeds the subject token's"));
                }
                if !requested.iter().any(|r| r == s) {
                    requested.push(s.to_owned());
                }
            }
            requested
        }
        None => held.scopes.clone(),
    };
    let household = request.household.or(held.household);
    if unapproved {
        return Err(invalid_grant("consent_required"));
    }
    // The audience changes only through the consent step.
    if request.resource.is_some_and(|r| r != held.resource) {
        return Err(invalid_grant("consent_required"));
    }
    if household.is_some() {
        // `instance:admin` tokens never name a household.
        scopes.retain(|s| s != INSTANCE_ADMIN_SCOPE);
    }
    let Some(standing) = standing(tx, held.account, household).await? else {
        return Err(oauth(
            "invalid_target",
            "the account is not a member of the household",
        ));
    };
    // Not `invalid_grant`: an app takes that as the end of its grant, which
    // still works in the household it is bound to.
    if !standing.accepts(Some(held.auth_time)) {
        return Err(oauth("login_required", "the household needs a new sign-in"));
    }
    // An `/mcp` token carries the approval of the household it was issued
    // for; moving it to another one needs the consent step.
    if held.resource == mcp && household != held.household {
        return Err(invalid_grant("consent_required"));
    }
    // `core:admin` follows the live role in the target household.
    let scopes = standing.allowed(scopes);
    if client.kind != ClientKind::FirstParty {
        let Some(household) = household else {
            return Err(oauth("invalid_target", "the client needs a household"));
        };
        // The grant of the audience the token is issued for: an `/api` grant never
        // covers an `/mcp` token or the reverse.
        let audience = if held.resource == mcp { "mcp" } else { "api" };
        let granted: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT scopes FROM core.consent_grants \
             WHERE account_id = $1 AND client_id = $2 AND household_id = $3 AND resource = $4",
        )
        .bind(held.account)
        .bind(&client.id)
        .bind(household)
        .bind(audience)
        .fetch_optional(tx.conn())
        .await?;
        if !granted.is_some_and(|granted| scopes.iter().all(|s| granted.contains(s))) {
            return Err(invalid_grant("consent_required"));
        }
    }
    Ok((household, scopes, standing))
}

/// Binds the family `family` to `household` and `scopes`, so its later
/// refreshes issue exactly what the exchange did.
async fn rebind(
    tx: &mut InstanceTx,
    family: Uuid,
    household: Option<HouseholdId>,
    scopes: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE core.refresh_families SET household_id = $2, scopes = $3 WHERE id = $1")
        .bind(family)
        .bind(household)
        .bind(scopes)
        .execute(tx.conn())
        .await?;
    Ok(())
}
