//! Workflow contracts: action descriptors (task 1.1) and trusted comparison delivery (task 7.1).
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

use std::collections::BTreeSet;
use std::sync::Arc;

use stube_sdk::actions::{
    ActionCall, ActionCallError, ActionDescriptor, ActionError, ActionHandler,
};
use stube_sdk::contributions::{Collected, collect};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, RecordMatch, SubscriberScope,
};
use stube_sdk::{
    AccountId, BoxFuture, Capability, ContributionError, Contributions, ErrorCode, GlobalId,
    HouseholdId, Jti, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig, Principal,
    PrincipalKind, Registry, Scopes, Validators,
};
use wit_parser::{FunctionKind, Handle, Interface, PackageId, Resolve, Type, TypeDefKind};

const SHOPPING_ACTION: &str = "tasks.add-shopping-item";
const SHOPPING_SCHEMA: &str = r#"{"type":"object","required":["list_id","label"],"additionalProperties":false,"properties":{"list_id":{"type":"string","pattern":"^stube:tasks:list:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"},"label":{"type":"string","minLength":1}}}"#;
const LINK_ID: &str = "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";

#[derive(Clone)]
struct Tasks {
    descriptor: ActionDescriptor,
    declares_actions: bool,
}

impl Tasks {
    fn new(action: &'static str, schema: &str, declares_actions: bool) -> Self {
        Self {
            descriptor: ActionDescriptor::new(action, "Add item", "One item.", schema),
            declares_actions,
        }
    }
}

impl ActionHandler for Tasks {
    fn descriptor(&self) -> &ActionDescriptor {
        &self.descriptor
    }

    fn invoke<'a>(
        &'a self,
        _ctx: &'a ModuleCtx,
        _call: &'a ActionCall,
    ) -> BoxFuture<'a, Result<String, ActionError>> {
        Box::pin(async { Ok(r#"{"item_id":null}"#.to_owned()) })
    }
}

impl Module for Tasks {
    fn manifest(&self) -> Manifest {
        let capabilities: &'static [Capability] = if self.declares_actions {
            &[Capability::Actions]
        } else {
            &[]
        };
        let manifest = Manifest::new("tasks", "0.1.0").contract("^1");
        manifest.capabilities(capabilities)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add::<Box<dyn ActionHandler>>(Box::new(self.clone()));
        Ok(())
    }
}

fn collect_action(
    action: &'static str,
    schema: &str,
    declares_actions: bool,
) -> Result<Collected, Vec<ContributionError>> {
    let mut registry = Registry::default();
    registry.provide(Capability::Actions);
    let module = Tasks::new(action, schema, declares_actions);
    registry.register(Box::new(module)).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    collect(&order, &Validators::new())
}

#[test]
fn reject_unregistered_action() {
    let errors = collect_action("files.some-action", SHOPPING_SCHEMA, true).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].modules, ["tasks"]);
    assert_eq!(errors[0].item, "files.some-action");
}

#[test]
fn input_must_match_the_action_schema() {
    let descriptor = Tasks::new(SHOPPING_ACTION, SHOPPING_SCHEMA, true).descriptor;
    let valid = serde_json::json!({"list_id": "stube:tasks:list:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10", "label": "Oat milk"});
    assert_eq!(descriptor.check_input(&valid), Ok(()));
    for invalid in [
        serde_json::json!({}),
        serde_json::json!([]),
        serde_json::json!({"list_id": 1, "label": "Oat milk"}),
    ] {
        let refused = descriptor.check_input(&invalid);
        assert_eq!(refused, Err(ActionError::InvalidInput), "{invalid}");
    }
}

fn principal(household: Option<HouseholdId>, account: Option<AccountId>) -> Principal {
    let principal = Principal::mint(PrincipalKind::User, Jti::new("session"), Scopes::default());
    let principal = account.map_or(principal.clone(), |id| principal.with_account_id(id));
    household.map_or(principal.clone(), |id| principal.with_household_id(id))
}

fn action_call(actor: Principal) -> Result<ActionCall, ActionCallError> {
    let input = serde_json::json!({"label": "Milk"});
    ActionCall::new(actor, "run-1", SHOPPING_ACTION, input)
}

#[test]
fn action_call_derives_household_from_actor() {
    let home = HouseholdId::new();
    let actor = principal(Some(home), Some(AccountId::new()));
    let call = action_call(actor.clone()).unwrap();
    assert_eq!(call.household(), home);
    assert_eq!(call.actor(), &actor);
    assert_eq!(call.action(), SHOPPING_ACTION);
    assert_eq!(call.execution_key(), "run-1");
    assert_eq!(call.input(), &serde_json::json!({"label": "Milk"}));
}

#[test]
fn action_call_rejects_invalid_caller() {
    let home = HouseholdId::new();
    let link = Principal::mint_link(
        LINK_ID.parse().unwrap(),
        home,
        Jti::new("link"),
        Scopes::default(),
    );
    let rejected = |actor| action_call(actor).unwrap_err();
    assert_eq!(
        rejected(principal(Some(home), None)),
        ActionCallError::MissingAccount
    );
    let no_household = principal(None, Some(AccountId::new()));
    assert_eq!(rejected(no_household), ActionCallError::MissingHousehold);
    assert_eq!(rejected(link), ActionCallError::InvalidCaller);
    for (error, code) in [
        (ActionCallError::InvalidCaller, "invalid-caller"),
        (ActionCallError::MissingAccount, "missing-account"),
        (ActionCallError::MissingHousehold, "missing-household"),
    ] {
        assert_eq!(error.to_string(), code);
    }
}

#[test]
fn action_call_debug_hides_private_fields() {
    let account = AccountId::new();
    let actor = principal(Some(HouseholdId::new()), Some(account));
    let debug = format!("{:?}", action_call(actor).unwrap());
    assert!(debug.contains(SHOPPING_ACTION));
    assert!(!debug.contains(&account.to_string()));
    assert!(!debug.contains("run-1") && !debug.contains("Milk"));
}

#[test]
fn undeclared_action_capability_warns() {
    let collected = collect_action(SHOPPING_ACTION, SHOPPING_SCHEMA, false).unwrap();
    assert_eq!(collected.warnings.len(), 1);
    let warning = &collected.warnings[0];
    assert_eq!(warning.module, "tasks");
    assert_eq!(warning.kind, "action-handler");
    assert_eq!(warning.capability, "actions");
    let handlers = collected.contributions.get::<Box<dyn ActionHandler>>();
    assert_eq!(handlers.count(), 1);
}

fn schema_error(schema: &str) -> ContributionError {
    let mut errors = collect_action(SHOPPING_ACTION, schema, true).unwrap_err();
    assert_eq!(errors.len(), 1);
    let error = errors.pop().unwrap();
    assert_eq!(error.modules, ["tasks"]);
    assert_eq!(error.kind, "action-handler");
    assert_eq!(error.item, SHOPPING_ACTION);
    error
}

#[test]
fn reject_schema_not_2020_12() {
    let error =
        schema_error(r#"{"$schema":"http://json-schema.org/draft-07/schema#","type":"object"}"#);
    assert!(error.reason.contains("2020-12"), "{}", error.reason);
}

#[test]
fn reject_schema_with_remote_ref() {
    let error = schema_error(r#"{"type":"object","$ref":"https://example.com/s"}"#);
    assert!(error.reason.contains("leaves the document"));
}

#[test]
fn accept_schema_with_literal_refs_as_data_or_property_names() {
    let schemas = [
        r#"{"type":"object","const":{"$ref":"https://example.com/const"}}"#,
        r#"{"type":"object","enum":[{"$ref":"https://example.com/enum"}]}"#,
        r#"{"type":"object","default":{"$ref":"https://example.com/default"}}"#,
        r#"{"type":"object","examples":[{"$ref":"https://example.com/examples"}]}"#,
        r#"{"type":"object","properties":{"$ref":true}}"#,
        r#"{"type":"object","properties":{"$ref":{"type":"string"}}}"#,
    ];
    for schema in schemas {
        collect_action(SHOPPING_ACTION, schema, true)
            .unwrap_or_else(|errors| panic!("{schema}: {errors:?}"));
    }
}

#[test]
fn reject_nested_remote_refs_in_schema_locations() {
    let cases = [
        (
            r#"{"type":"object","properties":{"item":{"$ref":"https://example.com/prop"}}}"#,
            "https://example.com/prop",
        ),
        (
            r#"{"type":"object","properties":{"item":{"$dynamicRef":"https://example.com/prop-dyn#meta"}}}"#,
            "https://example.com/prop-dyn#meta",
        ),
        (
            r#"{"type":"object","$defs":{"item":{"$ref":"https://example.com/def"}}}"#,
            "https://example.com/def",
        ),
        (
            r#"{"type":"object","$defs":{"item":{"$dynamicRef":"https://example.com/def-dyn#meta"}}}"#,
            "https://example.com/def-dyn#meta",
        ),
        (
            r#"{"type":"object","allOf":[{"$ref":"https://example.com/all-of"}]}"#,
            "https://example.com/all-of",
        ),
        (
            r#"{"type":"object","if":{"$dynamicRef":"https://example.com/if-dyn#meta"}}"#,
            "https://example.com/if-dyn#meta",
        ),
    ];
    for (schema, reference) in cases {
        let error = schema_error(schema);
        assert!(
            error.reason.contains(reference),
            "{schema}: {}",
            error.reason
        );
    }
}

fn interface<'a>(resolve: &'a Resolve, package: PackageId, name: &str) -> &'a Interface {
    resolve.packages[package]
        .interfaces
        .values()
        .map(|id| &resolve.interfaces[*id])
        .find(|interface| interface.name.as_deref() == Some(name))
        .unwrap()
}

#[test]
fn action_contract_round_trips_wit() {
    collect_action(SHOPPING_ACTION, SHOPPING_SCHEMA, true).unwrap();
    let descriptor = Tasks::new(SHOPPING_ACTION, SHOPPING_SCHEMA, true).descriptor;
    let encoded = serde_json::to_value(&descriptor).unwrap();
    assert_eq!(encoded["action"], SHOPPING_ACTION);
    assert_eq!(encoded["input_schema"], SHOPPING_SCHEMA);
    let decoded: ActionDescriptor = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(decoded, descriptor);

    let mut resolve = Resolve::default();
    let package = resolve
        .push_str("actions.wit", include_str!("../wit/actions.wit"))
        .unwrap();
    let name = resolve.packages[package].name.to_string();
    let expected = format!("stube:core@{}", stube_sdk::MODULE_CONTRACT_VERSION);
    assert_eq!(name, expected);

    let types = interface(&resolve, package, "action-types");
    let TypeDefKind::Record(record) = &resolve.types[types.types["action-descriptor"]].kind else {
        panic!("action-descriptor must be a record");
    };
    let wit: BTreeSet<String> = record.fields.iter().map(|f| f.name.clone()).collect();
    let keys = encoded.as_object().unwrap().keys();
    let rust: BTreeSet<String> = keys.map(|k| k.replace('_', "-")).collect();
    assert_eq!(wit, rust);
    let call = types.types["action-call"];
    assert!(matches!(&resolve.types[call].kind, TypeDefKind::Resource));
    let mut names = BTreeSet::new();
    for method in types
        .functions
        .values()
        .filter(|f| f.kind.resource() == Some(call))
    {
        let name = method.name.rsplit('.').next().unwrap();
        if name == "take-transaction" {
            continue;
        }
        names.insert(name);
        assert!(matches!(&method.kind, FunctionKind::Method(id) if *id == call));
        assert_eq!(
            (method.params.len(), method.result),
            (1, Some(Type::String))
        );
    }
    let expected = BTreeSet::from(["action", "actor", "execution-key", "household", "input"]);
    assert_eq!(names, expected);

    let invoke = &interface(&resolve, package, "action-handler").functions["invoke"];
    assert_eq!(invoke.params.len(), 1);
    let Type::Id(handle) = &invoke.params[0].ty else {
        panic!("call handle");
    };
    let TypeDefKind::Handle(Handle::Borrow(borrowed)) = &resolve.types[*handle].kind else {
        panic!("invoke must borrow its call handle");
    };
    // `use action-types.{action-call}` introduces an alias type; follow it to the resource.
    let mut target = *borrowed;
    while let TypeDefKind::Type(Type::Id(next)) = &resolve.types[target].kind {
        target = *next;
    }
    assert_eq!(target, call);
}

struct Ignore;

impl EventHandler for Ignore {
    fn handle<'a>(
        &'a self,
        _: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async { Ok(()) })
    }
}

struct SubscriberModule(&'static str, &'static [Capability], EventSubscriber);

impl Module for SubscriberModule {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.0, "0.1.0")
            .contract("^1")
            .capabilities(self.1)
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        c.add(self.2.clone());
        Ok(())
    }
}

fn collect_sub(
    id: &'static str,
    capabilities: &'static [Capability],
    subscriber: EventSubscriber,
) -> Result<Collected, Vec<ContributionError>> {
    let mut registry = Registry::default();
    registry.provide(Capability::Events);
    registry.provide(Capability::RecordComparisons);
    let module = Box::new(SubscriberModule(id, capabilities, subscriber));
    registry.register(module).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    collect(&order, &Validators::new())
}

fn refused(result: Result<Collected, Vec<ContributionError>>) {
    let errors = result.unwrap_err();
    assert!(
        !errors.is_empty(),
        "comparison subscriber must report errors"
    );
    assert!(
        errors.iter().all(|error| error.kind == "event-subscriber"),
        "{errors:?}"
    );
}

fn comparison_subscriber(name: &str, patterns: &[&str]) -> EventSubscriber {
    EventSubscriber::new(name, patterns.iter().copied(), Arc::new(Ignore)).record_matches()
}

#[test]
fn comparison_subscriber_requires_capability_and_exact_event() {
    const UPDATED: &str = "dev.stube.records.record.updated";
    const EVENTS: &[Capability] = &[Capability::Events];
    const COMPARISONS: &[Capability] = &[Capability::RecordComparisons];
    const BOTH: &[Capability] = &[Capability::Events, Capability::RecordComparisons];
    const NONE: &[Capability] = &[];
    let valid = || comparison_subscriber("workflows.records", &[UPDATED]);
    let ok = collect_sub("workflows", BOTH, valid()).unwrap();
    assert!(ok.warnings.is_empty(), "{:?}", ok.warnings);

    for capabilities in [NONE, EVENTS, COMPARISONS] {
        refused(collect_sub("workflows", capabilities, valid()));
    }
    for patterns in [
        vec!["dev.stube.records.**"],
        vec!["dev.stube.records.record.created"],
        vec![UPDATED, "dev.stube.records.record.created"],
        vec![],
    ] {
        let sub = comparison_subscriber("workflows.records", &patterns);
        refused(collect_sub("workflows", BOTH, sub));
    }
    refused(collect_sub("workflows", BOTH, valid().backfill()));
    refused(collect_sub(
        "workflows",
        BOTH,
        valid().scope(SubscriberScope::Instance),
    ));
    let ordinary = EventSubscriber::new("workflows.audit", ["dev.stube.**"], Arc::new(Ignore));
    assert!(collect_sub("workflows", EVENTS, ordinary).is_ok());
}

#[test]
fn record_match_contract_round_trips_wit() {
    let read: for<'a> fn(&'a DeliveryTx) -> &'a [RecordMatch] = DeliveryTx::record_matches;
    let binding: fn(&RecordMatch) -> uuid::Uuid = RecordMatch::binding;
    let generation: fn(&RecordMatch) -> i64 = RecordMatch::generation;
    let row: for<'a> fn(&'a RecordMatch) -> &'a GlobalId = RecordMatch::row;
    let revision: fn(&RecordMatch) -> i64 = RecordMatch::revision;
    let _ = (read, binding, generation, row, revision);

    let mut resolve = Resolve::default();
    let package = resolve
        .push_str("events.wit", include_str!("../wit/events.wit"))
        .unwrap();
    let types = interface(&resolve, package, "event-types");
    let household_tx = *types
        .types
        .get("household-tx")
        .expect("events.wit must declare household-tx");
    assert!(
        matches!(&resolve.types[household_tx].kind, TypeDefKind::Resource),
        "household-tx must be an opaque resource"
    );
    let match_ty = *types
        .types
        .get("record-match")
        .expect("events.wit must declare record-match");
    let TypeDefKind::Record(record) = &resolve.types[match_ty].kind else {
        panic!("record-match must be a record");
    };
    let ty = |name: &str| {
        record
            .fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| &field.ty)
    };
    assert_eq!(record.fields.len(), 4);
    assert_eq!(ty("binding"), Some(&Type::String));
    assert_eq!(ty("generation"), Some(&Type::S64));
    assert_eq!(ty("row"), Some(&Type::String));
    assert_eq!(ty("revision"), Some(&Type::S64));

    let method = types
        .functions
        .get("[method]household-tx.record-matches")
        .expect("event-types must declare [method]household-tx.record-matches");
    let FunctionKind::Method(owner) = &method.kind else {
        panic!("record-matches must be a resource method");
    };
    assert_eq!(*owner, household_tx);
    assert_eq!(method.params.len(), 1, "record-matches takes only self");
    let Some(Type::Id(list)) = method.result else {
        panic!("record-matches must return list<record-match>");
    };
    let TypeDefKind::List(item) = &resolve.types[list].kind else {
        panic!("record-matches must return list<record-match>");
    };
    let Type::Id(mut item) = *item else {
        panic!("record-match list items");
    };
    while let TypeDefKind::Type(Type::Id(next)) = &resolve.types[item].kind {
        item = *next;
    }
    assert_eq!(item, match_ty);

    let handle = &interface(&resolve, package, "event-handler").functions["handle"];
    let Type::Id(tx) = &handle.params[0].ty else {
        panic!("handle must take the household transaction");
    };
    let TypeDefKind::Handle(Handle::Borrow(borrowed)) = &resolve.types[*tx].kind else {
        panic!("handle must borrow the household transaction");
    };
    let mut borrowed = *borrowed;
    while let TypeDefKind::Type(Type::Id(next)) = &resolve.types[borrowed].kind {
        borrowed = *next;
    }
    assert_eq!(borrowed, household_tx);
}
