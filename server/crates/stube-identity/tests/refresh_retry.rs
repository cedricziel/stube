//! Retrying a refresh whose reply was lost (design.md, Decision 5a): what is
//! accepted, what still counts as reuse, and what a retry ends.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, TOOL, TokenAnswer, assert_invalid_grant, claims, code_for, dynamic_client, exchange,
    oauth_post, refresh, token_request, web_member,
};
use http::StatusCode;
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};
use stube_identity::tokens::verify::Resource;
use stube_identity::web::{WebGrant, WebTokenError, WebTokenService};
use stube_sdk::{AccountId, HouseholdId};
use uuid::Uuid;

/// A member signed in to the General app whose first refresh was answered.
struct Setup {
    fx: Fixture,
    browser: Browser,
    router: axum::Router,
    service: WebTokenService,
    household: HouseholdId,
    account: AccountId,
    sid: Uuid,
    /// The rotated token, which the app still holds when `lost` never arrived.
    old: String,
    /// The answer to the first refresh.
    lost: TokenAnswer,
}

/// The answer was sent and the clock moved on one second.
async fn setup() -> Setup {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    dynamic_client(&fx).await;
    let router = fx.token_endpoint().await;
    let service = fx.web_token_service().await;
    let scope = "openid offline_access core:read";
    let redirect = APP_PRIVATE_USE_REDIRECT;
    let code = code_for(&browser, APP_CLIENT_ID, redirect, scope, household, &[]).await;
    let first = exchange(&router, APP_CLIENT_ID, redirect, &code).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.body);
    let old = first.str("refresh_token");
    let lost = refresh(&router, APP_CLIENT_ID, &old).await;
    assert_eq!(lost.status, StatusCode::OK, "{:?}", lost.body);
    let (claims, _) = claims(&lost.str("access_token"), &fx.jwks().await);
    fx.clock.advance_secs(1);
    Setup {
        sid: claims["sid"].as_str().unwrap().parse().unwrap(),
        fx,
        browser,
        router,
        service,
        household,
        account,
        old,
        lost,
    }
}

impl Setup {
    async fn refresh(&self, token: &str) -> TokenAnswer {
        refresh(&self.router, APP_CLIENT_ID, token).await
    }

    /// Presents the old token, which must be accepted.
    async fn retry(&self) -> TokenAnswer {
        let answer = self.refresh(&self.old).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        answer
    }

    async fn exchange_into(&self, token: &str, household: HouseholdId) -> TokenAnswer {
        token_request(
            &self.router,
            &[
                (
                    "grant_type",
                    "urn:ietf:params:oauth:grant-type:token-exchange",
                ),
                ("client_id", APP_CLIENT_ID),
                ("subject_token", token),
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

    async fn handoff(&self, issued_at: time::OffsetDateTime) -> Result<WebGrant, WebTokenError> {
        let scopes = ["core:read".to_owned()];
        self.service
            .exchange_handoff(self.sid, self.account, self.household, &scopes, issued_at)
            .await
    }

    fn now(&self) -> time::OffsetDateTime {
        stube_identity::clock::Clock::now(&*self.fx.clock)
    }

    async fn accepted(&self, access_token: &str) -> bool {
        let verifier = self.fx.token_verifier(Resource::Api);
        verifier.verify(access_token).await.is_ok()
    }

    /// Unrotated refresh tokens of the family, and whether it was revoked.
    async fn state(&self) -> (i64, bool) {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        let state = sqlx::query_as(
            "SELECT (SELECT count(*) FROM core.refresh_tokens \
                     WHERE family_id = f.id AND rotated_at IS NULL), \
                    f.revoked_at IS NOT NULL AND EXISTS ( \
                      SELECT 1 FROM core.revoked_sids WHERE sid = f.id) \
             FROM core.refresh_families f WHERE f.id = $1",
        )
        .bind(self.sid)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        state
    }

    async fn assert_revoked_by(&self, answer: &TokenAnswer) {
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{:?}", answer.body);
        assert_eq!(answer.error(), Some("invalid_grant"), "{:?}", answer.body);
        assert!(self.state().await.1, "the family is revoked");
    }
}

#[tokio::test]
async fn a_lost_reply_can_be_retried() {
    let s = setup().await;
    s.fx.clock.advance_secs(58);
    let retried = s.retry().await;
    let token = retried.str("refresh_token");
    assert!(token != s.old && token != s.lost.str("refresh_token"));
    assert!(s.accepted(&retried.str("access_token")).await);
    assert_eq!(s.state().await, (1, false));
    let next = s.refresh(&token).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
}

#[tokio::test]
async fn a_retry_after_60_seconds_revokes() {
    let s = setup().await;
    s.fx.clock.advance_secs(59);
    s.assert_revoked_by(&s.refresh(&s.old).await).await;
    let newest = s.refresh(&s.lost.str("refresh_token")).await;
    assert_eq!(newest.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn the_window_does_not_restart() {
    let s = setup().await;
    s.fx.clock.advance_secs(40);
    s.retry().await;
    s.fx.clock.advance_secs(20);
    s.assert_revoked_by(&s.refresh(&s.old).await).await;
}

#[tokio::test]
async fn a_used_successor_ends_the_retry() {
    for by_exchange in [false, true] {
        let s = setup().await;
        let successor = s.lost.str("refresh_token");
        let used = if by_exchange {
            s.exchange_into(&successor, s.household).await
        } else {
            s.refresh(&successor).await
        };
        assert_eq!(used.status, StatusCode::OK, "{:?}", used.body);
        s.assert_revoked_by(&s.refresh(&s.old).await).await;
        assert!(!s.accepted(&used.str("access_token")).await);
    }
}

#[tokio::test]
async fn the_discarded_successor_revokes() {
    for by_exchange in [false, true] {
        let s = setup().await;
        let retried = s.retry().await;
        let discarded = s.lost.str("refresh_token");
        let answer = if by_exchange {
            s.exchange_into(&discarded, s.household).await
        } else {
            s.refresh(&discarded).await
        };
        s.assert_revoked_by(&answer).await;
        assert!(!s.accepted(&retried.str("access_token")).await);
        let newest = s.refresh(&retried.str("refresh_token")).await;
        assert_eq!(newest.error(), Some("invalid_grant"));
    }
}

#[tokio::test]
async fn the_fourth_retry_revokes() {
    let s = setup().await;
    for _ in 0..3 {
        s.retry().await;
        assert_eq!(s.state().await, (1, false));
    }
    s.assert_revoked_by(&s.refresh(&s.old).await).await;
}

#[tokio::test]
async fn parallel_retries_leave_one_live_token() {
    let s = setup().await;
    let answers = tokio::join!(s.retry(), s.retry(), s.retry());
    assert_eq!(s.state().await, (1, false));
    // Only the last one's token is live; which one that is, is not known.
    let mut live = Vec::new();
    for answer in [answers.0, answers.1, answers.2] {
        let form = [
            ("client_id", APP_CLIENT_ID),
            ("token", &answer.str("refresh_token")),
        ];
        let state = oauth_post(&s.router, "/oauth/introspect", &form, None).await;
        live.push(state.body["active"] == true);
    }
    assert_eq!(live.iter().filter(|live| **live).count(), 1, "{live:?}");
}

#[tokio::test]
async fn another_client_cannot_retry() {
    let s = setup().await;
    let foreign = refresh(&s.router, TOOL, &s.old).await;
    assert_eq!(foreign.error(), Some("invalid_grant"));
    s.retry().await;
}

#[tokio::test]
async fn a_revoked_family_or_lost_membership_wins() {
    for change in [
        "UPDATE core.memberships SET signed_out_at = $3 WHERE household_id = $1 AND account_id = $2",
        "DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2 AND $3 IS NOT NULL",
    ] {
        let s = setup().await;
        let mut tx = s.fx.db().instance_tx().await.unwrap();
        sqlx::query(change)
            .bind(s.household)
            .bind(s.account)
            .bind(s.now())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        s.assert_revoked_by(&s.refresh(&s.old).await).await;
    }
    let s = setup().await;
    let form = [
        ("client_id", APP_CLIENT_ID),
        ("token", &s.lost.str("refresh_token")),
    ];
    oauth_post(&s.router, "/oauth/revoke", &form, None).await;
    s.assert_revoked_by(&s.refresh(&s.old).await).await;
}

#[tokio::test]
async fn a_token_spent_by_an_exchange_is_not_retried() {
    let s = setup().await;
    let other = s.fx.household("Other").await;
    s.fx.member(other, s.account, "member").await;
    let spent = s.lost.str("refresh_token");
    let moved = s.exchange_into(&spent, other).await;
    assert_eq!(moved.status, StatusCode::OK, "{:?}", moved.body);
    s.assert_revoked_by(&s.refresh(&spent).await).await;
}

#[tokio::test]
async fn a_retry_does_not_extend_the_family() {
    let s = setup().await;
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    // The family ends in ten seconds.
    sqlx::query("UPDATE core.refresh_families SET absolute_expires_at = $2 WHERE id = $1")
        .bind(s.sid)
        .bind(s.now() + time::Duration::seconds(10))
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let retried = s.retry().await;
    s.fx.clock.advance_secs(10);
    let late = s.refresh(&retried.str("refresh_token")).await;
    assert_eq!(late.error(), Some("invalid_grant"));
    s.assert_revoked_by(&s.refresh(&s.old).await).await;
}

#[tokio::test]
async fn access_from_the_discarded_reply_stops() {
    let s = setup().await;
    let discarded = s.lost.str("access_token");
    assert!(s.accepted(&discarded).await);
    // Exchanged in the very second of the retry, it is no better than its subject.
    let form = [
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        ),
        ("client_id", APP_CLIENT_ID),
        ("subject_token", &discarded),
        (
            "subject_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        ),
    ];
    let exchanged = token_request(&s.router, &form, None)
        .await
        .str("access_token");
    assert!(s.accepted(&exchanged).await);
    let retried = s.retry().await;
    assert!(!s.accepted(&discarded).await);
    assert!(!s.accepted(&exchanged).await);
    assert!(s.accepted(&retried.str("access_token")).await);
}

#[tokio::test]
async fn web_sessions_from_the_discarded_reply_stop() {
    let s = setup().await;
    let begun = s.handoff(s.now()).await.unwrap();
    let code_issued_at = s.now();
    s.fx.clock.advance_secs(1);
    s.retry().await;
    assert!(!s.accepted(begun.access_token.expose()).await);
    assert_invalid_grant(
        &s.service
            .refresh(begun.refresh_token.unwrap().expose())
            .await,
    );
    // Nor does a handoff code from before the retry begin another one.
    assert_invalid_grant(&s.handoff(code_issued_at).await);
    let kept = s.handoff(s.now()).await.unwrap();
    assert!(s.accepted(kept.access_token.expose()).await);

    // One from before the rotation is not from the lost reply and stays.
    let code = code_for(
        &s.browser,
        APP_CLIENT_ID,
        APP_PRIVATE_USE_REDIRECT,
        "offline_access core:read",
        s.household,
        &[],
    )
    .await;
    let app = exchange(&s.router, APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, &code).await;
    let (claims, _) = claims(&app.str("access_token"), &s.fx.jwks().await);
    let sid = claims["sid"].as_str().unwrap().parse().unwrap();
    let scopes = ["core:read".to_owned()];
    let earlier = s
        .service
        .exchange_handoff(sid, s.account, s.household, &scopes, s.now())
        .await
        .unwrap();
    s.fx.clock.advance_secs(1);
    for _ in 0..2 {
        let answer = s.refresh(&app.str("refresh_token")).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    }
    assert!(s.accepted(earlier.access_token.expose()).await);
}
