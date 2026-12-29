//! `/api/v1/me`: the caller's own account, sessions and credentials.

pub mod common;

use common::Fixture;
use common::upstream::MockUpstream;
use http::{Method, StatusCode};
use serde_json::json;
use stube_identity::authn::totp::TotpSecret;
use stube_sdk::principal::{ClientId, Jti, PrincipalKind, Scopes};
use stube_sdk::{Principal, Role};

#[tokio::test]
async fn self_promotion_is_validation_error() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let me = f.principal(alice, None, &["openid", "core:read", "core:write"]);
    let read = api.get(&me, "/me").await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    let etag = read.headers["etag"].to_str().unwrap().to_owned();

    let promoted = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Alice", "instance_admin": true})),
            &[("if-match", &etag)],
        )
        .await;

    assert_eq!(
        promoted.status,
        StatusCode::BAD_REQUEST,
        "{}",
        promoted.text
    );
    assert_eq!(promoted.problem(), "urn:stube:problem:validation");
    assert_eq!(promoted.body["errors"][0]["pointer"], "/instance_admin");
    let after = api.get(&me, "/me").await;
    assert_eq!(after.body["instance_admin"], false);
    assert_eq!(after.body["display_name"], "alice");
    assert_eq!(after.headers["etag"].to_str().unwrap(), etag);

    // A rename with the current tag passes and moves the tag; the old tag is
    // then stale.
    let renamed = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Alice"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.text);
    assert_eq!(renamed.body["display_name"], "Alice");
    assert_ne!(renamed.headers["etag"].to_str().unwrap(), etag);
    let stale = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Al"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED);
    // Without If-Match nothing changes; an empty patch keeps the tag.
    let blind = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Al"})),
            &[],
        )
        .await;
    assert_eq!(blind.status, StatusCode::PRECONDITION_FAILED);
    let current = renamed.headers["etag"].to_str().unwrap().to_owned();
    let empty = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({})),
            &[("if-match", &current)],
        )
        .await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.headers["etag"].to_str().unwrap(), current);
}

#[tokio::test]
async fn me_says_whether_a_password_signs_in() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, bob, "member").await;
    let me = f.principal(bob, Some((home, Role::Member)), &["openid", "core:read"]);
    assert_eq!(api.get(&me, "/me").await.body["password_sign_in"], false);

    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(stube_identity::clock::Clock::now_unix(f.clock.as_ref()));
    f.passwords()
        .set(bob, "correct horse battery", &secret, &code)
        .await
        .unwrap();
    assert_eq!(api.get(&me, "/me").await.body["password_sign_in"], true);
}

async fn set_language(
    api: &common::api::Api,
    me: &Principal,
    language: serde_json::Value,
    etag: &str,
) -> common::api::Response {
    let body = json!({ "language": language });
    let headers = [("if-match", etag)];
    api.send(me, Method::PATCH, "/me", Some(body), &headers)
        .await
}

#[tokio::test]
async fn unknown_language_is_refused() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let me = f.principal(alice, None, &["core:read", "core:write"]);
    let tag = api.get(&me, "/me").await.headers["etag"].clone();
    let set = set_language(&api, &me, json!("de"), tag.to_str().unwrap()).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.text);
    let tag = set.headers["etag"].to_str().unwrap();

    for unknown in [json!("xx"), json!("DE"), json!(""), json!(7)] {
        let refused = set_language(&api, &me, unknown.clone(), tag).await;

        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{unknown}");
        assert_eq!(refused.problem(), "urn:stube:problem:validation");
        assert_eq!(refused.body["errors"][0]["pointer"], "/language");
    }
    assert_eq!(api.get(&me, "/me").await.body["language"], "de");
    assert_eq!(api.get(&me, "/me/session").await.body["language"], "de");
    let export = api.get(&me, "/me/export").await;
    assert_eq!(export.body["account"]["language"], "de");
}

#[tokio::test]
async fn stale_language_change_is_refused() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let me = f.principal(alice, None, &["core:read", "core:write"]);
    let tag = api.get(&me, "/me").await.headers["etag"].clone();
    let old = tag.to_str().unwrap();
    let set = set_language(&api, &me, json!("de-x-formal"), old).await;
    assert_eq!(set.body["language"], "de-x-formal", "{}", set.text);

    let stale = set_language(&api, &me, json!("en"), old).await;

    assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED);
    let now = api.get(&me, "/me").await;
    assert_eq!(now.body["language"], "de-x-formal");
    let tag = now.headers["etag"].to_str().unwrap();
    let device = set_language(&api, &me, json!(null), tag).await;
    assert_eq!(device.status, StatusCode::OK, "{}", device.text);
    assert_eq!(device.body["language"], json!(null));
}

#[tokio::test]
async fn export_contains_no_secrets() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let home = f.household("Home").await;
    f.member(home, alice, "owner").await;
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(stube_identity::clock::Clock::now_unix(f.clock.as_ref()));
    f.passwords()
        .set(alice, "correct horse battery", &secret, &code)
        .await
        .unwrap();
    let codes = f.recovery_codes().regenerate(alice).await.unwrap();
    let me = f.principal(
        alice,
        Some((home, Role::Owner)),
        &["openid", "core:read", "core:write"],
    );

    let export = api.get(&me, "/me/export").await;

    assert_eq!(export.status, StatusCode::OK, "{}", export.text);
    assert_eq!(export.body["account"]["username"], "alice");
    assert_eq!(export.body["memberships"][0]["role"], "owner");
    assert_eq!(
        export.body["memberships"][0]["household_id"],
        home.to_string()
    );
    for secret_text in [
        "argon2".to_owned(),
        secret.to_base32(),
        codes[0].to_string(),
        "phc".to_owned(),
        "hash".to_owned(),
        "totp".to_owned(),
    ] {
        assert!(
            !export
                .text
                .to_lowercase()
                .contains(&secret_text.to_lowercase()),
            "export contains {secret_text}: {}",
            export.text
        );
    }
}

#[tokio::test]
async fn session_matches_principal() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, bob, "member").await;
    let me = f.principal(
        bob,
        Some((home, Role::Member)),
        &["openid", "core:read", "files:read"],
    );

    let session = api.get(&me, "/me/session").await;

    assert_eq!(session.status, StatusCode::OK, "{}", session.text);
    assert_eq!(
        session.body,
        json!({
            "account_id": bob.to_string(),
            "household_id": home.to_string(),
            "role": "member",
            "client_id": "stube-app",
            "scopes": ["core:read", "files:read", "openid"],
            "kind": "user",
            "language": null,
        })
    );

    let admin = Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["instance:admin"].into_iter().collect::<Scopes>(),
    )
    .with_account_id(bob)
    .with_client_id(ClientId::new("stube-web"));
    let session = api.get(&admin, "/me/session").await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body["household_id"], json!(null));
    assert_eq!(session.body["role"], json!(null));

    // Without core:read (and without instance:admin) the session stays
    // unread: the gateway leaves this check to the handler.
    let files_only = f.principal(bob, Some((home, Role::Member)), &["files:read"]);
    let refused = api.get(&files_only, "/me/session").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(
        refused.headers["www-authenticate"],
        "Bearer error=\"insufficient_scope\", scope=\"core:read\""
    );
}

#[tokio::test]
async fn current_household_flagged() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let carol = f.account("carol").await;
    let (a, b, other) = (
        f.household("A").await,
        f.household("B").await,
        f.household("Other").await,
    );
    f.member(a, carol, "admin").await;
    f.member(b, carol, "guest").await;
    let stranger = f.account("stranger").await;
    f.member(other, stranger, "owner").await;
    let me = f.principal(
        carol,
        Some((a, Role::Admin)),
        &["openid", "core:read", "core:write"],
    );

    let listed = api.get(&me, "/me/households").await;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let mut items = listed.body["items"].as_array().unwrap().clone();
    items.sort_by_key(|item| item["name"].as_str().unwrap().to_owned());
    assert_eq!(
        items,
        [
            json!({"id": a.to_string(), "name": "A", "role": "admin", "current": true,
                   "restores": null}),
            json!({"id": b.to_string(), "name": "B", "role": "guest", "current": false,
                   "restores": null}),
        ]
    );
}

#[tokio::test]
async fn households_openapi_matches_wire() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let carol = f.account("carol").await;
    let home = f.household("Home").await;
    f.member(home, carol, "member").await;
    let me = f.principal(
        carol,
        Some((home, Role::Member)),
        &["openid", "core:read", "core:write"],
    );
    let wire = api.get(&me, "/me/households").await;
    assert_eq!(wire.status, StatusCode::OK, "{}", wire.text);

    let handle = stube_identity::api::ApiHandle::default();
    let route = stube_identity::api::routes(&handle)
        .into_iter()
        .find(|route| route.method == Method::GET && route.path == "/me/households")
        .expect("GET /me/households is contributed");
    let operation = serde_json::to_value(&route.op).unwrap();
    let components = serde_json::to_value(&route.components).unwrap();
    let schemas = &components["schemas"];

    assert_eq!(
        operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/MyHouseholds"
    );
    let list = &schemas["MyHouseholds"];
    let keys = |object: &serde_json::Value| -> Vec<String> {
        let mut keys: Vec<String> = object.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(keys(&list["properties"]), keys(&wire.body));
    assert_eq!(
        list["properties"]["items"]["items"]["$ref"],
        "#/components/schemas/MyHousehold"
    );
    let household = &schemas["MyHousehold"];
    let item = &wire.body["items"][0];
    assert_eq!(keys(&household["properties"]), keys(item));
    assert_eq!(household["properties"]["current"]["type"], "boolean");
    let mut required: Vec<_> = household["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().to_owned())
        .collect();
    required.sort();
    // `restores` is optional: a client may talk to a server that does not send it.
    let mut always = keys(item);
    always.retain(|key| key != "restores");
    assert_eq!(required, always);
}

#[tokio::test]
async fn households_listing_is_refused_without_core_read() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, bob, "member").await;
    let files_only = f.principal(bob, Some((home, Role::Member)), &["files:read"]);

    let refused = api.get(&files_only, "/me/households").await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(
        refused.headers["www-authenticate"],
        "Bearer error=\"insufficient_scope\", scope=\"core:read\""
    );
    assert!(refused.body.get("items").is_none(), "{}", refused.text);
}

#[tokio::test]
async fn stale_auth_time_requires_step_up() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let stale = f
        .principal(alice, None, &["openid", "core:read", "core:write"])
        .with_auth_time(f.now() - time::Duration::minutes(30));

    for (method, path) in [
        (Method::POST, "/me/recovery-codes"),
        (Method::POST, "/me/passkeys/registration"),
        (Method::PUT, "/me/password"),
        (Method::DELETE, "/me"),
    ] {
        let response = api
            .send(&stale, method.clone(), path, Some(json!({})), &[])
            .await;

        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        assert_eq!(response.problem(), "urn:stube:problem:step-up-required");
        assert_eq!(
            response.headers["www-authenticate"],
            "Bearer error=\"insufficient_user_authentication\", max_age=600"
        );
    }
    let mut tx = f.db().instance_tx().await.unwrap();
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM core.recovery_codes")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stored, 0);

    // Within ten minutes the same request passes.
    let fresh = f.principal(alice, None, &["openid", "core:read", "core:write"]);
    let codes = api
        .send(&fresh, Method::POST, "/me/recovery-codes", None, &[])
        .await;
    assert_eq!(codes.status, StatusCode::CREATED, "{}", codes.text);
    assert_eq!(codes.body["codes"].as_array().unwrap().len(), 10);
}

#[tokio::test]
async fn third_party_client_cannot_change_password() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.oauth_clients \
           (id, kind, name, redirect_uris, grant_types, auth_method, created_at) \
         VALUES ('dyn-1', 'dynamic', 'Some app', '{}', '{authorization_code}', 'none', now())",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let third_party = f
        .principal(alice, None, &["openid", "core:read", "core:write"])
        .with_client_id(ClientId::new("dyn-1"));
    let secret = TotpSecret::generate().unwrap();
    let body = json!({
        "password": "correct horse battery",
        "totp_secret": secret.to_base32(),
        "totp_code": secret.code_at(stube_identity::clock::Clock::now_unix(f.clock.as_ref())),
    });

    let refused = api
        .send(
            &third_party,
            Method::PUT,
            "/me/password",
            Some(body.clone()),
            &[],
        )
        .await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    assert!(!f.passwords().has_password(alice).await.unwrap());

    // The first-party app may, and a short password is a validation error.
    let me = f.principal(alice, None, &["openid", "core:read", "core:write"]);
    let mut short = body.clone();
    short["password"] = json!("too short");
    let short = api
        .send(&me, Method::PUT, "/me/password", Some(short), &[])
        .await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST, "{}", short.text);
    let set = api
        .send(&me, Method::PUT, "/me/password", Some(body), &[])
        .await;
    assert_eq!(set.status, StatusCode::NO_CONTENT, "{}", set.text);
    assert!(f.passwords().has_password(alice).await.unwrap());
}

#[tokio::test]
async fn passkeys_register_list_and_delete() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let me = f.principal(alice, None, &["openid", "core:read", "core:write"]);

    let started = api
        .send(&me, Method::POST, "/me/passkeys/registration", None, &[])
        .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    let options = serde_json::from_value(started.body["options"].clone()).unwrap();
    let (_, credential) = common::authenticator::SoftKey::register(7, &options);
    let finished = api
        .send(
            &me,
            Method::POST,
            "/me/passkeys/registration/finish",
            Some(json!({
                "ceremony": started.body["ceremony"],
                "name": "Laptop",
                "credential": credential,
            })),
            &[],
        )
        .await;
    assert_eq!(finished.status, StatusCode::CREATED, "{}", finished.text);
    let id = finished.body["id"].as_str().unwrap().to_owned();

    let listed = api.get(&me, "/me/passkeys").await;
    assert_eq!(listed.body["items"][0]["name"], "Laptop");
    assert_eq!(listed.body["items"][0]["possibly_cloned"], false);

    // The only credential stays; another account's id is unknown.
    let last = api
        .send(
            &me,
            Method::DELETE,
            &format!("/me/passkeys/{id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(last.status, StatusCode::CONFLICT, "{}", last.text);
    let bob = f.account("bob").await;
    let other = api
        .send(
            &f.principal(bob, None, &["openid", "core:read", "core:write"]),
            Method::DELETE,
            &format!("/me/passkeys/{id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(other.status, StatusCode::NOT_FOUND, "{}", other.text);
    let malformed = api
        .send(&me, Method::DELETE, "/me/passkeys/not-a-uuid", None, &[])
        .await;
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sessions_list_and_sign_out() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let home = f.household("Home").await;
    let (_, browser) = f
        .sessions()
        .create(stube_identity::authn::session::NewSession {
            account: alice,
            restricted: false,
            amr: vec![stube_identity::authn::session::Amr::Hwk],
            auth_time: f.now(),
            ip: Some("192.0.2.7".parse().unwrap()),
            user_agent: Some("Firefox".into()),
        })
        .await
        .unwrap();
    let family = uuid::Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.refresh_families (id, client_id, account_id, household_id, resource, \
           scopes, auth_time, created_at, absolute_expires_at) \
         VALUES ($1, 'stube-app', $2, $3, 'https://home.example/api', '{openid}', $4, $4, \
                 $4 + interval '90 days')",
    )
    .bind(family)
    .bind(alice)
    .bind(home)
    .bind(f.now())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.refresh_tokens (token_hash, family_id, issued_at, idle_expires_at) \
         VALUES ('\\x01', $1, $2, $2 + interval '30 days')",
    )
    .bind(family)
    .bind(f.now())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let me = f
        .principal(
            alice,
            Some((home, Role::Owner)),
            &["openid", "core:read", "core:write"],
        )
        .with_session_id(stube_sdk::SessionId::from_uuid(family).unwrap());

    let listed = api.get(&me, "/me/sessions").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{}", listed.text);
    let grant = items.iter().find(|i| i["type"] == "grant").unwrap();
    assert_eq!(grant["client_id"], "stube-app");
    assert_eq!(grant["household_id"], home.to_string());
    assert_eq!(grant["household"], "Home");
    assert_eq!(grant["current"], true);
    let page = items.iter().find(|i| i["type"] == "browser").unwrap();
    assert_eq!(page["ip"], "192.0.2.7");
    assert_eq!(page["client"], "Firefox");
    assert_eq!(page["current"], false);

    // Another account cannot end them.
    let bob = f.account("bob").await;
    let bobs = f.principal(bob, None, &["openid", "core:read", "core:write"]);
    for id in [family.to_string(), browser.id.uuid().to_string()] {
        let refused = api
            .send(
                &bobs,
                Method::DELETE,
                &format!("/me/sessions/{id}"),
                None,
                &[],
            )
            .await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND);
    }

    for id in [family.to_string(), browser.id.uuid().to_string()] {
        let ended = api
            .send(
                &me,
                Method::DELETE,
                &format!("/me/sessions/{id}"),
                None,
                &[],
            )
            .await;
        assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
    }
    assert_eq!(api.get(&me, "/me/sessions").await.body["items"], json!([]));
    let mut tx = f.db().instance_tx().await.unwrap();
    let revoked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.revoked_sids WHERE sid = ANY($1)")
            .bind(vec![family, browser.id.uuid()])
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(revoked, 2);
}

#[tokio::test]
async fn export_names_the_resource_of_each_consent_grant() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, alice, "owner").await;
    f.member(home, bob, "member").await;
    common::oauth::dynamic_client(&f).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    for resource in ["api", "mcp", "legacy"] {
        sqlx::query(
            "INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, \
               scopes, updated_at) VALUES ($1, $2, $3, $4, '{files:read}', now())",
        )
        .bind(alice)
        .bind(common::oauth::TOOL)
        .bind(home)
        .bind(resource)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let me = f.principal(alice, Some((home, Role::Owner)), &["openid", "core:read"]);
    let other = f.principal(bob, Some((home, Role::Member)), &["openid", "core:read"]);

    let export = api.get(&me, "/me/export").await;

    assert_eq!(export.status, StatusCode::OK, "{}", export.text);
    let mut resources: Vec<&str> = export.body["consent_grants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|grant| grant["resource"].as_str().unwrap())
        .collect();
    resources.sort_unstable();
    assert_eq!(resources, ["api", "legacy", "mcp"]);
    // Another account's export holds none of them.
    let theirs = api.get(&other, "/me/export").await;
    assert_eq!(theirs.body["consent_grants"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn unlinking_only_sign_in_conflicts() {
    let f = Fixture::new().await;
    let upstream = MockUpstream::new();
    let provider = f.kanidm(&upstream).await;
    let api = f
        .api_from(f.api_services().with_federation(f.federation(&upstream)))
        .await;
    let alice = f.account("alice").await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, alice, "owner").await;
    f.member(home, bob, "member").await;
    f.linked(&provider, alice, "alice").await;
    let scopes = ["openid", "core:read", "core:write"];
    let me = f.principal(alice, Some((home, Role::Owner)), &scopes);
    let other = f.principal(bob, Some((home, Role::Member)), &scopes);

    let listed = api.get(&me, "/me/federated-identities").await;
    let item = &listed.body["items"][0];
    assert_eq!(item["provider_name"], "Kanidm", "{}", listed.text);
    assert_eq!(item["sub"], "alice");
    let export = api.get(&me, "/me/export").await;
    assert_eq!(export.body["federated_identities"][0]["sub"], "alice");
    let theirs = api.get(&other, "/me/federated-identities").await;
    assert_eq!(theirs.body["items"], json!([]));

    let path = format!("/me/federated-identities/{}", item["id"].as_str().unwrap());
    let unlink = async |who| api.send(who, Method::DELETE, &path, None, &[]).await;
    let foreign = unlink(&other).await;
    assert_eq!(foreign.problem(), "urn:stube:problem:not-found");
    let only = unlink(&me).await;
    assert_eq!(only.status, StatusCode::CONFLICT);
    assert_eq!(only.problem(), "urn:stube:problem:conflict");

    f.linked(&provider, alice, "alice-too").await;
    assert_eq!(unlink(&me).await.status, StatusCode::NO_CONTENT);
    assert_eq!(unlink(&me).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_a_stube_app_ends_a_session() {
    let f = Fixture::new().await;
    common::oauth::app_client(&f).await;
    common::oauth::dynamic_client(&f).await;
    let api = f.api().await;
    let home = f.household("Home").await;
    let alice = f.account("alice").await;
    f.member(home, alice, "member").await;
    let mut browser = common::oauth::Browser::new(&f);
    browser.sign_in(&f, alice).await;
    let me = f.principal(
        alice,
        Some((home, Role::Member)),
        &["openid", "core:read", "core:write"],
    );
    let listed = api.get(&me, "/me/sessions").await;
    let id = listed.body["items"][0]["id"].as_str().unwrap().to_owned();
    let path = format!("/me/sessions/{id}");
    // Another OAuth client, and a personal access token as the gateway names it.
    let token = format!("pat:{}", uuid::Uuid::now_v7());
    for client in [common::oauth::TOOL, token.as_str()] {
        let other = me.clone().with_client_id(ClientId::new(client));
        let refused = api.send(&other, Method::DELETE, &path, None, &[]).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{client}");
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    let ended = api.send(&me, Method::DELETE, &path, None, &[]).await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
}

#[tokio::test]
async fn an_account_tag_from_before_a_restore_is_412_after_it() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let me = f.principal(alice, None, &["openid", "core:read", "core:write"]);
    let rename = async |tag: &str, name: &str| {
        let body = Some(json!({"display_name": name}));
        api.send(&me, Method::PATCH, "/me", body, &[("if-match", tag)])
            .await
    };
    let held = rename("\"1\"", "After the backup").await.headers["etag"]
        .to_str()
        .unwrap()
        .to_owned();

    // The restore: the account is back at the backup, and the floor is raised.
    let admin = sqlx::PgPool::connect(f.test_db.admin_url()).await.unwrap();
    let mut admin = admin.acquire().await.unwrap();
    sqlx::query("UPDATE core.accounts SET version = 1")
        .execute(&mut *admin)
        .await
        .unwrap();
    stube_db::versions::record_floor(&mut admin).await.unwrap();
    stube_db::versions::raise_floor(f.test_db.db())
        .await
        .unwrap();

    assert_eq!(rename("\"1\"", "Since").await.status, StatusCode::OK);
    let stale = rename(&held, "Old client").await;
    assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED);
}

#[tokio::test]
async fn recovery_code_status_says_whether_one_is_left() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, bob, "member").await;
    let me = f.principal(bob, Some((home, Role::Member)), &["openid", "core:read"]);

    let before = api.get(&me, "/me/recovery-codes").await;
    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert_eq!(before.body, json!({ "unused": false }));

    f.recovery_codes().regenerate(bob).await.unwrap();
    let after = api.get(&me, "/me/recovery-codes").await;
    assert_eq!(after.body, json!({ "unused": true }));

    let carol = f.account("carol").await;
    f.member(home, carol, "member").await;
    let other = f.principal(carol, Some((home, Role::Member)), &["openid", "core:read"]);
    let theirs = api.get(&other, "/me/recovery-codes").await;
    assert_eq!(
        theirs.body,
        json!({ "unused": false }),
        "another account's codes"
    );
}
