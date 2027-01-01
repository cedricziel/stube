//! Installed modules belong to the server, and a version has files only after its check.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::module_packages::{self, Checked, State};
use stube_db::testing::TestDb;
use stube_sdk::AccountId;
use stube_sdk::scope::{TxScope, TxSource};
use uuid::Uuid;

async fn requested(test: &TestDb) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = test.db().instance_tx().await.unwrap();
    module_packages::request(
        &mut tx,
        id,
        "ada/shelf",
        "1.0.0",
        Uuid::now_v7(),
        AccountId::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

const CHECKED: Checked<'_> = Checked {
    repository_id: 7,
    module_id: "shelf",
    module_name: "Shelf",
    manifest: b"manifest",
    component: b"component",
    sha256: [0; 32],
    actions: serde_json::Value::Null,
};

async fn state(test: &TestDb, id: Uuid) -> State {
    let found = module_packages::asked(test.db(), id).await.unwrap();
    found.unwrap().state
}

#[tokio::test]
async fn module_packages_are_instance_scoped() {
    let test = TestDb::migrated().await.unwrap();
    let id = requested(&test).await;
    let home = Households::new(test.db().clone())
        .create("Home")
        .await
        .unwrap();

    let source = ModuleTxSource::core(test.db().clone());
    for (statement, changed) in [
        ("SELECT id FROM core.module_packages", 0),
        ("UPDATE core.module_packages SET version = '2'", 0),
        ("DELETE FROM core.module_packages", 0),
    ] {
        let mut tx = source
            .begin(&TxScope::for_job(home.id, "test"))
            .await
            .unwrap();
        let done = sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(tx.conn())
            .await
            .unwrap();
        assert_eq!(done.rows_affected(), changed, "{statement}");
        tx.commit().await.unwrap();
    }
    assert_eq!(state(&test, id).await, State::Fetching);
}

#[tokio::test]
async fn a_version_changes_only_from_the_state_it_is_in() {
    let test = TestDb::migrated().await.unwrap();
    let db = test.db();
    let id = requested(&test).await;

    assert!(!module_packages::ready(db, id, &CHECKED).await.unwrap());
    assert!(module_packages::checking(db, id).await.unwrap());
    assert!(!module_packages::checking(db, id).await.unwrap());
    assert!(module_packages::ready(db, id, &CHECKED).await.unwrap());
    assert!(!module_packages::fail(db, id, "late", None).await.unwrap());
    assert_eq!(state(&test, id).await, State::Ready);

    let gone = Uuid::now_v7();
    assert!(module_packages::asked(db, gone).await.unwrap().is_none());
    assert!(!module_packages::checking(db, gone).await.unwrap());
}

#[test]
fn the_digest_covers_both_files_and_where_one_ends() {
    let digest = module_packages::digest(b"ab", b"c");
    for (manifest, component) in [(b"a".as_slice(), b"bc".as_slice()), (b"ab", b"d")] {
        assert_ne!(digest, module_packages::digest(manifest, component));
    }
}
