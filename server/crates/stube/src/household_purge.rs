//! Emptying a deleted household's rows (household-deletion design D3).

use std::collections::BTreeSet;

use stube_db::{Db, DbError, InstanceTx, ModuleTxSource};
use stube_identity::household::PURGE_AFTER_DAYS;
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx::{self, AssertSqlSafe, PgConnection};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};

/// Rows per transaction: a long write holds back the events of the whole server (#1355).
const BATCH: u64 = 1_000;
const MAX_PASSES: u32 = 10;
/// The job and transaction scope that purges a household.
pub const JOB: &str = "core.household-purge";

/// What a sweep deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Deleted {
    /// The rows deleted.
    pub rows: u64,
    /// The tables that had rows deleted.
    pub tables: usize,
}

/// Why starting or running a purge failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PurgeError {
    /// The database failed outside a table.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The household does not exist or is not deleted.
    #[error("the household does not exist or is not deleted")]
    NotDeleted,
    /// The purge of its data has not started.
    #[error("the purge of the household has not started")]
    NotStarted,
    /// Deleting the table's rows failed.
    #[error("deleting rows of {table} failed: {reason}")]
    Table {
        /// The table.
        table: String,
        /// The cause, without any value of a row.
        reason: String,
    },
    /// Rows of the household are still there after the last pass.
    #[error("rows of the household are left in {table}")]
    Left {
        /// The table.
        table: String,
    },
}

impl From<sqlx::Error> for PurgeError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// A table with a `household_id`.
struct Table {
    name: String,
    quoted: String,
    /// Whether its policies let instance scope select and delete.
    instance: bool,
}

/// The deleted households whose data is due for deletion, oldest first.
///
/// # Errors
///
/// [`PurgeError::Db`] when the database fails.
pub async fn due(db: &Db) -> Result<Vec<HouseholdId>, PurgeError> {
    let mut tx = db.instance_tx().await?;
    let rows = sqlx::query_scalar(
        "SELECT id FROM core.households WHERE deleted_at IS NOT NULL \
         AND (purge_started_at IS NOT NULL OR greatest(deleted_at, tracked_since) <= \
              now() - make_interval(days => $1)) \
         ORDER BY greatest(deleted_at, tracked_since), id",
    )
    .bind(PURGE_AFTER_DAYS)
    .fetch_all(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(rows)
}

/// Marks `household` as being purged, so it can no longer be restored. Only a
/// deleted household whose 30 days are over, or one whose purge started, is marked.
///
/// # Errors
///
/// [`PurgeError::NotDeleted`] unless the household exists, is deleted and is due, or
/// [`PurgeError::Db`] when the database fails.
pub async fn start(db: &Db, household: HouseholdId) -> Result<(), PurgeError> {
    let mut tx = db.instance_tx().await?;
    let marked = sqlx::query(
        "UPDATE core.households SET purge_started_at = coalesce(purge_started_at, now()) \
         WHERE id = $1 AND deleted_at IS NOT NULL \
           AND (purge_started_at IS NOT NULL OR greatest(deleted_at, tracked_since) <= \
                now() - make_interval(days => $2))",
    )
    .bind(household)
    .bind(PURGE_AFTER_DAYS)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    if marked.rows_affected() == 0 {
        return Err(PurgeError::NotDeleted);
    }
    Ok(())
}

/// Deletes every row of `household` from the tables with a `household_id` in the
/// schemas `core` and `m_*`, whether their module is installed or not. Repeats until
/// nothing is left, because deleting some rows writes others through triggers.
///
/// # Errors
///
/// [`PurgeError::NotStarted`] before [`start`], [`PurgeError::Left`] when rows are still
/// there after the last pass, or the first failure.
pub async fn delete_rows(db: &Db, household: HouseholdId) -> Result<Deleted, PurgeError> {
    require_started(db, household).await?;
    let groups = delete_order(tables(db).await?, &references(db).await?);
    let mut touched = BTreeSet::new();
    let mut rows = 0;
    let mut pass = 1;
    loop {
        for group in &groups {
            let deleted = delete_group(db, household, group).await?;
            if deleted > 0 {
                rows += deleted;
                touched.extend(group.tables.iter().map(|table| &table.name));
            }
        }
        match first_left(db, household, &groups).await? {
            None => break,
            Some(table) if pass == MAX_PASSES => return Err(PurgeError::Left { table }),
            Some(_) => pass += 1,
        }
    }
    Ok(Deleted {
        rows,
        tables: touched.len(),
    })
}

/// Deletes the row of `household` itself, after everything that refers to it.
///
/// # Errors
///
/// [`PurgeError::NotStarted`] before [`start`], or [`PurgeError::Table`] while rows
/// still refer to it.
pub async fn delete_household_row(db: &Db, household: HouseholdId) -> Result<(), PurgeError> {
    require_started(db, household).await?;
    let mut tx = db.instance_tx().await?;
    sqlx::query("DELETE FROM core.households WHERE id = $1 AND purge_started_at IS NOT NULL")
        .bind(household)
        .execute(tx.conn())
        .await
        .map_err(|error| failed("core.households", &error))?;
    tx.commit().await?;
    Ok(())
}

async fn require_started(db: &Db, household: HouseholdId) -> Result<(), PurgeError> {
    let mut tx = db.instance_tx().await?;
    let started: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.households \
           WHERE id = $1 AND deleted_at IS NOT NULL AND purge_started_at IS NOT NULL)",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await?;
    tx.commit().await?;
    if started {
        Ok(())
    } else {
        Err(PurgeError::NotStarted)
    }
}

async fn tables(db: &Db) -> Result<Vec<Table>, PurgeError> {
    let rows: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT n.nspname || '.' || c.relname, format('%I.%I', n.nspname, c.relname), \
                (SELECT count(*) = 2 FROM pg_policy p WHERE p.polrelid = c.oid \
                   AND p.polname IN ('stube_instance_select', 'stube_instance_delete')) \
         FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_attribute a ON a.attrelid = c.oid \
           AND a.attname = 'household_id' AND NOT a.attisdropped \
         WHERE c.relkind IN ('r', 'p') AND NOT c.relispartition \
           AND (n.nspname = 'core' OR n.nspname LIKE 'm\\_%') \
         ORDER BY 1",
    )
    .fetch_all(db.pool())
    .await?;
    let table = |(name, quoted, instance)| Table {
        name,
        quoted,
        instance,
    };
    Ok(rows.into_iter().map(table).collect())
}

/// Every foreign key as the referring and the referred table.
async fn references(db: &Db) -> Result<Vec<(String, String)>, PurgeError> {
    Ok(sqlx::query_as(
        "SELECT cn.nspname || '.' || child.relname, pn.nspname || '.' || parent.relname \
         FROM pg_constraint con \
         JOIN pg_class child ON child.oid = con.conrelid \
         JOIN pg_namespace cn ON cn.oid = child.relnamespace \
         JOIN pg_class parent ON parent.oid = con.confrelid \
         JOIN pg_namespace pn ON pn.oid = parent.relnamespace \
         WHERE con.contype = 'f'",
    )
    .fetch_all(db.pool())
    .await?)
}

/// Tables to empty at the same time.
struct Group {
    tables: Vec<Table>,
    /// Whether rows may go in batches. Rows that refer to each other go in one statement.
    batched: bool,
}

/// The tables with those that refer to others first. Tables that refer to each other in
/// a circle, and those that only the circle refers to, form one last group.
fn delete_order(mut left: Vec<Table>, references: &[(String, String)]) -> Vec<Group> {
    let refers = |child: &Table, parent: &Table| {
        references
            .iter()
            .any(|(from, to)| *from == child.name && *to == parent.name)
    };
    let mut groups = Vec::new();
    while !left.is_empty() {
        let free = left.iter().position(|table| {
            !left
                .iter()
                .any(|other| other.name != table.name && refers(other, table))
        });
        let tables = match free {
            Some(index) => vec![left.remove(index)],
            None => std::mem::take(&mut left),
        };
        let batched = matches!(tables.as_slice(), [only] if !refers(only, only));
        groups.push(Group { tables, batched });
    }
    groups
}

/// A transaction in the scope that a table's policies let delete.
enum Scoped {
    Instance(InstanceTx),
    Household(HouseholdTx),
}

impl Scoped {
    async fn begin(db: &Db, household: HouseholdId, instance: bool) -> Result<Self, String> {
        let mut tx = if instance {
            Self::Instance(db.instance_tx().await.map_err(|error| error.to_string())?)
        } else {
            let source = ModuleTxSource::core(db.clone());
            let tx = source.begin(&TxScope::for_job(household, JOB)).await;
            Self::Household(tx.map_err(|problem| problem.type_uri().to_owned())?)
        };
        // Rows that go in one statement can take longer than the pool's 30 s.
        sqlx::query("SET LOCAL statement_timeout = '10min'")
            .execute(tx.conn())
            .await
            .map_err(|error| reason(&error))?;
        Ok(tx)
    }

    fn conn(&mut self) -> &mut PgConnection {
        match self {
            Self::Instance(tx) => tx.conn(),
            Self::Household(tx) => tx.conn(),
        }
    }

    async fn commit(self) -> Result<(), String> {
        match self {
            Self::Instance(tx) => tx.commit().await.map_err(|error| error.to_string()),
            Self::Household(tx) => {
                let done = tx.commit().await;
                done.map_err(|problem| problem.type_uri().to_owned())
            }
        }
    }
}

async fn delete_group(db: &Db, household: HouseholdId, group: &Group) -> Result<u64, PurgeError> {
    let names: Vec<&str> = group.tables.iter().map(|t| t.name.as_str()).collect();
    let names = names.join(", ");
    let failed_scope = |reason| PurgeError::Table {
        table: names.clone(),
        reason,
    };
    let instance = group.tables.iter().all(|table| table.instance);
    let sql = delete_sql(group);
    let mut total = 0;
    loop {
        let mut tx = Scoped::begin(db, household, instance)
            .await
            .map_err(failed_scope)?;
        let rows: i64 = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
            .bind(household)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| failed(&names, &error))?;
        tx.commit().await.map_err(failed_scope)?;
        let rows = rows.unsigned_abs();
        total += rows;
        if !group.batched || rows < BATCH {
            return Ok(total);
        }
    }
}

/// One statement that deletes the group's rows, or a batch of them, and counts them.
fn delete_sql(group: &Group) -> String {
    let mut deletes = Vec::new();
    let mut counts = Vec::new();
    for (index, Table { quoted, .. }) in group.tables.iter().enumerate() {
        // A `ctid` can occur in several partitions, but every match is the household's.
        let batch = if group.batched {
            format!(
                " AND ctid = ANY (ARRAY(SELECT ctid FROM {quoted} \
                 WHERE household_id = $1 LIMIT {BATCH}))"
            )
        } else {
            String::new()
        };
        deletes.push(format!(
            "d{index} AS (DELETE FROM {quoted} WHERE household_id = $1{batch} RETURNING 1)"
        ));
        counts.push(format!("(SELECT count(*) FROM d{index})"));
    }
    format!("WITH {} SELECT {}", deletes.join(", "), counts.join(" + "))
}

async fn first_left(
    db: &Db,
    household: HouseholdId,
    groups: &[Group],
) -> Result<Option<String>, PurgeError> {
    for instance in [true, false] {
        let scope = |reason| PurgeError::Table {
            table: "the household".to_owned(),
            reason,
        };
        let mut tx = Scoped::begin(db, household, instance)
            .await
            .map_err(scope)?;
        let tables = groups.iter().flat_map(|group| &group.tables);
        for table in tables.filter(|table| table.instance == instance) {
            let left: bool = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT EXISTS (SELECT 1 FROM {} WHERE household_id = $1)",
                table.quoted
            )))
            .bind(household)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| failed(&table.name, &error))?;
            if left {
                return Ok(Some(table.name.clone()));
            }
        }
        tx.commit().await.map_err(scope)?;
    }
    Ok(None)
}

fn failed(table: &str, error: &sqlx::Error) -> PurgeError {
    PurgeError::Table {
        table: table.to_owned(),
        reason: reason(error),
    }
}

/// The cause for the log. A database's message can quote a row, so only its code and
/// constraint are named.
fn reason(error: &sqlx::Error) -> String {
    match error.as_database_error() {
        Some(error) => format!(
            "SQLSTATE {} {}",
            error.code().unwrap_or_default(),
            error.constraint().unwrap_or_default()
        )
        .trim_end()
        .to_owned(),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(tables: &[&str], references: &[(&str, &str)]) -> Vec<(String, bool)> {
        let table = |name: &&str| Table {
            name: (*name).to_owned(),
            quoted: (*name).to_owned(),
            instance: false,
        };
        let references: Vec<(String, String)> = references
            .iter()
            .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
            .collect();
        delete_order(tables.iter().map(table).collect(), &references)
            .into_iter()
            .map(|group| {
                let names: Vec<String> = group.tables.into_iter().map(|t| t.name).collect();
                (names.join(" "), group.batched)
            })
            .collect()
    }

    #[test]
    fn tables_that_refer_to_others_come_first() {
        let order = order(
            &["albums", "artists", "tracks"],
            &[("tracks", "albums"), ("albums", "artists")],
        );
        let expected = ["tracks", "albums", "artists"].map(|name| (name.to_owned(), true));
        assert_eq!(order, expected);
    }

    #[test]
    fn rows_that_refer_to_each_other_go_in_one_statement() {
        let order = order(
            &["a", "b", "leaf", "nodes"],
            &[("a", "b"), ("b", "a"), ("leaf", "a"), ("nodes", "nodes")],
        );
        let expected = [("leaf", true), ("nodes", false), ("a b", false)];
        assert_eq!(order, expected.map(|(name, b)| (name.to_owned(), b)));
    }
}
