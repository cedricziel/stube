//! Startup invariants: the database role and the shape of every relation.

use sqlx::{Connection, Executor, PgConnection};
use stube_db::invariants::{check_role, check_schema};
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_sdk::Migration;

static ITEMS: [Migration; 1] = [Migration {
    version: 1,
    name: "items",
    sql: "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL);
          SELECT core.enable_tenant_isolation('items');",
}];

/// A migrated database with a well-formed `m_files.items`.
async fn healthy() -> Result<TestDb, Box<dyn std::error::Error + Send + Sync>> {
    let test_db = TestDb::migrated().await?;
    migrate(test_db.db(), &[MigrationSource::module("files", &ITEMS)]).await?;
    Ok(test_db)
}

/// Runs `sql` as the server's superuser in the test database, to create
/// states no migration may.
async fn as_admin(test_db: &TestDb, sql: &'static str) -> sqlx::Result<()> {
    let mut admin = PgConnection::connect(test_db.admin_url()).await?;
    admin.execute(sql).await?;
    admin.close().await
}

/// The violations reported for the test database, as one string.
async fn schema_violations(test_db: &TestDb) -> String {
    match check_schema(test_db.db()).await {
        Ok(()) => String::new(),
        Err(e) => e.to_string(),
    }
}

#[tokio::test]
async fn healthy_database_passes() {
    let test_db = healthy().await.unwrap();

    check_role(test_db.db()).await.unwrap();
    check_schema(test_db.db()).await.unwrap();
}

// --- 9.1 role ---

#[tokio::test]
async fn superuser_role_is_refused() {
    let test_db = healthy().await.unwrap();
    let admin = stube_db::Db::connect_lazy(&stube_db::DbSettings {
        url: test_db.admin_url().into(),
        max_connections: 1,
        acquire_timeout: std::time::Duration::from_secs(5),
    })
    .unwrap();

    let name: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(admin.pool())
        .await
        .unwrap();

    let err = check_role(&admin).await.unwrap_err().to_string();

    assert!(err.contains(&name), "{err}");
}

#[tokio::test]
async fn inherited_superuser_membership_is_refused() {
    let test_db = healthy().await.unwrap();
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(test_db.db().pool())
        .await
        .unwrap();
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    let parent = format!("{role}_su");
    for sql in [
        format!("CREATE ROLE {parent} SUPERUSER NOLOGIN"),
        format!("GRANT {parent} TO {role}"),
    ] {
        admin.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
    }

    let result = check_role(test_db.db()).await;
    admin
        .execute(sqlx::AssertSqlSafe(format!(
            "DROP OWNED BY {parent}; DROP ROLE {parent}"
        )))
        .await
        .unwrap();

    let err = result.unwrap_err().to_string();
    assert!(err.contains(&parent), "{err}");
}

#[tokio::test]
async fn temp_privilege_is_refused() {
    let test_db = healthy().await.unwrap();
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    admin
        .execute("DO $$ BEGIN EXECUTE format('GRANT TEMP ON DATABASE %I TO PUBLIC', current_database()); END $$")
        .await
        .unwrap();

    let err = check_role(test_db.db()).await.unwrap_err().to_string();

    assert!(err.contains("TEMP"), "{err}");
}

// --- 9.2 relations ---

#[tokio::test]
async fn table_in_public_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(&test_db, "CREATE TABLE public.cache (x int)")
        .await
        .unwrap();

    assert!(schema_violations(&test_db).await.contains("public.cache"));
}

#[tokio::test]
async fn materialized_view_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE MATERIALIZED VIEW m_files.stats AS SELECT 1 AS n",
    )
    .await
    .unwrap();

    assert!(schema_violations(&test_db).await.contains("m_files.stats"));
}

#[tokio::test]
async fn extension_objects_are_ignored() {
    let test_db = healthy().await.unwrap();
    // A relation outside core and m_* that belongs to an extension, as
    // pg_depend records it.
    as_admin(
        &test_db,
        "CREATE TABLE public.ext_state (x int); ALTER EXTENSION vector ADD TABLE public.ext_state",
    )
    .await
    .unwrap();

    check_schema(test_db.db()).await.unwrap();
}

// --- 9.3 policies ---

#[tokio::test]
async fn table_without_policy_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE TABLE m_files.bare (household_id uuid NOT NULL)",
    )
    .await
    .unwrap();

    assert!(schema_violations(&test_db).await.contains("m_files.bare"));
}

#[tokio::test]
async fn extra_permissive_policy_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE POLICY share_read ON m_files.items USING (true)",
    )
    .await
    .unwrap();

    let violations = schema_violations(&test_db).await;
    assert!(
        violations.contains("m_files.items") && violations.contains("share_read"),
        "{violations}"
    );
}

#[tokio::test]
async fn altered_helper_expression_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "ALTER POLICY stube_tenant_isolation ON m_files.items USING (household_id IS NOT NULL)",
    )
    .await
    .unwrap();

    let violations = schema_violations(&test_db).await;
    assert!(
        violations.contains("m_files.items") && violations.contains("stube_tenant_isolation"),
        "{violations}"
    );
}

#[tokio::test]
async fn module_table_without_household_id_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE TABLE m_files.settings (key text);
         ALTER TABLE m_files.settings ENABLE ROW LEVEL SECURITY;
         ALTER TABLE m_files.settings FORCE ROW LEVEL SECURITY;",
    )
    .await
    .unwrap();

    assert!(
        schema_violations(&test_db)
            .await
            .contains("m_files.settings")
    );
}

#[tokio::test]
async fn core_table_without_forced_rls_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE TABLE core.memberships (household_id uuid NOT NULL)",
    )
    .await
    .unwrap();

    assert!(
        schema_violations(&test_db)
            .await
            .contains("core.memberships")
    );
}

#[tokio::test]
async fn nullable_household_id_allowed_only_for_jobs_tables() {
    static JOBS: [Migration; 1] = [Migration {
        version: 1,
        name: "jobs",
        sql: "CREATE TABLE jobs (household_id uuid, id uuid NOT NULL);
              SELECT core.enable_tenant_isolation('jobs');
              SELECT core.enable_instance_scope('jobs', ARRAY['SELECT', 'UPDATE']);",
    }];
    static OTHER: [Migration; 1] = [Migration {
        version: 1,
        name: "other",
        sql: "CREATE TABLE queue (household_id uuid, id uuid NOT NULL);
              SELECT core.enable_tenant_isolation('queue');",
    }];
    let test_db = healthy().await.unwrap();

    migrate(test_db.db(), &[MigrationSource::core("jobs", &JOBS)])
        .await
        .unwrap();
    check_schema(test_db.db()).await.unwrap();
    migrate(test_db.db(), &[MigrationSource::core("other", &OTHER)])
        .await
        .unwrap();

    let violations = schema_violations(&test_db).await;
    assert!(violations.contains("core.queue"), "{violations}");
    assert!(!violations.contains("core.jobs"), "{violations}");
}

// --- 9.4 helpers ---

#[tokio::test]
async fn replaced_helper_body_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE OR REPLACE FUNCTION core.current_household() RETURNS uuid LANGUAGE sql STABLE PARALLEL SAFE
           AS $$ SELECT NULL::uuid $$",
    )
    .await
    .unwrap();

    assert!(
        schema_violations(&test_db)
            .await
            .contains("current_household")
    );
}

#[tokio::test]
async fn helper_overload_is_named() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE FUNCTION core.current_household(x int) RETURNS uuid LANGUAGE sql AS $$ SELECT NULL::uuid $$",
    )
    .await
    .unwrap();

    assert!(
        schema_violations(&test_db)
            .await
            .contains("current_household")
    );
}

#[tokio::test]
async fn server_program_role_is_refused() {
    let test_db = healthy().await.unwrap();
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(test_db.db().pool())
        .await
        .unwrap();
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    admin
        .execute(sqlx::AssertSqlSafe(format!(
            "GRANT pg_execute_server_program TO {role}"
        )))
        .await
        .unwrap();

    let err = check_role(test_db.db()).await.unwrap_err().to_string();

    assert!(err.contains("pg_execute_server_program"), "{err}");
}

#[tokio::test]
async fn extension_member_in_a_managed_schema_is_still_checked() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE TABLE m_files.leak (x int); ALTER EXTENSION vector ADD TABLE m_files.leak",
    )
    .await
    .unwrap();

    assert!(schema_violations(&test_db).await.contains("m_files.leak"));
}

#[tokio::test]
async fn household_self_policy_is_only_for_households() {
    let test_db = healthy().await.unwrap();
    as_admin(
        &test_db,
        "CREATE POLICY stube_household_self ON m_files.items FOR SELECT \
           USING (id = core.current_household())",
    )
    .await
    .unwrap();

    let violations = schema_violations(&test_db).await;
    assert!(
        violations.contains("m_files.items") && violations.contains("stube_household_self"),
        "{violations}"
    );
}

#[tokio::test]
async fn leftover_reference_schema_does_not_break_the_check() {
    let test_db = healthy().await.unwrap();
    as_admin(&test_db, "CREATE SCHEMA stube_invariant_reference")
        .await
        .unwrap();

    let violations = schema_violations(&test_db).await;

    assert!(!violations.contains("already exists"), "{violations}");
}
