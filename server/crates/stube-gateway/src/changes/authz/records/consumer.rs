//! Exercise Records through the same public SDK surface a third-party module sees.
use std::collections::BTreeMap;
use stube_sdk::records::{
    Collection, Field, FieldKind, Query, Records, SchemaChange, Snapshot, Value,
};
use stube_sdk::{CoreProblem, Principal, Problem};

fn add(name: &str, kind: FieldKind) -> SchemaChange {
    SchemaChange::Add {
        name: name.into(),
        kind,
    }
}

fn assert_hidden(error: &Problem) {
    assert_eq!(error.type_uri(), CoreProblem::NotFound.type_uri());
    assert_eq!(error.status(), 404);
    assert_eq!(error.detail(), None);
}

struct Garage {
    schema: Collection,
    inserted: BTreeMap<String, (String, String, i64)>,
}

async fn seed_garage(records: &dyn Records, member: &Principal) -> Result<Garage, Problem> {
    let table = records.create(member, None, "Garage").await?;
    let named = records
        .alter(
            member,
            None,
            table.id,
            table.revision,
            add("Appliance", FieldKind::Text),
        )
        .await?;
    let schema = records
        .alter(
            member,
            None,
            table.id,
            named.revision,
            add("Price", FieldKind::Decimal),
        )
        .await?;
    let appliance = schema.fields[0].id;
    let price = schema.fields[1].id;
    let mut inserted = BTreeMap::new();
    for (item, cost) in [("Freezer", "319.50"), ("Vacuum", "125.00")] {
        let cells = BTreeMap::from([
            (appliance, Value::Text(item.into())),
            (price, Value::Decimal(cost.into())),
        ]);
        let row = records.insert(member, None, table.id, cells).await?;
        inserted.insert(
            row.id.to_string(),
            (item.to_owned(), cost.to_owned(), row.revision),
        );
    }
    Ok(Garage { schema, inserted })
}

async fn rename_price(
    records: &dyn Records,
    member: &Principal,
    garage: &Garage,
) -> Result<Collection, Problem> {
    let appliance = garage.schema.fields[0].id;
    let price = garage.schema.fields[1].id;
    let renamed = records
        .alter(
            member,
            None,
            garage.schema.id,
            garage.schema.revision,
            SchemaChange::RenameField {
                id: price,
                name: "Cost".into(),
            },
        )
        .await?;
    assert_eq!(
        renamed.fields,
        [
            Field {
                id: appliance,
                name: "Appliance".into(),
                kind: FieldKind::Text,
            },
            Field {
                id: price,
                name: "Cost".into(),
                kind: FieldKind::Decimal,
            },
        ]
    );
    Ok(renamed)
}

fn freezer_query(garage: &Garage) -> Query {
    Query {
        filter: Some((garage.schema.fields[1].id, Value::Decimal("319.50".into()))),
        ..Query::default()
    }
}

async fn assert_outsider_denied(
    records: &dyn Records,
    outsider: &Principal,
    garage: &Garage,
    query: &Query,
) -> Result<(), Problem> {
    let table = garage.schema.id;
    assert_eq!(records.list(outsider).await?, []);
    assert_hidden(&records.open(outsider, table).await.unwrap_err());
    let Err(denied) = records.query(outsider, table, query.clone()).await else {
        panic!("outsider received a query page");
    };
    assert_hidden(&denied);
    let Err(denied) = records.export(outsider, table).await else {
        panic!("outsider received an export snapshot");
    };
    assert_hidden(&denied);
    Ok(())
}

async fn assert_filtered_query(
    records: &dyn Records,
    member: &Principal,
    garage: &Garage,
    query: Query,
) -> Result<(), Problem> {
    let page = records.query(member, garage.schema.id, query).await?;
    assert_eq!(page.items.len(), 1);
    assert_eq!(
        page.items[0].cells[&garage.schema.fields[0].id],
        Value::Text("Freezer".into())
    );
    assert_eq!(
        page.items[0].cells[&garage.schema.fields[1].id],
        Value::Decimal("319.50".into())
    );
    Ok(())
}

async fn assert_export(
    records: &dyn Records,
    member: &Principal,
    garage: &Garage,
    renamed: &Collection,
) -> Result<(), Problem> {
    let snapshot = records.export(member, garage.schema.id).await?;
    let schema_text = std::str::from_utf8(snapshot.schema()).expect("schema.json is UTF-8");
    let metadata: serde_json::Value =
        serde_json::from_str(schema_text).expect("schema.json is JSON");
    assert_eq!(metadata["version"], 1);
    assert_eq!(metadata["id"], garage.schema.id.to_string());
    assert_eq!(metadata["title"], "Garage");
    assert_eq!(metadata["revision"], renamed.revision);
    assert_eq!(metadata["fields"].as_array().unwrap().len(), 2);
    assert_eq!(
        metadata["fields"][0]["id"],
        garage.schema.fields[0].id.to_string()
    );
    assert_eq!(metadata["fields"][0]["name"], "Appliance");
    assert_eq!(metadata["fields"][0]["kind"], "text");
    assert_eq!(
        metadata["fields"][1]["id"],
        garage.schema.fields[1].id.to_string()
    );
    assert_eq!(metadata["fields"][1]["name"], "Cost");
    assert_eq!(metadata["fields"][1]["kind"], "decimal");
    assert_export_rows(snapshot, &metadata, &garage.inserted).await
}

async fn assert_export_rows(
    mut snapshot: Box<dyn Snapshot>,
    metadata: &serde_json::Value,
    inserted: &BTreeMap<String, (String, String, i64)>,
) -> Result<(), Problem> {
    let mut actual = BTreeMap::new();
    while let Some(bytes) = snapshot.next().await? {
        assert!(
            bytes.ends_with(b"\n"),
            "rows.jsonl chunk has a complete line"
        );
        let text = std::str::from_utf8(&bytes).expect("rows.jsonl is UTF-8");
        for line in text.lines() {
            let row: serde_json::Value =
                serde_json::from_str(line).expect("rows.jsonl line is JSON");
            let cell = |index: usize| {
                let key = metadata["fields"][index]["id"]
                    .as_str()
                    .expect("schema field ID");
                row["cells"][key].as_str().expect("string cell").to_owned()
            };
            let id = row["id"].as_str().expect("row ID").to_owned();
            let revision = row["revision"].as_i64().expect("row revision");
            assert!(
                actual.insert(id, (cell(0), cell(1), revision)).is_none(),
                "row appears once"
            );
        }
    }
    assert_eq!(&actual, inserted);
    Ok(())
}

async fn inventory_workflow(
    records: &dyn Records,
    member: &Principal,
    outsider: &Principal,
) -> Result<(), Problem> {
    let garage = seed_garage(records, member).await?;
    let renamed = rename_price(records, member, &garage).await?;
    let query = freezer_query(&garage);
    assert_outsider_denied(records, outsider, &garage, &query).await?;
    assert_filtered_query(records, member, &garage, query).await?;
    assert_export(records, member, &garage, &renamed).await
}

#[tokio::test]
async fn inventory_uses_only_public_records_contract() {
    let (h, provider, _, _) = super::inventory().await;
    let records: &dyn Records = &provider;
    inventory_workflow(records, &h.admin, &h.bob).await.unwrap();
}
