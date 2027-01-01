//! RFC 8693 token exchange at `/oauth/token`: household switching and
//! narrowing of access and refresh tokens.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::consent::{Spy, approvals};
use common::oauth::{
    Browser, ISSUER, TOOL, TOOL_REDIRECT, TokenAnswer, claims, code_for, dynamic_client, exchange,
    make_instance_admin, oauth_post, refresh, token_request, web_client,
};
use http::StatusCode;
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};
use stube_sdk::{AccountId, HouseholdId};

const GRANT: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
const ACCESS: &str = "urn:ietf:params:oauth:token-type:access_token";
const REFRESH: &str = "urn:ietf:params:oauth:token-type:refresh_token";

/// Alice, a member of "Home" (A) and "Cabin" (B), signed in.
struct Setup {
    fx: Fixture,
    router: axum::Router,
    browser: Browser,
    account: AccountId,
    a: HouseholdId,
    b: HouseholdId,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    web_client(&fx).await;
    let a = fx.household("Home").await;
    let b = fx.household("Cabin").await;
    let account = fx.account("alice").await;
    fx.member(a, account, "member").await;
    fx.member(b, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    Setup {
        fx,
        router,
        browser,
        account,
        a,
        b,
    }
}

impl Setup {
    /// The token response of `client` for `scope` in `household`.
    async fn tokens(&self, client: &str, scope: &str, household: HouseholdId) -> TokenAnswer {
        let redirect = if client == APP_CLIENT_ID {
            APP_PRIVATE_USE_REDIRECT
        } else {
            TOOL_REDIRECT
        };
        let code = code_for(&self.browser, client, redirect, scope, household, &[]).await;
        let answer = exchange(&self.router, client, redirect, &code).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        answer
    }

    async fn claims(&self, token: &str) -> serde_json::Value {
        claims(token, &self.fx.jwks().await).0
    }
}

/// Exchanges `subject` of `subject_type` as the public client `client`
/// with the `extra` parameters.
async fn exchange_token(
    router: &axum::Router,
    client: &str,
    subject: &str,
    subject_type: &str,
    extra: &[(&str, &str)],
) -> TokenAnswer {
    let mut form = vec![
        ("grant_type", GRANT),
        ("client_id", client),
        ("subject_token", subject),
        ("subject_token_type", subject_type),
    ];
    form.extend_from_slice(extra);
    token_request(router, &form, None).await
}

#[track_caller]
fn assert_error(answer: &TokenAnswer, error: &str) {
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{:?}", answer.body);
    assert_eq!(answer.error(), Some(error), "{:?}", answer.body);
}

#[tokio::test]
async fn other_client_cannot_exchange() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(&s.router, TOOL, &subject, kind, &[]).await;
        assert_error(&answer, "invalid_grant");
    }
    // The owner's refresh token was not touched.
    let own = refresh(&s.router, APP_CLIENT_ID, &app.str("refresh_token")).await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
}

#[tokio::test]
async fn exchanged_token_does_not_outlive_subject() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read files:read", s.a).await;
    let subject = s.claims(&app.str("access_token")).await;
    s.fx.clock.advance(time::Duration::minutes(6));
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        ACCESS,
        &[("scope", "core:read")],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.str("issued_token_type"), ACCESS);
    assert_eq!(answer.str("scope"), "core:read");
    assert!(answer.body.get("refresh_token").is_none());
    let issued = s.claims(&answer.str("access_token")).await;
    assert!(issued["exp"].as_i64() <= subject["exp"].as_i64());
    assert!(answer.body["expires_in"].as_i64() <= Some(4 * 60));
    assert_eq!(issued["sid"], subject["sid"]);
    assert_eq!(issued["auth_time"], subject["auth_time"]);
    assert_eq!(issued["hh"], subject["hh"]);
    assert_ne!(issued["jti"], subject["jti"]);
}

#[tokio::test]
async fn refresh_exchange_rotates_and_rebinds() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let subject = s.claims(&app.str("access_token")).await;
    let b = s.b.to_string();
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("refresh_token"),
        REFRESH,
        &[("household", &b)],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    let issued = s.claims(&answer.str("access_token")).await;
    assert_eq!(issued["hh"], b.as_str());
    assert_eq!(issued["sid"], subject["sid"]);
    assert_eq!(issued["auth_time"], subject["auth_time"]);
    assert_eq!(issued["aud"], format!("{ISSUER}/api"));
    let rotated = answer.str("refresh_token");
    assert_ne!(rotated, app.str("refresh_token"));
    // The family is bound to B from now on.
    let next = refresh(&s.router, APP_CLIENT_ID, &rotated).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    assert_eq!(s.claims(&next.str("access_token")).await["hh"], b.as_str());
    // The presented token was rotated: presenting it again is reuse.
    let reuse = refresh(&s.router, APP_CLIENT_ID, &app.str("refresh_token")).await;
    assert_error(&reuse, "invalid_grant");
    let after = refresh(&s.router, APP_CLIENT_ID, &next.str("refresh_token")).await;
    assert_error(&after, "invalid_grant");
}

#[tokio::test]
async fn revoked_sid_cannot_exchange() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let revoked = oauth_post(
        &s.router,
        "/oauth/revoke",
        &[
            ("client_id", APP_CLIENT_ID),
            ("token", &app.str("refresh_token")),
        ],
        None,
    )
    .await;
    assert_eq!(revoked.status, StatusCode::OK, "{:?}", revoked.body);
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        ACCESS,
        &[],
    )
    .await;
    assert_error(&answer, "invalid_grant");
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("refresh_token"),
        REFRESH,
        &[],
    )
    .await;
    assert_error(&answer, "invalid_grant");
}

#[tokio::test]
async fn instance_admin_cannot_exchange_into_foreign_household() {
    let s = setup().await;
    make_instance_admin(&s.fx, s.account).await;
    let foreign = s.fx.household("Elsewhere").await.to_string();
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(
            &s.router,
            APP_CLIENT_ID,
            &subject,
            kind,
            &[("household", &foreign)],
        )
        .await;
        assert_error(&answer, "invalid_target");
        assert!(answer.body.get("access_token").is_none());
    }
    // A refused exchange consumes nothing.
    let own = refresh(&s.router, APP_CLIENT_ID, &app.str("refresh_token")).await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
}

#[tokio::test]
async fn widening_scope_is_invalid_scope() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(
            &s.router,
            APP_CLIENT_ID,
            &subject,
            kind,
            &[("scope", "core:read files:write")],
        )
        .await;
        assert_error(&answer, "invalid_scope");
    }
}

#[tokio::test]
async fn third_party_without_target_consent_is_consent_required() {
    let s = setup().await;
    let tool = s
        .tokens(TOOL, "core:read files:read offline_access", s.a)
        .await;
    let b = s.b.to_string();
    let answer = exchange_token(
        &s.router,
        TOOL,
        &tool.str("refresh_token"),
        REFRESH,
        &[("household", &b)],
    )
    .await;
    assert_error(&answer, "invalid_grant");
    assert_eq!(answer.str("error_description"), "consent_required");
    // With consent in B, the same exchange succeeds.
    s.tokens(TOOL, "core:read files:read offline_access", s.b)
        .await;
    let answer = exchange_token(
        &s.router,
        TOOL,
        &tool.str("refresh_token"),
        REFRESH,
        &[("household", &b)],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
}

#[tokio::test]
async fn unsupported_subject_token_type_is_invalid_request() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        "urn:ietf:params:oauth:token-type:id_token",
        &[],
    )
    .await;
    assert_error(&answer, "invalid_request");
}

impl Setup {
    /// The scopes stored on the only refresh family of `client`.
    async fn family_scopes(&self, client: &str) -> Vec<String> {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        let scopes = sqlx::query_scalar(
            "SELECT scopes FROM core.refresh_families WHERE client_id = $1 AND revoked_at IS NULL",
        )
        .bind(client)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        scopes
    }

    async fn set_role(&self, household: HouseholdId, role: &str) {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "UPDATE core.memberships SET role = $3 WHERE household_id = $1 AND account_id = $2",
        )
        .bind(household)
        .bind(self.account)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn target_grant_narrower_than_subject_is_consent_required() {
    let s = setup().await;
    let tool = s
        .tokens(TOOL, "files:read files:write offline_access", s.a)
        .await;
    // The grant in B covers less than the subject token.
    s.tokens(TOOL, "files:read offline_access", s.b).await;
    let b = s.b.to_string();
    let answer = exchange_token(
        &s.router,
        TOOL,
        &tool.str("refresh_token"),
        REFRESH,
        &[("household", &b)],
    )
    .await;
    assert_error(&answer, "invalid_grant");
    assert_eq!(answer.str("error_description"), "consent_required");
    let answer = exchange_token(
        &s.router,
        TOOL,
        &tool.str("refresh_token"),
        REFRESH,
        &[("household", &b), ("scope", "files:read offline_access")],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.str("scope"), "files:read offline_access");
}

#[tokio::test]
async fn core_admin_dropped_for_member_role() {
    let s = setup().await;
    s.set_role(s.a, "owner").await;
    let app = s.tokens(APP_CLIENT_ID, "core:read core:admin", s.a).await;
    assert_eq!(app.str("scope"), "core:read core:admin");
    let b = s.b.to_string();
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("refresh_token"),
        REFRESH,
        &[("household", &b)],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.str("scope"), "core:read");
    assert_eq!(
        s.claims(&answer.str("access_token")).await["scope"],
        "core:read"
    );
    assert_eq!(s.family_scopes(APP_CLIENT_ID).await, ["core:read"]);
}

#[tokio::test]
async fn rebound_family_persists_narrowed_scope() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read files:read", s.a).await;
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("refresh_token"),
        REFRESH,
        &[("scope", "core:read")],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(s.family_scopes(APP_CLIENT_ID).await, ["core:read"]);
    // A later refresh issues only the narrowed scope and cannot widen it.
    let next = refresh(&s.router, APP_CLIENT_ID, &answer.str("refresh_token")).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    assert_eq!(next.str("scope"), "core:read");
    let wider = token_request(
        &s.router,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", APP_CLIENT_ID),
            ("refresh_token", &next.str("refresh_token")),
            ("scope", "core:read files:read"),
        ],
        None,
    )
    .await;
    assert_error(&wider, "invalid_scope");
}

#[tokio::test]
async fn audience_change_without_consent_is_refused() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let mcp = format!("{ISSUER}/mcp");
    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(
            &s.router,
            APP_CLIENT_ID,
            &subject,
            kind,
            &[("resource", &mcp)],
        )
        .await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
        assert!(answer.body.get("access_token").is_none());
    }
    // The audience may be named when it does not change.
    let api = format!("{ISSUER}/api");
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        ACCESS,
        &[("resource", &api)],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
}

#[tokio::test]
async fn mcp_token_cannot_rebind_household_without_mcp_approval() {
    let s = setup().await;
    let mcp = format!("{ISSUER}/mcp");
    let code = code_for(
        &s.browser,
        APP_CLIENT_ID,
        APP_PRIVATE_USE_REDIRECT,
        "core:read",
        s.a,
        &[("resource", &mcp)],
    )
    .await;
    let app = exchange(&s.router, APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, &code).await;
    assert_eq!(app.status, StatusCode::OK, "{:?}", app.body);
    assert_eq!(s.claims(&app.str("access_token")).await["aud"], mcp);
    // The MCP approval belongs to A; rebinding to B needs the consent step.
    let b = s.b.to_string();
    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(
            &s.router,
            APP_CLIENT_ID,
            &subject,
            kind,
            &[("household", &b)],
        )
        .await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
        assert!(answer.body.get("access_token").is_none());
    }
    // Keeping the household keeps the approval and needs no consent step.
    let a = s.a.to_string();
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        ACCESS,
        &[("household", &a)],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
}

/// Exchanges `subject` to the `/mcp` audience as `client`.
async fn exchange_to_mcp(s: &Setup, client: &str, subject: &str, kind: &str) -> TokenAnswer {
    let mcp = format!("{ISSUER}/mcp");
    exchange_token(&s.router, client, subject, kind, &[("resource", &mcp)]).await
}

#[tokio::test]
async fn mcp_audience_without_approval_is_consent_required() {
    let s = setup().await;
    let spy = Spy::attach(&s.fx).await;
    let tool = s.tokens(TOOL, "files:read offline_access", s.a).await;

    for (subject, kind) in [
        (tool.str("access_token"), ACCESS),
        (tool.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_to_mcp(&s, TOOL, &subject, kind).await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
        assert!(answer.body.get("access_token").is_none());
    }

    // The token endpoint asked the extension and recorded nothing.
    assert!(spy.needs_calls() >= 2);
    assert_eq!(spy.granted_calls(), 0);
    assert_eq!(approvals(&s.fx).await.len(), 0);
}

#[tokio::test]
async fn first_party_mcp_exchange_needs_approval() {
    let s = setup().await;
    let spy = Spy::attach(&s.fx).await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;

    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_to_mcp(&s, APP_CLIENT_ID, &subject, kind).await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
    }

    // First-party clients are asked too, and exchange granted nothing.
    assert!(spy.needs_calls() >= 2);
    assert_eq!(spy.granted_calls(), 0);
    assert_eq!(approvals(&s.fx).await.len(), 0);
}

#[tokio::test]
async fn exchange_never_writes_mcp_approval() {
    let s = setup().await;
    let spy = Spy::attach(&s.fx).await;
    let mcp = format!("{ISSUER}/mcp");
    // The consent step records the approval with the grant.
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "files:read offline_access",
        s.a,
        &[("resource", &mcp)],
    )
    .await;
    let tool = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(tool.status, StatusCode::OK, "{:?}", tool.body);
    assert_eq!(spy.granted_calls(), 1);
    let before = approvals(&s.fx).await;
    assert_eq!(before.len(), 1);

    // Narrowing and keeping the household succeed with the approval in place,
    // by access and by refresh token, and write no second approval.
    let a = s.a.to_string();
    for (subject, kind) in [
        (tool.str("access_token"), ACCESS),
        (tool.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(&s.router, TOOL, &subject, kind, &[("household", &a)]).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        assert_eq!(s.claims(&answer.str("access_token")).await["aud"], mcp);
    }
    assert_eq!(spy.granted_calls(), 1);
    assert_eq!(approvals(&s.fx).await, before);

    // Once the approval is revoked the same exchange is refused, and still
    // writes nothing.
    let mut conn = <sqlx::PgConnection as sqlx::Connection>::connect(s.fx.test_db.admin_url())
        .await
        .unwrap();
    sqlx::query("UPDATE core.mcp_approvals SET revoked_at = now()")
        .execute(&mut conn)
        .await
        .unwrap();
    let answer = exchange_token(
        &s.router,
        TOOL,
        &tool.str("access_token"),
        ACCESS,
        &[("household", &a)],
    )
    .await;
    assert_error(&answer, "invalid_grant");
    assert_eq!(answer.str("error_description"), "consent_required");
    assert_eq!(spy.granted_calls(), 1);
    assert_eq!(approvals(&s.fx).await.len(), 0);
}

/// Gets an `/api` and an `/mcp` token set for `TOOL` in household A, each with its own grant.
async fn api_and_mcp_tokens(s: &Setup) -> (TokenAnswer, TokenAnswer) {
    let api = s.tokens(TOOL, "files:read offline_access", s.a).await;
    let mcp = format!("{ISSUER}/mcp");
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "files:read offline_access",
        s.a,
        &[("resource", &mcp)],
    )
    .await;
    let mcp = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(mcp.status, StatusCode::OK, "{:?}", mcp.body);
    (api, mcp)
}

/// Moves the grants of `from` to `to`, as if only that one existed.
async fn regrant(s: &Setup, drop_resource: &str, keep_as: Option<&str>) {
    let mut conn = <sqlx::PgConnection as sqlx::Connection>::connect(s.fx.test_db.admin_url())
        .await
        .unwrap();
    sqlx::query("DELETE FROM core.consent_grants WHERE resource = $1")
        .bind(drop_resource)
        .execute(&mut conn)
        .await
        .unwrap();
    if let Some(keep_as) = keep_as {
        sqlx::query("UPDATE core.consent_grants SET resource = $1")
            .bind(keep_as)
            .execute(&mut conn)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn api_grant_does_not_cover_an_mcp_exchange() {
    let s = setup().await;
    Spy::attach(&s.fx).await;
    let (_, mcp) = api_and_mcp_tokens(&s).await;
    let a = s.a.to_string();
    // With both grants, narrowing the `/mcp` token works.
    let ok = exchange_token(
        &s.router,
        TOOL,
        &mcp.str("access_token"),
        ACCESS,
        &[("household", &a)],
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.body);

    // Only the `/api` grant is left: it cannot stand in for the `/mcp` one.
    regrant(&s, "mcp", None).await;
    for (subject, kind) in [
        (mcp.str("access_token"), ACCESS),
        (mcp.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(&s.router, TOOL, &subject, kind, &[("household", &a)]).await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
    }
}

#[tokio::test]
async fn mcp_grant_does_not_cover_an_api_exchange() {
    let s = setup().await;
    Spy::attach(&s.fx).await;
    let (api, _) = api_and_mcp_tokens(&s).await;
    let a = s.a.to_string();
    let ok = exchange_token(
        &s.router,
        TOOL,
        &api.str("access_token"),
        ACCESS,
        &[("household", &a)],
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.body);

    // Only the `/mcp` grant is left.
    regrant(&s, "api", None).await;
    for (subject, kind) in [
        (api.str("access_token"), ACCESS),
        (api.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(&s.router, TOOL, &subject, kind, &[("household", &a)]).await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
    }
}

#[tokio::test]
async fn legacy_grant_covers_no_exchange() {
    let s = setup().await;
    Spy::attach(&s.fx).await;
    let (api, mcp) = api_and_mcp_tokens(&s).await;
    let a = s.a.to_string();
    // Both grants predate the recorded audience.
    {
        let mut conn = <sqlx::PgConnection as sqlx::Connection>::connect(s.fx.test_db.admin_url())
            .await
            .unwrap();
        sqlx::query("UPDATE core.consent_grants SET resource = 'legacy' WHERE resource = 'api'")
            .execute(&mut conn)
            .await
            .unwrap();
        sqlx::query("DELETE FROM core.consent_grants WHERE resource = 'mcp'")
            .execute(&mut conn)
            .await
            .unwrap();
    }
    for token in [api, mcp] {
        let answer = exchange_token(
            &s.router,
            TOOL,
            &token.str("access_token"),
            ACCESS,
            &[("household", &a)],
        )
        .await;
        assert_error(&answer, "invalid_grant");
        assert_eq!(answer.str("error_description"), "consent_required");
    }
}

#[tokio::test]
async fn exchanges_need_one_database_connection() {
    let mut s = setup().await;
    let spy = Spy::attach(&s.fx).await;
    let mcp = format!("{ISSUER}/mcp");
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "files:read offline_access",
        s.a,
        &[("resource", &mcp)],
    )
    .await;
    let tool = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(tool.status, StatusCode::OK, "{:?}", tool.body);
    s.fx.narrow();
    s.router = s.fx.token_endpoint().await;

    // Both subject kinds ask for the `/mcp` approval.
    let a = s.a.to_string();
    for (subject, kind) in [
        (tool.str("access_token"), ACCESS),
        (tool.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(&s.router, TOOL, &subject, kind, &[("household", &a)]).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    }
    assert!(spy.needs_calls() >= 2);
}
