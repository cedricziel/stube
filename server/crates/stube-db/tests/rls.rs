//! Row-level security: what each kind of transaction can see and change.

use stube_db::households::Households;
use stube_db::testing::TestDb;

#[tokio::test]
async fn instance_tx_lists_all_households() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());
    households.create("One").await.unwrap();
    households.create("Two").await.unwrap();

    let mut tx = test_db.db().instance_tx().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.households")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(count, 2);
}

#[tokio::test]
async fn plain_session_sees_no_households() {
    let test_db = TestDb::migrated().await.unwrap();
    Households::new(test_db.db().clone())
        .create("Hidden")
        .await
        .unwrap();

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.households")
        .fetch_one(test_db.db().pool())
        .await
        .unwrap();
    let inserted =
        sqlx::query("INSERT INTO core.households (id, name) VALUES (gen_random_uuid(), 'x')")
            .execute(test_db.db().pool())
            .await;

    assert_eq!(count, 0);
    assert!(inserted.is_err());
}

#[tokio::test]
async fn helpers_refuse_tables_outside_the_migration_schema() {
    static FOREIGN: [Migration; 1] = [Migration {
        version: 1,
        name: "foreign",
        sql: "SELECT core.enable_instance_scope('core.households', ARRAY['SELECT']);",
    }];
    static OWN: [Migration; 1] = [Migration {
        version: 1,
        name: "own",
        sql: "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL);
              SELECT core.enable_tenant_isolation('items');",
    }];
    let test_db = TestDb::migrated().await.unwrap();

    let err = migrate(test_db.db(), &[MigrationSource::module("files", &FOREIGN)])
        .await
        .unwrap_err();
    migrate(test_db.db(), &[MigrationSource::module("photos", &OWN)])
        .await
        .unwrap();

    assert!(err.to_string().contains("outside"), "{err}");
}

// --- household transactions (task 8.2) ---

use sqlx::Connection;
use stube_db::ModuleTxSource;
use stube_db::migrate::{MigrateError, MigrationSource, migrate};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{HouseholdId, Migration};

static ITEMS: [Migration; 1] = [Migration {
    version: 1,
    name: "items",
    sql: "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL, name text,
            PRIMARY KEY (household_id, id));
          SELECT core.enable_tenant_isolation('items');",
}];

/// A database with `core/db`, `m_files.items`, two households and one item
/// in each.
struct Fixture {
    test_db: TestDb,
    files: ModuleTxSource,
    a: HouseholdId,
    b: HouseholdId,
}

async fn fixture() -> Result<Fixture, Box<dyn std::error::Error + Send + Sync>> {
    let test_db = TestDb::migrated().await?;
    migrate(test_db.db(), &[MigrationSource::module("files", &ITEMS)]).await?;
    let households = Households::new(test_db.db().clone());
    let a = households.create("A").await?.id;
    let b = households.create("B").await?.id;
    let files = ModuleTxSource::new(test_db.db().clone(), "files")?;
    for (household, name) in [(a, "a-item"), (b, "b-item")] {
        let mut tx = files
            .begin(&scope(household))
            .await
            .map_err(|p| p.type_uri().to_owned())?;
        sqlx::query("INSERT INTO items VALUES ($1, gen_random_uuid(), $2)")
            .bind(household)
            .bind(name)
            .execute(tx.conn())
            .await?;
        tx.commit().await.map_err(|p| p.type_uri().to_owned())?;
    }
    Ok(Fixture {
        test_db,
        files,
        a,
        b,
    })
}

fn scope(household: HouseholdId) -> TxScope {
    TxScope::for_job(household, "test")
}

#[tokio::test]
async fn reads_only_own_household() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM items")
        .fetch_all(tx.conn())
        .await
        .unwrap();

    assert_eq!(names, ["a-item"]);
}

#[tokio::test]
async fn setting_changed_in_transaction_rolls_back_at_commit() {
    let fx = fixture().await.unwrap();
    let other = fx.b.uuid().to_string();

    for (setting, value) in [
        ("stube.household_id", other.as_str()),
        ("stube.scope", "instance"),
        ("search_path", "core, public"),
    ] {
        let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();
        sqlx::query("INSERT INTO m_files.items VALUES ($1, gen_random_uuid(), 'sneaky')")
            .bind(fx.a)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query("SELECT set_config($1, $2, true)")
            .bind(setting)
            .bind(value)
            .execute(tx.conn())
            .await
            .unwrap();

        assert!(tx.commit().await.is_err(), "{setting}");
    }
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE name = 'sneaky'")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn insert_for_other_household_is_denied() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let result = sqlx::query("INSERT INTO items VALUES ($1, gen_random_uuid(), 'x')")
        .bind(fx.b)
        .execute(tx.conn())
        .await;

    let err = result.unwrap_err().to_string();
    assert!(err.contains("row-level security"), "{err}");
}

#[tokio::test]
async fn delete_of_other_household_row_affects_nothing() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let deleted = sqlx::query("DELETE FROM items WHERE household_id = $1")
        .bind(fx.b)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(deleted.rows_affected(), 0);
    let mut tx = fx.files.begin(&scope(fx.b)).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn household_tx_sees_only_own_household_record() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let ids: Vec<HouseholdId> = sqlx::query_scalar("SELECT id FROM core.households")
        .fetch_all(tx.conn())
        .await
        .unwrap();

    assert_eq!(ids, [fx.a]);
}

#[tokio::test]
async fn household_tx_cannot_update_households() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let updated = sqlx::query("UPDATE core.households SET name = 'hijacked'")
        .execute(tx.conn())
        .await
        .unwrap();

    assert_eq!(updated.rows_affected(), 0);
}

#[tokio::test]
async fn instance_tx_sees_no_tenant_rows() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.test_db.db().instance_tx().await.unwrap();

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.items")
        .fetch_one(tx.conn())
        .await
        .unwrap();

    assert_eq!(count, 0);
}

#[tokio::test]
async fn module_tx_resolves_own_schema_first() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let (schema, path): (String, String) =
        sqlx::query_as("SELECT current_schema(), current_setting('search_path')")
            .fetch_one(tx.conn())
            .await
            .unwrap();

    assert_eq!(schema, "m_files");
    assert!(path.ends_with("pg_temp"), "{path}");
}

#[tokio::test]
async fn deleted_household_still_accepts_household_tx() {
    let fx = fixture().await.unwrap();
    Households::new(fx.test_db.db().clone())
        .soft_delete(fx.a)
        .await
        .unwrap();

    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();
    sqlx::query("DELETE FROM items")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn migration_function_cannot_switch_household() {
    static SWITCH: [Migration; 1] = [Migration {
        version: 1,
        name: "switch",
        sql: "CREATE FUNCTION switch(h text) RETURNS void LANGUAGE sql AS $$
                SELECT set_config('stube.household_id', h, true) $$;",
    }];
    let fx = fixture().await.unwrap();

    let err = migrate(
        fx.test_db.db(),
        &[MigrationSource::module("photos", &SWITCH)],
    )
    .await
    .unwrap_err();

    assert!(matches!(err, MigrateError::NotSchemaOnly { .. }), "{err}");
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();
    let (function, household): (Option<String>, Option<HouseholdId>) =
        sqlx::query_as("SELECT to_regproc('m_photos.switch')::text, core.current_household()")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(function, None);
    assert_eq!(household, Some(fx.a));
    tx.rollback().await.unwrap();

    // Had such a function got in another way, a transaction that runs it
    // still never commits.
    let mut admin = sqlx::PgConnection::connect(fx.test_db.admin_url())
        .await
        .unwrap();
    sqlx::query(
        "CREATE FUNCTION m_files.switch(h text) RETURNS void LANGUAGE sql AS $$
           SELECT set_config('stube.household_id', h, true) $$",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();
    sqlx::query("SELECT switch($1)")
        .bind(fx.b.uuid().to_string())
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("INSERT INTO items VALUES ($1, gen_random_uuid(), 'switched')")
        .bind(fx.b)
        .execute(tx.conn())
        .await
        .unwrap();
    assert!(tx.commit().await.is_err());
}

// --- connection hygiene (task 8.3) ---

#[tokio::test]
async fn setting_does_not_survive_connection_reuse() {
    let test_db = TestDb::with_max_connections(1).await.unwrap();
    migrate(test_db.db(), &[stube_db::core_migrations()])
        .await
        .unwrap();
    let household = Households::new(test_db.db().clone())
        .create("A")
        .await
        .unwrap()
        .id;
    let files = ModuleTxSource::new(test_db.db().clone(), "files").unwrap();
    let mut tx = files.begin(&scope(household)).await.unwrap();
    // Session-level, with the bound value, so the commit read-back passes and
    // the value outlives the transaction on this pooled connection.
    sqlx::query("SELECT set_config('stube.household_id', $1, false)")
        .bind(household.uuid().to_string())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (current, visible): (Option<HouseholdId>, i64) =
        sqlx::query_as("SELECT core.current_household(), (SELECT count(*) FROM core.households)")
            .fetch_one(test_db.db().pool())
            .await
            .unwrap();

    assert_eq!(current, None);
    assert_eq!(visible, 0);
}

#[tokio::test]
async fn session_level_scope_does_not_leak_to_next_household() {
    let test_db = TestDb::with_max_connections(1).await.unwrap();
    migrate(test_db.db(), &[stube_db::core_migrations()])
        .await
        .unwrap();
    let households = Households::new(test_db.db().clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;
    // Code that wrongly sets the binding for the whole session.
    let mut conn = test_db.db().pool().acquire().await.unwrap();
    sqlx::query("SELECT set_config('stube.household_id', $1, false), set_config('stube.scope', 'instance', false)")
        .bind(a.uuid().to_string())
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);

    let files = ModuleTxSource::new(test_db.db().clone(), "files").unwrap();
    let mut tx = files.begin(&scope(b)).await.unwrap();
    let ids: Vec<HouseholdId> = sqlx::query_scalar("SELECT id FROM core.households")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (current, scope_setting): (Option<HouseholdId>, Option<String>) =
        sqlx::query_as("SELECT core.current_household(), current_setting('stube.scope', true)")
            .fetch_one(test_db.db().pool())
            .await
            .unwrap();

    assert_eq!(ids, [b]);
    assert_eq!(current, None);
    assert_eq!(scope_setting.unwrap_or_default(), "");
}

#[tokio::test]
async fn temp_table_creation_is_denied() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let err = sqlx::query("CREATE TEMP TABLE items (household_id uuid)")
        .execute(tx.conn())
        .await
        .unwrap_err();

    assert!(err.to_string().contains("permission denied"), "{err}");
}

#[tokio::test]
async fn household_id_round_trips_through_uuid_column() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.files.begin(&scope(fx.a)).await.unwrap();

    let (stored, as_uuid): (HouseholdId, uuid::Uuid) =
        sqlx::query_as("SELECT household_id, household_id FROM items LIMIT 1")
            .fetch_one(tx.conn())
            .await
            .unwrap();

    assert_eq!(stored, fx.a);
    assert_eq!(as_uuid, fx.a.uuid());
}

#[tokio::test]
async fn module_tx_source_refuses_invalid_module_ids() {
    // Building the source needs no connection: the pool is lazy.
    let db = stube_db::Db::connect_lazy(&stube_db::DbSettings {
        url: "postgres://localhost/stube".into(),
        max_connections: 1,
        acquire_timeout: std::time::Duration::from_secs(1),
    })
    .unwrap();
    for id in ["files, core", "Files", &"x".repeat(62)] {
        assert!(ModuleTxSource::new(db.clone(), id).is_err(), "{id}");
    }
    assert!(ModuleTxSource::new(db, "photo-tags").is_ok());
}

#[tokio::test]
async fn collections_isolate_same_id_across_households() {
    let Fixture {
        files,
        a,
        b,
        test_db: _db,
    } = fixture().await.unwrap();
    let id = uuid::Uuid::now_v7();
    for (household, title) in [(a, "Fridge"), (b, "Oven")] {
        let mut tx = files.begin(&scope(household)).await.unwrap();
        sqlx::query(
            "INSERT INTO core.record_collections (household_id, module, id, title, owner_id)
                     VALUES ($1, 'inventory', $2, $3, gen_random_uuid())",
        )
        .bind(household)
        .bind(id)
        .bind(title)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let mut tx = files.begin(&scope(a)).await.unwrap();
    let titles: Vec<String> =
        sqlx::query_scalar("SELECT title FROM core.record_collections WHERE id = $1")
            .bind(id)
            .fetch_all(tx.conn())
            .await
            .unwrap();
    assert_eq!(titles, ["Fridge"]);
    assert!(sqlx::query("INSERT INTO core.record_fields (household_id, module, collection_id, id, name, kind, ordinal)
                        VALUES ($1, 'inventory', $2, gen_random_uuid(), 'Price', 'decimal', 0)")
        .bind(b).bind(id).execute(tx.conn()).await.is_err());
}
