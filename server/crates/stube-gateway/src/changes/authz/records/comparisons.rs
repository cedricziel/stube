//! Host-only comparisons require opt-in, current grants and stable decimal fields.
use super::inventory;
use std::collections::BTreeMap;
use stube_db::records::RecordStore;
use stube_sdk::records::{ComparisonSource, FieldKind, Records, Role, SchemaChange, Value};
use stube_sdk::{CoreProblem, GlobalId, Principal, Problem};
use uuid::Uuid;

const MODULE: &str = "tables";

fn add(name: &str, kind: FieldKind) -> SchemaChange {
    SchemaChange::Add {
        name: name.into(),
        kind,
    }
}

fn gid(ty: &str, uuid: Uuid) -> GlobalId {
    GlobalId::from_parts(MODULE, ty, uuid).unwrap()
}

fn assert_hidden(result: Result<(), Problem>) {
    let error = result.unwrap_err();
    assert_eq!(error.type_uri(), CoreProblem::NotFound.type_uri());
    assert_eq!(error.status(), 404);
    assert_eq!(error.detail(), None);
}

fn assert_invalid(result: Result<(), Problem>) {
    let error = result.unwrap_err();
    assert_eq!(error.type_uri(), CoreProblem::Validation.type_uri());
    assert_eq!(error.status(), 400);
}

async fn allows(records: &RecordStore, actor: &Principal, source: &ComparisonSource) {
    records.check_comparison(actor, source).await.unwrap();
}

async fn seed(
    records: &RecordStore,
    actor: &Principal,
    table: Uuid,
) -> (ComparisonSource, GlobalId) {
    let mut schema = records.open(actor, table).await.unwrap();
    for (name, kind) in [
        ("Note", FieldKind::Text),
        ("Stock", FieldKind::Decimal),
        ("Minimum", FieldKind::Decimal),
    ] {
        let revision = schema.revision;
        schema = records
            .alter(actor, None, table, revision, add(name, kind))
            .await
            .unwrap();
    }
    assert_eq!(schema.revision, 4);
    let (note, stock, minimum) = (
        schema.fields[0].id,
        schema.fields[1].id,
        schema.fields[2].id,
    );
    let cells = [
        (note, Value::Text("Kitchen".into())),
        (stock, Value::Decimal("4".into())),
        (minimum, Value::Decimal("3".into())),
    ];
    let row = records
        .insert(actor, None, table, cells.into_iter().collect())
        .await
        .unwrap();
    assert_eq!(row.revision, 1);
    let source = ComparisonSource {
        collection: gid("collection", table),
        row: gid("record", row.id),
        stock: gid("field", stock),
        minimum: gid("field", minimum),
    };
    (source, gid("field", note))
}

#[tokio::test]
async fn comparison_requires_tables_opt_in_and_current_grant() {
    let (h, records, table, bob) = inventory().await;
    let (source, note) = seed(&records, &h.admin, table).await;
    assert_hidden(records.check_comparison(&h.admin, &source).await);

    let records = records.with_comparisons();
    assert_hidden(records.check_comparison(&h.bob, &source).await);
    let granted = records
        .grant(&h.admin, None, table, 4, bob, Some(Role::Reader))
        .await
        .unwrap();
    assert_eq!(granted.revision, 5);
    allows(&records, &h.bob, &source).await;
    let revoked = records
        .grant(&h.admin, None, table, 5, bob, None)
        .await
        .unwrap();
    assert_eq!(revoked.revision, 6);
    assert_hidden(records.check_comparison(&h.bob, &source).await);

    let rebind = |stock: GlobalId, minimum: GlobalId, row: GlobalId| ComparisonSource {
        collection: source.collection.clone(),
        row,
        stock,
        minimum,
    };
    let same = rebind(
        source.stock.clone(),
        source.stock.clone(),
        source.row.clone(),
    );
    assert_invalid(records.check_comparison(&h.admin, &same).await);
    let text = rebind(note, source.minimum.clone(), source.row.clone());
    assert_invalid(records.check_comparison(&h.admin, &text).await);
    let missing = gid("field", Uuid::now_v7());
    let missing_both = rebind(missing.clone(), missing, source.row.clone());
    assert_hidden(records.check_comparison(&h.admin, &missing_both).await);
    let row = GlobalId::from_parts("other", "record", source.row.uuid()).unwrap();
    let wrong_module = rebind(source.stock.clone(), source.minimum.clone(), row);
    assert_hidden(records.check_comparison(&h.admin, &wrong_module).await);
    let other = records.create(&h.admin, None, "Other").await.unwrap();
    let foreign = records
        .insert(&h.admin, None, other.id, BTreeMap::new())
        .await
        .unwrap();
    let foreign_row = rebind(
        source.stock.clone(),
        source.minimum.clone(),
        gid("record", foreign.id),
    );
    assert_hidden(records.check_comparison(&h.admin, &foreign_row).await);

    let mut tx = h.tx().await;
    let sql = "UPDATE core.record_collections SET managed = true WHERE id = $1";
    sqlx::query(sql)
        .bind(table)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_hidden(records.check_comparison(&h.admin, &source).await);
    assert_hidden(records.check_comparison(&h.admin, &same).await);
}

#[tokio::test]
async fn renamed_decimal_stays_bound() {
    let (h, records, table, bob) = inventory().await;
    let (source, _) = seed(&records, &h.admin, table).await;
    let records = records.with_comparisons();
    let granted = records
        .grant(&h.admin, None, table, 4, bob, Some(Role::Reader))
        .await
        .unwrap();
    allows(&records, &h.bob, &source).await;
    let stock = source.stock.uuid();
    let rename = SchemaChange::RenameField {
        id: stock,
        name: "On hand".into(),
    };
    let renamed = records
        .alter(&h.admin, None, table, granted.revision, rename)
        .await
        .unwrap();
    assert_eq!(renamed.revision, 6);
    assert_eq!(renamed.fields[1].id, stock);
    assert_eq!(renamed.fields[1].name, "On hand");
    allows(&records, &h.bob, &source).await;
    let edit = BTreeMap::from([(stock, Some(Value::Decimal("2".into())))]);
    let updated = records
        .patch(&h.admin, None, table, source.row.uuid(), 1, edit)
        .await
        .unwrap();
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.cells.len(), 3);
    assert_eq!(updated.cells.get(&stock), Some(&Value::Decimal("2".into())));
    allows(&records, &h.admin, &source).await;
}

mod crossings;
