//! `GET /api/v1/system/backup` on a running server: who may read how the backups went.

#![expect(
    clippy::unwrap_used,
    reason = "integration assertions unwrap only after asserting endpoint status"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::sync::Arc;

use base64::Engine as _;
use parity::{CLIENT, Fixture};
use serde_json::Value;
use stube_identity::clock::SystemClock;
use stube_identity::oauth::clients::{
    APP_GENERAL_CLAIMED_REDIRECT, APP_GENERAL_SCHEME_REDIRECT, APP_PHOTOS_SCHEME_REDIRECT,
    APP_PRIVATE_USE_REDIRECT,
};
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_identity::tokens::pat::{NewPersonalToken, PersonalAccessTokens};
use stube_sdk::db::sqlx;
use stube_sdk::{AccountId, GlobalId, Role};
use stube_testkit::demo::Demo;

const PATH: &str = "/api/v1/system/backup";

async fn fixture() -> Fixture {
    Fixture::with_modules(vec![Box::new(Demo::new())]).await
}

async fn session(
    f: &Fixture,
    account: AccountId,
    client: &str,
    mcp: bool,
    parent: Option<uuid::Uuid>,
) -> (String, uuid::Uuid) {
    let (kind, audience) = if mcp {
        ("agent", "/mcp")
    } else {
        ("user", "/api")
    };
    let (token, sid) = f.session_token(client, account, kind, "core:read", audience);
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.refresh_families
         (id, account_id, client_id, household_id, resource, scopes, auth_time, created_at, absolute_expires_at, parent_sid)
         VALUES ($1,$2,$3,$4,$5,'{core:read}',now(),now(),now()+interval '1 day',$6)",
    ).bind(sid).bind(account).bind(client).bind(f.home).bind(audience).bind(parent)
        .execute(tx.conn()).await.unwrap();
    if client == "stube-app" {
        sqlx::query(
            "INSERT INTO core.authorization_codes
             (code_hash, client_id, account_id, redirect_uri, code_challenge, resource, scopes, session_id,
              auth_time, expires_at, used_at, family_id)
             VALUES ($1,'stube-app',$2,$3,'challenge',$4,'{core:read}',$5,now(),now(),now(),$5)",
        ).bind(sid.as_bytes().as_slice()).bind(account).bind(APP_GENERAL_CLAIMED_REDIRECT)
            .bind(audience).bind(sid).execute(tx.conn()).await.unwrap();
    }
    tx.commit().await.unwrap();
    (token, sid)
}

async fn web(f: &Fixture, account: AccountId) -> String {
    session(f, account, "stube-web", false, None).await.0
}

/// Rewrites where the account's app sign-ins came back.
async fn came_back_on(f: &Fixture, redirect: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.authorization_codes SET redirect_uri = $1 WHERE account_id = $2")
        .bind(redirect)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn set_instance_admin(f: &Fixture, admin: bool) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = $2 WHERE id = $1")
        .bind(f.account)
        .bind(admin)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn record(f: &Fixture, outcome: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("SELECT core.record_backup_outcome($1)")
        .bind(outcome)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_instance_admin_reads_how_the_backups_went_in_an_ordinary_web_session() {
    let f = fixture().await;
    set_instance_admin(&f, true).await;
    let token = web(&f, f.account).await;
    let read = || {
        let reply = f.rest(&token, "GET", PATH, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        serde_json::from_str::<Value>(&reply.text).unwrap()
    };
    assert_eq!(
        read(),
        serde_json::json!({"backup": null, "alert": null, "last_update": null})
    );
    let read = || read()["backup"].clone();

    // A failure before any success has no good backup to date.
    record(&f, "full").await;
    assert_eq!(read()["last_outcome"], "full");
    assert_eq!(read()["last_success_at"], Value::Null);

    record(&f, "ok").await;
    let good = read();
    assert_eq!(good["last_outcome"], "ok");
    assert_eq!(good["last_success_at"], good["last_attempt_at"]);

    // A later failure keeps the time of the last good one, and is not yet worth telling.
    record(&f, "failed").await;
    let reply = f.rest(&token, "GET", PATH, None);
    assert_eq!(
        serde_json::from_str::<Value>(&reply.text).unwrap()["alert"],
        Value::Null
    );
    let after = read();
    assert_eq!(after["last_outcome"], "failed");
    assert_eq!(after["last_success_at"], good["last_success_at"]);
    assert_ne!(after["last_attempt_at"], good["last_attempt_at"]);

    // The flag counts as it is now, not as it was when the token was issued.
    set_instance_admin(&f, false).await;
    assert_eq!(f.rest(&token, "GET", PATH, None).status, 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn household_owners_and_members_are_refused() {
    let f = fixture().await;
    let member = f.new_member().await;
    let owner = f.new_member().await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'owner' WHERE account_id = $1")
        .bind(owner)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for account in [member, owner] {
        f.approve_client(account, "stube-app").await;
        let agent = session(&f, account, "stube-app", true, None).await.0;
        let denied = f.mcp_call(&agent, "core_backup_status", &serde_json::json!({}));
        assert_eq!(denied.tool_problem()["status"], 403);
        assert!(denied.structured().is_null());
        let reply = f.rest(&web(&f, account).await, "GET", PATH, None);

        assert_eq!(reply.status, 403, "{}", reply.text);
        assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_instance_admins_other_credentials_are_refused() {
    let f = fixture().await;
    set_instance_admin(&f, true).await;
    let scopes = "core:read core:write";

    let connected = f.client_token(CLIENT, f.account, "user", scopes, "/api");
    let agent = f.client_token("stube-web", f.account, "agent", scopes, "/api");
    let personal = PersonalAccessTokens::new(f.db().clone(), Arc::new(SystemClock))
        .create(
            f.account,
            f.home,
            Some(Role::Member),
            &NewPersonalToken {
                name: "script",
                scopes: &["core:read"],
                expires_in_days: None,
            },
        )
        .await
        .unwrap();
    for token in [&connected, &agent, personal.value.as_str()] {
        let reply = f.rest(token, "GET", PATH, None);

        assert_eq!(reply.status, 403, "{}", reply.text);
    }

    // An MCP client's token is not for `/api` at all.
    let mcp = f.client_token(CLIENT, f.account, "agent", scopes, "/mcp");
    let denied = f.mcp_call(&mcp, "core_backup_status", &serde_json::json!({}));
    assert_eq!(denied.tool_problem()["status"], 403);
    assert_eq!(f.rest(&mcp, "GET", PATH, None).status, 401);
    assert_eq!(f.rest_anonymous("GET", PATH, None).status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_password_is_not_a_credential_here() {
    let f = fixture().await;
    set_instance_admin(&f, true).await;
    let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
        .create(
            f.account,
            f.home,
            &NewAppPassword {
                name: "phone",
                scopes: &["demo:read"],
            },
        )
        .await
        .unwrap();
    let basic = base64::engine::general_purpose::STANDARD
        .encode(format!("parity:{}", password.value.as_str()));
    let headers = [("Authorization".to_owned(), format!("Basic {basic}"))];

    let reply = parity::request(&f.addr, "GET", PATH, &headers, None);

    assert_eq!(reply.status, 401, "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_link_is_refused() {
    let f = fixture().await;
    let link = uuid::Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
         token_hash, expires_at, created_by, created_at) \
         VALUES ($1, $2, 'demo/item', $3, 'viewer', $4, now() + interval '1 day', $5, now())",
    )
    .bind(link)
    .bind(f.home)
    .bind(uuid::Uuid::now_v7())
    .bind(&[1_u8; 32][..])
    .bind(f.account.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let id: GlobalId = format!("stube:core:link:{link}").parse().unwrap();

    let reply = f.rest(
        &f.link_token_with_scope(&id, "core:read"),
        "GET",
        PATH,
        None,
    );

    assert_eq!(reply.status, 403, "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_health_matches_across_first_party_sessions() {
    let f = fixture().await;
    set_instance_admin(&f, true).await;
    record(&f, "ok").await;
    record(&f, "full").await;
    let browser = web(&f, f.account).await;
    let expected = f.rest(&browser, "GET", PATH, None).body;
    assert_eq!(expected["alert"], "full");
    f.approve_client(f.account, "stube-app").await;
    let user = session(&f, f.account, "stube-app", false, None).await.0;
    let agent = session(&f, f.account, "stube-app", true, None).await.0;
    let tool = || f.mcp_call(&agent, "core_backup_status", &serde_json::json!({}));
    for _ in 0..2 {
        assert_eq!(f.rest(&user, "GET", PATH, None).body, expected);
        assert_eq!(tool().structured(), &expected);
    }
    set_instance_admin(&f, false).await;
    for token in [browser, user] {
        assert_eq!(f.rest(&token, "GET", PATH, None).status, 403);
    }
    assert_eq!(tool().tool_problem()["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_hubs_callbacks_and_their_handoff_are_accepted() {
    let f = fixture().await;
    set_instance_admin(&f, true).await;
    f.approve_client(f.account, "stube-app").await;
    let (app, sid) = session(&f, f.account, "stube-app", false, None).await;
    let (agent, _) = session(&f, f.account, "stube-app", true, None).await;
    let (child, _) = session(&f, f.account, "stube-web", false, Some(sid)).await;
    assert_eq!(f.rest(&child, "GET", PATH, None).status, 200);
    came_back_on(&f, APP_GENERAL_SCHEME_REDIRECT).await;
    for token in [&app, &child] {
        assert_eq!(f.rest(token, "GET", PATH, None).status, 200);
    }
    for redirect in [APP_PHOTOS_SCHEME_REDIRECT, APP_PRIVATE_USE_REDIRECT] {
        came_back_on(&f, redirect).await;
        for token in [&app, &child] {
            assert_eq!(f.rest(token, "GET", PATH, None).status, 403, "{redirect}");
        }
    }
    let denied = f.mcp_call(&agent, "core_backup_status", &serde_json::json!({}));
    assert_eq!(denied.tool_problem()["status"], 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_without_a_copy_is_reported() {
    let f = fixture().await;
    // `stube upgrade` leaves its record next to the master key file; there is no setting for it.
    let file = f.data_dir().join("update.json");
    set_instance_admin(&f, true).await;
    let token = web(&f, f.account).await;
    let last_update = || {
        let reply = f.rest(&token, "GET", PATH, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        serde_json::from_str::<Value>(&reply.text).unwrap()["last_update"].clone()
    };

    // No update has left a record yet.
    assert_eq!(last_update(), Value::Null);

    let write = |outcome: &str, reason: Value| {
        let record =
            serde_json::json!({"at": "2026-12-26T10:30:00Z", "outcome": outcome, "reason": reason});
        std::fs::write(&file, record.to_string()).unwrap();
    };
    write("copied", Value::Null);
    assert_eq!(
        last_update(),
        serde_json::json!({"at": "2026-12-26T10:30:00Z", "outcome": "copied", "reason": null})
    );
    write("without_copy", "the backup destination is full".into());
    assert_eq!(last_update()["outcome"], "without_copy");
    assert_eq!(last_update()["reason"], "the backup destination is full");
    write("no_destination", Value::Null);
    assert_eq!(last_update()["outcome"], "no_destination");

    // A file this server cannot read is no news, not an error for the overview.
    std::fs::write(&file, "not json").unwrap();
    assert_eq!(last_update(), Value::Null);

    // MCP gives the same answer from the same service.
    write("without_copy", "the backup destination is full".into());
    f.approve_client(f.account, "stube-app").await;
    let agent = session(&f, f.account, "stube-app", true, None).await.0;
    let said = f.mcp_call(&agent, "core_backup_status", &serde_json::json!({}));
    assert_eq!(said.structured()["last_update"]["outcome"], "without_copy");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_without_the_step_is_reported() {
    let f = fixture().await;
    let file = f.data_dir().join("update.json");
    set_instance_admin(&f, true).await;
    let token = web(&f, f.account).await;
    let record =
        serde_json::json!({"at": "2026-12-26T10:30:00Z", "outcome": "no_step", "reason": null});
    // While a start is still migrating the record carries a mark that the API never returns.
    let mut marked = record.clone();
    marked["in_progress"] = true.into();
    std::fs::write(&file, marked.to_string()).unwrap();

    let reply = f.rest(&token, "GET", PATH, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    assert_eq!(
        serde_json::from_str::<Value>(&reply.text).unwrap()["last_update"],
        record
    );

    // MCP gives the same answer, and its output schema admits the value.
    f.approve_client(f.account, "stube-app").await;
    let agent = session(&f, f.account, "stube-app", true, None).await.0;
    let said = f.mcp_call(&agent, "core_backup_status", &serde_json::json!({}));
    assert_eq!(said.structured()["last_update"], record);
}
