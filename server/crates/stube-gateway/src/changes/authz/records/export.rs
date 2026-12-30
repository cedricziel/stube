//! An ordinary JSON reader can recover the inventory without a server.
use super::{inventory, schema::price};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use stube_sdk::records::{Records, Role, SchemaChange, Value};

#[tokio::test]
async fn export_round_trips_empty_and_populated_schema() {
    let (h, records, id, bob) = inventory().await;
    let table = records.alter(&h.admin, None, id, 1, price()).await.unwrap();
    let field = table.fields[0].id;
    let mut empty = records.export(&h.admin, id).await.unwrap();
    let schema: Json = serde_json::from_slice(empty.schema()).unwrap();
    assert_eq!(schema["version"], 1);
    assert_eq!(schema["fields"][0]["id"], field.to_string());
    assert_eq!(schema["fields"][0]["kind"], "decimal");
    assert_eq!(empty.next().await.unwrap(), None);
    let decimal = "9876543210123456789.1200";
    let row = records
        .insert(
            &h.admin,
            None,
            id,
            BTreeMap::from([(field, Value::Decimal(decimal.into()))]),
        )
        .await
        .unwrap();
    records
        .alter(
            &h.admin,
            None,
            id,
            2,
            SchemaChange::RenameField {
                id: field,
                name: "Cost".into(),
            },
        )
        .await
        .unwrap();
    records
        .grant(&h.admin, None, id, 3, bob, Some(Role::Reader))
        .await
        .unwrap();
    let mut snapshot = records.export(&h.bob, id).await.unwrap();
    let schema: Json = serde_json::from_slice(snapshot.schema()).unwrap();
    assert_eq!(schema["fields"][0]["name"], "Cost");
    let key = schema["fields"][0]["id"].as_str().unwrap();
    // A write after the schema was returned must not change this snapshot.
    let change = BTreeMap::from([(field, Some(Value::Decimal("1.00".into())))]);
    let update = records.patch(&h.admin, None, id, row.id, row.revision, change);
    tokio::time::timeout(std::time::Duration::from_secs(5), update)
        .await
        .expect("a paused export must not block editing")
        .unwrap();
    let bytes = snapshot.next().await.unwrap().unwrap();
    assert!(bytes.ends_with(b"\n"));
    let saved: Json = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["cells"][key], decimal);
    assert_eq!(saved["id"], row.id.to_string());
    assert_eq!(saved["revision"], row.revision);
    assert_eq!(snapshot.next().await.unwrap(), None);
}

#[tokio::test]
async fn revoked_export_returns_no_bytes() {
    let (h, records, id, bob) = inventory().await;
    records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Reader))
        .await
        .unwrap();
    records
        .grant(&h.admin, None, id, 2, bob, None)
        .await
        .unwrap();
    for target in [id, uuid::Uuid::now_v7()] {
        let Err(denied) = records.export(&h.bob, target).await else {
            panic!("unexpected snapshot")
        };
        assert_eq!(denied.status(), 404);
        assert_eq!(denied.detail(), None);
    }
}

#[tokio::test]
async fn export_streams_complete_lines_across_batches() {
    let (h, records, id, _) = inventory().await;
    let add = SchemaChange::Add {
        name: "Purchased".into(),
        kind: stube_sdk::records::FieldKind::Date,
    };
    let date = records
        .alter(&h.admin, None, id, 1, add)
        .await
        .unwrap()
        .fields[0]
        .id;
    let mut ids = Vec::new();
    for _ in 0..10 {
        let cells = BTreeMap::from([(date, Value::Date("2024-02-29".into()))]);
        ids.push(
            records
                .insert(&h.admin, None, id, cells)
                .await
                .unwrap()
                .id
                .to_string(),
        );
    }
    ids.sort_unstable();
    let mut stream = records.export(&h.admin, id).await.unwrap();
    let mut read = Vec::new();
    let mut batches = 0;
    while let Some(bytes) = stream.next().await.unwrap() {
        batches += 1;
        assert!(bytes.ends_with(b"\n"));
        for line in std::str::from_utf8(&bytes).unwrap().lines() {
            let row: Json = serde_json::from_str(line).unwrap();
            assert_eq!(row["cells"][date.to_string()], "2024-02-29");
            read.push(row["id"].as_str().unwrap().to_owned());
        }
    }
    assert!(batches > 1);
    assert_eq!(read, ids);
}
