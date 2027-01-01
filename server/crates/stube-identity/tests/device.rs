//! The device authorization grant (RFC 8628): asking for a code, the person's
//! answer and polling.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::Fixture;
use common::device::{Codes, Tv, poll, start};
use common::oauth::{TokenAnswer, claims, oauth_post, refresh, token_request};
use http::{Method, StatusCode, header};
use stube_identity::accounts::{AccountStatus, Accounts};
use stube_identity::oauth::clients::TV_CLIENT_ID as TV;
use stube_identity::oauth::token::device::{Decided, UserCode};
use stube_identity::tokens::verify::Resource;
use stube_sdk::principal::Role;
use time::Duration;
use tower::ServiceExt as _;

const SCOPES: &str = "photos:read music:read";

async fn rows(fx: &Fixture) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM core.device_authorizations")
        .fetch_one(tx.conn())
        .await
        .unwrap()
}

#[tokio::test]
async fn request_answers_with_both_codes_and_stores_neither() {
    let tv = Tv::new().await;
    let answer = start(&tv.router, TV, SCOPES).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let (device, user) = (answer.str("device_code"), answer.str("user_code"));
    assert_eq!(answer.body["expires_in"], 600);
    assert_eq!(answer.body["interval"], 5);
    assert_eq!(
        answer.body["verification_uri"],
        "https://home.example/device"
    );
    assert_eq!(
        answer.body["verification_uri_complete"],
        format!("https://home.example/device?user_code={user}")
    );

    let mut tx = tv.fx.db().instance_tx().await.unwrap();
    let stored: String =
        sqlx::query_scalar("SELECT row_to_json(d)::text FROM core.device_authorizations d")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    for secret in [&device, &user, &user.replace('-', "")] {
        assert!(!stored.contains(secret.as_str()), "{stored}");
    }
}

#[tokio::test]
async fn scopes_stay_within_what_a_device_may_have() {
    let tv = Tv::new().await;
    for scope in [
        "",
        "core:read",
        "photos:write",
        "photos:read core:admin",
        "photos:read instance:admin",
        "photos:read openid email",
        "openid profile",
        "nonsense",
    ] {
        let answer = start(&tv.router, TV, scope).await;
        assert_eq!(answer.error(), Some("invalid_scope"), "{scope}");
    }
    let mcp = oauth_post(
        &tv.router,
        "/oauth/device_authorization",
        &[
            ("client_id", TV),
            ("scope", "photos:read"),
            ("resource", "https://home.example/mcp"),
        ],
        None,
    )
    .await;
    assert_eq!(mcp.error(), Some("invalid_target"));
    assert_eq!(rows(&tv.fx).await, 0);
}

async fn userinfo(tv: &Tv, access_token: &str) -> (StatusCode, serde_json::Value) {
    let request = http::Request::get("/oauth/userinfo")
        .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let answer = tv.router.clone().oneshot(request).await.unwrap();
    let status = answer.status();
    let body = axum::body::to_bytes(answer.into_body(), 1 << 16)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

/// The TV says whose libraries it shows, and learns nothing else about them.
#[tokio::test]
async fn tv_may_read_whose_sign_in_it_has() {
    let tv = Tv::new().await;
    let scopes = "photos:read music:read openid profile";
    let codes = Codes::of(&start(&tv.router, TV, scopes).await);
    tv.approve(&codes).await;
    let first = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(first.body["scope"], scopes);
    let renewed = refresh(&tv.router, TV, &first.str("refresh_token")).await;
    let token = renewed.str("access_token");

    let (status, info) = userinfo(&tv, &token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        info,
        serde_json::json!({
            "sub": tv.account.to_string(),
            "name": "alice",
            "preferred_username": "alice",
            "household_name": "Home",
        })
    );

    Accounts::new(tv.fx.db().clone())
        .set_status(tv.account, AccountStatus::Disabled)
        .await
        .unwrap();
    let (status, info) = userinfo(&tv, &token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(info.is_null(), "{info}");
}

/// A TV signed in before it could ask for the names does not get them.
#[tokio::test]
async fn tv_without_the_profile_scope_learns_no_name() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    tv.approve(&codes).await;
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert!(answer.body.get("id_token").is_none());
    let (status, info) = userinfo(&tv, &answer.str("access_token")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(info.is_null(), "{info}");
}

/// A server without the Music module still lets the TV show the photos.
#[tokio::test]
async fn tv_does_without_a_module_the_server_lacks() {
    let tv = Tv::with_modules(&["photos"]).await;
    let codes = tv.start().await;
    tv.approve(&codes).await;
    assert_eq!(
        poll(&tv.router, TV, &codes.device).await.body["scope"],
        "photos:read"
    );
}

#[tokio::test]
async fn only_first_party_clients_of_the_grant_may_ask() {
    let tv = Tv::new().await;
    // Registered while anybody could register the grant, under the TV's name.
    tv.device_client("stranger", "dynamic").await;
    for client in ["stube-app", "stranger"] {
        let answer = start(&tv.router, client, "photos:read").await;
        assert_eq!(answer.error(), Some("unauthorized_client"), "{client}");
        let answer = poll(&tv.router, client, "garbage").await;
        assert_eq!(answer.error(), Some("unauthorized_client"), "{client}");
    }
    assert_eq!(rows(&tv.fx).await, 0);
    let unknown = start(&tv.router, "nobody", "photos:read").await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.error(), Some("invalid_client"));
}

#[tokio::test]
async fn one_address_cannot_fill_the_table() {
    let tv = Tv::new().await;
    for _ in 0..20 {
        assert_eq!(start(&tv.router, TV, SCOPES).await.status, StatusCode::OK);
    }
    let refused = start(&tv.router, TV, SCOPES).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.body["type"], "urn:stube:problem:rate-limited");
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
    assert_eq!(rows(&tv.fx).await, 20);

    tv.fx.clock.advance(Duration::minutes(21));
    assert_eq!(tv.devices.sweep().await.unwrap(), 20);
    assert_eq!(rows(&tv.fx).await, 0);
}

#[tokio::test]
async fn approved_code_yields_household_bound_tokens() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let waiting = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(waiting.status, StatusCode::BAD_REQUEST);
    assert_eq!(waiting.error(), Some("authorization_pending"));

    tv.approve(&codes).await;
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.body["scope"], SCOPES);
    let (claims, _) = claims(&answer.str("access_token"), &tv.fx.jwks().await);
    assert_eq!(claims["hh"], tv.household.to_string());
    assert_eq!(claims["sub"], tv.account.to_string());
    assert_eq!(claims["client_id"], TV);
    let renewed = refresh(&tv.router, TV, &answer.str("refresh_token")).await;
    assert_eq!(renewed.status, StatusCode::OK, "{:?}", renewed.body);

    // Used once.
    let again = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(again.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn simultaneous_polls_redeem_once() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    tv.approve(&codes).await;
    // Holds the row until both polls wait for it.
    let mut tx = tv.fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT 1 FROM core.device_authorizations FOR UPDATE")
        .execute(tx.conn())
        .await
        .unwrap();
    let release = async {
        common::wait_for_lock(&mut tx).await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        tx.commit().await.unwrap();
    };
    let (a, b, ()) = tokio::join!(
        poll(&tv.router, TV, &codes.device),
        poll(&tv.router, TV, &codes.device),
        release
    );
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::BAD_REQUEST]);
    let mut tx = tv.fx.db().instance_tx().await.unwrap();
    let families: i64 = sqlx::query_scalar("SELECT count(*) FROM core.refresh_families")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(families, 1);
}

#[tokio::test]
async fn fast_poll_gets_slow_down() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let error = async |after: i64| {
        tv.fx.clock.advance(Duration::seconds(after));
        let answer = poll(&tv.router, TV, &codes.device).await;
        answer.error().unwrap().to_owned()
    };
    assert_eq!(error(0).await, "authorization_pending");
    assert_eq!(error(4).await, "slow_down");
    // Now 10 seconds, counted from the poll that was too fast.
    assert_eq!(error(9).await, "slow_down");
    assert_eq!(error(15).await, "authorization_pending");
}

#[tokio::test]
async fn refused_expired_and_foreign_codes() {
    let tv = Tv::new().await;
    let refused = tv.start().await;
    let request = tv.find(&refused).await.unwrap();
    assert!(tv.devices.deny(&request.id).await.unwrap());
    let answer = poll(&tv.router, TV, &refused.device).await;
    assert_eq!(answer.error(), Some("access_denied"));

    let codes = tv.start().await;
    tv.device_client("kiosk", "first_party").await;
    let foreign = poll(&tv.router, "kiosk", &codes.device).await;
    assert_eq!(foreign.error(), Some("invalid_grant"));
    let garbage = poll(&tv.router, TV, "garbage").await;
    assert_eq!(garbage.error(), Some("invalid_grant"));

    let request = tv.find(&codes).await.unwrap();
    tv.fx.clock.advance(Duration::minutes(10));
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(answer.error(), Some("expired_token"));
    assert!(tv.find(&codes).await.is_none());
    assert_eq!(tv.answer(&request).await, Decided::Gone);
}

#[tokio::test]
async fn an_answer_counts_once() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let request = tv.find(&codes).await.unwrap();
    assert!(tv.devices.deny(&request.id).await.unwrap());
    assert_eq!(tv.answer(&request).await, Decided::Gone);
    assert!(tv.find(&codes).await.is_none());
}

#[tokio::test]
async fn losing_access_ends_an_approved_code() {
    // Each way to lose access, after the approval and before the next poll.
    for case in ["everywhere", "member", "removed", "disabled"] {
        let tv = Tv::new().await;
        let accounts = Accounts::new(tv.fx.db().clone());
        let owner = tv.fx.account("olga").await;
        tv.fx.member(tv.household, owner, "owner").await;
        let codes = tv.start().await;
        tv.approve(&codes).await;
        match case {
            "everywhere" => tv.sign_out_everywhere().await,
            "member" => accounts
                .sign_out_member(
                    tv.household,
                    owner,
                    tv.account,
                    false,
                    stube_identity::clock::Clock::now(&*tv.fx.clock),
                )
                .await
                .unwrap(),
            "removed" => accounts
                .remove_member(tv.household, owner, tv.account)
                .await
                .unwrap(),
            _ => accounts
                .set_status(tv.account, AccountStatus::Disabled)
                .await
                .unwrap(),
        }
        if case != "disabled" {
            assert_eq!(rows(&tv.fx).await, 0, "{case}");
        }
        let answer = poll(&tv.router, TV, &codes.device).await;
        assert_eq!(answer.error(), Some("invalid_grant"), "{case}");
    }
}

/// A sign-out that finds an approval under way waits for it and ends it.
#[tokio::test]
async fn sign_out_waits_for_an_approval_under_way() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let request = tv.find(&codes).await.unwrap();
    // Holds the request's row, so the approval stops with the sign-in locked.
    let mut tx = tv.fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT 1 FROM core.device_authorizations FOR UPDATE")
        .execute(tx.conn())
        .await
        .unwrap();
    let approval = tv.answer(&request);
    let sign_out = async {
        common::wait_for_lock(&mut tx).await;
        let ending = tv.sign_out_everywhere();
        let release = async {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            tx.commit().await.unwrap();
        };
        tokio::join!(ending, release);
    };
    let (decided, ()) = tokio::join!(approval, sign_out);
    assert_eq!(decided, Decided::Approved);
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(answer.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn an_outsider_cannot_approve() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let request = tv.find(&codes).await.unwrap();
    let elsewhere = tv.fx.household("Elsewhere").await;
    let decided = tv
        .devices
        .approve(&request.id, &tv.approval(elsewhere))
        .await
        .unwrap();
    assert_eq!(decided, Decided::NotAllowed);
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(answer.error(), Some("authorization_pending"));
}

/// The access token of `subject` exchanged by `client` for `scope`.
async fn exchange(tv: &Tv, client: &str, subject: &str, scope: &str) -> TokenAnswer {
    let form = [
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        ),
        ("client_id", client),
        ("subject_token", subject),
        (
            "subject_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        ),
        ("scope", scope),
    ];
    token_request(&tv.router, &form, None).await
}

#[tokio::test]
async fn device_token_never_counts_as_a_recent_sign_in() {
    let tv = Tv::new().await;
    // The TV itself has no exchange; another app of ours may get both one day.
    tv.device_client("kiosk", "first_party").await;
    let codes = Codes::of(&start(&tv.router, "kiosk", SCOPES).await);
    // The person signed in this very second.
    tv.approve(&codes).await;
    let first = poll(&tv.router, "kiosk", &codes.device).await;
    let renewed = refresh(&tv.router, "kiosk", &first.str("refresh_token")).await;
    let subject = renewed.str("access_token");
    let exchanged = exchange(&tv, "kiosk", &subject, "photos:read").await;
    let wider = exchange(&tv, "kiosk", &subject, "photos:read core:write").await;
    assert_eq!(wider.error(), Some("invalid_scope"));

    let api = tv.fx.api().await;
    for answer in [&first, &renewed, &exchanged] {
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        let token = answer.str("access_token");
        let (claims, _) = claims(&token, &tv.fx.jwks().await);
        assert_eq!(claims["amr"], serde_json::json!(["device"]));
        let principal = tv
            .fx
            .token_verifier(Resource::Api)
            .verify(&token)
            .await
            .unwrap();
        assert_eq!(principal.membership_role(), Some(Role::Member));
        let answer = api
            .send(&principal, Method::POST, "/me/recovery-codes", None, &[])
            .await;
        assert_eq!(answer.problem(), "urn:stube:problem:step-up-required");
    }
}

#[tokio::test]
async fn the_tv_exchanges_no_token() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    tv.approve(&codes).await;
    let token = poll(&tv.router, TV, &codes.device)
        .await
        .str("access_token");
    let answer = exchange(&tv, TV, &token, "photos:read").await;
    assert_eq!(answer.error(), Some("unauthorized_client"));
}

#[tokio::test]
async fn request_is_a_form_post() {
    let tv = Tv::new().await;
    let request = http::Request::builder()
        .method(Method::POST)
        .uri("/oauth/device_authorization")
        .extension(common::device::peer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let response = tower::ServiceExt::oneshot(tv.router.clone(), request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn a_typed_code_is_read_loosely() {
    for typed in ["WDJB-MJHT", "wdjbmjht", " wdjb mjht "] {
        assert_eq!(UserCode::parse(typed).unwrap().display(), "WDJB-MJHT");
    }
    for wrong in ["", "WDJB-MJH", "WDJB-MJHTX", "AEIO-UAEI", "WDJB-MJH1"] {
        assert!(UserCode::parse(wrong).is_none(), "{wrong}");
    }
    let code = UserCode::parse("WDJB-MJHT").unwrap();
    assert!(!format!("{code:?}").contains("WDJB"));
}

#[tokio::test]
async fn a_device_sign_in_needs_one_database_connection() {
    let mut tv = Tv::new().await;
    let codes = tv.start().await;
    tv.approve(&codes).await;
    tv.fx.narrow();
    let router = tv.fx.token_endpoint().await;
    let answer = poll(&router, TV, &codes.device).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
}
