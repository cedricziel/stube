//! Retrying a refresh whose reply was lost (design.md, Decision 5a): what is
//! accepted, what still counts as reuse, and what a retry ends.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::oauth::{
    Browser, TOOL, TokenAnswer, assert_invalid_grant, claims, code_for, dynamic_client, exchange,
    oauth_post, refresh, token_request, web_member,
};
use common::{Fixture, wait_for_lock};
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
    let s = setup_within_a_second().await;
    s.fx.clock.advance_secs(1);
    s
}

/// The answer was sent and the clock stands still.
async fn setup_within_a_second() -> Setup {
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

    /// The access token that `token` is exchanged for.
    async fn exchange_access(&self, token: &str) -> String {
        let form = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("client_id", APP_CLIENT_ID),
            ("subject_token", token),
            (
                "subject_token_type",
                "urn:ietf:params:oauth:token-type:access_token",
            ),
        ];
        let answer = token_request(&self.router, &form, None).await;
        answer.str("access_token")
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
async fn a_retry_racing_the_successor_ends_the_family() {
    for by_exchange in [false, true] {
        let s = setup().await;
        let successor = s.lost.str("refresh_token");
        let (retried, used) = tokio::join!(s.refresh(&s.old), async {
            if by_exchange {
                s.exchange_into(&successor, s.household).await
            } else {
                s.refresh(&successor).await
            }
        });
        // Whichever came first, the other one was a reuse.
        let (won, lost) = if retried.status == StatusCode::OK {
            (retried, used)
        } else {
            (used, retried)
        };
        assert_eq!(won.status, StatusCode::OK, "{:?}", won.body);
        s.assert_revoked_by(&lost).await;
        assert!(!s.accepted(&won.str("access_token")).await);
        let newest = s.refresh(&won.str("refresh_token")).await;
        assert_eq!(newest.error(), Some("invalid_grant"));
    }
}

#[tokio::test]
async fn a_retry_racing_a_revocation_leaves_nothing() {
    let s = setup().await;
    let successor = s.lost.str("refresh_token");
    let form = [("client_id", APP_CLIENT_ID), ("token", &*successor)];
    let (retried, _) = tokio::join!(
        s.refresh(&s.old),
        oauth_post(&s.router, "/oauth/revoke", &form, None)
    );
    assert!(s.state().await.1, "the family is revoked");
    if retried.status == StatusCode::OK {
        assert!(!s.accepted(&retried.str("access_token")).await);
        let newest = s.refresh(&retried.str("refresh_token")).await;
        assert_eq!(newest.error(), Some("invalid_grant"));
    }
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
    let exchanged = s.exchange_access(&discarded).await;
    assert!(s.accepted(&exchanged).await);
    let retried = s.retry().await;
    assert!(!s.accepted(&discarded).await);
    assert!(!s.accepted(&exchanged).await);
    assert!(s.accepted(&retried.str("access_token")).await);
}

#[tokio::test]
async fn access_from_replies_of_the_same_second_stops() {
    let s = setup_within_a_second().await;
    let mut earlier = vec![s.lost.str("access_token")];
    let mut newest = s.lost.str("refresh_token");
    for _ in 0..3 {
        let retried = s.retry().await;
        newest = retried.str("refresh_token");
        let access = retried.str("access_token");
        for token in &earlier {
            assert!(!s.accepted(token).await);
        }
        assert!(s.accepted(&access).await);
        let (claims, _) = claims(&access, &s.fx.jwks().await);
        assert_eq!(claims["iat"], s.now().unix_timestamp(), "never ahead");
        let exchanged = s.exchange_access(&access).await;
        assert!(s.accepted(&exchanged).await);
        earlier.extend([access, exchanged]);
    }
    // A normal refresh in that second goes on from the last retry.
    let next = s.refresh(&newest).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    assert!(s.accepted(&next.str("access_token")).await);
}

#[tokio::test]
async fn retries_cannot_push_token_times_far_ahead() {
    let s = setup_within_a_second().await;
    s.retry().await;
    s.retry().await;
    let token = s.retry().await.str("refresh_token");
    let next = s.refresh(&token).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    // Each of the three retries dated its token one second later; a fourth in
    // the same second is refused although this rotation was never retried.
    s.assert_revoked_by(&s.refresh(&token).await).await;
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

#[tokio::test]
async fn a_retry_that_waits_past_60_seconds_revokes() {
    let s = setup().await;
    s.fx.clock.advance_secs(58);
    // It arrives 59 s after the rotation and waits for the token's row.
    let mut held = s.fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "SELECT 1 FROM core.refresh_tokens \
         WHERE family_id = $1 AND successor_hash IS NOT NULL FOR UPDATE",
    )
    .bind(s.sid)
    .execute(held.conn())
    .await
    .unwrap();
    let (late, ()) = tokio::join!(s.refresh(&s.old), async {
        wait_for_lock(&mut held).await;
        s.fx.clock.advance_secs(2);
        held.commit().await.unwrap();
    });
    s.assert_revoked_by(&late).await;
}

/// Asserts that `answer` asks to try again later, and spent and ended nothing.
fn assert_try_later(answer: &TokenAnswer) {
    assert_eq!(
        answer.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{:?}",
        answer.body
    );
    assert_eq!(answer.error(), Some("temporarily_unavailable"));
}

#[tokio::test]
async fn a_clock_set_back_a_little_only_delays_a_refresh() {
    let s = setup().await;
    s.fx.clock.advance_secs(20);
    let retried = s.retry().await.str("refresh_token");
    s.fx.clock.advance_secs(-10);
    assert_try_later(&s.refresh(&retried).await);
    assert_try_later(&s.exchange_into(&retried, s.household).await);
    assert_eq!(s.state().await, (1, false));
    // Close enough again: the token expires no later than a retry's could.
    s.fx.clock.advance_secs(7);
    let next = s.refresh(&retried).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    let (claims, _) = claims(&next.str("access_token"), &s.fx.jwks().await);
    let lifetime = claims["exp"].as_i64().unwrap() - s.now().unix_timestamp();
    assert_eq!(lifetime, 603);
    assert!(s.accepted(&next.str("access_token")).await);
}

#[tokio::test]
async fn a_clock_set_back_a_little_only_delays_a_retry() {
    let s = setup().await;
    s.fx.clock.advance_secs(-10);
    assert_try_later(&s.refresh(&s.old).await);
    assert_eq!(s.state().await, (1, false));
    s.fx.clock.advance_secs(10);
    s.retry().await;
}

#[tokio::test]
async fn a_clock_set_back_far_needs_a_new_sign_in() {
    let s = setup().await;
    s.fx.clock.advance_secs(3600);
    let spent = s.lost.str("refresh_token");
    s.refresh(&spent).await;
    let retried = s.refresh(&spent).await.str("refresh_token");
    s.fx.clock.advance_secs(-3600);
    let refused = s.refresh(&retried).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.error(), Some("invalid_grant"));
    // A spent token still counts as reuse.
    s.assert_revoked_by(&s.refresh(&spent).await).await;
}
