//! Bearer token verification into a `Principal` (design.md §4).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::oauth::{Browser, TOOL, TOOL_REDIRECT, code_for, dynamic_client, exchange};
use http::StatusCode;
use stube_identity::clock::Clock;
use stube_identity::tokens::verify::Resource;
use stube_sdk::principal::{PrincipalKind, Role};
use stube_sdk::{AccountId, HouseholdId, Principal, Problem, SignatureCheck};

/// A member's access token from `TOOL`.
struct Setup {
    fx: Fixture,
    household: HouseholdId,
    account: AccountId,
    browser: Browser,
    access_token: String,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let access_token = token(&fx, &browser, household, &[]).await;
    Setup {
        fx,
        household,
        account,
        browser,
        access_token,
    }
}

/// An access token for `core:read` in `household` with `extra` authorization
/// parameters.
async fn token(
    fx: &Fixture,
    browser: &Browser,
    household: HouseholdId,
    extra: &[(&str, &str)],
) -> String {
    let router = fx.token_endpoint().await;
    let code = code_for(browser, TOOL, TOOL_REDIRECT, "core:read", household, extra).await;
    let answer = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    answer.str("access_token")
}

async fn verify(fx: &Fixture, resource: Resource, token: &str) -> Result<Principal, Problem> {
    fx.token_verifier(resource).verify(token).await
}

async fn execute(fx: &Fixture, sql: &'static str, bind: uuid::Uuid) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(sql)
        .bind(bind)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn assert_unauthenticated(result: Result<Principal, Problem>) {
    let problem = result.unwrap_err();
    assert_eq!(problem.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(problem.type_uri(), "urn:stube:problem:unauthenticated");
}

#[tokio::test]
async fn role_read_from_membership_not_token() {
    let s = setup().await;
    execute(
        &s.fx,
        "UPDATE core.memberships SET role = 'admin' WHERE account_id = $1",
        s.account.uuid(),
    )
    .await;
    let principal = verify(&s.fx, Resource::Api, &s.access_token).await.unwrap();
    assert_eq!(principal.membership_role(), Some(Role::Admin));
    assert_eq!(principal.account_id(), Some(s.account));
    assert_eq!(principal.household_id(), Some(s.household));
    assert_eq!(principal.kind(), PrincipalKind::User);
    assert_eq!(
        principal.client_id().map(stube_sdk::ClientId::as_str),
        Some(TOOL)
    );
    assert!(principal.scopes().has("core:read"));
    assert!(principal.session_id().is_some());
    assert_eq!(principal.auth_time(), Some(s.fx.clock.now()));
    assert!(principal.token_id().as_str().parse::<uuid::Uuid>().is_ok());
}

#[tokio::test]
async fn revoked_sid_rejected_within_30s() {
    let s = setup().await;
    let principal = verify(&s.fx, Resource::Api, &s.access_token).await.unwrap();
    let sid = principal.session_id().unwrap().uuid();
    execute(
        &s.fx,
        "INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         VALUES ($1, now(), now() + interval '1 hour')",
        sid,
    )
    .await;
    // At once, not only after 30 s: no instance caches revocations.
    assert_unauthenticated(verify(&s.fx, Resource::Api, &s.access_token).await);
}

#[tokio::test]
async fn api_verifier_rejects_mcp_audience() {
    let s = setup().await;
    let mcp = token(
        &s.fx,
        &s.browser,
        s.household,
        &[("resource", "https://home.example/mcp")],
    )
    .await;
    assert_unauthenticated(verify(&s.fx, Resource::Api, &mcp).await);
    let agent = verify(&s.fx, Resource::Mcp, &mcp).await.unwrap();
    assert_eq!(agent.kind(), PrincipalKind::Agent);
    assert_unauthenticated(verify(&s.fx, Resource::Mcp, &s.access_token).await);
}

#[tokio::test]
async fn account_and_household_state_are_read_live() {
    let s = setup().await;
    execute(
        &s.fx,
        "UPDATE core.accounts SET status = 'disabled' WHERE id = $1",
        s.account.uuid(),
    )
    .await;
    assert_unauthenticated(verify(&s.fx, Resource::Api, &s.access_token).await);
    execute(
        &s.fx,
        "UPDATE core.accounts SET status = 'active' WHERE id = $1",
        s.account.uuid(),
    )
    .await;
    verify(&s.fx, Resource::Api, &s.access_token).await.unwrap();
    execute(
        &s.fx,
        "DELETE FROM core.memberships WHERE account_id = $1",
        s.account.uuid(),
    )
    .await;
    assert_unauthenticated(verify(&s.fx, Resource::Api, &s.access_token).await);
}

#[tokio::test]
async fn expired_revoked_and_malformed_tokens_are_rejected() {
    let s = setup().await;
    assert_unauthenticated(verify(&s.fx, Resource::Api, "not-a-token").await);
    let (head, _) = s.access_token.rsplit_once('.').unwrap();
    assert_unauthenticated(verify(&s.fx, Resource::Api, &format!("{head}.AAAA")).await);
    let jti = verify(&s.fx, Resource::Api, &s.access_token)
        .await
        .unwrap()
        .token_id()
        .as_str()
        .parse()
        .unwrap();
    execute(
        &s.fx,
        "INSERT INTO core.revoked_jti (jti, expires_at) VALUES ($1, now() + interval '1 hour')",
        jti,
    )
    .await;
    assert_unauthenticated(verify(&s.fx, Resource::Api, &s.access_token).await);

    let fresh = token(&s.fx, &s.browser, s.household, &[]).await;
    // 600 s lifetime plus 30 s of skew.
    s.fx.clock.advance(time::Duration::seconds(629));
    verify(&s.fx, Resource::Api, &fresh).await.unwrap();
    s.fx.clock.advance(time::Duration::seconds(1));
    assert_unauthenticated(verify(&s.fx, Resource::Api, &fresh).await);
}

#[tokio::test]
async fn forged_tokens_never_reach_the_database() {
    let s = setup().await;
    let verifier = s.fx.token_verifier(Resource::Api);
    // Reads the published keys into the cache.
    verifier.verify(&s.access_token).await.unwrap();
    s.fx.db().pool().close().await;

    let valid = verifier.verify(&s.access_token).await.unwrap_err();
    assert_eq!(valid.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let (head, signature) = s.access_token.rsplit_once('.').unwrap();
    let (header, _) = head.split_once('.').unwrap();
    for forged in [
        "not-a-token".to_owned(),
        format!("{head}.AAAA"),
        format!("{head}.{}", "A".repeat(signature.len())),
        // Another payload under this token's signature.
        format!("{header}.e30.{signature}"),
    ] {
        assert_eq!(
            verifier.check_signature(&forged).await.unwrap(),
            SignatureCheck::Forged
        );
        assert_unauthenticated(verifier.verify(&forged).await);
    }
    // Nor does the signature of a valid one.
    assert_eq!(
        verifier.check_signature(&s.access_token).await.unwrap(),
        SignatureCheck::Signed
    );
}

#[tokio::test]
async fn a_signature_tells_expired_and_signed_tokens_of_this_resource() {
    let s = setup().await;
    let check = async |resource| {
        let verifier = s.fx.token_verifier(resource);
        verifier.check_signature(&s.access_token).await.unwrap()
    };
    assert_eq!(check(Resource::Api).await, SignatureCheck::Signed);
    assert_eq!(check(Resource::Mcp).await, SignatureCheck::Forged);
    // 600 s lifetime plus 30 s of skew.
    s.fx.clock.advance(time::Duration::seconds(630));
    assert_eq!(check(Resource::Api).await, SignatureCheck::Expired);
    assert_eq!(check(Resource::Mcp).await, SignatureCheck::Forged);
}

/// While the keys cannot be read again, the old ones serve for one more minute.
#[tokio::test]
async fn old_signing_keys_serve_for_a_bounded_time_during_an_outage() {
    let s = setup().await;
    let verifier = s.fx.token_verifier(Resource::Api);
    verifier.verify(&s.access_token).await.unwrap();
    s.fx.db().pool().close().await;
    s.fx.clock.advance(time::Duration::seconds(119));
    assert_eq!(
        verifier.check_signature(&s.access_token).await.unwrap(),
        SignatureCheck::Signed
    );
    s.fx.clock.advance(time::Duration::seconds(1));
    let error = verifier.check_signature(&s.access_token).await.unwrap_err();
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn one_request_reads_the_signing_keys_while_others_use_the_old_ones() {
    let s = setup().await;
    let verifier = s.fx.token_verifier(Resource::Api);
    verifier.verify(&s.access_token).await.unwrap();
    s.fx.clock.advance(time::Duration::seconds(61));

    let mut lock = s.fx.db().pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE core.signing_keys IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let checks: Vec<_> = (0..20)
        .map(|_| {
            let (verifier, token) = (verifier.clone(), s.access_token.clone());
            tokio::spawn(async move { verifier.check_signature(&token).await.unwrap() })
        })
        .collect();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let done = checks.iter().filter(|check| check.is_finished()).count();
    assert_eq!(done, 19, "only the one that reads the keys waits");
    for check in checks {
        assert_eq!(check.await.unwrap(), SignatureCheck::Signed);
    }
}

#[tokio::test]
async fn personal_access_tokens_cost_a_lookup_on_the_api_only() {
    let fx = Fixture::new().await;
    let pat = stube_identity::crypto::OpaqueToken::generate(
        stube_identity::crypto::OpaqueKind::PersonalAccess,
    )
    .unwrap();
    let pat = pat.expose();
    for (resource, expected) in [
        (Resource::Api, SignatureCheck::Unsigned),
        (Resource::Mcp, SignatureCheck::Forged),
    ] {
        let verifier = fx.token_verifier(resource);
        assert_eq!(verifier.check_signature(pat).await.unwrap(), expected);
    }
}
