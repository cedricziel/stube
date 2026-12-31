//! Host-dispatched module actions (household-workflows design D6): a module declares an
//! [`ActionDescriptor`] and implements [`ActionHandler`]; the host owns validation and keys.

use std::fmt;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::BoxFuture;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::HouseholdId;
use crate::jobs::has_module_prefix;
use crate::module::Capability;
use crate::principal::Principal;
use crate::scope::HouseholdTx;

const SCHEMA_DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

/// What a module's action does and the JSON object its input must satisfy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ActionDescriptor {
    /// `<module>.<name>`, unique across the instance.
    pub action: String,
    /// Short human-readable title.
    pub title: String,
    /// Plain-text description of the effect, with no private data.
    pub description: String,
    /// JSON Schema 2020-12 object for the input, with no external references.
    pub input_schema: String,
}

impl ActionDescriptor {
    /// Describes action `action` with `title`, `description` and `input_schema`.
    #[must_use]
    pub fn new(
        action: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
        input_schema: impl Into<String>,
    ) -> Self {
        Self {
            action: action.into(),
            title: title.into(),
            description: description.into(),
            input_schema: input_schema.into(),
        }
    }

    /// Checks `input` against the schema; the host calls it before the handler.
    ///
    /// # Errors
    ///
    /// [`ActionError::InvalidInput`] when it does not match, and [`ActionError::Internal`]
    /// for a schema that startup would have refused.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn check_input(&self, input: &Value) -> Result<(), ActionError> {
        let schema = serde_json::from_str(&self.input_schema).map_err(|_| ActionError::Internal)?;
        let schema = compile(&schema).map_err(|_| ActionError::Internal)?;
        if schema.is_valid(input) {
            Ok(())
        } else {
            Err(ActionError::InvalidInput)
        }
    }
}

fn compile(schema: &Value) -> Result<jsonschema::Validator, jsonschema::ValidationError<'static>> {
    jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .offline()
        .build(schema)
}

/// Why a module's action could not run. It carries a fixed, safe code and no user data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ActionError {
    /// The input did not match the action's schema.
    InvalidInput,
    /// The actor may not perform the action in the household.
    Forbidden,
    /// The referenced object does not exist or is hidden from the actor.
    NotFound,
    /// The action was stopped because its rule or access changed.
    Stopped,
    /// A transient dependency was unavailable; the host may retry with the same key.
    Unavailable,
    /// The module failed internally; the cause belongs in logs, not in the result.
    Internal,
}

impl ActionError {
    /// The safe machine-readable code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid-input",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not-found",
            Self::Stopped => "stopped",
            Self::Unavailable => "unavailable",
            Self::Internal => "internal",
        }
    }
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ActionError {}

/// A module's action implementation.
pub trait ActionHandler: Send + Sync {
    /// The action's validated descriptor.
    fn descriptor(&self) -> &ActionDescriptor;

    /// Runs the action for the host-bound `call`, returning a JSON result string.
    ///
    /// When [`ActionCall::take_transaction`] gives a transaction, do every write of the
    /// action in it and commit exactly that one. It holds the member's approval, so a write
    /// in any other transaction is not covered by it and may outlive a revocation. The host
    /// treats a success that left the transaction untaken as an internal error.
    ///
    /// # Errors
    ///
    /// A safe [`ActionError`]; keep private data out of errors and logs.
    fn invoke<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        call: &'a ActionCall,
    ) -> BoxFuture<'a, Result<String, ActionError>>;
}

/// Runs the action bound to a trusted host job. Only the host (`core-mint`) attaches
/// one to a [`JobCtx`](crate::jobs::JobCtx).
pub trait ActionDispatcher: Send + Sync {
    /// Runs the job's bound action.
    ///
    /// # Errors
    ///
    /// A safe [`ActionError`]; keep private data out of errors and logs.
    fn dispatch(&self) -> BoxFuture<'_, Result<(), ActionError>>;
}

impl Contribution for Box<dyn ActionHandler> {
    const KIND: &'static str = "action-handler";

    fn key(&self) -> Option<String> {
        Some(self.descriptor().action.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Actions)
    }
}

/// Why the host cannot bind an actor and execution to an [`ActionCall`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ActionCallError {
    /// The actor is not a user, agent or service, or is bound to a share link.
    #[error("invalid-caller")]
    InvalidCaller,
    /// The actor has no account.
    #[error("missing-account")]
    MissingAccount,
    /// The actor has no household.
    #[error("missing-household")]
    MissingHousehold,
}

/// The host's hand-off to an action: a verified actor, the actor's household, execution
/// key, action and input. Only the host (`core-mint`) builds one.
#[derive(Clone)]
pub struct ActionCall {
    action: String,
    input: Value,
    actor: Principal,
    household: HouseholdId,
    execution_key: String,
    transaction: Option<Arc<Mutex<Option<HouseholdTx>>>>,
}

impl ActionCall {
    /// Builds the call for `action` and `input` from the verified `actor` and
    /// `execution_key`. The household comes only from the actor.
    ///
    /// # Errors
    ///
    /// An [`ActionCallError`] for a principal or household the host cannot bind.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn new(
        actor: Principal,
        execution_key: impl Into<String>,
        action: impl Into<String>,
        input: Value,
    ) -> Result<Self, ActionCallError> {
        use crate::principal::PrincipalKind;

        if !matches!(
            actor.kind(),
            PrincipalKind::User | PrincipalKind::Agent | PrincipalKind::Service
        ) || actor.link_id().is_some()
        {
            return Err(ActionCallError::InvalidCaller);
        }
        if actor.account_id().is_none() {
            return Err(ActionCallError::MissingAccount);
        }
        let household = actor
            .household_id()
            .ok_or(ActionCallError::MissingHousehold)?;
        Ok(Self {
            action: action.into(),
            input,
            actor,
            household,
            execution_key: execution_key.into(),
            transaction: None,
        })
    }

    /// The action's `<module>.<name>`.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }

    /// The input object.
    #[must_use]
    pub fn input(&self) -> &Value {
        &self.input
    }

    /// The host's deduplication key for this execution.
    #[must_use]
    pub fn execution_key(&self) -> &str {
        &self.execution_key
    }

    /// The verified actor the host acts for.
    #[must_use]
    pub fn actor(&self) -> &Principal {
        &self.actor
    }

    /// The household the call runs in.
    #[must_use]
    pub fn household(&self) -> HouseholdId {
        self.household
    }

    /// Binds the host-prepared transaction to this call; host code only.
    ///
    /// # Errors
    ///
    /// [`ActionError::Forbidden`] for another household's transaction, one without a
    /// host-stamped automation parent, or a call that already has a transaction.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn with_transaction(mut self, mut tx: HouseholdTx) -> Result<Self, ActionError> {
        if tx.household() != self.household
            || tx.automation_parent().is_none()
            || self.transaction.is_some()
        {
            return Err(ActionError::Forbidden);
        }
        self.transaction = Some(Arc::new(Mutex::new(Some(tx))));
        Ok(self)
    }

    /// Takes the host-prepared transaction once. Ordinary calls return `None` every time.
    ///
    /// # Errors
    ///
    /// [`ActionError::Forbidden`] when a bound call's transaction was already taken, and
    /// [`ActionError::Internal`] when its shared lock was poisoned.
    pub fn take_transaction(&self) -> Result<Option<HouseholdTx>, ActionError> {
        let Some(transaction) = &self.transaction else {
            return Ok(None);
        };
        let mut guard = transaction.lock().map_err(|_| ActionError::Internal)?;
        guard.take().map(Some).ok_or(ActionError::Forbidden)
    }
}

impl fmt::Debug for ActionCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionCall")
            .field("action", &self.action)
            .field("household", &self.household)
            .finish_non_exhaustive()
    }
}

/// Checks action names and schemas; the contribution key already refuses duplicates.
pub(crate) struct ActionHandlerValidator;

impl ContributionValidator for ActionHandlerValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, handler) in all.get::<Box<dyn ActionHandler>>() {
            let descriptor = handler.descriptor();
            let error = |reason: String| ContributionError {
                modules: vec![module],
                kind: <Box<dyn ActionHandler>>::KIND,
                item: descriptor.action.clone(),
                reason,
            };
            if !has_module_prefix(module, &descriptor.action) {
                errors.push(error(format!("the action must be `{module}.<name>`")));
            }
            if let Some(reason) = schema_problem(&descriptor.input_schema) {
                errors.push(error(format!("input schema: {reason}")));
            }
        }
        into_result(errors)
    }
}

fn schema_problem(source: &str) -> Option<String> {
    let mut document: Value = match serde_json::from_str(source) {
        Ok(value) => value,
        Err(error) => return Some(format!("not valid JSON: {error}")),
    };
    let Some(object) = document.as_object() else {
        return Some("the schema is not an object".to_owned());
    };
    if object.get("type").and_then(Value::as_str) != Some("object") {
        return Some("the root type must be `object`".to_owned());
    }
    if object
        .get("$schema")
        .is_some_and(|draft| draft.as_str() != Some(SCHEMA_DRAFT))
    {
        return Some(format!("unsupported `$schema`; expected {SCHEMA_DRAFT}"));
    }
    if let Some(reference) = external_ref(&document) {
        return Some(format!("`$ref` leaves the document: {reference}"));
    }
    if let Some(object) = document.as_object_mut() {
        object
            .entry("$schema")
            .or_insert_with(|| Value::from(SCHEMA_DRAFT));
    }
    if let Err(error) = jsonschema::meta::options().validate(&document) {
        return Some(format!("not a JSON Schema 2020-12 document: {error}"));
    }
    if let Err(error) = compile(&document) {
        return Some(format!("does not compile: {error}"));
    }
    None
}

fn external_ref(value: &Value) -> Option<&str> {
    let object = value.as_object()?;
    let reference = ["$ref", "$dynamicRef", "$recursiveRef"]
        .into_iter()
        .filter_map(|key| object.get(key).and_then(Value::as_str))
        .find(|reference| !reference.starts_with('#'));
    reference.or_else(|| {
        jsonschema::Draft::Draft202012
            .subresources_of(value)
            .find_map(external_ref)
    })
}
