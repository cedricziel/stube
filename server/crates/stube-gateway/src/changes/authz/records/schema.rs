//! Schema changes are conditional and preserve field identity.
use super::inventory;
use stube_sdk::CoreProblem;
use stube_sdk::records::{FieldKind, Records, Role, SchemaChange};

pub(super) fn price() -> SchemaChange {
    SchemaChange::Add {
        name: "Price".into(),
        kind: FieldKind::Decimal,
    }
}

#[tokio::test]
async fn rename_keeps_values_and_field_ids() {
    let (h, records, id, _) = inventory().await;
    let table = records.alter(&h.admin, None, id, 1, price()).await.unwrap();
    let field = table.fields[0].id;
    let mut tx = h.tx().await;
    sqlx::query(
        "INSERT INTO core.record_rows (household_id, module, collection_id, id, cells)
                 VALUES ($1,'tables',$2,gen_random_uuid(),jsonb_build_object($3::text,'12.30'))",
    )
    .bind(h.home)
    .bind(id)
    .bind(field.to_string())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let rename = SchemaChange::RenameField {
        id: field,
        name: "Cost".into(),
    };
    let renamed = records.alter(&h.admin, None, id, 2, rename).await.unwrap();
    assert_eq!(renamed.fields[0].name, "Cost");
    let date = SchemaChange::Add {
        name: "Purchased".into(),
        kind: FieldKind::Date,
    };
    let updated = records.alter(&h.admin, None, id, 3, date).await.unwrap();
    assert_eq!(updated.fields[0].id, field);
    assert_eq!(updated.revision, 4);
    let mut tx = h.tx().await;
    let cells: serde_json::Value =
        sqlx::query_scalar("SELECT cells FROM core.record_rows WHERE collection_id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(cells, serde_json::json!({(field.to_string()):"12.30"}));
}

#[tokio::test]
async fn editor_cannot_change_schema() {
    let (h, records, id, bob) = inventory().await;
    records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Editor))
        .await
        .unwrap();
    let denied = records
        .alter(&h.bob, None, id, 2, price())
        .await
        .unwrap_err();
    assert_eq!(denied.type_uri(), CoreProblem::Forbidden.type_uri());
    assert_eq!(denied.status(), 403);
    assert_eq!(records.open(&h.admin, id).await.unwrap().revision, 2);
}

#[tokio::test]
async fn managed_schema_requires_provisioning() {
    let (h, records, id, _) = inventory().await;
    let mut tx = h.tx().await;
    sqlx::query("UPDATE core.record_collections SET managed = true WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let denied = records
        .alter(&h.admin, None, id, 1, price())
        .await
        .unwrap_err();
    assert_eq!(denied.type_uri(), CoreProblem::Forbidden.type_uri());
    assert_eq!(denied.status(), 403);
    assert_eq!(records.open(&h.admin, id).await.unwrap().revision, 1);
    let provisioned = records.provision(&h.admin, id, 1, price()).await.unwrap();
    assert_eq!(provisioned.fields[0].kind, FieldKind::Decimal);
}

#[tokio::test]
async fn invalid_types_and_lossy_changes_leave_schema_intact() {
    let (h, records, id, _) = inventory().await;
    let table = records.alter(&h.admin, None, id, 1, price()).await.unwrap();
    for bad in [
        price(),
        SchemaChange::ChangeType {
            id: table.fields[0].id,
            kind: FieldKind::Text,
        },
        SchemaChange::Rename(" ".into()),
        SchemaChange::Rename("x".repeat(257)),
    ] {
        let problem = records.alter(&h.admin, None, id, 2, bad).await.unwrap_err();
        assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(problem.status(), 400);
    }
    let stale = records
        .alter(
            &h.admin,
            None,
            id,
            1,
            SchemaChange::Rename("Kitchen".into()),
        )
        .await
        .unwrap_err();
    assert_eq!(stale.status(), 412);
    assert_eq!(records.open(&h.admin, id).await.unwrap(), table);
}
