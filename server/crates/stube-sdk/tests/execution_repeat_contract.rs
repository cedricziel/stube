//! The module contract addition for repeating an approved execution refuses on legacy
//! implementations and leaves the `wasm-module` world alone.

#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

use stube_db::{ModuleTxSource, households::Households, testing::TestDb};
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs, ScheduleId, ScheduleRequest};
use stube_sdk::{BoxFuture, HouseholdTx, Problem, TxScope, TxSource};
use wit_parser::{Function, InterfaceId, PackageId, Resolve, Type, TypeDefKind};

#[derive(Debug, Default)]
struct LegacyJobs;

impl Jobs for LegacyJobs {
    fn enqueue<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        Box::pin(async { Ok(JobId::new()) })
    }

    fn cancel<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _id: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }

    fn upsert_schedule<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _req: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async { Ok(ScheduleId::new()) })
    }

    fn delete_schedule<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _name: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

type Outcome = Result<(), Box<dyn std::error::Error + Send + Sync>>;

#[tokio::test]
async fn execution_state_and_repeat_defaults_refuse() -> Outcome {
    let db = TestDb::migrated().await?;
    let home = Households::new(db.db().clone()).create("Home").await?.id;
    let scope = TxScope::for_event(home, "execution-repeat");
    let source = ModuleTxSource::core(db.db().clone());
    let short = |problem: Problem| problem.type_uri().to_owned();
    let mut tx = source.begin(&scope).await.map_err(short)?;
    assert!(
        sqlx::query("SELECT 1 / 0")
            .execute(tx.conn())
            .await
            .is_err(),
        "the transaction must be aborted before the calls"
    );
    let jobs = LegacyJobs;
    assert_eq!(
        jobs.execution_states(&mut tx, &[JobId::new()]).await,
        Err(JobError::Forbidden)
    );
    assert_eq!(
        jobs.repeat_execution(&mut tx, JobId::new()).await,
        Err(JobError::Forbidden)
    );
    Ok(())
}

fn canonical(resolve: &Resolve, ty: Type) -> Option<wit_parser::TypeId> {
    let mut ty = ty;
    for _ in 0..8 {
        let Type::Id(id) = ty else { return None };
        match &resolve.types[id].kind {
            TypeDefKind::Type(next) => ty = *next,
            _ => return Some(id),
        }
    }
    None
}

fn resolve_wit() -> (Resolve, PackageId) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("wit");
    let mut resolve = Resolve::default();
    let (package, _) = resolve.push_dir(&folder).unwrap();
    (resolve, package)
}

fn interface<'a>(
    resolve: &'a Resolve,
    package: PackageId,
    name: &str,
) -> (InterfaceId, &'a wit_parser::Interface) {
    let found = resolve.packages[package]
        .interfaces
        .values()
        .copied()
        .find(|id| resolve.interfaces[*id].name.as_deref() == Some(name))
        .unwrap();
    (found, &resolve.interfaces[found])
}

fn function(resolve: &Resolve, package: PackageId, name: &str) -> Function {
    let suffix = format!(".{name}");
    resolve.packages[package]
        .interfaces
        .values()
        .flat_map(|id| resolve.interfaces[*id].functions.values())
        .find(|f| f.name == name || f.name.ends_with(&suffix))
        .cloned()
        .unwrap()
}

#[test]
fn execution_repeat_wit_round_trips() {
    assert!(stube_sdk::MODULE_CONTRACT_VERSION >= semver::Version::new(1, 67, 0));
    let (resolve, package) = resolve_wit();
    let (_, authority) = interface(&resolve, package, "workflow-authority");
    let state = canonical(&resolve, Type::Id(authority.types["execution-state"])).unwrap();
    let TypeDefKind::Enum(cases) = &resolve.types[state].kind else {
        panic!("execution-state must be an enum");
    };
    assert_eq!(
        cases
            .cases
            .iter()
            .map(|case| case.name.as_str())
            .collect::<Vec<_>>(),
        ["waiting", "running", "ended"]
    );

    let states = function(&resolve, package, "execution-states");
    assert_eq!(states.params.len(), 2);
    assert_eq!(states.params[0].name, "tx");
    assert_eq!(states.params[1].name, "jobs");
    let Type::Id(list) = states.params[1].ty else {
        panic!("jobs must be a list");
    };
    let TypeDefKind::List(item) = &resolve.types[list].kind else {
        panic!("jobs must be a list");
    };
    assert_eq!(*item, Type::String);
    let Type::Id(result) = states.result.as_ref().unwrap() else {
        panic!("execution-states must return a result");
    };
    let TypeDefKind::Result(result) = &resolve.types[*result].kind else {
        panic!("execution-states must return a result");
    };
    let Some(Type::Id(ok)) = result.ok else {
        panic!("execution-states must return states");
    };
    let TypeDefKind::List(ok_item) = &resolve.types[ok].kind else {
        panic!("execution-states must return a list");
    };
    assert_eq!(
        canonical(&resolve, *ok_item),
        canonical(&resolve, Type::Id(state))
    );
    let (_, records) = interface(&resolve, package, "records");
    assert_eq!(
        result.err.and_then(|ty| canonical(&resolve, ty)),
        canonical(&resolve, Type::Id(records.types["problem"]))
    );

    let repeat = function(&resolve, package, "repeat-execution");
    assert_eq!(repeat.params.len(), 2);
    assert_eq!(repeat.params[0].name, "tx");
    assert_eq!(repeat.params[1].name, "job");
    assert_eq!(repeat.params[1].ty, Type::String);
    let Type::Id(result) = repeat.result.as_ref().unwrap() else {
        panic!("repeat-execution must return a result");
    };
    let TypeDefKind::Result(result) = &resolve.types[*result].kind else {
        panic!("repeat-execution must return a result");
    };
    assert!(result.ok.is_none());
    assert_eq!(
        result.err.and_then(|ty| canonical(&resolve, ty)),
        canonical(&resolve, Type::Id(records.types["problem"]))
    );
}

#[test]
fn workflow_authority_stays_out_of_the_wasm_module_world() {
    let (resolve, package) = resolve_wit();
    let world = &resolve.worlds[resolve.packages[package].worlds["wasm-module"]];
    let names: Vec<String> = world
        .imports
        .keys()
        .chain(world.exports.keys())
        .map(|key| resolve.name_world_key(key))
        .collect();
    assert!(
        names
            .iter()
            .all(|name| !name.contains("workflow-authority")),
        "{names:?}"
    );
}
