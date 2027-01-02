//! Removing one household's data of one module (core-foundation design D14, R51): the
//! [`PurgeHook`] a module may contribute, and the [`default_purge`] that runs without one.

use std::collections::BTreeSet;

use crate::contributions::{AllContributions, Contribution, ContributionError, into_result};
use crate::{
    BoxFuture, Capability, ContributionValidator, CoreProblem, HouseholdTx, ModuleCtx, Problem,
};

/// Replaces the [`default_purge`] of the contributing module.
///
/// The core runs it for a module that is off for the household, then deletes that
/// household's settings of the module in the same transaction. It also runs it before it
/// deletes the data of a whole household, 30 days after the household was deleted.
pub trait PurgeHook: Send + Sync {
    /// Removes the data the module holds for `tx`'s household, writing through `tx`.
    ///
    /// The transaction can still roll back, and the purge then runs again, so effects
    /// outside the database must be repeatable.
    ///
    /// # Errors
    ///
    /// Any failure rolls the whole purge back.
    fn purge<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        tx: &'a mut HouseholdTx,
    ) -> BoxFuture<'a, Result<(), Problem>>;
}

impl Contribution for Box<dyn PurgeHook> {
    const KIND: &'static str = "purge-hook";

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Db)
    }
}

/// Refuses a module with two purge hooks.
#[derive(Debug)]
pub struct PurgeHookValidator;

impl ContributionValidator for PurgeHookValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut seen = BTreeSet::new();
        let errors = all
            .get::<Box<dyn PurgeHook>>()
            .filter(|(module, _)| !seen.insert(*module))
            .map(|(module, _)| ContributionError {
                modules: vec![module],
                kind: "purge-hook",
                item: module.to_owned(),
                reason: "contributed more than once".to_owned(),
            })
            .collect();
        into_result(errors)
    }
}

/// Deletes the rows of `tx`'s household from every table of `module`'s schema, tables
/// that reference others first. Tables without a `household_id` column hold no
/// household's data and are left alone. Nothing of the household may be left afterwards,
/// whatever the module's delete triggers write.
///
/// Row-level security already limits `tx` to its household; the deletes name it too, so
/// a table a module forgot to isolate keeps the other households' rows.
///
/// # Errors
///
/// `internal` when the database refuses a delete or a row of the household survives;
/// `tx` must then roll back.
pub async fn default_purge(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    let schema = format!("m_{}", module.replace('-', "_"));
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.relname::text, format('%I.%I', n.nspname, c.relname) \
         FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_attribute a ON a.attrelid = c.oid \
           AND a.attname = 'household_id' AND NOT a.attisdropped \
         WHERE n.nspname = $1 AND c.relkind IN ('r', 'p') AND NOT c.relispartition \
         ORDER BY c.relname",
    )
    .bind(&schema)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    let references: Vec<(String, String)> = sqlx::query_as(
        "SELECT child.relname::text, parent.relname::text \
         FROM pg_constraint con \
         JOIN pg_class child ON child.oid = con.conrelid \
         JOIN pg_class parent ON parent.oid = con.confrelid \
         JOIN pg_namespace n ON n.oid = child.relnamespace \
         WHERE con.contype = 'f' AND n.nspname = $1 AND parent.relnamespace = n.oid",
    )
    .bind(&schema)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;

    let names: Vec<&str> = tables.iter().map(|(name, _)| name.as_str()).collect();
    let references: Vec<(&str, &str)> = references
        .iter()
        .map(|(child, parent)| (child.as_str(), parent.as_str()))
        .collect();
    let statements: Vec<String> = delete_order(&names, &references)
        .into_iter()
        .map(|step| {
            let deletes: Vec<String> = tables
                .iter()
                .filter(|(name, _)| step.contains(&name.as_str()))
                .enumerate()
                .map(|(i, (_, table))| {
                    format!("d{i} AS (DELETE FROM {table} WHERE household_id = $1)")
                })
                .collect();
            format!("WITH {} SELECT 1", deletes.join(", "))
        })
        .collect();
    // Twice: a delete trigger may write rows into a table that was already emptied.
    delete_household(tx, &statements).await?;
    // A deferred trigger would otherwise write at commit, after the check below. This
    // runs the pending ones now, and those of the second pass at once.
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(tx.conn())
        .await
        .map_err(internal)?;
    delete_household(tx, &statements).await?;
    require_empty(tx, &tables).await
}

/// Runs each of `statements`, the delete steps of [`default_purge`], for `tx`'s household.
async fn delete_household(tx: &mut HouseholdTx, statements: &[String]) -> Result<(), Problem> {
    let household = tx.household();
    for statement in statements {
        // Only quoted catalog names are spliced in.
        sqlx::query(sqlx::AssertSqlSafe(statement.as_str()))
            .bind(household)
            .execute(tx.conn())
            .await
            .map_err(internal)?;
    }
    Ok(())
}

/// Fails when one of `tables`, as `(name, quoted name)`, still holds a row of `tx`'s
/// household: the purge must not be reported as done then.
async fn require_empty(tx: &mut HouseholdTx, tables: &[(String, String)]) -> Result<(), Problem> {
    let household = tx.household();
    for (name, table) in tables {
        // Only quoted catalog names are spliced in.
        let left: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {table} WHERE household_id = $1)"
        )))
        .bind(household)
        .fetch_one(tx.conn())
        .await
        .map_err(internal)?;
        if left {
            tracing::error!(table = %name, "module data is left after the purge");
            return Err(Problem::core(CoreProblem::Internal));
        }
    }
    Ok(())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    crate::database::note(&error);
    tracing::error!(%error, "module data purge failed");
    Problem::core(CoreProblem::Internal)
}

/// The tables in the order to delete them: one that references another comes before it.
/// Tables that reference each other in a circle share a step.
fn delete_order<'a>(tables: &[&'a str], references: &[(&str, &str)]) -> Vec<Vec<&'a str>> {
    let mut left = tables.to_vec();
    let mut steps = Vec::new();
    while !left.is_empty() {
        let next = left.iter().position(|table| {
            !references
                .iter()
                .any(|(child, parent)| parent == table && child != table && left.contains(child))
        });
        match next {
            Some(index) => steps.push(vec![left.remove(index)]),
            None => steps.push(std::mem::take(&mut left)),
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Contributions, Manifest, Module, ModuleError, ModulesConfig, Registry, Validators,
    };

    #[test]
    fn referencing_tables_are_deleted_first() {
        let order = delete_order(
            &["albums", "artists", "tracks"],
            &[("tracks", "albums"), ("albums", "artists")],
        );
        assert_eq!(order, [vec!["tracks"], vec!["albums"], vec!["artists"]]);
    }

    #[test]
    fn a_table_referencing_itself_is_not_a_circle() {
        let order = delete_order(&["notebooks", "notes"], &[("notes", "notes")]);
        assert_eq!(order, [vec!["notebooks"], vec!["notes"]]);
    }

    #[test]
    fn tables_in_a_circle_are_deleted_in_one_step() {
        let order = delete_order(
            &["a", "b", "leaf"],
            &[("a", "b"), ("b", "a"), ("leaf", "a")],
        );
        assert_eq!(order, [vec!["leaf"], vec!["a", "b"]]);
    }

    struct Hook;

    impl PurgeHook for Hook {
        fn purge<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct TwoHooks;

    impl Module for TwoHooks {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "1.0.0")
                .contract("^1")
                .capabilities(&[Capability::Db])
        }

        fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
            for _ in 0..2 {
                let hook: Box<dyn PurgeHook> = Box::new(Hook);
                contributions.add(hook);
            }
            Ok(())
        }
    }

    #[test]
    fn a_disabled_modules_hook_is_still_found() {
        let mut registry = Registry::default();
        registry.register(Box::new(TwoHooks)).unwrap();

        assert!(registry.contributes::<Box<dyn PurgeHook>>("notes"));
        assert!(!registry.contributes::<Box<dyn crate::Exporter>>("notes"));
        assert!(!registry.contributes::<Box<dyn PurgeHook>>("files"));
    }

    #[test]
    fn second_purge_hook_of_a_module_is_refused() {
        let mut registry = Registry::default();
        registry.provide(Capability::Db);
        registry.register(Box::new(TwoHooks)).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();

        let errors = crate::contributions::collect(&order, &Validators::new()).unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "purge-hook");
    }
}
