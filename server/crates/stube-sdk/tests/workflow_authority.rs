//! Cross-module comparison authority (household-workflows task 12c2a.1).
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

use std::sync::Arc;

use stube_sdk::ctx::{CapabilityError, ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::events::{DeliveryTx, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs};
use stube_sdk::records::{ComparisonApproval, ComparisonApprovals, ComparisonSource};
use stube_sdk::{
    BoxFuture, Capability, GlobalId, HouseholdId, HouseholdTx, Manifest, Principal, Problem,
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};
use wit_parser::{Handle, Resolve, Type, TypeDefKind, TypeId};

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

#[test]
fn comparison_authority_contract_round_trips_wit() {
    assert!(stube_sdk::MODULE_CONTRACT_VERSION >= semver::Version::new(1, 57, 0));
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
    let lookup_type = |name: &str| {
        let found = resolve.packages[package]
            .interfaces
            .values()
            .find_map(|id| resolve.interfaces[*id].types.get(name).copied())
            .unwrap();
        id(&resolve, Type::Id(found)).unwrap_or(found)
    };
    let lookup_function = |name: &str| {
        let suffix = format!(".{name}");
        resolve.packages[package]
            .interfaces
            .values()
            .flat_map(|id| resolve.interfaces[*id].functions.values())
            .find(|f| f.name == name || f.name.ends_with(&suffix))
            .cloned()
            .unwrap()
    };

    let approval = lookup_type("comparison-approval");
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
        Some(lookup_type("comparison-source"))
    );
    let household_tx = lookup_type("household-tx");
    let confirm = lookup_function("confirm");
    assert_eq!(confirm.params.len(), 2);
    assert_eq!(borrowed(&resolve, confirm.params[0].ty), Some(household_tx));
    assert_eq!(id(&resolve, confirm.params[1].ty), Some(approval));
    let request = lookup_type("enqueue-request");
    assert!(matches!(&resolve.types[request].kind, TypeDefKind::Record(r) if r.fields.len() == 5));
    let record_match = lookup_type("record-match");
    let match_record = record(&resolve, record_match).unwrap();
    assert_eq!(
        match_record
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["binding", "generation", "row", "revision"]
    );
    let old_matches = lookup_function("record-matches");
    assert_eq!(old_matches.params.len(), 1);
    let old_result = list_item(&resolve, old_matches.result.unwrap()).unwrap();
    assert_eq!(id(&resolve, old_result), Some(record_match));
    let source_handles = lookup_function("record-match-handles");
    assert_eq!(source_handles.params.len(), 1);
    let handle_item = list_item(&resolve, source_handles.result.unwrap()).unwrap();
    let handle = resource(&resolve, handle_item).unwrap();
    assert!(matches!(resolve.types[handle].kind, TypeDefKind::Resource));
    assert_ne!(handle, record_match);
    let metadata = lookup_function("metadata");
    assert_eq!(metadata.params.len(), 1);
    assert_eq!(id(&resolve, metadata.result.unwrap()), Some(record_match));
    assert_eq!(borrowed(&resolve, metadata.params[0].ty), Some(handle));

    let matched = lookup_function("enqueue-matched");
    assert_eq!(matched.params.len(), 3);
    assert_eq!(borrowed(&resolve, matched.params[0].ty), Some(household_tx));
    assert_eq!(
        borrowed(&resolve, matched.params[1].ty),
        Some(handle),
        "enqueue-matched must borrow an opaque match handle, not metadata"
    );
    assert_eq!(id(&resolve, matched.params[2].ty), Some(request));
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
