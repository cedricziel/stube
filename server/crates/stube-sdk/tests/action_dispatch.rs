//! Host-bound action dispatch (household-workflows task 12.1).
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use stube_sdk::actions::{ActionDispatcher, ActionError};
use stube_sdk::jobs::{JobControl, JobCtx, JobError, JobId};
use stube_sdk::{BoxFuture, HouseholdId, HouseholdTx};
use wit_parser::{FunctionKind, Handle, Interface, PackageId, Resolve, Type, TypeDefKind};

struct NoControl;

impl JobControl for NoControl {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

struct FakeHost {
    calls: AtomicUsize,
    result: Result<(), ActionError>,
}

impl FakeHost {
    fn new(result: Result<(), ActionError>) -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            result,
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl ActionDispatcher for FakeHost {
    fn dispatch(&self) -> BoxFuture<'_, Result<(), ActionError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.result
        })
    }
}

fn job_ctx(household: Option<HouseholdId>, parent: Option<uuid::Uuid>) -> JobCtx {
    JobCtx::new(
        JobId::new(),
        "workflows.purchase",
        household,
        1,
        Arc::new(NoControl),
    )
    .with_automation_parent(parent)
}

#[tokio::test]
async fn dispatch_refuses_untrusted_job() {
    let home = HouseholdId::new();
    let parent = uuid::Uuid::now_v7();

    // Missing dispatcher: only the core-mint binding can authorize dispatch.
    let unbound = job_ctx(Some(home), Some(parent));
    assert_eq!(unbound.dispatch_action().await, Err(ActionError::Forbidden));

    // Instance jobs have no household authority even when a dispatcher is bound.
    let instance_host = FakeHost::new(Ok(()));
    let instance = job_ctx(None, Some(parent)).with_action_dispatcher(instance_host.clone());
    assert_eq!(
        instance.dispatch_action().await,
        Err(ActionError::Forbidden)
    );
    assert_eq!(instance_host.calls(), 0);

    // A household job without the host-stamped automation parent is not an authorized bound run.
    let no_parent_host = FakeHost::new(Ok(()));
    let no_parent = job_ctx(Some(home), None).with_action_dispatcher(no_parent_host.clone());
    assert_eq!(
        no_parent.dispatch_action().await,
        Err(ActionError::Forbidden)
    );
    assert_eq!(no_parent_host.calls(), 0);

    // A host-bound household job with its automation parent invokes the dispatcher once.
    let host = FakeHost::new(Ok(()));
    let bound = job_ctx(Some(home), Some(parent)).with_action_dispatcher(host.clone());
    assert_eq!(bound.dispatch_action().await, Ok(()));
    assert_eq!(host.calls(), 1);

    // Host failures pass through as safe codes without leaking job, household or parent IDs.
    let failing = job_ctx(Some(home), Some(parent))
        .with_action_dispatcher(FakeHost::new(Err(ActionError::Stopped)));
    let error = failing.dispatch_action().await.unwrap_err();
    assert_eq!(error, ActionError::Stopped);
    assert_eq!(error.to_string(), "stopped");
    for rendered in [error.to_string(), format!("{error:?}")] {
        assert!(!rendered.contains(&home.to_string()), "{rendered}");
        assert!(!rendered.contains(&parent.to_string()), "{rendered}");
        assert!(
            !rendered.contains(&failing.job_id().to_string()),
            "{rendered}"
        );
    }
    let debug = format!("{bound:?}");
    assert!(!debug.contains(&parent.to_string()), "{debug}");
}

fn alias_target(resolve: &Resolve, ty: Type) -> Type {
    match ty {
        Type::Id(mut id) => loop {
            match &resolve.types[id].kind {
                TypeDefKind::Type(Type::Id(next)) => id = *next,
                TypeDefKind::Type(other) => return *other,
                _ => return Type::Id(id),
            }
        },
        other => other,
    }
}

fn result_parts(resolve: &Resolve, ty: Type) -> Option<(Option<Type>, Option<Type>)> {
    let Type::Id(id) = alias_target(resolve, ty) else {
        return None;
    };
    let TypeDefKind::Result(result) = &resolve.types[id].kind else {
        return None;
    };
    Some((result.ok, result.err))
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
fn action_dispatch_contract_round_trips_wit() {
    let mut resolve = Resolve::default();
    let package = resolve
        .push_str("actions.wit", include_str!("../wit/actions.wit"))
        .unwrap();
    let name = resolve.packages[package].name.to_string();
    let expected = format!("stube:core@{}", stube_sdk::MODULE_CONTRACT_VERSION);
    assert_eq!(name, expected);

    let types = interface(&resolve, package, "action-types");
    let call = types.types["action-call"];
    let error = types.types["action-error"];
    let job = types.types["job"];
    let transaction = *types.types.get("action-transaction").unwrap();
    assert!(
        matches!(&resolve.types[transaction].kind, TypeDefKind::Resource),
        "action-transaction must be an opaque resource"
    );
    assert_eq!(
        types
            .functions
            .values()
            .filter(|method| matches!(&method.kind, FunctionKind::Method(owner) if *owner == transaction))
            .count(),
        0,
        "action-transaction must stay an opaque handle"
    );

    let take = types
        .functions
        .get("[method]action-call.take-transaction")
        .unwrap();
    assert!(matches!(&take.kind, FunctionKind::Method(owner) if *owner == call));
    assert_eq!(take.params.len(), 1, "take-transaction takes only self");
    let Some(result) = take.result else {
        panic!("take-transaction must return a result");
    };
    let (ok, err) = result_parts(&resolve, result).unwrap();
    let Some(Type::Id(option)) = ok else {
        panic!("take-transaction must return option<action-transaction>");
    };
    let TypeDefKind::Option(inner) = &resolve.types[option].kind else {
        panic!("take-transaction must return option<action-transaction>");
    };
    let Type::Id(handle) = alias_target(&resolve, *inner) else {
        panic!("take-transaction must return option<action-transaction>");
    };
    assert_eq!(
        resolve.types[handle].kind,
        TypeDefKind::Handle(Handle::Own(transaction)),
        "take-transaction returns an owned action-transaction handle"
    );
    assert_eq!(
        err.map(|ty| alias_target(&resolve, ty)),
        Some(Type::Id(error)),
        "take-transaction reports action-error"
    );

    let dispatch: Vec<_> = resolve.packages[package]
        .interfaces
        .values()
        .flat_map(|id| resolve.interfaces[*id].functions.values())
        .filter(|function| {
            function.name == "dispatch-action" || function.name.ends_with(".dispatch-action")
        })
        .collect();
    assert_eq!(
        dispatch.len(),
        1,
        "actions.wit must declare one opaque job dispatch method"
    );
    let dispatch = dispatch[0];
    let FunctionKind::Method(owner) = &dispatch.kind else {
        panic!("dispatch-action must be a resource method");
    };
    assert!(
        matches!(&resolve.types[*owner].kind, TypeDefKind::Resource),
        "dispatch-action must hang off an opaque job resource"
    );
    assert_eq!(*owner, job, "dispatch-action belongs to the job handle");
    assert_ne!(*owner, call, "dispatch-action belongs to the job handle");
    assert_eq!(dispatch.params.len(), 1, "dispatch-action takes only self");
    let Some(result) = dispatch.result else {
        panic!("dispatch-action must return a result");
    };
    let (ok, err) = result_parts(&resolve, result).unwrap();
    assert!(
        ok.is_none(),
        "dispatch-action returns result<_, action-error>"
    );
    assert_eq!(
        err.map(|ty| alias_target(&resolve, ty)),
        Some(Type::Id(error)),
        "dispatch-action reports action-error"
    );
}
