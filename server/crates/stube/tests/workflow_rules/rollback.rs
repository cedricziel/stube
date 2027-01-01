//! Part of the Workflows rule API tests.

use super::*;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use stube_sdk::{HouseholdId, Module};
use stube_workflows::Workflows;

const ROLLBACK_BEGIN: &str = "-- ROLLBACK SQL BEGIN";
const ROLLBACK_END: &str = "-- ROLLBACK SQL END";

fn documented_rollback(migration: &str) -> String {
    let rest = migration
        .split_once(ROLLBACK_BEGIN)
        .map_or("", |(_, rest)| rest);
    let block = rest.split_once(ROLLBACK_END).map_or("", |(block, _)| block);
    let sql = block
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            trimmed.strip_prefix("--").unwrap_or(trimmed).trim_start()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!sql.trim().is_empty(), "missing rollback SQL block");
    sql
}

async fn migrated() -> (TestDb, HouseholdId) {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db();
    let migrations = Workflows::default().migrations();
    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        MigrationSource::module("workflows", migrations),
    ];
    migrate(db, &sources).await.unwrap();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    (test_db, home)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the rollback seed names the complete rule row"
)]
async fn insert_rule(
    admin: &mut PgConnection,
    home: HouseholdId,
    id: Uuid,
    owner: Uuid,
    binding: Option<Uuid>,
    sources: Option<(&str, &str, &str, &str)>,
    list: &str,
    scopes: &[&str],
    enabled: bool,
) {
    let (collection, row, stock, minimum) = sources.unwrap_or(("", "", "", ""));
    let scopes: Vec<String> = scopes.iter().map(|scope| (*scope).to_owned()).collect();
    sqlx::query(
        "INSERT INTO m_workflows.rules \
         (household_id, id, owner_account_id, binding_id, generation, label, \
          collection_id, row_id, stock_field_id, minimum_field_id, list_id, \
          approved_scopes, enabled, revision) \
         VALUES ($1, $2, $3, $4, 1, 'Rule', $5, $6, $7, $8, $9, $10, $11, 1)",
    )
    .bind(home)
    .bind(id)
    .bind(owner)
    .bind(binding)
    .bind((!collection.is_empty()).then_some(collection))
    .bind((!row.is_empty()).then_some(row))
    .bind((!stock.is_empty()).then_some(stock))
    .bind((!minimum.is_empty()).then_some(minimum))
    .bind(list)
    .bind(scopes)
    .bind(enabled)
    .execute(&mut *admin)
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one migration rollback scenario seeds and checks every affected table"
)]
async fn rules_rollback_drops_new_rules_and_keeps_old_style_rules() {
    let (test_db, home) = migrated().await;
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    let owner = Uuid::now_v7();
    let new_rule = Uuid::now_v7();
    let old_rule = Uuid::now_v7();
    let binding = Uuid::now_v7();
    let list = format!("stube:tasks:list:{}", Uuid::now_v7());
    let old_list = format!("stube:tasks:list:{}", Uuid::now_v7());
    let source = (
        format!("stube:tables:collection:{}", Uuid::now_v7()),
        format!("stube:tables:record:{}", Uuid::now_v7()),
        format!("stube:tables:field:{}", Uuid::now_v7()),
        format!("stube:tables:field:{}", Uuid::now_v7()),
    );
    insert_rule(
        &mut admin,
        home,
        new_rule,
        owner,
        None,
        Some((
            source.0.as_str(),
            source.1.as_str(),
            source.2.as_str(),
            source.3.as_str(),
        )),
        &list,
        &[],
        false,
    )
    .await;
    insert_rule(
        &mut admin,
        home,
        old_rule,
        owner,
        Some(binding),
        None,
        &old_list,
        &["workflows:write"],
        true,
    )
    .await;
    for (run, rule) in [(Uuid::now_v7(), new_rule), (Uuid::now_v7(), old_rule)] {
        sqlx::query(
            "INSERT INTO m_workflows.runs \
             (household_id, id, rule_id, generation, row_id, revision, action) \
             VALUES ($1, $2, $3, 1, $4, 1, 'tasks.add-shopping-item')",
        )
        .bind(home)
        .bind(run)
        .bind(rule)
        .bind(Uuid::now_v7())
        .execute(&mut admin)
        .await
        .unwrap();
    }
    for rule in [new_rule, old_rule] {
        sqlx::query(
            "INSERT INTO core.authz_tuples \
             (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
             VALUES ($1, $2, 'workflows/rule', $3, 'owner', 'core/account', $4, now())",
        )
        .bind(Uuid::now_v7())
        .bind(home)
        .bind(rule)
        .bind(owner)
        .execute(&mut admin)
        .await
        .unwrap();
    }

    let migrations = Workflows::default().migrations();
    let source_sql = migrations
        .iter()
        .find(|migration| migration.version == 4)
        .unwrap()
        .sql;
    let rollback = documented_rollback(source_sql);
    let mut app = PgConnection::connect(test_db.url()).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(rollback))
        .execute(&mut app)
        .await
        .unwrap();
    app.close().await.unwrap();

    let rules: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM m_workflows.rules WHERE household_id = $1 ORDER BY id")
            .bind(home)
            .fetch_all(&mut admin)
            .await
            .unwrap();
    assert_eq!(rules, vec![old_rule]);
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT rule_id FROM m_workflows.runs WHERE household_id = $1 ORDER BY rule_id",
    )
    .bind(home)
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(runs, vec![old_rule]);
    let tuples: Vec<Uuid> = sqlx::query_scalar(
        "SELECT object_id FROM core.authz_tuples \
         WHERE household_id = $1 AND object_type = 'workflows/rule' ORDER BY object_id",
    )
    .bind(home)
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(tuples, vec![old_rule]);
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.schema_migrations \
         WHERE source = 'm_workflows' AND version = 4",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(recorded, 0);
    let columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns \
         WHERE table_schema = 'm_workflows' AND table_name = 'rules' \
           AND column_name IN ('collection_id', 'row_id', 'stock_field_id', 'minimum_field_id')",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(columns, 0);
    let nullable: String = sqlx::query_scalar(
        "SELECT is_nullable FROM information_schema.columns \
         WHERE table_schema = 'm_workflows' AND table_name = 'rules' AND column_name = 'binding_id'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(nullable, "NO");

    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        MigrationSource::module("workflows", migrations),
    ];
    let reapplied = migrate(test_db.db(), &sources).await.unwrap();
    assert_eq!(reapplied.applied, vec![("m_workflows".to_owned(), 4u32)]);
    admin.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enabled_source_rule_still_requires_a_binding() {
    let (test_db, home) = migrated().await;
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    let owner = Uuid::now_v7();
    let list = format!("stube:tasks:list:{}", Uuid::now_v7());
    let source = (
        format!("stube:tables:collection:{}", Uuid::now_v7()),
        format!("stube:tables:record:{}", Uuid::now_v7()),
        format!("stube:tables:field:{}", Uuid::now_v7()),
        format!("stube:tables:field:{}", Uuid::now_v7()),
    );
    let error = sqlx::query(
        "INSERT INTO m_workflows.rules \
         (household_id, id, owner_account_id, binding_id, generation, label, \
          collection_id, row_id, stock_field_id, minimum_field_id, list_id, \
          approved_scopes, enabled, revision) \
         VALUES ($1, $2, $3, NULL, 1, 'Rule', $4, $5, $6, $7, $8, \
                 ARRAY['workflows:write'], true, 1)",
    )
    .bind(home)
    .bind(Uuid::now_v7())
    .bind(owner)
    .bind(&source.0)
    .bind(&source.1)
    .bind(&source.2)
    .bind(&source.3)
    .bind(&list)
    .execute(&mut admin)
    .await
    .unwrap_err();
    assert!(error.to_string().contains("rules_source_check"), "{error}");
    admin.close().await.unwrap();
}
