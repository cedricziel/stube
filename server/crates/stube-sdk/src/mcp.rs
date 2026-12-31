//! The Model Context Protocol contract a module contributes: tools, resources, prompts and
//! the consent identity asks for before an agent may use them (mcp-host design D3).
//!
//! A module adds a [`ToolSpec`] to its [`Contributions`](crate::Contributions) and serves
//! calls through [`Module::call_tool`](crate::Module::call_tool); the host routes a tool
//! call to the module that contributed it. Tool names are `<module>_<action>`, so a
//! module's id (which contains no `_`) keeps them apart.
//!
//! # WIT
//!
//! These types map to `stube:core@1.x`'s `mcp-types`, `call-context` and `mcp-handler`
//! interfaces, versioned with
//! [`MODULE_CONTRACT_VERSION`](crate::MODULE_CONTRACT_VERSION); the guest side is
//! `stube-sdk/wit/mcp.wit`.

use std::collections::BTreeMap;
use std::fmt;

use crate::BoxFuture;
use crate::contributions::Contribution;
use crate::ids::{AccountId, HouseholdId};
use crate::module::Capability;
use crate::principal::{ClientId, Principal};
use crate::problem::Problem;
use crate::scope::{HouseholdTx, TxScope};

/// A tool's behaviour hints, as MCP requires them on every tool.
#[expect(
    clippy::struct_excessive_bools,
    reason = "MCP defines exactly these four hints"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolAnnotations {
    /// The tool does not modify state.
    pub read_only: bool,
    /// The tool may delete or overwrite data.
    pub destructive: bool,
    /// Calling it again with the same input has the same effect.
    pub idempotent: bool,
    /// The tool reaches data outside the household (the web, another server).
    pub open_world: bool,
}

impl ToolAnnotations {
    /// The four hints.
    #[must_use]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "MCP defines exactly these four hints"
    )]
    pub const fn new(
        read_only: bool,
        destructive: bool,
        idempotent: bool,
        open_world: bool,
    ) -> Self {
        Self {
            read_only,
            destructive,
            idempotent,
            open_world,
        }
    }

    /// Whether the pair contradicts itself: a tool cannot be read-only and destructive.
    #[must_use]
    pub const fn contradict(&self) -> bool {
        self.read_only && self.destructive
    }
}

/// How much a tool may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Exposure {
    /// Reads and edits inside the household.
    #[default]
    Internal,
    /// Can delete data.
    DeletesData,
    /// Sends household data outside it.
    ExposesOutsideHousehold,
}

impl Exposure {
    /// The name the WIT enum uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::DeletesData => "deletes-data",
            Self::ExposesOutsideHousehold => "exposes-outside-household",
        }
    }
}

/// Whether a tool's output can be trusted to be shaped as its schema says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum OutputTrust {
    /// The host produced the output; its schema is exact.
    Trusted,
    /// The output includes content the user or an outside party controls.
    #[default]
    UserControlled,
}

/// Whether one call of a tool needs the person's approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CallConfirmation {
    /// As for every call of the tool.
    #[default]
    AsTool,
    /// Always, even with unattended writes enabled.
    Always,
}

/// The REST operation a tool mirrors, for the parity check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteRef {
    /// The method, e.g. `GET`.
    pub method: String,
    /// The path template, e.g. `/blobs/{blake3}`.
    pub path: String,
}

impl RouteRef {
    /// The operation `method` on `path`.
    #[must_use]
    pub fn new(method: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            path: path.into(),
        }
    }
}

/// One MCP tool a module offers.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ToolSpec {
    /// Require confirmation for each call even when unattended writes are approved.
    pub always_confirm: bool,
    /// When single calls always need confirmation, as [`ToolSpecBuilder::may_always_confirm`]
    /// says it.
    pub may_always_confirm: Option<String>,
    /// Whether this write saves results atomically and reauthorizes retries.
    pub transactional_replay: bool,
    /// Whether a call with an invalid input names only the first violation. Set for a schema
    /// that Stube did not write: listing every violation can take far more memory than the input.
    pub first_violation_only: bool,
    /// The action, without the module prefix (`<module>_<action>`).
    pub action: String,
    /// The human title the host lists.
    pub title: String,
    /// [`Self::title`] in other languages, by primary language tag, such as `de`. Only the
    /// consent page reads them; `tools/list` stays English.
    pub title_in: BTreeMap<String, String>,
    /// [`Self::may_always_confirm`] in other languages, by primary language tag.
    pub may_always_confirm_in: BTreeMap<String, String>,
    /// What the tool does, for the model.
    pub description: String,
    /// The input schema, JSON Schema 2020-12 with an object root.
    pub input_schema: serde_json::Value,
    /// The output schema; [`OutputTrust::UserControlled`] tools may not guarantee it.
    pub output_schema: serde_json::Value,
    /// The behaviour hints MCP requires.
    pub annotations: ToolAnnotations,
    /// Scopes the caller needs beyond `<module>:read` or `<module>:write`.
    pub extra_scopes: Vec<String>,
    /// How much the tool may change.
    pub exposure: Exposure,
    /// Whether the output is the host's own.
    pub output_trust: OutputTrust,
    /// The REST operation the tool mirrors, or `None` with a [`ParityExemption`].
    pub rest_counterpart: Option<RouteRef>,
}

impl ToolSpec {
    /// A builder for the tool `action` with `title` and `description`.
    #[must_use]
    pub fn builder(
        action: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> ToolSpecBuilder {
        ToolSpecBuilder {
            always_confirm: false,
            may_always_confirm: None,
            transactional_replay: false,
            first_violation_only: false,
            action: action.into(),
            title: title.into(),
            title_in: BTreeMap::new(),
            may_always_confirm_in: BTreeMap::new(),
            description: description.into(),
            input_schema: None,
            output_schema: None,
            annotations: None,
            extra_scopes: Vec::new(),
            exposure: Exposure::Internal,
            output_trust: OutputTrust::UserControlled,
            rest_counterpart: None,
        }
    }

    /// The scopes a caller needs for this tool in the module `owner`.
    #[must_use]
    pub fn required_scopes(&self, owner: &str) -> Vec<String> {
        let level = if self.annotations.read_only {
            "read"
        } else {
            "write"
        };
        let mut scopes = vec![format!("{owner}:{level}")];
        scopes.extend(self.extra_scopes.iter().cloned());
        scopes
    }
}

/// Builds a [`ToolSpec`]; the schemas and annotations are required.
#[derive(Debug, Clone)]
pub struct ToolSpecBuilder {
    always_confirm: bool,
    may_always_confirm: Option<String>,
    transactional_replay: bool,
    first_violation_only: bool,
    action: String,
    title: String,
    title_in: BTreeMap<String, String>,
    may_always_confirm_in: BTreeMap<String, String>,
    description: String,
    input_schema: Option<serde_json::Value>,
    output_schema: Option<serde_json::Value>,
    annotations: Option<ToolAnnotations>,
    extra_scopes: Vec<String>,
    exposure: Exposure,
    output_trust: OutputTrust,
    rest_counterpart: Option<RouteRef>,
}

impl ToolSpecBuilder {
    /// Require the person to approve each call, even with unattended writes enabled.
    /// The host refuses the call if the client cannot ask.
    #[must_use]
    pub const fn always_confirm(mut self) -> Self {
        self.always_confirm = true;
        self
    }

    /// Let [`crate::Module::call_confirmation`] require the person's approval for single calls,
    /// even with unattended writes enabled. The host asks the module only about tools that say
    /// this, and the consent page shows `when` after "Stube always asks", such as "when it sets
    /// a reminder that rings for other people". Use fixed words, never text a person wrote.
    #[must_use]
    pub fn may_always_confirm(mut self, when: impl Into<String>) -> Self {
        self.may_always_confirm = Some(when.into());
        self
    }

    /// The title on the consent page for readers of the language `tag`, such as `de`. Give
    /// words that fit every form of address.
    #[must_use]
    pub fn title_in(mut self, tag: impl Into<String>, title: impl Into<String>) -> Self {
        self.title_in.insert(tag.into(), title.into());
        self
    }

    /// The `when` of [`Self::may_always_confirm`] in the language `tag`. It follows a comma,
    /// such as "wenn es …".
    #[must_use]
    pub fn may_always_confirm_in(
        mut self,
        tag: impl Into<String>,
        when: impl Into<String>,
    ) -> Self {
        self.may_always_confirm_in.insert(tag.into(), when.into());
        self
    }

    /// Name only the first violation of an invalid input, for a schema that Stube did not write.
    #[must_use]
    pub const fn first_violation_only(mut self) -> Self {
        self.first_violation_only = true;
        self
    }

    /// Opt a mutation into keyed replay. Handle both states of [`ToolReplay`].
    #[must_use]
    pub fn transactional_replay(mut self) -> Self {
        self.transactional_replay = true;
        self
    }

    /// The input schema, JSON Schema 2020-12 with an object root.
    #[must_use]
    pub fn input_schema(mut self, schema: serde_json::Value) -> Self {
        self.input_schema = Some(schema);
        self
    }

    /// The output schema.
    #[must_use]
    pub fn output_schema(mut self, schema: serde_json::Value) -> Self {
        self.output_schema = Some(schema);
        self
    }

    /// The behaviour hints MCP requires on every tool.
    #[must_use]
    pub const fn annotations(mut self, annotations: ToolAnnotations) -> Self {
        self.annotations = Some(annotations);
        self
    }

    /// Scopes beyond the module's own read or write scope.
    #[must_use]
    pub fn extra_scopes(mut self, scopes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.extra_scopes = scopes.into_iter().map(Into::into).collect();
        self
    }

    /// How much the tool may change.
    #[must_use]
    pub const fn exposure(mut self, exposure: Exposure) -> Self {
        self.exposure = exposure;
        self
    }

    /// Whether the output is the host's own.
    #[must_use]
    pub const fn output_trust(mut self, trust: OutputTrust) -> Self {
        self.output_trust = trust;
        self
    }

    /// The REST operation the tool mirrors.
    #[must_use]
    pub fn rest_counterpart(mut self, method: impl Into<String>, path: impl Into<String>) -> Self {
        self.rest_counterpart = Some(RouteRef::new(method, path));
        self
    }

    /// The tool.
    ///
    /// # Errors
    ///
    /// [`IncompleteTool`] when the input schema, the output schema or the annotations are
    /// missing: MCP requires all three.
    pub fn build(self) -> Result<ToolSpec, IncompleteTool> {
        let missing = |field| {
            Err(IncompleteTool {
                action: self.action.clone(),
                field,
            })
        };
        let Some(input_schema) = self.input_schema else {
            return missing("input schema");
        };
        let Some(output_schema) = self.output_schema else {
            return missing("output schema");
        };
        let Some(annotations) = self.annotations else {
            return missing("annotations");
        };
        Ok(ToolSpec {
            always_confirm: self.always_confirm,
            may_always_confirm: self.may_always_confirm,
            transactional_replay: self.transactional_replay,
            first_violation_only: self.first_violation_only,
            action: self.action,
            title: self.title,
            title_in: self.title_in,
            may_always_confirm_in: self.may_always_confirm_in,
            description: self.description,
            input_schema,
            output_schema,
            annotations,
            extra_scopes: self.extra_scopes,
            exposure: self.exposure,
            output_trust: self.output_trust,
            rest_counterpart: self.rest_counterpart,
        })
    }
}

/// A tool that cannot be built because a required part is missing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("mcp tool `{action}` needs its {field}")]
pub struct IncompleteTool {
    /// The tool's action.
    pub action: String,
    /// What is missing.
    pub field: &'static str,
}

/// A resource type a module serves over MCP.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResourceSpec {
    /// The global id type, e.g. `file` under `stube:files`.
    pub type_name: String,
    /// The MIME type its contents have.
    pub mime_type: String,
    /// Whether clients may list the resources of this type.
    pub listable: bool,
}

impl ResourceSpec {
    /// A resource type.
    #[must_use]
    pub fn new(type_name: impl Into<String>, mime_type: impl Into<String>, listable: bool) -> Self {
        Self {
            type_name: type_name.into(),
            mime_type: mime_type.into(),
            listable,
        }
    }
}

/// One argument a prompt accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PromptArgument {
    /// The argument's name.
    pub name: String,
    /// What it is for.
    pub description: String,
    /// Whether the client must send it.
    pub required: bool,
}

impl PromptArgument {
    /// An argument `name` described by `description`.
    #[must_use]
    pub fn new(name: impl Into<String>, description: impl Into<String>, required: bool) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            required,
        }
    }
}

/// One MCP prompt a module offers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PromptSpec {
    /// The action, without the module prefix.
    pub action: String,
    /// The human title.
    pub title: String,
    /// What the prompt is for.
    pub description: String,
    /// Its arguments.
    pub arguments: Vec<PromptArgument>,
}

impl PromptSpec {
    /// A builder for the prompt `action`.
    #[must_use]
    pub fn builder(
        action: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> PromptSpecBuilder {
        PromptSpecBuilder {
            action: action.into(),
            title: title.into(),
            description: description.into(),
            arguments: Vec::new(),
        }
    }
}

/// Builds a [`PromptSpec`].
#[derive(Debug, Clone)]
pub struct PromptSpecBuilder {
    action: String,
    title: String,
    description: String,
    arguments: Vec<PromptArgument>,
}

impl PromptSpecBuilder {
    /// Adds an argument.
    #[must_use]
    pub fn argument(
        mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        required: bool,
    ) -> Self {
        self.arguments
            .push(PromptArgument::new(name, description, required));
        self
    }

    /// The prompt.
    #[must_use]
    pub fn build(self) -> PromptSpec {
        PromptSpec {
            action: self.action,
            title: self.title,
            description: self.description,
            arguments: self.arguments,
        }
    }
}

/// Why a tool has no REST counterpart.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParityExemption {
    /// The tool's action.
    pub tool: String,
    /// Why parity does not apply.
    pub reason: String,
}

impl ParityExemption {
    /// An exemption for `tool`.
    #[must_use]
    pub fn new(tool: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            tool: tool.into(),
            reason: reason.into(),
        }
    }
}

impl Contribution for ToolSpec {
    // No key: names are `<module>_<action>`, so uniqueness is the validator's per-module
    // check rather than a global key.
    const KIND: &'static str = "mcp-tool";

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Mcp)
    }
}

impl Contribution for ResourceSpec {
    const KIND: &'static str = "mcp-resource";

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Mcp)
    }
}

impl Contribution for PromptSpec {
    const KIND: &'static str = "mcp-prompt";

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Mcp)
    }
}

impl Contribution for ParityExemption {
    const KIND: &'static str = "mcp-parity-exemption";

    fn key(&self) -> Option<String> {
        Some(self.tool.clone())
    }
}

/// A keyed write must either commit the result with the mutation or
/// reauthorize the saved object without performing another mutation.
#[derive(Clone)]
pub enum ToolReplay {
    /// Save the structured output with [`Self::complete`] before commit.
    Execute(crate::IdempotencyCompletion),
    /// Check current access before returning the original structured output.
    Stored(serde_json::Value),
}

impl fmt::Debug for ToolReplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolReplay").finish_non_exhaustive()
    }
}

impl ToolReplay {
    /// Record the structured output on the mutation's transaction.
    ///
    /// # Errors
    /// Roll back on a lost ticket, invalid state or storage failure.
    pub async fn complete(
        &self,
        tx: &mut HouseholdTx,
        value: &serde_json::Value,
    ) -> Result<(), Problem> {
        let Self::Execute(completion) = self else {
            return Err(Problem::core(crate::CoreProblem::Internal));
        };
        completion
            .complete(
                tx.conn(),
                &crate::StoredResponse {
                    status: 200,
                    headers: vec![],
                    body: serde_json::to_vec(value)
                        .map_err(|e| Problem::internal(&e))?
                        .into(),
                },
            )
            .await
    }
}

/// What a tool, resource or prompt call may read, report and watch.
pub trait ToolCallCtx: Send + Sync {
    /// The replay state for an opted-in keyed mutation.
    fn replay(&self) -> Option<&ToolReplay> {
        None
    }
    /// The caller.
    fn principal(&self) -> &Principal;
    /// The transaction scope the host minted for this call; services begin from it.
    fn scope(&self) -> &TxScope;
    /// Reports progress, if the request asked for it.
    fn progress(&self, done: f64, total: Option<f64>, message: Option<&str>);
    /// Whether the client cancelled the call.
    fn is_cancelled(&self) -> bool;
}

/// The contents of one resource.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResourceContents {
    /// The resource's global id as a URI.
    pub uri: String,
    /// Its MIME type.
    pub mime_type: String,
    /// Text contents, when it is text.
    pub text: Option<String>,
    /// Binary contents, when it is not.
    pub blob: Option<Vec<u8>>,
}

impl ResourceContents {
    /// Text contents of `uri`.
    #[must_use]
    pub fn text(
        uri: impl Into<String>,
        mime_type: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            uri: uri.into(),
            mime_type: mime_type.into(),
            text: Some(text.into()),
            blob: None,
        }
    }

    /// Binary contents of `uri`.
    #[must_use]
    pub fn blob(uri: impl Into<String>, mime_type: impl Into<String>, blob: Vec<u8>) -> Self {
        Self {
            uri: uri.into(),
            mime_type: mime_type.into(),
            text: None,
            blob: Some(blob),
        }
    }
}

/// One message of a prompt's rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PromptMessage {
    /// `user` or `assistant`.
    pub role: String,
    /// The message text.
    pub text: String,
}

impl PromptMessage {
    /// A message from `role`.
    #[must_use]
    pub fn new(role: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            text: text.into(),
        }
    }
}

/// What a consent screen is rendered for.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ConsentRequest<'a> {
    /// The resource being authorized, e.g. `/mcp`.
    pub resource: &'a str,
    /// The household the grant applies to.
    pub household: HouseholdId,
    /// The account granting it.
    pub account: AccountId,
    /// The client asking.
    pub client: &'a ClientId,
    /// The scopes the grant carries.
    pub scopes: &'a [String],
    /// The role the person holds in the household.
    pub role: crate::principal::Role,
    /// The BCP 47 tag of the language the screen is in, such as `de`; `en` unless
    /// [`in_language`](Self::in_language) says otherwise.
    pub language: &'a str,
}

impl<'a> ConsentRequest<'a> {
    /// A request to render consent for `resource`.
    #[must_use]
    pub const fn new(
        resource: &'a str,
        household: HouseholdId,
        account: AccountId,
        client: &'a ClientId,
        scopes: &'a [String],
        role: crate::principal::Role,
    ) -> Self {
        Self {
            resource,
            household,
            account,
            client,
            scopes,
            role,
            language: "en",
        }
    }

    /// The same request for a screen in `language`.
    #[must_use]
    pub const fn in_language(mut self, language: &'a str) -> Self {
        self.language = language;
        self
    }
}

/// One check on the consent screen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConsentItem {
    /// What is granted; empty when `detail` stands alone.
    pub label: String,
    /// The consequence, in one sentence.
    pub detail: String,
    /// Whether it can delete data.
    pub destructive: bool,
    /// Whether `label` is in the language of the page. Otherwise it is English.
    pub translated: bool,
}

impl ConsentItem {
    /// An item `label` with `detail`.
    #[must_use]
    pub fn new(label: impl Into<String>, detail: impl Into<String>, destructive: bool) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            destructive,
            translated: false,
        }
    }

    /// The item with a `label` in the language of the page.
    #[must_use]
    pub const fn translated(mut self) -> Self {
        self.translated = true;
        self
    }

    /// The sentence `detail` without a label.
    #[must_use]
    pub fn note(detail: impl Into<String>, destructive: bool) -> Self {
        Self::new("", detail, destructive)
    }
}

/// A choice on the consent screen, e.g. "let the agent delete files".
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConsentChoice {
    /// The id the grant reports back.
    pub id: String,
    /// The label shown.
    pub label: String,
    /// Whether it starts checked.
    pub default: bool,
}

impl ConsentChoice {
    /// A choice.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>, default: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            default,
        }
    }
}

/// One section of the consent screen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConsentSection {
    /// The section's title.
    pub title: String,
    /// What it grants.
    pub items: Vec<ConsentItem>,
    /// Choices it offers.
    pub choices: Vec<ConsentChoice>,
}

impl ConsentSection {
    /// A section `title` with `items`.
    #[must_use]
    pub fn new(title: impl Into<String>, items: Vec<ConsentItem>) -> Self {
        Self {
            title: title.into(),
            items,
            choices: Vec::new(),
        }
    }

    /// The section with `choices`.
    #[must_use]
    pub fn with_choices(mut self, choices: Vec<ConsentChoice>) -> Self {
        self.choices = choices;
        self
    }
}

/// An extension that renders part of the consent screen and records what it granted.
pub trait ConsentExtension: Send + Sync {
    /// Whether this extension renders the consent for `resource`.
    fn applies_to(&self, resource: &str) -> bool;

    /// Whether the grant needs a consent screen at all.
    fn needs_consent<'a>(
        &'a self,
        account: AccountId,
        client: &'a ClientId,
        household: HouseholdId,
    ) -> BoxFuture<'a, Result<bool, Problem>>;

    /// The sections to show.
    fn sections(&self, req: &ConsentRequest<'_>) -> Vec<ConsentSection>;

    /// Records what the person chose, in the grant's transaction.
    fn on_granted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: &'a ConsentRequest<'a>,
        choices: &'a BTreeMap<String, bool>,
    ) -> BoxFuture<'a, Result<(), Problem>>;

    /// Called once the grant's transaction ended, so what [`Self::on_granted`] recorded can
    /// be read: the moment to forget what was remembered of an earlier grant. Also called
    /// when the commit failed, because its outcome may be unknown.
    fn after_grant(&self, _req: &ConsentRequest<'_>) {}
}

impl fmt::Display for Exposure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_spec_builder_requires_all_annotations() {
        let error = ToolSpec::builder("delete", "Delete", "Deletes a thing")
            .input_schema(serde_json::json!({"type": "object"}))
            .output_schema(serde_json::json!({"type": "object"}))
            .build()
            .unwrap_err();

        assert_eq!(error.field, "annotations");
        assert_eq!(error.action, "delete");
        // The schemas are required too.
        assert_eq!(
            ToolSpec::builder("delete", "Delete", "x")
                .build()
                .unwrap_err()
                .field,
            "input schema"
        );
    }

    #[test]
    fn a_complete_tool_spec_keeps_its_scopes() {
        let tool = ToolSpec::builder("delete", "Delete", "Deletes a thing")
            .input_schema(serde_json::json!({"type": "object"}))
            .output_schema(serde_json::json!({"type": "object"}))
            .annotations(ToolAnnotations::new(false, true, false, false))
            .extra_scopes(["core:admin"])
            .exposure(Exposure::DeletesData)
            .rest_counterpart("DELETE", "/things/{id}")
            .build()
            .unwrap();

        assert_eq!(tool.required_scopes("notes"), ["notes:write", "core:admin"]);
        assert_eq!(tool.exposure.as_str(), "deletes-data");
        assert!(!tool.annotations.contradict());
    }

    const MCP_WIT: &str = include_str!("../wit/mcp.wit");

    #[test]
    fn mcp_wit_parses_with_contract_version() {
        let package = format!("package stube:core@{};", crate::MODULE_CONTRACT_VERSION);
        assert!(
            MCP_WIT.lines().any(|line| line == package),
            "not `{package}`"
        );
        for item in [
            "interface mcp-types {",
            "record tool-spec {",
            "always-confirm: bool,",
            "may-always-confirm: option<string>,",
            "enum call-confirmation { as-tool, always }",
            "call-confirmation: func(ctx: borrow<call-ctx>, action: string, arguments: string)",
            "annotations: tool-annotations,",
            "enum exposure { internal, deletes-data, exposes-outside-household }",
            "interface call-context {",
            "progress: func(done: f64, total: option<f64>, message: option<string>);",
            "interface mcp-handler {",
            "call-tool: func(ctx: borrow<call-ctx>, action: string, arguments: string)",
            "read-resource: func(ctx: borrow<call-ctx>, global-id: string)",
            "get-prompt: func(ctx: borrow<call-ctx>, action: string,",
        ] {
            assert!(MCP_WIT.contains(item), "mcp.wit lacks `{item}`");
        }
    }

    #[test]
    fn an_extension_only_applies_to_its_resource() {
        struct Mcp;
        impl ConsentExtension for Mcp {
            fn applies_to(&self, resource: &str) -> bool {
                resource == "/mcp"
            }
            fn needs_consent<'a>(
                &'a self,
                _: AccountId,
                _: &'a ClientId,
                _: HouseholdId,
            ) -> BoxFuture<'a, Result<bool, Problem>> {
                Box::pin(async { Ok(true) })
            }
            fn sections(&self, _: &ConsentRequest<'_>) -> Vec<ConsentSection> {
                Vec::new()
            }
            fn on_granted<'a>(
                &'a self,
                _: &'a mut HouseholdTx,
                _: &'a ConsentRequest<'a>,
                _: &'a BTreeMap<String, bool>,
            ) -> BoxFuture<'a, Result<(), Problem>> {
                Box::pin(async { Ok(()) })
            }
        }

        let extension = Mcp;

        assert!(extension.applies_to("/mcp"));
        assert!(!extension.applies_to("/api/v1/me"));
    }
}
