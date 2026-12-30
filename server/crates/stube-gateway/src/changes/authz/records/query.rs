//! Numeric ordering, stable page boundaries and authorization of continuations.
use super::{inventory, schema::price};
use std::collections::BTreeMap;
use stube_sdk::records::{FieldKind, Query, Records, Role, SchemaChange, Value};
use uuid::Uuid;

#[tokio::test]
async fn equal_prices_page_once() {
    let (h, records, id, _) = inventory().await;
    records.alter(&h.admin, None, id, 1, price()).await.unwrap();
    let table = records
        .alter(
            &h.admin,
            None,
            id,
            2,
            SchemaChange::Add {
                name: "Room".into(),
                kind: FieldKind::Text,
            },
        )
        .await
        .unwrap();
    let amount = table.fields[0].id;
    let room = table.fields[1].id;
    let mut ids = Vec::new();
    for (location, cost) in [
        ("Hall", Some("10")),
        ("Hall", None),
        ("Hall", Some("2.0")),
        ("Hall", Some("2.00")),
        ("Bedroom", Some("1")),
    ] {
        let mut cells = BTreeMap::from([(room, Value::Text(location.into()))]);
        if let Some(cost) = cost {
            cells.insert(amount, Value::Decimal(cost.into()));
        }
        ids.push(records.insert(&h.admin, None, id, cells).await.unwrap().id);
    }
    ids[2..4].sort_unstable();
    let equal = Query {
        filter: Some((amount, Value::Decimal("2".into()))),
        ..Query::default()
    };
    let matches = records.query(&h.admin, id, equal).await.unwrap();
    assert_eq!(
        serde_json::from_value::<stube_sdk::records::Page>(serde_json::to_value(&matches).unwrap())
            .unwrap(),
        matches
    );
    assert_eq!(
        matches.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        ids[2..4]
    );
    for (descending, order) in [(false, [2, 3, 0, 1]), (true, [0, 2, 3, 1])] {
        let mut query = Query {
            filter: Some((room, Value::Text("Hall".into()))),
            sort_field: Some(amount),
            descending,
            limit: Some(1),
            cursor: None,
        };
        for index in order {
            let page = records.query(&h.admin, id, query.clone()).await.unwrap();
            assert_eq!(page.items.len(), 1);
            assert_eq!(page.items[0].id, ids[index]);
            assert_eq!(page.next_cursor.is_some(), index != 1);
            query.cursor = page.next_cursor;
        }
    }
}

#[tokio::test]
async fn reject_unknown_filter_and_excess_limit() {
    let (h, records, id, _) = inventory().await;
    let table = records.alter(&h.admin, None, id, 1, price()).await.unwrap();
    for query in [
        Query {
            filter: Some((table.fields[0].id, Value::Text("2".into()))),
            ..Query::default()
        },
        Query {
            filter: Some((Uuid::now_v7(), Value::Boolean(false))),
            ..Query::default()
        },
        Query {
            sort_field: Some(Uuid::now_v7()),
            ..Query::default()
        },
        Query {
            limit: Some(101),
            ..Query::default()
        },
        Query {
            limit: Some(0),
            ..Query::default()
        },
    ] {
        assert_eq!(
            records
                .query(&h.admin, id, query)
                .await
                .unwrap_err()
                .status(),
            400
        );
    }
}

#[tokio::test]
async fn cursor_cannot_cross_query_or_grant() {
    let (h, records, id, bob) = inventory().await;
    records
        .grant(&h.admin, None, id, 1, bob, Some(Role::Reader))
        .await
        .unwrap();
    for _ in 0..2 {
        records
            .insert(&h.admin, None, id, BTreeMap::new())
            .await
            .unwrap();
    }
    let mut query = Query {
        limit: Some(1),
        ..Query::default()
    };
    query.cursor = Some(
        records
            .query(&h.bob, id, query.clone())
            .await
            .unwrap()
            .next_cursor
            .unwrap(),
    );
    let changed = Query {
        descending: true,
        ..query.clone()
    };
    assert_eq!(
        records
            .query(&h.bob, id, changed)
            .await
            .unwrap_err()
            .status(),
        400
    );
    assert_eq!(
        records
            .query(&h.admin, id, query.clone())
            .await
            .unwrap_err()
            .status(),
        400
    );
    records.alter(&h.admin, None, id, 2, price()).await.unwrap();
    assert_eq!(
        records
            .query(&h.bob, id, query.clone())
            .await
            .unwrap_err()
            .status(),
        400
    );
    query.cursor = None;
    query.cursor = records
        .query(&h.bob, id, query.clone())
        .await
        .unwrap()
        .next_cursor;
    assert!(query.cursor.is_some());
    records
        .grant(&h.admin, None, id, 3, bob, None)
        .await
        .unwrap();
    assert_eq!(
        records
            .query(&h.bob, id, query.clone())
            .await
            .unwrap_err()
            .status(),
        404
    );
    records
        .grant(&h.admin, None, id, 4, bob, Some(Role::Reader))
        .await
        .unwrap();
    assert_eq!(
        records.query(&h.bob, id, query).await.unwrap_err().status(),
        400
    );
}
