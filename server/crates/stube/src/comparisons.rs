//! Host service behind a module's `ModuleCtx::comparison_approvals()`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, RwLock};

use serde_json::Value;
use stube_db::records::RecordStore;
use stube_sdk::actions::{ActionDescriptor, ActionError, ActionHandler};
use stube_sdk::authz::{Authz, AuthzError, ObjectRef};
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::ErrorCode;
use stube_sdk::records::{
    ComparisonApproval, ComparisonApprovals, ComparisonCheck, ComparisonSource,
};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, GlobalId, HouseholdId, HouseholdTx, ModuleError,
    Principal, PrincipalKind, Problem,
};
use uuid::Uuid;

pub(crate) type ComparisonStores = Arc<RwLock<BTreeMap<&'static str, Arc<RecordStore>>>>;

fn hidden() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}

fn scope(module: &str, level: &str) -> String {
    format!("{module}:{level}")
}

fn require_scope(actor: &Principal, module: &str, level: &str) -> Result<(), Problem> {
    if stube_mcp::catalog::satisfies(actor.scopes(), &scope(module, level)) {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

fn collect_ids(value: &Value, named: &mut BTreeSet<GlobalId>) {
    match value {
        Value::String(text) => {
            if let Ok(id) = text.parse::<GlobalId>() {
                named.insert(id);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_ids(item, named);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                if let Ok(id) = key.parse::<GlobalId>() {
                    named.insert(id);
                }
                collect_ids(item, named);
            }
        }
        _ => {}
    }
}

fn names_only_target(input: &Value, target: &GlobalId) -> bool {
    let mut named = BTreeSet::new();
    collect_ids(input, &mut named);
    named.len() == 1 && named.contains(target)
}

fn member(actor: &Principal, tx: &HouseholdTx) -> Result<(), Problem> {
    if actor.kind() == PrincipalKind::Link
        || actor.account_id().is_none()
        || actor.membership_role().is_none()
    {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if actor.household_id() != Some(tx.household()) {
        return Err(hidden());
    }
    Ok(())
}

pub(crate) struct Service {
    module: &'static str,
    stores: ComparisonStores,
    contributions: Arc<AllContributions>,
    household_modules: Arc<dyn HouseholdModules>,
    authz: Arc<dyn Authz>,
    objects: crate::objects::Api,
}

impl fmt::Debug for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComparisonService")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl Service {
    pub(crate) fn new(
        module: &'static str,
        stores: ComparisonStores,
        contributions: Arc<AllContributions>,
        household_modules: Arc<dyn HouseholdModules>,
        authz: Arc<dyn Authz>,
        objects: crate::objects::Api,
    ) -> Self {
        Self {
            module,
            stores,
            contributions,
            household_modules,
            authz,
            objects,
        }
    }

    fn consumer(&self, consumer: &str) -> Result<(), Problem> {
        let found = self
            .contributions
            .get::<EventSubscriber>()
            .any(|(module, sub)| {
                module == self.module && sub.record_matches && sub.name == consumer
            });
        if found { Ok(()) } else { Err(hidden()) }
    }

    fn action(&self, name: &str) -> Option<(&'static str, ActionDescriptor)> {
        self.contributions
            .get::<Box<dyn ActionHandler>>()
            .find(|(_, handler)| handler.descriptor().action == name)
            .map(|(owner, handler)| (owner, handler.descriptor().clone()))
    }

    async fn enabled(&self, household: HouseholdId, module: &str) -> Result<bool, Problem> {
        self.household_modules.is_enabled(household, module).await
    }

    async fn store(
        &self,
        household: HouseholdId,
        module: &str,
    ) -> Result<Arc<RecordStore>, Problem> {
        let store = self
            .stores
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(module)
            .cloned();
        let Some(store) = store else {
            return Err(hidden());
        };
        if !self.enabled(household, module).await? {
            return Err(hidden());
        }
        Ok(store)
    }

    async fn prepare_action(
        &self,
        actor: &Principal,
        household: HouseholdId,
        action: &str,
        target: &GlobalId,
        input: &Value,
    ) -> Result<&'static str, Problem> {
        let Some((owner, descriptor)) = self.action(action) else {
            return Err(hidden());
        };
        if !self.enabled(household, owner).await? {
            return Err(hidden());
        }
        require_scope(actor, owner, "write")?;
        match descriptor.check_input(input) {
            Ok(()) => {}
            Err(ActionError::InvalidInput) => return Err(invalid()),
            Err(_) => return Err(Problem::core(CoreProblem::Internal)),
        }
        if target.module() != owner || !names_only_target(input, target) {
            return Err(invalid());
        }
        Ok(owner)
    }

    async fn action_target(
        &self,
        actor: &Principal,
        household: HouseholdId,
        action: &str,
        target: &GlobalId,
        input: &Value,
    ) -> Result<&'static str, Problem> {
        let owner = self
            .prepare_action(actor, household, action, target, input)
            .await?;
        let (items, not_found) = self
            .objects
            .resolve_summaries(actor, std::slice::from_ref(target))
            .await?;
        if items.is_empty() || !not_found.is_empty() {
            return Err(hidden());
        }
        Ok(owner)
    }

    async fn confirm_target(
        &self,
        actor: &Principal,
        tx: &mut HouseholdTx,
        action: &str,
        target: &GlobalId,
        input: &Value,
    ) -> Result<&'static str, Problem> {
        let owner = self
            .prepare_action(actor, tx.household(), action, target, input)
            .await?;
        let objects = [ObjectRef::from(target)];
        match self.authz.check_batch(tx, actor, "view", &objects).await {
            Ok(shown) if matches!(shown.as_slice(), [true]) => Ok(owner),
            Ok(_) | Err(AuthzError::Undeclared { .. }) => Err(hidden()),
            Err(error) => Err(error.into()),
        }
    }
}

impl ComparisonApprovals for Service {
    fn confirm<'a>(
        &'a self,
        actor: &'a Principal,
        tx: &'a mut HouseholdTx,
        approval: ComparisonApproval,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            member(actor, tx)?;
            if approval.rule.module() != self.module {
                return Err(hidden());
            }
            self.consumer(&approval.consumer)?;
            let source_module = approval.source.collection.module();
            let store = self.store(tx.household(), source_module).await?;
            require_scope(actor, source_module, "read")?;
            let owner = self
                .confirm_target(
                    actor,
                    tx,
                    &approval.action,
                    &approval.target,
                    &approval.input,
                )
                .await?;
            let write = scope(owner, "write");
            store
                .confirm_comparison_in(tx, actor, &approval, &[write.as_str()])
                .await
        })
    }

    fn check<'a>(
        &'a self,
        actor: &'a Principal,
        tx: &'a mut HouseholdTx,
        check: &'a ComparisonCheck,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            member(actor, tx)?;
            let source_module = check.source.collection.module();
            let store = self.store(tx.household(), source_module).await?;
            require_scope(actor, source_module, "read")?;
            self.action_target(
                actor,
                tx.household(),
                &check.action,
                &check.target,
                &check.input,
            )
            .await?;
            store.check_comparison_in(tx, actor, &check.source).await
        })
    }

    fn bind<'a>(
        &'a self,
        actor: &'a Principal,
        tx: &'a mut HouseholdTx,
        source: &'a ComparisonSource,
        binding: Uuid,
        generation: i64,
        consumer: &'a str,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            member(actor, tx)?;
            self.consumer(consumer)?;
            let source_module = source.collection.module();
            let store = self.store(tx.household(), source_module).await?;
            require_scope(actor, source_module, "read")?;
            store
                .bind_comparison_in(tx, actor, source, binding, generation, consumer)
                .await
        })
    }

    fn disable<'a>(
        &'a self,
        actor: &'a Principal,
        tx: &'a mut HouseholdTx,
        binding: Uuid,
        generation: i64,
        consumer: &'a str,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            member(actor, tx)?;
            self.consumer(consumer)?;
            RecordStore::disable_comparison_in(tx, actor, binding, generation, consumer).await
        })
    }
}

/// Removes the comparison bindings of an account whose account was deleted.
struct AccountPurge;

impl EventHandler for AccountPurge {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(scope) = delivery.household_scope().cloned() else {
                return Ok(());
            };
            if event.household != scope.household() {
                return Ok(());
            }
            let Some(account) = event
                .data
                .get("account")
                .and_then(Value::as_str)
                .and_then(|text| text.parse::<GlobalId>().ok())
                .map(|id| id.uuid())
            else {
                return Err(code("payload-invalid"));
            };
            let Some(tx) = delivery.household_tx() else {
                return Err(code("wrong-scope"));
            };
            stube_db::records::purge_account_comparisons(tx, account)
                .await
                .map_err(|_| code("purge-failed"))
        })
    }
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

/// Contributes the core subscriber that removes a deleted account's comparison bindings.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the core module part signature returns a result"
)]
pub(crate) fn contribute_account_purge(
    contributions: &mut Contributions,
) -> Result<(), ModuleError> {
    contributions.add(EventSubscriber::new(
        "core.comparison-account-purge",
        ["dev.stube.core.account.deleted"],
        Arc::new(AccountPurge),
    ));
    Ok(())
}
