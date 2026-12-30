//! Collection grants against real gateway replay tickets and sync states.
use super::{Household, sealer};
use crate::idempotency::PgIdempotency;
use std::sync::Arc;
use stube_db::records::RecordStore;
use stube_sdk::records::{Records, Role};
use stube_sdk::{
    AccountId, ClientId, IdemBegin, IdemKey, Idempotency, IdempotencyCompletion, Principal,
};
use uuid::Uuid;

async fn inventory() -> (Household, RecordStore, Uuid, AccountId) {
    let mut h = Household::new(true).await;
    h.admin = h.admin.with_client_id(ClientId::new("tables"));
    let mut tx = h.db.db().instance_tx().await.unwrap();
    for actor in [&h.admin, &h.bob] {
        let id = actor.account_id().unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id,kind,username,display_name,instance_admin,created_at)
                     VALUES ($1,'person',$2,'Person',false,now())",
        )
        .bind(id)
        .bind(id.uuid().simple().to_string())
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id,account_id,role,created_at)
                     VALUES ($1,$2,'member',now())",
        )
        .bind(h.home)
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let records = RecordStore::new(
        h.db.db().clone(),
        "tables",
        h.engine.clone(),
        Arc::new(h.changes.clone()),
        Arc::new(stube_jobs::events::ModuleEvents::records()),
        Arc::new(crate::SealedCursors::new(sealer())),
    )
    .unwrap();
    let table = records.create(&h.admin, None, "Inventory").await.unwrap();
    let bob = h.bob.account_id().unwrap();
    (h, records, table.id, bob)
}

#[tokio::test]
async fn only_owner_manages_current_member_grants() {
    let (h, records, id, bob) = inventory().await;
    let outsider = h.carol.account_id().unwrap();
    let denied = records
        .grant(&h.admin, None, id, 1, outsider, Some(Role::Reader))
        .await
        .unwrap_err();
    assert_eq!(denied.status(), 400);
    let updated = records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Editor))
        .await
        .unwrap();
    assert_eq!(updated.revision, 2);
    assert_eq!(records.list(&h.bob).await.unwrap()[0].role, Role::Editor);
    assert_eq!(records.grants(&h.bob, id).await.unwrap_err().status(), 403);
    assert_eq!(
        records
            .grant(&h.bob, None, id, 2, bob, None)
            .await
            .unwrap_err()
            .status(),
        403
    );
    assert_eq!(
        records.grants(&h.admin, id).await.unwrap()[0].account_id,
        bob
    );
    assert_eq!(
        records
            .grant(&h.admin, None, id, 1, bob, None)
            .await
            .unwrap_err()
            .status(),
        412
    );
}

#[tokio::test]
async fn grant_retry_advances_epoch_once() {
    let (h, records, id, bob) = inventory().await;
    let store = Arc::new(PgIdempotency::new(h.db.db().clone(), sealer()).unwrap());
    let key = || IdemKey {
        principal: &h.admin,
        key: "grant",
        fingerprint: [2; 32],
        sealed: false,
    };
    let IdemBegin::Execute(ticket) = store.begin(key()).await.unwrap() else {
        panic!()
    };
    let completion = IdempotencyCompletion::new(store.clone(), ticket);
    let before = h.state(&h.bob).await;
    let original = records
        .grant(&h.admin, Some(&completion), id, 1, bob, Some(Role::Reader))
        .await
        .unwrap();
    let state = h.state(&h.bob).await;
    assert_eq!(h.since(&h.bob, &before).await.unwrap_err().status(), 410);
    let IdemBegin::Replay(saved) = store.begin(key()).await.unwrap() else {
        panic!()
    };
    assert_eq!(records.open(&h.admin, id).await.unwrap().role, Role::Owner);
    assert_eq!(saved.body.as_ref(), serde_json::to_vec(&original).unwrap());
    h.since(&h.bob, &state).await.unwrap();

    // A cached result outlives membership. The adapter must reopen even for
    // the creator before handing the bytes to the caller.
    let mut tx = h.db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
        .bind(h.home)
        .bind(h.admin.account_id().unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        store.begin(key()).await.unwrap(),
        IdemBegin::Replay(_)
    ));
    hidden(&records, &h.admin, id).await;
}

#[tokio::test]
async fn revoked_reader_must_resync() {
    let (h, records, id, bob) = inventory().await;
    records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Reader))
        .await
        .unwrap();
    let state = h.state(&h.bob).await;
    assert_eq!(records.open(&h.bob, id).await.unwrap().role, Role::Reader);
    records
        .grant(&h.admin, None, id, 2, bob, None)
        .await
        .unwrap();
    assert_eq!(h.since(&h.bob, &state).await.unwrap_err().status(), 410);
    assert_eq!(records.open(&h.bob, id).await.unwrap_err().status(), 404);
    assert_eq!(records.list(&h.bob).await.unwrap(), []);
    assert_eq!(records.grants(&h.bob, id).await.unwrap_err().status(), 404);
    assert_eq!(
        records
            .grant(&h.bob, None, id, 1, bob, None)
            .await
            .unwrap_err()
            .status(),
        404
    );
}

async fn hidden(records: &RecordStore, actor: &Principal, id: Uuid) {
    assert_eq!(records.list(actor).await.unwrap(), []);
    for candidate in [id, Uuid::now_v7()] {
        let error = records.open(actor, candidate).await.unwrap_err();
        assert_eq!(error.status(), 404);
        assert_eq!(error.type_uri(), "urn:stube:problem:not-found");
        assert_eq!(error.detail(), None);
    }
}

#[tokio::test]
async fn second_module_cannot_open_inventory() {
    let (h, _, id, _) = inventory().await;
    let other = RecordStore::new(
        h.db.db().clone(),
        "other",
        h.engine.clone(),
        Arc::new(h.changes.clone()),
        Arc::new(stube_jobs::events::ModuleEvents::records()),
        Arc::new(crate::SealedCursors::new(sealer())),
    )
    .unwrap();
    hidden(&other, &h.admin, id).await;
}

#[tokio::test]
async fn ungranted_collection_matches_missing_id() {
    let (h, records, id, _) = inventory().await;
    let created = records.open(&h.admin, id).await.unwrap();
    assert_eq!(records.list(&h.admin).await.unwrap(), [created]);
    hidden(&records, &h.bob, id).await;
    let elsewhere = crate::testing::household(&h.db, "other").await;
    hidden(&records, &h.admin.with_household_id(elsewhere), id).await;
}

#[tokio::test]
async fn existing_private_inventory_survives_grant_rollout() {
    let (h, records, _, _) = inventory().await;
    let id = Uuid::now_v7();
    let mut tx = h.tx().await;
    sqlx::query(
        "INSERT INTO core.record_collections (household_id, module, id, title, owner_id)
                 VALUES ($1,'tables',$2,'Existing',$3)",
    )
    .bind(h.home)
    .bind(id)
    .bind(h.admin.account_id().unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(records.open(&h.admin, id).await.unwrap().role, Role::Owner);
    hidden(&records, &h.bob, id).await;
}

mod schema;

mod rows;

mod query;

mod export;

mod consumer;

mod comparisons;
