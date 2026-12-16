//! Photos' asset search source alone publishes no hit: the document is indexed and the
//! caller may view it, but without summaries or a resolver for `photos/asset` nothing can
//! render it, so browse and query both answer an empty page. Group 3 supplies the summaries.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use parity::Fixture;
use serde_json::json;
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use uuid::Uuid;

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_photos::Photos::default()),
    ];
    Fixture::with_modules_and_env(modules, &env).await
}

/// One indexed `photos/asset` document the fixture account may view through its file.
async fn seed_document(f: &Fixture) {
    let (asset, file) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.search_documents \
           (household_id, object_id, kind, revision, title, body, lang, facets, \
            created_at, updated_at, generation, tsv) \
         VALUES ($1, $2, 'photos/asset', 1, 'Beach day', 'IMG_0001.jpg', 'simple', \
           '{}'::jsonb, now(), now(), 1, to_tsvector('simple', 'Beach day IMG_0001.jpg'))",
    )
    .bind(f.home)
    .bind(asset)
    .execute(tx.conn())
    .await
    .unwrap();
    for (kind, object, relation, subject_type, subject) in [
        ("photos/asset", asset, "source", "files/file", file),
        (
            "files/file",
            file,
            "viewer",
            "core/account",
            f.account.uuid(),
        ),
    ] {
        sqlx::query(
            "INSERT INTO core.authz_tuples \
               (id, household_id, object_type, object_id, relation, subject_type, \
                subject_id, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now())",
        )
        .bind(Uuid::now_v7())
        .bind(f.home)
        .bind(kind)
        .bind(object)
        .bind(relation)
        .bind(subject_type)
        .bind(subject)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn indexed_asset_without_summaries_is_not_found_by_browse_or_query() {
    let f = fixture().await;
    seed_document(&f).await;
    let token = f.token("user", "core:read photos:read", "/api", f.home);

    for path in [
        "/api/v1/search?type=photos/asset",
        "/api/v1/search?type=photos/asset&query=beach",
    ] {
        let reply = f.rest(&token, "GET", path, None);

        assert_eq!(reply.status, 200, "{path}: {}", reply.text);
        assert_eq!(reply.body["items"], json!([]), "{path}: {}", reply.text);
    }
    f.stop().await;
}
