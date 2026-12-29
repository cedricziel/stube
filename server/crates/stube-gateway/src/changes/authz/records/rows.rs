//! Row mutations share one transaction with changes, events and replay.
use super::schema::price;
use super::{inventory, sealer};
use crate::idempotency::PgIdempotency;
use std::collections::BTreeMap;
use std::sync::Arc;
use stube_sdk::records::{Records, Role, Value};
use stube_sdk::{CoreProblem, IdemBegin, IdemKey, Idempotency, IdempotencyCompletion};
use uuid::Uuid;

#[tokio::test]
async fn reader_cannot_write() {
    let (h, records, id, bob) = inventory().await;
    records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Reader))
        .await
        .unwrap();
    let row = records
        .insert(&h.admin, None, id, BTreeMap::new())
        .await
        .unwrap();
    assert_eq!(records.get(&h.bob, id, row.id).await.unwrap(), row);
    let insert = records
        .insert(&h.bob, None, id, BTreeMap::new())
        .await
        .unwrap_err();
    let patch = records
        .patch(&h.bob, None, id, row.id, 1, BTreeMap::new())
        .await
        .unwrap_err();
    let delete = records
        .delete(&h.bob, None, id, row.id, 1)
        .await
        .unwrap_err();
    for denied in [insert, patch, delete] {
        assert_eq!(denied.type_uri(), CoreProblem::Forbidden.type_uri());
        assert_eq!(denied.status(), 403);
    }
    records
        .grant(&h.admin, None, id, 2, bob, None)
        .await
        .unwrap();
    assert_eq!(
        records.get(&h.bob, id, row.id).await.unwrap_err().status(),
        404
    );
}

#[tokio::test]
async fn stale_revision_preserves_winner() {
    let (h, records, id, bob) = inventory().await;
    let field = records
        .alter(&h.admin, None, id, 1, price())
        .await
        .unwrap()
        .fields[0]
        .id;
    records
        .grant(&h.admin, None, id, 2, bob, Some(Role::Editor))
        .await
        .unwrap();
    let row = records
        .insert(&h.admin, None, id, BTreeMap::new())
        .await
        .unwrap();
    let winning = BTreeMap::from([(field, Some(Value::Decimal("42.50".into())))]);
    let updated = records
        .patch(&h.bob, None, id, row.id, 1, winning)
        .await
        .unwrap();
    assert_eq!(updated.revision, 2);
    let clear = BTreeMap::from([(field, None)]);
    let stale = records
        .patch(&h.admin, None, id, row.id, 1, clear.clone())
        .await
        .unwrap_err();
    assert_eq!(stale.type_uri(), CoreProblem::PreconditionFailed.type_uri());
    assert_eq!(stale.status(), 412);
    assert_eq!(
        records
            .delete(&h.admin, None, id, row.id, 1)
            .await
            .unwrap_err()
            .status(),
        412
    );
    assert_eq!(records.get(&h.admin, id, row.id).await.unwrap(), updated);
    let cleared = records
        .patch(&h.admin, None, id, row.id, 2, clear)
        .await
        .unwrap();
    assert_eq!(cleared.cells, BTreeMap::new());
    let deleted = records.delete(&h.bob, None, id, row.id, 3).await.unwrap();
    assert_eq!((deleted.id, deleted.revision), (row.id, 4));
    assert_eq!(
        records
            .get(&h.admin, id, row.id)
            .await
            .unwrap_err()
            .status(),
        404
    );
}

#[tokio::test]
async fn invalid_document_rolls_back() {
    let (h, records, id, _) = inventory().await;
    let field = records
        .alter(&h.admin, None, id, 1, price())
        .await
        .unwrap()
        .fields[0]
        .id;
    let add_date = stube_sdk::records::SchemaChange::Add {
        name: "Purchased".into(),
        kind: stube_sdk::records::FieldKind::Date,
    };
    let schema = records
        .alter(&h.admin, None, id, 2, add_date)
        .await
        .unwrap();
    for cell in [
        (schema.fields[1].id, Value::Date("2025-02-29".into())),
        (field, Value::Text("42".into())),
        (Uuid::now_v7(), Value::Boolean(true)),
        (field, Value::Decimal("NaN".into())),
    ] {
        let bad = records
            .insert(&h.admin, None, id, BTreeMap::from([cell]))
            .await
            .unwrap_err();
        assert_eq!(bad.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(bad.status(), 400);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.record_rows")
        .fetch_one(h.tx().await.conn())
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn retry_emits_one_change_and_event() {
    let (h, records, id, _) = inventory().await;
    let field = records
        .alter(&h.admin, None, id, 1, price())
        .await
        .unwrap()
        .fields[0]
        .id;
    let store = Arc::new(PgIdempotency::new(h.db.db().clone(), sealer()).unwrap());
    let key = IdemKey {
        principal: &h.admin,
        key: "insert",
        fingerprint: [5; 32],
        sealed: false,
    };
    let IdemBegin::Execute(ticket) = store.begin(key).await.unwrap() else {
        panic!()
    };
    let completion = IdempotencyCompletion::new(store.clone(), ticket);
    let row = records
        .insert(
            &h.admin,
            Some(&completion),
            id,
            BTreeMap::from([(field, Value::Decimal("936.73".into()))]),
        )
        .await
        .unwrap();
    let IdemBegin::Replay(saved) = store.begin(key).await.unwrap() else {
        panic!()
    };
    assert_eq!(saved.body.as_ref(), serde_json::to_vec(&row).unwrap());
    for (name, revision) in [("patch", 2), ("delete", 3)] {
        let operation = IdemKey { key: name, ..key };
        let IdemBegin::Execute(ticket) = store.begin(operation).await.unwrap() else {
            panic!()
        };
        let completion = IdempotencyCompletion::new(store.clone(), ticket);
        let bytes = if revision == 2 {
            let edit = BTreeMap::from([(field, Some(Value::Decimal("124.00".into())))]);
            serde_json::to_vec(
                &records
                    .patch(&h.admin, Some(&completion), id, row.id, 1, edit)
                    .await
                    .unwrap(),
            )
            .unwrap()
        } else {
            serde_json::to_vec(
                &records
                    .delete(&h.admin, Some(&completion), id, row.id, 2)
                    .await
                    .unwrap(),
            )
            .unwrap()
        };
        let IdemBegin::Replay(saved) = store.begin(operation).await.unwrap() else {
            panic!()
        };
        assert_eq!(saved.body.as_ref(), bytes);
    }
    let mut tx = h.tx().await;
    let entries: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT type, subject, envelope::text FROM core.events
         WHERE type LIKE 'dev.stube.records.%' ORDER BY seq",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert_eq!(entries.len(), 3);
    for ((kind, subject, data), suffix) in entries.iter().zip(["created", "updated", "deleted"]) {
        assert_eq!(kind, &format!("dev.stube.records.record.{suffix}"));
        assert_eq!(subject, &format!("stube:tables:record:{}", row.id));
        assert!(data.contains(&format!("stube:tables:collection:{id}")));
        assert!(data.contains(&field.to_string()));
        assert!(!data.contains("936.73") && !data.contains("124.00"));
    }
    let changes: Vec<i16> = sqlx::query_scalar(
        "SELECT kind FROM core.change_log WHERE collection = $1 AND object_id = $2 ORDER BY seq",
    )
    .bind(format!("tables/collection:{id}"))
    .bind(format!("stube:tables:record:{}", row.id))
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert_eq!(changes, [1, 2, 3]);
}

#[tokio::test]
async fn rollback_emits_nothing() {
    let (h, records, id, _) = inventory().await;
    let store = Arc::new(PgIdempotency::new(h.db.db().clone(), sealer()).unwrap());
    let key = IdemKey {
        principal: &h.admin,
        key: "lost",
        fingerprint: [9; 32],
        sealed: false,
    };
    let IdemBegin::Execute(ticket) = store.begin(key).await.unwrap() else {
        panic!()
    };
    let completion = IdempotencyCompletion::new(store, ticket);
    completion.abandon().await;
    assert!(
        records
            .insert(&h.admin, Some(&completion), id, BTreeMap::new())
            .await
            .is_err()
    );
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.record_rows),
                (SELECT count(*) FROM core.change_log),
                (SELECT count(*) FROM core.events WHERE type LIKE 'dev.stube.records.%')",
    )
    .fetch_one(h.tx().await.conn())
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));
}

#[tokio::test]
async fn deleted_record_changes_follow_current_collection_grant() {
    use stube_sdk::{AuthzChangeFilter, ChangeFilter, GlobalId};
    let (h, records, id, bob) = inventory().await;
    records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Reader))
        .await
        .unwrap();
    let row = records
        .insert(&h.admin, None, id, BTreeMap::new())
        .await
        .unwrap();
    let ids = [GlobalId::from_parts("tables", "record", row.id).unwrap()];
    let filter = AuthzChangeFilter::new(&*h.engine);
    assert_eq!(
        filter
            .visible(&mut h.tx().await, &h.bob, &ids)
            .await
            .unwrap(),
        ids
    );
    assert!(
        filter
            .visible(&mut h.tx().await, &h.carol, &ids)
            .await
            .unwrap()
            .is_empty()
    );
    records.delete(&h.admin, None, id, row.id, 1).await.unwrap();
    assert_eq!(
        filter
            .was_visible(&mut h.tx().await, &h.bob, &ids)
            .await
            .unwrap(),
        ids
    );
    records
        .grant(&h.admin, None, id, 2, bob, None)
        .await
        .unwrap();
    assert!(
        filter
            .was_visible(&mut h.tx().await, &h.bob, &ids)
            .await
            .unwrap()
            .is_empty()
    );
}
