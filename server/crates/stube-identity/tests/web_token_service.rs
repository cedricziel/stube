//! `WebTokenService::exchange_handoff` (client-architecture amendment I7):
//! the General app's webview gets a `stube-web` refresh family of its own,
//! linked to the app's family, so signing the app out ends the web session
//! and the web session never holds the app's refresh token.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, TokenAnswer, WEB, assert_invalid_grant, claims, code_for, exchange, oauth_post,
    refresh, token_request, web_member,
};
use http::{Method, StatusCode};
use stube_identity::accounts::Accounts;
use stube_identity::household::HouseholdStore;
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};
use stube_identity::tokens::verify::Resource;
use stube_identity::web::{WebGrant, WebTokenError, WebTokenService};
use stube_sdk::{AccountId, HouseholdId};
use uuid::Uuid;

const APP_SCOPE: &str = "openid offline_access core:read core:write";

/// A member signed in to the General app, and the services around it.
struct Setup {
    fx: Fixture,
    browser: Browser,
    router: axum::Router,
    service: WebTokenService,
    household: HouseholdId,
    account: AccountId,
    /// The app family's `sid`.
    sid: Uuid,
    access_token: String,
    refresh_token: String,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    let router = fx.token_endpoint().await;
    let service = fx.web_token_service().await;
    let code = code_for(
        &browser,
        APP_CLIENT_ID,
        APP_PRIVATE_USE_REDIRECT,
        APP_SCOPE,
        household,
        &[],
    )
    .await;
    let answer = exchange(&router, APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    let access_token = answer.str("access_token");
    let (claims, _) = claims(&access_token, &fx.jwks().await);
    Setup {
        sid: claims["sid"].as_str().unwrap().parse().unwrap(),
        refresh_token: answer.str("refresh_token"),
        access_token,
        fx,
        browser,
        router,
        service,
        household,
        account,
    }
}

fn scopes(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

impl Setup {
    fn now(&self) -> time::OffsetDateTime {
        stube_identity::clock::Clock::now(&*self.fx.clock)
    }

    async fn handoff(&self, requested: &[&str]) -> Result<WebGrant, WebTokenError> {
        self.service
            .exchange_handoff(
                self.sid,
                self.account,
                self.household,
                &scopes(requested),
                self.now(),
            )
            .await
    }

    async fn accepted(&self, token: &str) -> bool {
        self.fx
            .token_verifier(Resource::Api)
            .verify(token)
            .await
            .is_ok()
    }

    async fn revoke_app_family(&self) -> TokenAnswer {
        oauth_post(
            &self.router,
            "/oauth/revoke",
            &[("client_id", APP_CLIENT_ID), ("token", &self.refresh_token)],
            None,
        )
        .await
    }
}

/// What the database stores for a refresh family.
#[derive(Debug, sqlx::FromRow)]
struct FamilyRow {
    client_id: String,
    parent_sid: Option<Uuid>,
    household_id: Option<Uuid>,
    resource: String,
    scopes: Vec<String>,
    auth_time: time::OffsetDateTime,
    absolute_expires_at: time::OffsetDateTime,
}

async fn family(fx: &Fixture, sid: Uuid) -> FamilyRow {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row = sqlx::query_as(
        "SELECT client_id, parent_sid, household_id, resource, scopes, auth_time, \
           absolute_expires_at FROM core.refresh_families WHERE id = $1",
    )
    .bind(sid)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

#[tokio::test]
async fn handoff_family_is_new_and_linked() {
    let s = setup().await;
    let grant = s.handoff(&["core:read", "core:write"]).await.unwrap();

    // A family of its own, for `stube-web`, linked to the app's.
    assert_ne!(grant.sid, s.sid);
    assert_eq!(grant.account, s.account);
    assert_eq!(grant.household, Some(s.household));
    assert_eq!(grant.scopes, ["core:read", "core:write"]);
    let child = family(&s.fx, grant.sid).await;
    let parent = family(&s.fx, s.sid).await;
    assert_eq!(child.client_id, WEB);
    assert_eq!(child.parent_sid, Some(s.sid));
    assert_eq!(parent.parent_sid, None);
    assert_eq!(child.household_id, Some(s.household.uuid()));
    assert_eq!(child.resource, parent.resource);
    assert_eq!(child.scopes, ["core:read", "core:write"]);
    // The web session never outlives the sign-in it came from.
    assert_eq!(child.auth_time, parent.auth_time);
    assert_eq!(child.absolute_expires_at, parent.absolute_expires_at);

    // The access token is the web client's, on the new family.
    let (web, _) = claims(grant.access_token.expose(), &s.fx.jwks().await);
    assert_eq!(web["client_id"], WEB);
    assert_eq!(web["sid"], grant.sid.to_string());
    assert_eq!(web["sub"], s.account.to_string());
    assert_eq!(web["hh"], s.household.to_string());
    assert!(s.accepted(grant.access_token.expose()).await);

    // Its refresh token is new and rotates; the app's own is untouched.
    let child_refresh = grant.refresh_token.unwrap();
    assert_ne!(child_refresh.expose(), s.refresh_token);
    let rotated = s.service.refresh(child_refresh.expose()).await.unwrap();
    assert_eq!(rotated.sid, grant.sid);
    let app = refresh(&s.router, APP_CLIENT_ID, &s.refresh_token).await;
    assert_eq!(app.status, StatusCode::OK, "{:?}", app.body);
    // ... and the app cannot present the web family's token as its own.
    let crossed = refresh(&s.router, APP_CLIENT_ID, child_refresh.expose()).await;
    assert_eq!(crossed.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn revoking_parent_revokes_child() {
    let s = setup().await;
    let grant = s.handoff(&["core:read"]).await.unwrap();
    let child_refresh = grant.refresh_token.unwrap();
    assert!(s.accepted(grant.access_token.expose()).await);

    // The app signs out: its family is revoked at `/oauth/revoke`.
    let answer = s.revoke_app_family().await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);

    // The web family goes with it: its access token stops at once and its
    // refresh token no longer rotates.
    assert!(!s.accepted(grant.access_token.expose()).await);
    assert_invalid_grant(&s.service.refresh(child_refresh.expose()).await);
}

#[tokio::test]
async fn deleting_the_app_session_revokes_child() {
    let s = setup().await;
    let grant = s.handoff(&["core:read"]).await.unwrap();
    let child_refresh = grant.refresh_token.unwrap();
    let principal =
        s.fx.token_verifier(Resource::Api)
            .verify(&s.access_token)
            .await
            .unwrap();

    // `DELETE /me/sessions/{id}` on the app's grant.
    let ended =
        s.fx.api()
            .await
            .send(
                &principal,
                Method::DELETE,
                &format!("/me/sessions/{}", s.sid),
                None,
                &[],
            )
            .await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);

    assert!(!s.accepted(grant.access_token.expose()).await);
    assert_invalid_grant(&s.service.refresh(child_refresh.expose()).await);
}

#[tokio::test]
async fn revoking_child_leaves_parent() {
    let s = setup().await;
    let grant = s.handoff(&["core:read"]).await.unwrap();
    let web = grant.refresh_token.unwrap();

    // Signing out of the web session does not sign the app out.
    s.service.revoke(web.expose()).await.unwrap();
    assert_invalid_grant(&s.service.refresh(web.expose()).await);
    assert!(s.accepted(&s.access_token).await);
    let app = refresh(&s.router, APP_CLIENT_ID, &s.refresh_token).await;
    assert_eq!(app.status, StatusCode::OK, "{:?}", app.body);
}

#[tokio::test]
async fn child_never_gets_instance_admin() {
    let s = setup().await;
    // Even a parent that somehow holds admin scopes hands none down, and a
    // member's `core:admin` is dropped by the live role.
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.refresh_families SET scopes = scopes || ARRAY['instance:admin', 'core:admin'] \
         WHERE id = $1",
    )
    .bind(s.sid)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let grant = s
        .handoff(&["core:read", "core:admin", "instance:admin"])
        .await
        .unwrap();
    assert_eq!(grant.scopes, ["core:read"]);
    assert_eq!(family(&s.fx, grant.sid).await.scopes, ["core:read"]);
    let (web, _) = claims(grant.access_token.expose(), &s.fx.jwks().await);
    assert_eq!(web["scope"], "core:read");
    // Refreshing keeps the family's scopes.
    let rotated = s
        .service
        .refresh(grant.refresh_token.unwrap().expose())
        .await
        .unwrap();
    assert_eq!(rotated.scopes, ["core:read"]);
}

#[tokio::test]
async fn handoff_refuses_scopes_beyond_the_parent() {
    let s = setup().await;
    let result = s.handoff(&["core:read", "files:read"]).await;
    assert_invalid_grant(&result);
}

#[tokio::test]
async fn handoff_refuses_a_parent_that_is_not_a_live_app_family() {
    let s = setup().await;

    // Unknown family.
    let unknown = s
        .service
        .exchange_handoff(
            Uuid::now_v7(),
            s.account,
            s.household,
            &scopes(&["core:read"]),
            s.now(),
        )
        .await;
    assert_invalid_grant(&unknown);

    // Another account's family, even in the same household.
    let bob = s.fx.account("bob").await;
    s.fx.member(s.household, bob, "member").await;
    let other_account = s
        .service
        .exchange_handoff(s.sid, bob, s.household, &scopes(&["core:read"]), s.now())
        .await;
    assert_invalid_grant(&other_account);

    // A household the family is not bound to, even one the account is in.
    let other = s.fx.household("Other").await;
    s.fx.member(other, s.account, "member").await;
    let other_household = s
        .service
        .exchange_handoff(s.sid, s.account, other, &scopes(&["core:read"]), s.now())
        .await;
    assert_invalid_grant(&other_household);

    // A family of another client: a web family cannot parent a web family.
    let web = s.handoff(&["core:read"]).await.unwrap();
    let from_web = s
        .service
        .exchange_handoff(
            web.sid,
            s.account,
            s.household,
            &scopes(&["core:read"]),
            s.now(),
        )
        .await;
    assert_invalid_grant(&from_web);

    // A revoked family.
    let answer = s.revoke_app_family().await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_invalid_grant(&s.handoff(&["core:read"]).await);
}

#[tokio::test]
async fn handoff_refuses_an_account_that_left_the_household() {
    let s = setup().await;
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE account_id = $1")
        .bind(s.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_invalid_grant(&s.handoff(&["core:read"]).await);
}

#[tokio::test]
async fn a_handoff_ends_with_its_household_and_an_undo_does_not_renew_it() {
    let s = setup().await;
    let web = s.handoff(&["core:read"]).await.unwrap();
    let web_refresh = web.refresh_token.unwrap();
    assert!(s.accepted(web.access_token.expose()).await);
    let store = HouseholdStore::new(s.fx.db().clone());

    store.delete(s.household, s.now()).await.unwrap();
    assert!(!s.accepted(web.access_token.expose()).await);
    assert_invalid_grant(&s.handoff(&["core:read"]).await);

    let mut tx = s.fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.households SET deleted_at = deleted_at - interval '5 minutes'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    store.restore(s.household, s.now()).await.unwrap();
    assert!(!s.accepted(web.access_token.expose()).await);
    assert_invalid_grant(&s.service.refresh(web_refresh.expose()).await);
    assert_invalid_grant(&s.handoff(&["core:read"]).await);
}

#[tokio::test]
async fn leaving_the_app_households_revokes_a_switched_child() {
    let s = setup().await;
    let other = s.fx.household("Other").await;
    s.fx.member(other, s.account, "member").await;
    let grant = s.handoff(&["core:read"]).await.unwrap();
    // The webview switches to another household; its family stays linked.
    let switched = s
        .service
        .switch_household(grant.refresh_token.unwrap().expose(), other)
        .await
        .unwrap();
    assert_eq!(switched.household, Some(other));
    assert!(s.accepted(switched.access_token.expose()).await);

    // The account leaves the household the app family is bound to.
    Accounts::new(s.fx.db().clone())
        .remove_member(s.household, s.account, s.account)
        .await
        .unwrap();

    assert!(!s.accepted(switched.access_token.expose()).await);
    assert_invalid_grant(
        &s.service
            .refresh(switched.refresh_token.unwrap().expose())
            .await,
    );
}

/// Moves the app family of `refresh_token` to `household` by the RFC 8693
/// token exchange.
async fn exchange_into(s: &Setup, refresh_token: &str, household: HouseholdId) -> TokenAnswer {
    token_request(
        &s.router,
        &[
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("client_id", APP_CLIENT_ID),
            ("subject_token", refresh_token),
            (
                "subject_token_type",
                "urn:ietf:params:oauth:token-type:refresh_token",
            ),
            ("household", &household.to_string()),
        ],
        None,
    )
    .await
}

#[tokio::test]
async fn switching_the_app_household_revokes_its_children() {
    let s = setup().await;
    let other = s.fx.household("Other").await;
    s.fx.member(other, s.account, "member").await;
    let child = s.handoff(&["core:read"]).await.unwrap();
    let child_refresh = child.refresh_token.unwrap();

    // A second app sign-in of the same account, with a web child of its own.
    let code = code_for(
        &s.browser,
        APP_CLIENT_ID,
        APP_PRIVATE_USE_REDIRECT,
        APP_SCOPE,
        s.household,
        &[],
    )
    .await;
    let second = exchange(&s.router, APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, &code).await;
    assert_eq!(second.status, StatusCode::OK, "{:?}", second.body);
    let (second_claims, _) = claims(&second.str("access_token"), &s.fx.jwks().await);
    let second_sid: Uuid = second_claims["sid"].as_str().unwrap().parse().unwrap();
    let bystander = s
        .service
        .exchange_handoff(
            second_sid,
            s.account,
            s.household,
            &scopes(&["core:read"]),
            s.now(),
        )
        .await
        .unwrap();

    // The app moves to the other household.
    let moved = exchange_into(&s, &s.refresh_token, other).await;
    assert_eq!(moved.status, StatusCode::OK, "{:?}", moved.body);

    // Its web child still names the old household: it stops at once.
    assert!(!s.accepted(child.access_token.expose()).await);
    assert_invalid_grant(&s.service.refresh(child_refresh.expose()).await);
    // The parent is not revoked; it holds the new household.
    assert!(s.accepted(&moved.str("access_token")).await);
    let next = refresh(&s.router, APP_CLIENT_ID, &moved.str("refresh_token")).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    // The other app family and its child are untouched.
    assert!(s.accepted(&second.str("access_token")).await);
    assert!(s.accepted(bystander.access_token.expose()).await);
    s.service
        .refresh(bystander.refresh_token.unwrap().expose())
        .await
        .unwrap();
    // A new handoff of the moved parent is for its new household only.
    assert_invalid_grant(&s.handoff(&["core:read"]).await);
}

#[tokio::test]
async fn same_household_refresh_keeps_children() {
    let s = setup().await;
    let child = s.handoff(&["core:read"]).await.unwrap();

    // Neither a plain refresh nor an exchange that keeps the household
    // touches the web session.
    let refreshed = refresh(&s.router, APP_CLIENT_ID, &s.refresh_token).await;
    assert_eq!(refreshed.status, StatusCode::OK, "{:?}", refreshed.body);
    let kept = exchange_into(&s, &refreshed.str("refresh_token"), s.household).await;
    assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.body);

    assert!(s.accepted(child.access_token.expose()).await);
    s.service
        .refresh(child.refresh_token.unwrap().expose())
        .await
        .unwrap();
}

#[tokio::test]
async fn reusing_the_parent_refresh_token_revokes_children() {
    for by_exchange in [false, true] {
        let s = setup().await;
        let child = s.handoff(&["core:read"]).await.unwrap();
        let rotated = refresh(&s.router, APP_CLIENT_ID, &s.refresh_token).await;
        assert_eq!(rotated.status, StatusCode::OK, "{:?}", rotated.body);

        s.fx.clock.advance_secs(60);

        // The rotated token comes back too late, at the token endpoint or the exchange.
        let reused = if by_exchange {
            exchange_into(&s, &s.refresh_token, s.household).await
        } else {
            refresh(&s.router, APP_CLIENT_ID, &s.refresh_token).await
        };
        assert_eq!(reused.error(), Some("invalid_grant"), "{:?}", reused.body);

        // The whole app family is revoked, and its web child with it.
        assert!(!s.accepted(child.access_token.expose()).await);
        assert_invalid_grant(
            &s.service
                .refresh(child.refresh_token.unwrap().expose())
                .await,
        );
        let live = refresh(&s.router, APP_CLIENT_ID, &rotated.str("refresh_token")).await;
        assert_eq!(live.error(), Some("invalid_grant"), "{:?}", live.body);
    }
}

#[tokio::test]
async fn a_handoff_needs_one_database_connection() {
    let mut s = setup().await;
    s.fx.narrow();
    s.service = s.fx.web_token_service().await;
    s.handoff(&["core:read"]).await.unwrap();
}
