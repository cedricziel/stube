//! Startup invariants (design D5): the database role cannot bypass row-level
//! security, and every relation is placed and protected as household
//! isolation needs.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::postgres::PgConnection;
use sqlx::{Connection, Executor};

use crate::{Db, DbError};

/// The `core` functions that write and evaluate isolation policies.
const HELPERS: &[&str] = &[
    "current_household",
    "in_instance_scope",
    "require_own_schema",
    "enable_tenant_isolation",
    "enable_instance_scope",
    "enable_household_self",
];

/// Core tables that may have a nullable `household_id`: instance-wide jobs,
/// and identity's grant tables, where it is the household a token is bound
/// to and NULL marks an `instance:admin` grant (identity design.md §3, §6),
/// and the web sessions holding such grants (client-architecture D16).
const NULLABLE_HOUSEHOLD_TABLES: &[&str] = &[
    "core.jobs",
    "core.job_schedules",
    "core.authorization_codes",
    "core.refresh_families",
    "core.device_authorizations",
    "core.web_sessions",
];

/// Roles whose members can run programs or touch files as the server's OS
/// user, outside any policy.
const SERVER_ACCESS_ROLES: &[&str] = &[
    "pg_execute_server_program",
    "pg_read_server_files",
    "pg_write_server_files",
];

/// A stable digest of a function: its language, source, signature (type
/// oids), security, volatility, parallel safety and settings. Unlike the
/// deparsed `pg_get_functiondef`, it does not change across PostgreSQL
/// versions. Must match the expression in `core/db` migration 1.
const HELPER_DIGEST: &str = "sha256(convert_to(concat_ws('|', l.lanname, p.prosrc, \
     p.proargtypes::text, p.prorettype::text, p.prosecdef::text, p.provolatile::text, \
     p.proparallel::text, coalesce(array_to_string(p.proconfig, ','), '')), 'UTF8'))";

/// The startup check failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InvariantError {
    /// A restore stopped before its last step.
    #[error(
        "a restore into this database did not finish. Start again with empty database and \
         data volumes"
    )]
    UnfinishedRestore,
    /// The database role can bypass household isolation.
    #[error(
        "the database role cannot be used: {}. Stube needs a role that is not a superuser, \
         has no BYPASSRLS or CREATEROLE, is in no server file or program role and cannot \
         create temporary tables, for example: CREATE ROLE stube LOGIN PASSWORD '…'; GRANT \
         CREATE ON DATABASE stube TO stube; REVOKE TEMP ON DATABASE stube FROM PUBLIC; (if the \
         role owns the database, also REVOKE TEMP ON DATABASE stube FROM stube;)",
        .0.join("; ")
    )]
    Role(Vec<String>),
    /// Relations, policies or helpers do not have the required shape.
    #[error("the database schema breaks household isolation:\n- {}", .0.join("\n- "))]
    Schema(Vec<String>),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for InvariantError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// Refuses a role that is, or is a member of, a superuser, `BYPASSRLS` or
/// `CREATEROLE` role or a server file or program role, or that has the
/// `TEMP` privilege on the database.
///
/// # Errors
///
/// [`InvariantError::Role`] naming each problem and the roles involved.
pub async fn check_role(db: &Db) -> Result<(), InvariantError> {
    let mut conn = db.pool().acquire().await?;
    let bypassing: Vec<String> = sqlx::query_scalar(
        "SELECT r.rolname::text FROM pg_roles r \
         WHERE (r.rolsuper OR r.rolbypassrls OR r.rolcreaterole OR r.rolname = ANY($1)) \
           AND pg_has_role(current_user, r.oid, 'MEMBER') \
         ORDER BY 1",
    )
    .bind(SERVER_ACCESS_ROLES)
    .fetch_all(&mut *conn)
    .await?;
    let temp: bool = sqlx::query_scalar(
        "SELECT has_database_privilege(current_user, current_database(), 'TEMP')",
    )
    .fetch_one(&mut *conn)
    .await?;
    let mut problems = Vec::new();
    if !bypassing.is_empty() {
        problems.push(format!(
            "it is, or is a member of, a superuser, BYPASSRLS, CREATEROLE or server \
             file or program role ({})",
            bypassing.join(", ")
        ));
    }
    if temp {
        problems.push("it has the TEMP privilege on the database".into());
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(InvariantError::Role(problems))
    }
}

/// A relation outside the system schemas, not owned by an extension.
#[derive(Debug)]
struct Relation {
    name: String,
    schema: String,
    kind: String,
    /// Row-level security is enabled and forced.
    protected: bool,
    /// The `household_id` column: `none`, `uuid not null`, `nullable` or
    /// `other` (not null, another type).
    household: String,
}

/// A permissive policy as `pg_policies` deparses it.
#[derive(Debug, PartialEq, Eq)]
struct Policy {
    table: String,
    name: String,
    cmd: String,
    qual: Option<String>,
    with_check: Option<String>,
}

/// Verifies relation placement and kinds, row-level security, the
/// `household_id` column, policy shape and the helper definitions; reports
/// every violation at once.
///
/// # Errors
///
/// [`InvariantError::Schema`] listing every violation.
pub async fn check_schema(db: &Db) -> Result<(), InvariantError> {
    let mut conn = db.pool().acquire().await?;
    let mut tx = conn.begin().await?;
    let violations = schema_violations(&mut tx).await;
    tx.rollback().await?;
    let violations = violations?;
    if violations.is_empty() {
        Ok(())
    } else {
        Err(InvariantError::Schema(violations))
    }
}

/// The empty schema that stands in the database while a restore is unfinished. A schema
/// and not a table: the schema check the restore itself runs refuses other relations.
pub const RESTORE_MARKER: &str = "stube_restore_incomplete";

/// Refuses a database that a restore has not finished: it may still accept the sync
/// states clients got before the restore, and its files may be missing.
///
/// # Errors
///
/// [`InvariantError::UnfinishedRestore`], or the database's error.
pub async fn check_restore_finished(db: &Db) -> Result<(), InvariantError> {
    let unfinished: bool = sqlx::query_scalar("SELECT to_regnamespace($1) IS NOT NULL")
        .bind(RESTORE_MARKER)
        .fetch_one(db.pool())
        .await?;
    if unfinished {
        return Err(InvariantError::UnfinishedRestore);
    }
    Ok(())
}

async fn schema_violations(conn: &mut PgConnection) -> Result<Vec<String>, InvariantError> {
    // Instance scope reads core.helper_digests; the search_path matches the
    // one core/db migration 1 ran with, so function definitions deparse the
    // same way.
    conn.execute(
        "SELECT set_config('stube.household_id', '', true), \
                set_config('stube.scope', 'instance', true), \
                set_config('search_path', 'core, public', true)",
    )
    .await?;
    let mut violations = Vec::new();
    let relations = relations(conn).await?;
    violations.extend(relations.iter().flat_map(relation_violations));
    violations.extend(helper_violations(conn).await?);
    violations.extend(policy_violations(conn, &relations).await?);
    violations.sort();
    Ok(violations)
}

type RelationRow = (String, String, String, bool, String);
type HelperRow = (String, bool, Vec<u8>, Option<Vec<u8>>);
type PolicyRow = (String, String, String, Option<String>, Option<String>);

impl From<PolicyRow> for Policy {
    fn from((table, name, cmd, qual, with_check): PolicyRow) -> Self {
        Self {
            table,
            name,
            cmd,
            qual,
            with_check,
        }
    }
}

async fn relations(conn: &mut PgConnection) -> Result<Vec<Relation>, InvariantError> {
    let rows: Vec<RelationRow> = sqlx::query_as(
        "SELECT c.relname::text AS name, n.nspname::text AS schema, c.relkind::text AS kind, \
                c.relrowsecurity AND c.relforcerowsecurity AS protected, \
                CASE WHEN a.attnum IS NULL THEN 'none' \
                     WHEN NOT a.attnotnull THEN 'nullable' \
                     WHEN a.atttypid = 'uuid'::regtype THEN 'uuid not null' \
                     ELSE 'other' END AS household \
         FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         LEFT JOIN pg_attribute a \
           ON a.attrelid = c.oid AND a.attname = 'household_id' AND NOT a.attisdropped \
         WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') \
           AND n.nspname NOT LIKE 'pg\\_%' \
           AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S', 'c') \
           AND NOT (n.nspname <> 'core' AND n.nspname NOT LIKE 'm\\_%' \
                    AND EXISTS (SELECT 1 FROM pg_depend d \
                                WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid \
                                  AND d.deptype = 'e')) \
         ORDER BY 2, 1",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, schema, kind, protected, household)| Relation {
            name,
            schema,
            kind,
            protected,
            household,
        })
        .collect())
}

fn relation_violations(relation: &Relation) -> Vec<String> {
    let name = format!("{}.{}", relation.schema, relation.name);
    let managed = relation.schema == "core" || relation.schema.starts_with("m_");
    let mut violations = Vec::new();
    if !managed {
        violations.push(format!("{name} is outside the core and module schemas"));
    }
    match relation.kind.as_str() {
        "m" => violations.push(format!(
            "{name} is a materialized view, which RLS cannot protect"
        )),
        "f" => violations.push(format!("{name} is a foreign table")),
        _ => {}
    }
    let table = matches!(relation.kind.as_str(), "r" | "p");
    if !managed || !table || name == "core.schema_migrations" {
        return violations;
    }
    if !relation.protected {
        violations.push(format!(
            "{name} does not enable and force row-level security"
        ));
    }
    if relation.schema.starts_with("m_") && relation.household != "uuid not null" {
        violations.push(format!(
            "{name} needs a `household_id uuid NOT NULL` column"
        ));
    }
    if relation.schema == "core"
        && relation.household == "nullable"
        && !NULLABLE_HOUSEHOLD_TABLES.contains(&name.as_str())
    {
        violations.push(format!("{name} has a nullable household_id"));
    }
    violations
}

async fn helper_violations(conn: &mut PgConnection) -> Result<Vec<String>, InvariantError> {
    let rows: Vec<HelperRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.proname::text, p.prosecdef, {HELPER_DIGEST}, d.digest \
         FROM pg_proc p \
         JOIN pg_language l ON l.oid = p.prolang \
         LEFT JOIN core.helper_digests d ON d.name = p.proname \
         WHERE p.pronamespace = 'core'::regnamespace AND p.proname = ANY($1)"
    )))
    .bind(HELPERS)
    .fetch_all(&mut *conn)
    .await?;
    let mut violations = Vec::new();
    for helper in HELPERS {
        let definitions: Vec<_> = rows.iter().filter(|r| r.0 == *helper).collect();
        match definitions.as_slice() {
            [] => violations.push(format!("helper core.{helper} is missing")),
            [(_, security_definer, digest, recorded)] => {
                if *security_definer {
                    violations.push(format!("helper core.{helper} is SECURITY DEFINER"));
                }
                if recorded.as_ref() != Some(digest) {
                    violations.push(format!("helper core.{helper} was replaced"));
                }
            }
            _ => violations.push(format!("helper core.{helper} is overloaded")),
        }
    }
    Ok(violations)
}

async fn policy_violations(
    conn: &mut PgConnection,
    relations: &[Relation],
) -> Result<Vec<String>, InvariantError> {
    let reference = reference_policies(conn).await?;
    let actual: Vec<PolicyRow> = sqlx::query_as(
        "SELECT schemaname || '.' || tablename AS table, policyname::text AS name, cmd, \
                qual, with_check \
         FROM pg_policies \
         WHERE permissive = 'PERMISSIVE' AND (schemaname = 'core' OR schemaname LIKE 'm\\_%')",
    )
    .fetch_all(&mut *conn)
    .await?;
    let actual: Vec<Policy> = actual.into_iter().map(Policy::from).collect();
    let mut violations = Vec::new();
    for policy in &actual {
        match reference.get(&policy.name) {
            None => violations.push(format!(
                "{} has policy {}, which the core helpers did not create",
                policy.table, policy.name
            )),
            Some(_)
                if policy.name == "stube_household_self" && policy.table != "core.households" =>
            {
                violations.push(format!(
                    "{} has policy {}, which only core.households may have",
                    policy.table, policy.name
                ));
            }
            Some(expected)
                if (&expected.cmd, &expected.qual, &expected.with_check)
                    != (&policy.cmd, &policy.qual, &policy.with_check) =>
            {
                violations.push(format!(
                    "{} has policy {} with an expression the core helpers did not write",
                    policy.table, policy.name
                ));
            }
            Some(_) => {}
        }
    }
    let isolated: BTreeSet<&str> = actual
        .iter()
        .filter(|p| p.name == "stube_tenant_isolation")
        .map(|p| p.table.as_str())
        .collect();
    for relation in relations {
        let name = format!("{}.{}", relation.schema, relation.name);
        if relation.schema.starts_with("m_")
            && matches!(relation.kind.as_str(), "r" | "p")
            && !isolated.contains(name.as_str())
        {
            violations.push(format!("{name} has no stube_tenant_isolation policy"));
        }
    }
    Ok(violations)
}

/// The policies the helpers write, deparsed by this server: built on a
/// scratch table in a schema unique to this run, which the caller's
/// rollback removes.
async fn reference_policies(
    conn: &mut PgConnection,
) -> Result<BTreeMap<String, Policy>, InvariantError> {
    let schema: String = sqlx::query_scalar(
        "SELECT 'stube_invariant_ref_' || pg_backend_pid() || '_' || txid_current()",
    )
    .fetch_one(&mut *conn)
    .await?;
    conn.execute(sqlx::AssertSqlSafe(format!(
        "CREATE SCHEMA {schema}; \
         SELECT set_config('search_path', '{schema}, core, public', true); \
         CREATE TABLE reference (household_id uuid NOT NULL, id uuid NOT NULL); \
         SELECT core.enable_tenant_isolation('reference'); \
         SELECT core.enable_instance_scope('reference', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']); \
         SELECT core.enable_household_self('reference'); \
         SELECT set_config('search_path', 'core, public', true);"
    )))
    .await?;
    let policies: Vec<PolicyRow> = sqlx::query_as(
        "SELECT tablename::text AS table, policyname::text AS name, cmd, qual, with_check \
         FROM pg_policies WHERE schemaname = $1",
    )
    .bind(&schema)
    .fetch_all(conn)
    .await?;
    Ok(policies
        .into_iter()
        .map(|row| {
            let policy = Policy::from(row);
            (policy.name.clone(), policy)
        })
        .collect())
}
