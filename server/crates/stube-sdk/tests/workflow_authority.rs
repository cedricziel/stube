//! Cross-module comparison authority (household-workflows task 12c2a.1).
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

use std::sync::Arc;

use stube_db::{ModuleTxSource, households::Households, testing::TestDb};
use stube_sdk::ctx::{CapabilityError, ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::events::{DeliveryTx, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs};
use stube_sdk::records::{
    ComparisonApproval, ComparisonApprovals, ComparisonCheck, ComparisonSource,
};
use stube_sdk::{
    BoxFuture, Capability, CoreProblem, GlobalId, HouseholdId, HouseholdTx, Jti, Manifest,
    Principal, PrincipalKind, Problem, Scopes, TxScope, TxSource,
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};
use wit_parser::{Function, Handle, PackageId, Resolve, Type, TypeDefKind, TypeId};

type EnqueueMatchedFn = for<'a> fn(
    &'a dyn Jobs,
    &'a mut DeliveryTx,
    &'a RecordMatch,
    EnqueueRequest,
) -> BoxFuture<'a, Result<JobId, JobError>>;

type ConfirmComparisonFn = for<'a> fn(
    &'a dyn ComparisonApprovals,
    &'a Principal,
    &'a mut HouseholdTx,
    ComparisonApproval,
) -> BoxFuture<'a, Result<(), Problem>>;

type CheckComparisonFn = for<'a> fn(
    &'a dyn ComparisonApprovals,
    &'a Principal,
    &'a mut HouseholdTx,
    &'a ComparisonCheck,
) -> BoxFuture<'a, Result<(), Problem>>;

type BindComparisonFn = for<'a> fn(
    &'a dyn ComparisonApprovals,
    &'a Principal,
    &'a mut HouseholdTx,
    &'a ComparisonSource,
    uuid::Uuid,
    i64,
    &'a str,
) -> BoxFuture<'a, Result<(), Problem>>;

type DisableComparisonFn = for<'a> fn(
    &'a dyn ComparisonApprovals,
    &'a Principal,
    &'a mut HouseholdTx,
    uuid::Uuid,
    i64,
    &'a str,
) -> BoxFuture<'a, Result<(), Problem>>;

fn global(module: &str, ty: &str) -> GlobalId {
    GlobalId::from_parts(module, ty, uuid::Uuid::now_v7()).unwrap()
}

fn legacy_context(manifest: &Manifest) -> ModuleCtx {
    ModuleCtxBuilder::new(
        manifest,
        serde_json::Value::Null,
        ModuleMetrics::new("workflows", Arc::new(SharedMetrics::default())),
    )
    .service::<()>(Capability::RecordComparisons, Arc::new(()))
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .unwrap()
}

#[test]
fn matched_enqueue_requires_host_receipt() {
    let _: EnqueueMatchedFn =
        |jobs, delivery, matched, req| jobs.enqueue_matched(delivery, matched, req);
    assert_eq!(JobError::Forbidden.to_string(), "forbidden");

    let (binding, row) = (uuid::Uuid::now_v7(), global("records", "row"));
    let first = RecordMatch::mint(binding, 7, row.clone(), 3);
    let clone = first.clone();
    let separate = RecordMatch::mint(binding, 7, row.clone(), 3);
    assert_eq!(first, separate, "existing structural equality is preserved");
    assert_eq!(first, clone);
    assert!(first.same_mint(&clone), "a clone keeps its host mint");
    assert!(
        !first.same_mint(&separate),
        "another delivery's match differs"
    );
    let debug = format!("{first:?}");
    assert!(!debug.contains(&binding.to_string()) && !debug.contains(&row.to_string()));
}

#[test]
fn match_origin_is_private_and_clone_bound() {
    let (binding, row, household, event, approval) = (
        uuid::Uuid::now_v7(),
        global("records", "row"),
        HouseholdId::new(),
        uuid::Uuid::now_v7(),
        uuid::Uuid::now_v7(),
    );
    let subscriber = "workflows.secret-consumer";
    let first = RecordMatch::mint_with_origin(
        binding,
        7,
        row.clone(),
        3,
        (household, event, subscriber, Some(approval)),
    );
    let clone = first.clone();
    let separate = RecordMatch::mint_with_origin(
        binding,
        7,
        row.clone(),
        3,
        (household, event, subscriber, Some(approval)),
    );
    assert_eq!(
        first, separate,
        "structural equality ignores the private mint"
    );
    assert_eq!(first, clone);
    assert_eq!(clone.origin(), first.origin());
    assert!(first.same_mint(&clone), "a clone keeps its host mint");
    assert!(
        !first.same_mint(&separate),
        "an independently minted equal match must not share identity"
    );
    assert_eq!(
        first.origin(),
        Some((household, event, subscriber, Some(approval)))
    );
    assert_eq!(
        separate.origin(),
        Some((household, event, subscriber, Some(approval)))
    );

    let unapproved = RecordMatch::mint_with_origin(
        binding,
        7,
        row.clone(),
        3,
        (household, event, subscriber, None),
    );
    assert_eq!(
        first, unapproved,
        "structural equality ignores private origin metadata"
    );
    assert_eq!(
        unapproved.origin(),
        Some((household, event, subscriber, None)),
        "an unapproved crossing keeps its observation origin without authority"
    );
    let legacy = RecordMatch::mint(binding, 7, row.clone(), 3);
    assert_eq!(legacy.origin(), None, "legacy mint has no private origin");

    let debug = format!("{first:?}");
    let hidden = [
        binding.to_string(),
        row.to_string(),
        household.to_string(),
        household.uuid().to_string(),
        event.to_string(),
        approval.to_string(),
        subscriber.to_owned(),
    ];
    for value in hidden {
        assert!(!debug.contains(&value), "{debug} leaked {value}");
    }
}

struct ConfirmOnly;

impl ComparisonApprovals for ConfirmOnly {
    fn confirm<'a>(
        &'a self,
        _actor: &'a Principal,
        _tx: &'a mut HouseholdTx,
        _approval: ComparisonApproval,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Ok(()) })
    }
}

type Outcome = Result<(), Box<dyn std::error::Error + Send + Sync>>;

#[tokio::test]
async fn comparison_management_defaults_closed() -> Outcome {
    let _: ConfirmComparisonFn =
        |approvals, actor, tx, approval| approvals.confirm(actor, tx, approval);
    let _: CheckComparisonFn = |approvals, actor, tx, check| approvals.check(actor, tx, check);
    let _: BindComparisonFn = |approvals, actor, tx, source, binding, generation, consumer| {
        approvals.bind(actor, tx, source, binding, generation, consumer)
    };
    let _: DisableComparisonFn = |approvals, actor, tx, binding, generation, consumer| {
        approvals.disable(actor, tx, binding, generation, consumer)
    };

    let db = TestDb::migrated().await?;
    let home = Households::new(db.db().clone()).create("Home").await?.id;
    let scope = TxScope::for_event(home, "comparison-management");
    let source = ModuleTxSource::core(db.db().clone());
    let short = |problem: Problem| problem.type_uri().to_owned();
    let mut tx = source.begin(&scope).await.map_err(short)?;
    let actor = Principal::mint(PrincipalKind::User, Jti::new("session"), Scopes::default())
        .with_household_id(home);
    let check = ComparisonCheck {
        source: ComparisonSource {
            collection: global("tables", "collection"),
            row: global("tables", "row"),
            stock: global("tables", "field"),
            minimum: global("tables", "field"),
        },
        action: "tasks.add-shopping-item".to_owned(),
        target: global("tasks", "list"),
        input: serde_json::json!({"label": "Oat milk"}),
    };
    let binding = uuid::Uuid::now_v7();
    approvals_are_forbidden(&actor, &mut tx, &check, binding).await?;

    let debug = format!("{check:?}");
    let hidden = [
        check.source.collection.to_string(),
        check.source.row.to_string(),
        check.source.stock.to_string(),
        check.source.minimum.to_string(),
        check.action.clone(),
        check.target.to_string(),
        "Oat milk".to_owned(),
    ];
    for value in hidden {
        assert!(!debug.contains(&value), "{debug} leaked {value}");
    }
    tx.rollback().await.map_err(short)?;
    Ok(())
}

async fn approvals_are_forbidden(
    actor: &Principal,
    tx: &mut HouseholdTx,
    check: &ComparisonCheck,
    binding: uuid::Uuid,
) -> Outcome {
    let approvals = ConfirmOnly;
    assert!(
        sqlx::query("SELECT 1 / 0")
            .execute(tx.conn())
            .await
            .is_err(),
        "the transaction must be aborted before the calls"
    );
    let expected = Problem::core(CoreProblem::Forbidden).type_uri().to_owned();
    let check_result = approvals.check(actor, tx, check).await;
    assert_eq!(check_result.unwrap_err().type_uri(), expected);
    let bind_result = approvals
        .bind(actor, tx, &check.source, binding, 2, "workflows")
        .await;
    assert_eq!(bind_result.unwrap_err().type_uri(), expected);
    let disable_result = approvals.disable(actor, tx, binding, 2, "workflows").await;
    assert_eq!(disable_result.unwrap_err().type_uri(), expected);
    Ok(())
}

#[test]
fn comparison_approval_defaults_closed() {
    let _: ConfirmComparisonFn =
        |approvals, actor, tx, approval| approvals.confirm(actor, tx, approval);

    let declared = Manifest::new("workflows", "0.1.0")
        .contract("^1")
        .capabilities(&[Capability::RecordComparisons]);
    let bare = Manifest::new("workflows", "0.1.0").contract("^1");
    let approvals = |manifest| legacy_context(manifest).comparison_approvals().map(|_| ());
    assert!(matches!(
        approvals(&declared),
        Err(CapabilityError::WrongType {
            module: "workflows",
            capability: "record-comparisons"
        })
    ));
    assert!(matches!(
        approvals(&bare),
        Err(CapabilityError::NotDeclared {
            module: "workflows",
            capability: "record-comparisons"
        })
    ));

    let approval = ComparisonApproval {
        rule: global("workflows", "rule"),
        generation: 2,
        binding: uuid::Uuid::now_v7(),
        consumer: "workflows".to_owned(),
        source: ComparisonSource {
            collection: global("tables", "collection"),
            row: global("tables", "row"),
            stock: global("tables", "field"),
            minimum: global("tables", "field"),
        },
        action: "tasks.add-shopping-item".to_owned(),
        target: global("tasks", "list"),
        input: serde_json::json!({"label": "Oat milk"}),
    };
    let debug = format!("{approval:?}");
    let hidden = [
        approval.rule.to_string(),
        approval.source.row.to_string(),
        approval.target.to_string(),
        "Oat milk".to_owned(),
    ];
    assert!(!hidden.iter().any(|value| debug.contains(value)), "{debug}");
}

fn record(resolve: &Resolve, id: TypeId) -> Option<&wit_parser::Record> {
    match &resolve.types[id].kind {
        TypeDefKind::Record(record) => Some(record),
        _ => None,
    }
}

fn id(resolve: &Resolve, mut ty: Type) -> Option<TypeId> {
    for _ in 0..8 {
        let Type::Id(current) = ty else { return None };
        match &resolve.types[current].kind {
            TypeDefKind::Type(next) => ty = *next,
            TypeDefKind::Handle(Handle::Own(owner) | Handle::Borrow(owner)) => {
                ty = Type::Id(*owner);
            }
            _ => return Some(current),
        }
    }
    None
}

fn borrowed(resolve: &Resolve, mut ty: Type) -> Option<TypeId> {
    for _ in 0..8 {
        let Type::Id(current) = ty else { return None };
        match &resolve.types[current].kind {
            TypeDefKind::Type(next) => ty = *next,
            TypeDefKind::Handle(Handle::Borrow(owner)) => {
                return id(resolve, Type::Id(*owner));
            }
            _ => return None,
        }
    }
    None
}

fn resolve_wit() -> (Resolve, PackageId) {
    let text = [
        include_str!("../wit/events.wit"),
        include_str!("../wit/records.wit"),
        include_str!("../wit/workflow-authority.wit"),
    ]
    .join("\n");
    let body = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("package "))
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!(
        "package stube:core@{};\n{body}",
        stube_sdk::MODULE_CONTRACT_VERSION
    );
    let mut resolve = Resolve::default();
    let package = resolve.push_str("all.wit", &source).unwrap();
    (resolve, package)
}

fn lookup_type(resolve: &Resolve, package: PackageId, name: &str) -> TypeId {
    let found = resolve.packages[package]
        .interfaces
        .values()
        .find_map(|id| resolve.interfaces[*id].types.get(name).copied())
        .unwrap();
    id(resolve, Type::Id(found)).unwrap_or(found)
}

fn lookup_function(resolve: &Resolve, package: PackageId, name: &str) -> Function {
    let suffix = format!(".{name}");
    resolve.packages[package]
        .interfaces
        .values()
        .flat_map(|id| resolve.interfaces[*id].functions.values())
        .find(|f| f.name == name || f.name.ends_with(&suffix))
        .cloned()
        .unwrap()
}

fn result_parts(resolve: &Resolve, ty: Type) -> Option<(Option<Type>, Option<Type>)> {
    let current = id(resolve, ty)?;
    let TypeDefKind::Result(result) = &resolve.types[current].kind else {
        return None;
    };
    Some((result.ok, result.err))
}

#[test]
fn comparison_authority_contract_round_trips_wit() {
    assert!(stube_sdk::MODULE_CONTRACT_VERSION >= semver::Version::new(1, 57, 0));
    let (resolve, package) = resolve_wit();

    let approval = lookup_type(&resolve, package, "comparison-approval");
    let approval_record = record(&resolve, approval).unwrap();
    let approval_fields = approval_record
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        approval_fields,
        "rule,generation,binding,consumer,source,action,target,input"
    );
    let source_ty = approval_record
        .fields
        .iter()
        .find(|field| field.name == "source")
        .map(|field| field.ty)
        .unwrap();
    assert_eq!(
        id(&resolve, source_ty),
        Some(lookup_type(&resolve, package, "comparison-source"))
    );
    let household_tx = lookup_type(&resolve, package, "household-tx");
    let confirm = lookup_function(&resolve, package, "confirm");
    assert_eq!(confirm.params.len(), 2);
    assert_eq!(borrowed(&resolve, confirm.params[0].ty), Some(household_tx));
    assert_eq!(id(&resolve, confirm.params[1].ty), Some(approval));
    let request = lookup_type(&resolve, package, "enqueue-request");
    assert!(matches!(&resolve.types[request].kind, TypeDefKind::Record(r) if r.fields.len() == 5));
    let record_match = lookup_type(&resolve, package, "record-match");
    let match_record = record(&resolve, record_match).unwrap();
    assert_eq!(
        match_record
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["binding", "generation", "row", "revision"]
    );
    let old_matches = lookup_function(&resolve, package, "record-matches");
    assert_eq!(old_matches.params.len(), 1);
    let old_result = list_item(&resolve, old_matches.result.unwrap()).unwrap();
    assert_eq!(id(&resolve, old_result), Some(record_match));
    let source_handles = lookup_function(&resolve, package, "record-match-handles");
    assert_eq!(source_handles.params.len(), 1);
    let handle_item = list_item(&resolve, source_handles.result.unwrap()).unwrap();
    let handle = resource(&resolve, handle_item).unwrap();
    assert!(matches!(resolve.types[handle].kind, TypeDefKind::Resource));
    assert_ne!(handle, record_match);
    let metadata = lookup_function(&resolve, package, "metadata");
    assert_eq!(metadata.params.len(), 1);
    assert_eq!(id(&resolve, metadata.result.unwrap()), Some(record_match));
    assert_eq!(borrowed(&resolve, metadata.params[0].ty), Some(handle));

    let matched = lookup_function(&resolve, package, "enqueue-matched");
    assert_eq!(matched.params.len(), 3);
    assert_eq!(borrowed(&resolve, matched.params[0].ty), Some(household_tx));
    assert_eq!(
        borrowed(&resolve, matched.params[1].ty),
        Some(handle),
        "enqueue-matched must borrow an opaque match handle, not metadata"
    );
    assert_eq!(id(&resolve, matched.params[2].ty), Some(request));
}

#[test]
fn comparison_management_round_trips_wit() {
    assert!(stube_sdk::MODULE_CONTRACT_VERSION >= semver::Version::new(1, 64, 0));
    let (resolve, package) = resolve_wit();
    let records = resolve.packages[package]
        .interfaces
        .values()
        .map(|id| &resolve.interfaces[*id])
        .find(|interface| interface.name.as_deref() == Some("records"))
        .unwrap();
    let problem =
        id(&resolve, Type::Id(records.types["problem"])).unwrap_or(records.types["problem"]);
    let household_tx = lookup_type(&resolve, package, "household-tx");
    let compare_source = lookup_type(&resolve, package, "comparison-source");

    let check_type = lookup_type(&resolve, package, "comparison-check");
    let check_record = record(&resolve, check_type).unwrap();
    assert_eq!(
        check_record
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["source", "action", "target", "input"]
    );
    let field = |name: &str| {
        check_record
            .fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.ty)
            .unwrap()
    };
    assert_eq!(id(&resolve, field("source")), Some(compare_source));
    assert_eq!(field("action"), Type::String);
    assert_eq!(field("target"), Type::String);
    assert_eq!(field("input"), Type::String);

    let names = |function: &Function| {
        function
            .params
            .iter()
            .map(|param| param.name.clone())
            .collect::<Vec<_>>()
    };
    let assert_problem = |function: &Function| {
        let (ok, err) = result_parts(&resolve, function.result.unwrap()).unwrap();
        assert!(ok.is_none(), "{} must return a unit success", function.name);
        assert_eq!(id(&resolve, err.unwrap()), Some(problem));
    };

    let check = lookup_function(&resolve, package, "check");
    assert_eq!(names(&check), ["tx", "check"]);
    assert_eq!(borrowed(&resolve, check.params[0].ty), Some(household_tx));
    assert_eq!(id(&resolve, check.params[1].ty), Some(check_type));
    assert_problem(&check);

    let bind = lookup_function(&resolve, package, "bind");
    assert_eq!(
        names(&bind),
        ["tx", "source", "binding", "generation", "consumer"]
    );
    assert_eq!(borrowed(&resolve, bind.params[0].ty), Some(household_tx));
    assert_eq!(id(&resolve, bind.params[1].ty), Some(compare_source));
    assert_eq!(bind.params[2].ty, Type::String);
    assert_eq!(bind.params[3].ty, Type::S64);
    assert_eq!(bind.params[4].ty, Type::String);
    assert_problem(&bind);

    let disable = lookup_function(&resolve, package, "disable");
    assert_eq!(names(&disable), ["tx", "binding", "generation", "consumer"]);
    assert_eq!(borrowed(&resolve, disable.params[0].ty), Some(household_tx));
    assert_eq!(disable.params[1].ty, Type::String);
    assert_eq!(disable.params[2].ty, Type::S64);
    assert_eq!(disable.params[3].ty, Type::String);
    assert_problem(&disable);

    let approval = lookup_type(&resolve, package, "comparison-approval");
    let confirm = lookup_function(&resolve, package, "confirm");
    assert_eq!(names(&confirm), ["tx", "approval"]);
    assert_eq!(borrowed(&resolve, confirm.params[0].ty), Some(household_tx));
    assert_eq!(id(&resolve, confirm.params[1].ty), Some(approval));
    assert_problem(&confirm);

    let handle = lookup_type(&resolve, package, "record-match-handle");
    let request = lookup_type(&resolve, package, "enqueue-request");
    let matched = lookup_function(&resolve, package, "enqueue-matched");
    assert_eq!(names(&matched), ["tx", "matched", "request"]);
    assert_eq!(borrowed(&resolve, matched.params[0].ty), Some(household_tx));
    assert_eq!(borrowed(&resolve, matched.params[1].ty), Some(handle));
    assert_eq!(id(&resolve, matched.params[2].ty), Some(request));
    let (ok, err) = result_parts(&resolve, matched.result.unwrap()).unwrap();
    assert_eq!(ok, Some(Type::String));
    assert_eq!(id(&resolve, err.unwrap()), Some(problem));
}

fn list_item(resolve: &Resolve, ty: Type) -> Option<Type> {
    match &resolve.types[id(resolve, ty)?].kind {
        TypeDefKind::List(item) => Some(*item),
        _ => None,
    }
}

fn resource(resolve: &Resolve, ty: Type) -> Option<TypeId> {
    let current = id(resolve, ty)?;
    match &resolve.types[current].kind {
        TypeDefKind::Handle(Handle::Own(owner) | Handle::Borrow(owner)) => {
            id(resolve, Type::Id(*owner))
        }
        TypeDefKind::Resource => Some(current),
        _ => None,
    }
}
