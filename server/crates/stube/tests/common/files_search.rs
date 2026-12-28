//! What the tests of searching inside files share: the server with Files, its PDFs, the
//! search and the shares.

use std::sync::Arc;

use serde_json::json;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, CORE_ID, HouseholdId, Principal};
use uuid::Uuid;

use crate::parity::Fixture;

pub(crate) const SCOPES: &str = "core:read core:write files:read files:write";
pub(crate) const SENTENCE: &str = "Der Zaunpfosten im Garten wurde ersetzt.";

pub(crate) async fn fixture() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await
}

pub(crate) fn engine() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| (CORE_ID, def))
            .chain(files.iter().map(|def| ("files", def))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}

pub(crate) fn actor(account: AccountId, household: HouseholdId) -> Principal {
    let scopes: Scopes = ["core:read", "files:read"].into_iter().collect();
    Principal::mint(PrincipalKind::User, Jti::new("seed"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

pub(crate) fn root_of(f: &Fixture, token: &str) -> String {
    let spaces = f.rest(token, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    spaces.body["items"][0]["root"].as_str().unwrap().to_owned()
}

/// Uploads `content` and returns its hash.
pub(crate) fn upload_blob(f: &Fixture, token: &str, content: &str) -> String {
    let upload = f.rest_with_headers(
        token,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "application/pdf".to_owned()),
        ],
        Some(content),
    );
    assert_eq!(upload.status, 201, "{}", upload.text);
    upload.body["blake3"].as_str().unwrap().to_owned()
}

/// A PDF file in `parent`; what is in it does not matter, its words are stored by hand.
pub(crate) fn upload_pdf(f: &Fixture, token: &str, parent: &str, name: &str) -> Uuid {
    let blob = upload_blob(
        f,
        token,
        "%PDF-1.4\n% fixture, the words are stored separately\n",
    );
    let file = f.rest_with_idempotency(
        token,
        "POST",
        "/api/files/v1/files",
        Some(json!({"parent": parent, "name": name, "blob": blob})),
        &format!("pdf-{}", Uuid::now_v7()),
    );
    assert_eq!(file.status, 201, "{}", file.text);
    Uuid::parse_str(
        file.body["id"]
            .as_str()
            .unwrap()
            .rsplit(':')
            .next()
            .unwrap(),
    )
    .unwrap()
}

pub(crate) async fn files_tx(f: &Fixture, home: HouseholdId) -> stube_sdk::HouseholdTx {
    ModuleTxSource::new(f.db().clone(), "files")
        .unwrap()
        .begin(&TxScope::for_job(home, "files.pdf-search-test"))
        .await
        .unwrap()
}

/// No hits.
pub(crate) fn none() -> Vec<serde_json::Value> {
    Vec::new()
}

pub(crate) fn find(f: &Fixture, token: &str, query: &str) -> Vec<serde_json::Value> {
    let reply = f.rest(
        token,
        "GET",
        &format!("/api/v1/search?type=files/file&mode=lexical&query={query}"),
        None,
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["items"].as_array().unwrap().clone()
}

pub(crate) async fn wait_for_hit(
    f: &Fixture,
    token: &str,
    query: &str,
    id: Uuid,
) -> serde_json::Value {
    let want = format!("stube:files:file:{id}");
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(hit) = find(f, token, query)
            .into_iter()
            .find(|item| item["id"] == want)
        {
            return hit;
        }
        assert!(tokio::time::Instant::now() < deadline, "no hit for {query}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

pub(crate) async fn wait_for_name_document(f: &Fixture, token: &str, name: &str, id: Uuid) {
    wait_for_hit(f, token, &name.replace(".pdf", ""), id).await;
}

pub(crate) async fn share(f: &Fixture, owner: AccountId, file: Uuid, with: AccountId, on: bool) {
    let mut tx = files_tx(f, f.home).await;
    let key = TupleKey::new(
        ObjectRef::new("files/file", file),
        "viewer",
        SubjectRef::new("core/account", with.uuid()),
    );
    let (add, remove) = if on {
        (vec![TupleWrite::permanent(key)], vec![])
    } else {
        (vec![], vec![key])
    };
    engine()
        .write(&mut tx, &actor(owner, f.home), &add, &remove)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

pub(crate) fn member_token(f: &Fixture, account: AccountId) -> String {
    f.token_for(account, "user", "core:read files:read", "/api")
}

/// Asks for the document of file `id` to be built again, as a reader's job does.
pub(crate) async fn index_again(f: &Fixture, home: HouseholdId, id: Uuid, version: i64) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, dedup_key) \
         VALUES ($1, $2, 'default', 'files.index', 'files', $3::jsonb, 'pending', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(home)
    .bind(json!({"id": format!("stube:files:file:{id}"), "revision": version}).to_string())
    .bind(format!("node:{id}:words"))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}
