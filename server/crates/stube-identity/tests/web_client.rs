//! The web desktop's client `stube-web` (client-architecture amendments I1
//! and I2): preregistered, confidential, reachable only in process through
//! `stube_identity::web::WebTokenService`.

pub mod common;

use common::Fixture;
use common::oauth::{
    ISSUER, TOOL, TOOL_REDIRECT, VERIFIER, WEB, WEB_REDIRECT, assert_invalid_grant, claims,
    code_for, dynamic_client, exchange, oauth_post, refresh, web_client, web_member,
};
use http::StatusCode;
use stube_identity::oauth::clients::{ClientError, ClientKind, Clients, WEB_CLIENT_ID};
use stube_identity::tokens::verify::Resource;

#[tokio::test]
async fn stube_web_shows_continue_as_page() {
    let fx = Fixture::new().await;
    let (browser, _, _) = web_member(&fx).await;
    assert_eq!(WEB, WEB_CLIENT_ID);
    assert_eq!(WEB_REDIRECT, format!("{ISSUER}/bff/callback"));

    let page = browser
        .authorize(&common::oauth::params(
            WEB,
            WEB_REDIRECT,
            "openid core:read offline_access",
        ))
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert!(page.body.contains("Continue as alice"), "{}", page.body);
    // First-party: no scope list to consent to.
    assert!(!page.body.contains("See your household"), "{}", page.body);
}

#[tokio::test]
async fn stube_web_code_rejected_on_http_token_endpoint() {
    let fx = Fixture::new().await;
    let (browser, household, _) = web_member(&fx).await;
    let router = fx.token_endpoint().await;
    let code = code_for(&browser, WEB, WEB_REDIRECT, "core:read", household, &[]).await;

    let answer = exchange(&router, WEB, WEB_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{:?}", answer.body);
    assert_eq!(answer.error(), Some("invalid_client"));

    // The code was not consumed: the in-process service still redeems it.
    let grant = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await
        .unwrap();
    assert_eq!(grant.household, Some(household));
}

#[tokio::test]
async fn stube_web_cannot_be_deleted() {
    let fx = Fixture::new().await;
    web_client(&fx).await;
    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    let client = clients.get(WEB_CLIENT_ID).await.unwrap().unwrap();
    assert_eq!(client.kind, ClientKind::FirstParty);
    assert_eq!(client.redirect_uris, [WEB_REDIRECT]);
    assert_ne!(client.auth_method, "none", "a confidential client");
    assert!(matches!(
        clients.delete(WEB_CLIENT_ID).await,
        Err(ClientError::FirstParty)
    ));
    assert!(clients.get(WEB_CLIENT_ID).await.unwrap().is_some());
}

#[tokio::test]
async fn code_exchange_matches_http_grant_claims() {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    dynamic_client(&fx).await;
    let router = fx.token_endpoint().await;
    let scope = "openid core:read core:write core:admin offline_access";
    let nonce = [("nonce", "n-0S6_WzA2Mj")];

    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &nonce).await;
    let grant = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await
        .unwrap();
    let tool_code = code_for(&browser, TOOL, TOOL_REDIRECT, scope, household, &[]).await;
    let http = exchange(&router, TOOL, TOOL_REDIRECT, &tool_code).await;
    assert_eq!(http.status, StatusCode::OK, "{:?}", http.body);

    let jwks = fx.jwks().await;
    let (web, alg) = claims(grant.access_token.expose(), &jwks);
    let (tool, _) = claims(&http.str("access_token"), &jwks);
    assert_eq!(alg, "EdDSA");
    for claim in ["iss", "sub", "aud", "hh", "kind", "scope", "auth_time"] {
        assert_eq!(web[claim], tool[claim], "{claim}");
    }
    assert_eq!(web["client_id"], WEB);
    assert_eq!(web["sid"], grant.sid.to_string());
    // A member: `core:admin` is left out, as over HTTP.
    assert_eq!(
        grant.scopes,
        ["openid", "core:read", "core:write", "offline_access"]
    );
    assert_eq!(grant.account, account);
    assert_eq!(grant.nonce.as_deref(), Some("n-0S6_WzA2Mj"));
    assert!(
        grant
            .refresh_token
            .unwrap()
            .expose()
            .starts_with("stube_rt_")
    );
    assert_eq!(grant.expires_in, 600);

    // Single use, as over HTTP.
    let again = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await;
    assert_invalid_grant(&again);
}

/// Amendment I3: `stube-web` asks for every scope the shell may use; the
/// grant leaves out what the member's role and household do not allow
/// instead of failing the sign-in.
#[tokio::test]
async fn stube_web_grant_leaves_out_core_admin_and_disabled_modules() {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    let service = fx.web_token_service().await;
    let scope = "openid offline_access core:read core:admin files:read notes:read photos:read";

    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &[]).await;
    let grant = service.exchange_code(&code, VERIFIER).await.unwrap();
    assert_eq!(
        grant.scopes,
        ["openid", "offline_access", "core:read", "files:read"]
    );

    // An owner of the same household keeps `core:admin`.
    let owner_household = fx.household("Owned").await;
    fx.member(owner_household, account, "owner").await;
    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, owner_household, &[]).await;
    let grant = service.exchange_code(&code, VERIFIER).await.unwrap();
    assert_eq!(
        grant.scopes,
        [
            "openid",
            "offline_access",
            "core:read",
            "core:admin",
            "files:read"
        ]
    );

    // Another client asking for a module the instance lacks still fails.
    dynamic_client(&fx).await;
    let page = browser
        .authorize(&common::oauth::params(TOOL, TOOL_REDIRECT, "photos:read"))
        .await;
    assert_eq!(page.param("error").as_deref(), Some("invalid_scope"));
}

#[tokio::test]
async fn exchange_code_refuses_other_clients_codes_and_wrong_verifiers() {
    let fx = Fixture::new().await;
    let (browser, household, _) = web_member(&fx).await;
    dynamic_client(&fx).await;
    let service = fx.web_token_service().await;

    let tool_code = code_for(&browser, TOOL, TOOL_REDIRECT, "core:read", household, &[]).await;
    let refused = service.exchange_code(&tool_code, VERIFIER).await;
    assert_invalid_grant(&refused);

    let code = code_for(&browser, WEB, WEB_REDIRECT, "core:read", household, &[]).await;
    let wrong = "x".repeat(43);
    let refused = service.exchange_code(&code, &wrong).await;
    assert_invalid_grant(&refused);
}

#[tokio::test]
async fn exchange_code_refuses_mcp_codes() {
    let fx = Fixture::new().await;
    let (browser, household, _) = web_member(&fx).await;
    let mcp = [("resource", "https://home.example/mcp")];
    let code = code_for(&browser, WEB, WEB_REDIRECT, "core:read", household, &mcp).await;
    let refused = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await;
    assert_invalid_grant(&refused);
}

#[tokio::test]
async fn stube_web_redirect_matches_exactly_on_loopback() {
    let fx = Fixture::new().await;
    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    clients
        .seed_first_party(&"http://127.0.0.1:8080".parse().unwrap())
        .await
        .unwrap();
    let web = clients.get(WEB_CLIENT_ID).await.unwrap().unwrap();
    assert!(web.redirect_matches("http://127.0.0.1:8080/bff/callback"));
    assert!(!web.redirect_matches("http://127.0.0.1:9999/bff/callback"));
}

#[tokio::test]
async fn refresh_reuse_revokes_family() {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    let service = fx.web_token_service().await;
    let scope = "openid core:read core:write offline_access";
    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &[]).await;
    let first = service.exchange_code(&code, VERIFIER).await.unwrap();
    let presented = first.refresh_token.unwrap();

    let rotated = service.refresh(presented.expose()).await.unwrap();
    assert_eq!(rotated.account, account);
    assert_eq!(rotated.household, Some(household));
    assert_eq!(rotated.sid, first.sid);
    assert_eq!(rotated.scopes, first.scopes);
    assert_eq!(rotated.auth_time, first.auth_time);
    assert_eq!(rotated.nonce, None);
    let next = rotated.refresh_token.unwrap();
    assert_ne!(next.expose(), presented.expose());
    let jwks = fx.jwks().await;
    let (claims, _) = claims(rotated.access_token.expose(), &jwks);
    assert_eq!(claims["client_id"], WEB);
    assert_eq!(claims["sid"], first.sid.to_string());

    // Presenting the used token again after the retry window revokes the family: the rotated token
    // dies with it.
    fx.clock.advance_secs(60);
    let reused = service.refresh(presented.expose()).await;
    assert_invalid_grant(&reused);
    let after = service.refresh(next.expose()).await;
    assert_invalid_grant(&after);
}

#[tokio::test]
async fn refresh_refuses_other_clients_tokens() {
    let fx = Fixture::new().await;
    let (browser, household, _) = web_member(&fx).await;
    dynamic_client(&fx).await;
    let router = fx.token_endpoint().await;
    let code = code_for(
        &browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read offline_access",
        household,
        &[],
    )
    .await;
    let http = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(http.status, StatusCode::OK, "{:?}", http.body);

    let service = fx.web_token_service().await;
    let foreign = http.str("refresh_token");
    assert_invalid_grant(&service.refresh(&foreign).await);
    for garbage in ["", "stube_rt_x", "not-a-token"] {
        assert_invalid_grant(&service.refresh(garbage).await);
    }
    // The refusal left the other client's token alone: it still rotates.
    let rotated = refresh(&router, TOOL, &foreign).await;
    assert_eq!(rotated.status, StatusCode::OK, "{:?}", rotated.body);
}

/// `stube-web` has no secret, so it can never authenticate over HTTP: its
/// tokens are revoked only in process, through [`WebTokenService::revoke`].
#[tokio::test]
async fn stube_web_rejected_on_revoke_and_introspect() {
    let fx = Fixture::new().await;
    let (browser, household, _) = web_member(&fx).await;
    let router = fx.token_endpoint().await;
    let service = fx.web_token_service().await;
    let scope = "openid offline_access core:read";
    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &[]).await;
    let grant = service.exchange_code(&code, VERIFIER).await.unwrap();
    let refresh_token = grant.refresh_token.unwrap();

    for path in ["/oauth/revoke", "/oauth/introspect"] {
        for token in [refresh_token.expose(), grant.access_token.expose()] {
            // As `client_id` in the form, and as Basic with an empty secret.
            for (form, basic) in [
                (&[("client_id", WEB), ("token", token)][..], None),
                (&[("token", token)][..], Some((WEB, ""))),
            ] {
                let answer = oauth_post(&router, path, form, basic).await;
                assert_eq!(
                    answer.status,
                    StatusCode::UNAUTHORIZED,
                    "{path} {:?}",
                    answer.body
                );
                assert_eq!(answer.error(), Some("invalid_client"), "{path}");
            }
        }
    }
    // Nothing was revoked: the family still refreshes.
    let refreshed = service.refresh(refresh_token.expose()).await.unwrap();
    assert_eq!(refreshed.sid, grant.sid);
}

/// Sign-out revokes the family in process, as `/oauth/revoke` does: its
/// refresh token stops, and so do its access tokens, at once. Revoking
/// again, or revoking another client's token, changes nothing.
#[tokio::test]
async fn revoke_ends_the_family() {
    let fx = Fixture::new().await;
    let (browser, household, _) = web_member(&fx).await;
    dynamic_client(&fx).await;
    let router = fx.token_endpoint().await;
    let service = fx.web_token_service().await;
    let verifier = fx.token_verifier(Resource::Api);
    let scope = "openid offline_access core:read";
    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &[]).await;
    let grant = service.exchange_code(&code, VERIFIER).await.unwrap();
    let refresh_token = grant.refresh_token.unwrap();
    let tool_code = code_for(&browser, TOOL, TOOL_REDIRECT, scope, household, &[]).await;
    let tool = exchange(&router, TOOL, TOOL_REDIRECT, &tool_code)
        .await
        .str("refresh_token");

    service.revoke(refresh_token.expose()).await.unwrap();
    assert_invalid_grant(&service.refresh(refresh_token.expose()).await);
    assert!(verifier.verify(grant.access_token.expose()).await.is_err());
    // Again, and with values that name nothing of `stube-web`: no effect,
    // no error.
    for token in [refresh_token.expose(), "stube_rt_unknown", "", &tool] {
        service.revoke(token).await.unwrap();
    }
    let tool_refresh = refresh(&router, TOOL, &tool).await;
    assert_eq!(
        tool_refresh.status,
        StatusCode::OK,
        "{:?}",
        tool_refresh.body
    );
}

#[tokio::test]
async fn switch_household_requires_membership() {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    let service = fx.web_token_service().await;
    let code = code_for(
        &browser,
        WEB,
        WEB_REDIRECT,
        "openid core:read offline_access",
        household,
        &[],
    )
    .await;
    let grant = service.exchange_code(&code, VERIFIER).await.unwrap();
    let refresh = grant.refresh_token.unwrap();
    let other = fx.household("Other").await;

    // Not a member: the switch is refused and the presented token survives,
    // because every check runs before identity consumes it.
    let error = service
        .switch_household(refresh.expose(), other)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        stube_identity::web::WebTokenError::NotAMember
    ));

    // Once a member, the same token switches; the old binding is gone.
    fx.member(other, account, "member").await;
    let switched = service
        .switch_household(refresh.expose(), other)
        .await
        .unwrap();
    assert_eq!(switched.household, Some(other));
    assert_eq!(switched.account, account);
    assert!(
        switched
            .refresh_token
            .unwrap()
            .expose()
            .starts_with("stube_rt_")
    );
}
