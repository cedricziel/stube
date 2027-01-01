//! Installed modules belong to the server, and a version has files only after its check.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::module_packages::{self, Approval, Checked, Discarded, State, Stopped};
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

/// A version of `shelf` from the repository `publisher` that waits for an approval.
async fn waiting(test: &TestDb, publisher: i64) -> Uuid {
    let id = requested(test).await;
    let checked = Checked {
        repository_id: publisher,
        ..CHECKED
    };
    assert!(module_packages::checking(test.db(), id).await.unwrap());
    let kept = module_packages::ready(test.db(), id, &checked).await;
    assert!(kept.unwrap());
    id
}

/// Approves `id` and keeps it if that went well.
async fn approve(test: &TestDb, id: Uuid) -> Approval {
    let mut tx = test.db().instance_tx().await.unwrap();
    let digest = "00".repeat(32);
    let approval = module_packages::approve(&mut tx, id, &digest, AccountId::new())
        .await
        .unwrap();
    if approval == Approval::Done {
        tx.commit().await.unwrap();
    }
    approval
}

#[tokio::test]
async fn two_approvals_leave_one_version() {
    let test = TestDb::migrated().await.unwrap();
    let (one, two) = (waiting(&test, 7).await, waiting(&test, 7).await);
    let both = tokio::join!(approve(&test, one), approve(&test, two));
    assert_eq!(both, (Approval::Done, Approval::Done));
    let mut states = [state(&test, one).await, state(&test, two).await];
    states.sort_by_key(|state| *state == State::Retired);
    assert_eq!(states, [State::Approved, State::Retired]);
}

async fn stop(test: &TestDb, id: Uuid) -> Stopped {
    let mut tx = test.db().instance_tx().await.unwrap();
    let stopped = module_packages::stop(&mut tx, id, AccountId::new()).await;
    tx.commit().await.unwrap();
    stopped.unwrap()
}

#[tokio::test]
async fn stopping_an_update_keeps_the_version_before() {
    let test = TestDb::migrated().await.unwrap();
    let (before, update) = (waiting(&test, 7).await, waiting(&test, 7).await);
    for id in [before, update] {
        assert_eq!(approve(&test, id).await, Approval::Done);
    }
    assert_eq!(stop(&test, before).await, Stopped::NotApproved);
    assert_eq!(stop(&test, update).await, Stopped::Done);
    assert_eq!(stop(&test, update).await, Stopped::NotApproved);
    assert_eq!(stop(&test, Uuid::now_v7()).await, Stopped::Unknown);
    for id in [before, update] {
        assert_eq!(state(&test, id).await, State::Retired);
    }
    assert_eq!(approve(&test, before).await, Approval::Done);
    assert_eq!(state(&test, update).await, State::Retired);
}

#[tokio::test]
async fn only_the_last_two_approved_versions_stay() {
    let test = TestDb::migrated().await.unwrap();
    let mut versions = Vec::new();
    for _ in 0..4 {
        versions.push(waiting(&test, 7).await);
    }
    let [first, second, third, unapproved] = versions[..] else {
        unreachable!()
    };
    // Going back makes the first one newer than the second.
    for id in [first, second, first, third] {
        assert_eq!(approve(&test, id).await, Approval::Done);
    }
    assert_eq!(stop(&test, third).await, Stopped::Done);
    let gone = module_packages::asked(test.db(), second).await.unwrap();
    assert!(gone.is_none());
    for (id, expected) in [
        (first, State::Retired),
        (third, State::Retired),
        (unapproved, State::Ready),
    ] {
        assert_eq!(state(&test, id).await, expected);
    }
}

#[tokio::test]
async fn clock_that_went_back_does_not_change_what_stays() {
    let test = TestDb::migrated().await.unwrap();
    let mut versions = Vec::new();
    for _ in 0..3 {
        versions.push(waiting(&test, 7).await);
    }
    let [first, second, third] = versions[..] else {
        unreachable!()
    };
    for id in [first, second] {
        assert_eq!(approve(&test, id).await, Approval::Done);
    }
    let mut tx = test.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.module_packages SET approved_at = approved_at + interval '7 hours' \
         WHERE approved_at IS NOT NULL",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for id in [first, third] {
        assert_eq!(approve(&test, id).await, Approval::Done);
    }
    assert_eq!(state(&test, first).await, State::Retired);
    assert_eq!(state(&test, third).await, State::Approved);
    let gone = module_packages::asked(test.db(), second).await.unwrap();
    assert!(gone.is_none());
}

#[tokio::test]
async fn approval_and_discard_do_not_both_win() {
    let test = TestDb::migrated().await.unwrap();
    for _ in 0..5 {
        let id = waiting(&test, 7).await;
        let discard = async {
            let mut tx = test.db().instance_tx().await.unwrap();
            let discarded = module_packages::discard(&mut tx, id).await.unwrap();
            tx.commit().await.unwrap();
            discarded
        };
        let (approval, discarded) = tokio::join!(approve(&test, id), discard);
        let left = module_packages::asked(test.db(), id).await.unwrap();
        if approval == Approval::Done {
            assert_eq!(discarded, Discarded::Approved);
            assert_eq!(left.unwrap().state, State::Approved);
        } else {
            assert_eq!(discarded, Discarded::Done);
            assert!(left.is_none());
        }
    }
}

#[tokio::test]
async fn another_repository_cannot_take_over_an_id() {
    let test = TestDb::migrated().await.unwrap();
    let (mine, theirs) = (waiting(&test, 7).await, waiting(&test, 8).await);
    assert_eq!(approve(&test, mine).await, Approval::Done);
    assert_eq!(approve(&test, theirs).await, Approval::OtherPublisher);
    assert_eq!(state(&test, mine).await, State::Approved);
    assert_eq!(state(&test, theirs).await, State::Ready);

    // At the same time, only one of them gets the ID.
    let test = TestDb::migrated().await.unwrap();
    let (mine, theirs) = (waiting(&test, 7).await, waiting(&test, 8).await);
    let both = tokio::join!(approve(&test, mine), approve(&test, theirs));
    let won = [both.0, both.1].map(|one| one == Approval::Done);
    assert!(won[0] != won[1], "{both:?}");
}

#[tokio::test]
async fn first_approval_turns_old_choices_off() {
    let test = TestDb::migrated().await.unwrap();
    let households = Households::new(test.db().clone());
    let source = ModuleTxSource::core(test.db().clone());
    let mut homes = Vec::new();
    for name in ["Home", "Cabin"] {
        let home = households.create(name).await.unwrap().id;
        let mut tx = source.begin(&TxScope::for_job(home, "test")).await.unwrap();
        sqlx::query(
            "INSERT INTO core.household_modules (household_id, module_id, enabled) \
             VALUES ($1, 'shelf', true), ($1, 'files', true)",
        )
        .bind(home.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        homes.push(home);
    }
    let on = async || {
        let mut tx = test.db().instance_tx().await.unwrap();
        let on: Vec<String> = sqlx::query_scalar(
            "SELECT module_id FROM core.household_modules WHERE enabled ORDER BY module_id",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        on
    };
    let id = waiting(&test, 7).await;

    let mut tx = test.db().instance_tx().await.unwrap();
    let digest = "00".repeat(32);
    let approval = module_packages::approve(&mut tx, id, &digest, AccountId::new()).await;
    assert_eq!(approval.unwrap(), Approval::Done);
    tx.rollback().await.unwrap();
    assert_eq!(on().await, ["files", "files", "shelf", "shelf"]);

    assert_eq!(approve(&test, id).await, Approval::Done);
    assert_eq!(on().await, ["files", "files"]);

    // An update does not ask the households again.
    let mut tx = source
        .begin(&TxScope::for_job(homes[0], "test"))
        .await
        .unwrap();
    sqlx::query("UPDATE core.household_modules SET enabled = true WHERE module_id = 'shelf'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let update = waiting(&test, 7).await;
    assert_eq!(approve(&test, update).await, Approval::Done);
    assert_eq!(on().await, ["files", "files", "shelf"]);
}

#[test]
fn the_digest_covers_both_files_and_where_one_ends() {
    let digest = module_packages::digest(b"ab", b"c");
    for (manifest, component) in [(b"a".as_slice(), b"bc".as_slice()), (b"ab", b"d")] {
        assert_ne!(digest, module_packages::digest(manifest, component));
    }
}
