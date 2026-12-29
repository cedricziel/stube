//! Background activity providers (shell-background-activity design D2, D3): how a
//! module shows server work that outlives its windows.
//!
//! A module adds one [`BackgroundActivityProvider`]. The UI manifest publishes it, and
//! the shell reads its operation, which returns a [`BackgroundActivitySnapshot`].

use std::collections::BTreeMap;

use http::Method;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, Contributions,
};
use crate::mcp::{RouteRef, ToolSpec};
use crate::openapi::openapi::path::Operation;
use crate::openapi::openapi::{RefOr, Required};
use crate::route::{AuthMethods, RouteSpec, ScopeLevel};
use crate::surface::ClientSurface;

/// The version of [`BackgroundActivitySnapshot`].
pub const SNAPSHOT_VERSION: u32 = 1;
/// The most providers one instance serves.
pub const MAX_PROVIDERS: usize = 16;
/// The most bytes the accepted providers take together, as JSON.
pub const MAX_DESCRIPTOR_BYTES: usize = 8 * 1024;
/// The most bytes one snapshot takes, as JSON.
pub const MAX_SNAPSHOT_BYTES: usize = 4 * 1024;
/// The most labels in a provider's dictionary.
pub const MAX_PHASE_LABELS: usize = 8;
/// The longest label, in bytes.
pub const MAX_LABEL_BYTES: usize = 64;
/// The longest label key or id slug, in bytes.
pub const MAX_KEY_BYTES: usize = 32;

const BAD_ID: &str = "the id is not `<module>.<slug>` of its module";
const BAD_LABEL: &str = "the label is not short plain text";
const BAD_ICON: &str = "the icon is not in the shared icon set";
const BAD_PHASE_LABELS: &str = "the phase labels are too many, or a key or label is invalid";
const BAD_READ: &str =
    "`read` is not a parameter-free GET operation of the module that the web session may call";
const BAD_TOOL: &str = "`tool` is not a read-only MCP tool of the module mirroring `read`";
const BAD_DETAILS: &str = "`details` is not a parameter-free app route the module declares";
const SECOND_PROVIDER: &str = "a module contributes at most one provider";
const TOO_MANY: &str = "the instance already has 16 providers";
const TOO_LARGE: &str = "the providers would exceed 8 KiB together";

/// Who the UI manifest lists a provider for. Listing grants nothing: the read operation
/// authorizes every request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = BackgroundActivityAudience)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Audience {
    /// Callers with the module's read scope.
    ModuleReader,
    /// Those of them who also manage the household (`core/household#manage`).
    HouseholdManager,
}

/// What a module advertises so the shell can show its background work.
///
/// Unlike other contributions, an invalid or over-budget provider does not abort
/// startup: the registry leaves it out and reports it in
/// [`Collected::refused`](crate::contributions::Collected::refused). As WIT it is
/// `contribution { kind: "background-activity", key: id, payload-json }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BackgroundActivityProvider {
    /// `<module>.<slug>`, such as `files.mount-scan`.
    pub id: String,
    /// What the work is called, as plain text.
    pub label: String,
    /// An icon from [`crate::icons::NAMES`].
    pub icon: String,
    /// Who the UI manifest lists the provider for.
    pub audience: Audience,
    /// The full path of the module's GET operation that returns a
    /// [`BackgroundActivitySnapshot`] as `background_activity`. The operation requires
    /// no parameter and no body.
    pub read: String,
    /// The MCP tool mirroring `read`.
    pub tool: String,
    /// The module's app route that shows the work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Plain-text labels a snapshot row selects by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub phase_labels: BTreeMap<String, String>,
}

impl BackgroundActivityProvider {
    /// A provider with no details route and no phase labels.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        icon: impl Into<String>,
        audience: Audience,
        read: impl Into<String>,
        tool: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: icon.into(),
            audience,
            read: read.into(),
            tool: tool.into(),
            details: None,
            phase_labels: BTreeMap::new(),
        }
    }

    /// Sets the app route that shows the work.
    #[must_use]
    pub fn details(mut self, route: impl Into<String>) -> Self {
        self.details = Some(route.into());
        self
    }

    /// Adds a label rows may select with `key`.
    #[must_use]
    pub fn phase_label(mut self, key: impl Into<String>, label: impl Into<String>) -> Self {
        self.phase_labels.insert(key.into(), label.into());
        self
    }

    /// Whether everything the provider names belongs to `module`.
    fn check(&self, module: &Contributions) -> Result<(), &'static str> {
        let id = module.module();
        let slug = self
            .id
            .strip_prefix(id)
            .and_then(|rest| rest.strip_prefix('.'));
        if !slug.is_some_and(|slug| is_slug(slug, MAX_KEY_BYTES)) {
            return Err(BAD_ID);
        }
        if !is_label(&self.label) {
            return Err(BAD_LABEL);
        }
        if !crate::icons::contains(&self.icon) {
            return Err(BAD_ICON);
        }
        if self.phase_labels.len() > MAX_PHASE_LABELS
            || !self
                .phase_labels
                .iter()
                .all(|(key, label)| is_slug(key, MAX_KEY_BYTES) && is_label(label))
        {
            return Err(BAD_PHASE_LABELS);
        }
        let route = module
            .get::<RouteSpec>()
            .find(|route| {
                is_literal_path(&self.read)
                    && is_session_read(route)
                    && self.read == format!("/api/{id}/v{}{}", route.major, route.path)
            })
            .ok_or(BAD_READ)?;
        let counterpart = Some(RouteRef::new("GET", route.path));
        if !module.get::<ToolSpec>().any(|tool| {
            self.tool == format!("{id}_{}", tool.action)
                && tool.annotations.read_only
                && tool.extra_scopes.is_empty()
                && tool.rest_counterpart == counterpart
        }) {
            return Err(BAD_TOOL);
        }
        if let Some(details) = &self.details
            && (!is_literal_path(details)
                || !module
                    .get::<ClientSurface>()
                    .any(|surface| surface.routes.iter().any(|route| route == details)))
        {
            return Err(BAD_DETAILS);
        }
        Ok(())
    }
}

impl Contribution for BackgroundActivityProvider {
    // No `key`: a duplicate key aborts startup, and a bad provider must not.
    const KIND: &'static str = "background-activity";
}

/// A provider the registry left out. It carries nothing of the descriptor, so a host can
/// log it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RefusedProvider {
    /// The contributing module.
    pub module: &'static str,
    /// Why.
    pub reason: &'static str,
}

/// Removes the providers that are invalid or over budget, in startup order.
pub(crate) fn admit(modules: &mut [Contributions]) -> Vec<RefusedProvider> {
    let (mut count, mut bytes) = (0, 0);
    let mut refused = Vec::new();
    for contributions in modules {
        let module = contributions.module();
        let mut taken = false;
        let verdicts: Vec<bool> = contributions
            .get::<BackgroundActivityProvider>()
            .map(|provider| {
                let checked = if taken {
                    Err(SECOND_PROVIDER)
                } else {
                    provider.check(contributions)
                };
                let size = serde_json::to_vec(provider).map_or(usize::MAX, |json| json.len());
                let verdict = checked.and_then(|()| {
                    if count == MAX_PROVIDERS {
                        Err(TOO_MANY)
                    } else if size > MAX_DESCRIPTOR_BYTES - bytes {
                        Err(TOO_LARGE)
                    } else {
                        Ok(())
                    }
                });
                match verdict {
                    Ok(()) => {
                        (count, bytes, taken) = (count + 1, bytes + size, true);
                        true
                    }
                    Err(reason) => {
                        refused.push(RefusedProvider { module, reason });
                        false
                    }
                }
            })
            .collect();
        let mut verdicts = verdicts.into_iter();
        contributions.retain::<BackgroundActivityProvider>(|_| verdicts.next().unwrap_or_default());
    }
    refused
}

/// Knows the kind without ever failing startup; [`admit`] does the checking.
pub(crate) struct BackgroundActivityValidator;

impl ContributionValidator for BackgroundActivityValidator {
    fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

/// The state of a row's work. Snapshots order their rows as these are declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BackgroundActivityPhase)]
#[non_exhaustive]
pub enum Phase {
    /// Cannot go on until something changes.
    Blocked,
    /// Waits to be retried.
    RetryWait,
    /// Reported as running.
    Running,
    /// Waits to start.
    Queued,
}

/// What a count counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BackgroundActivityUnit)]
#[non_exhaustive]
pub enum Unit {
    /// Mounts.
    Mounts,
    /// Photos.
    Photos,
    /// Tracks.
    Tracks,
    /// Anything else.
    Items,
}

/// A counted amount of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = BackgroundActivityCount)]
#[non_exhaustive]
pub struct Count {
    /// How many.
    pub count: u64,
    /// Of what.
    pub unit: Unit,
    /// `count` is a lower bound, because counting exactly costs too much.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub at_least: bool,
}

impl Count {
    /// Exactly `count` of `unit`.
    #[must_use]
    pub const fn new(count: u64, unit: Unit) -> Self {
        Self {
            count,
            unit,
            at_least: false,
        }
    }
}

/// Why work waits, as the module or the scheduler confirmed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BackgroundActivityWaitReason)]
#[non_exhaustive]
pub enum WaitReason {
    /// Backing off before a retry.
    RetryBackoff,
    /// What it reads cannot be reached.
    SourceUnavailable,
    /// A person has to decide something.
    ReviewRequired,
}

/// A reason for waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = BackgroundActivityWait)]
#[non_exhaustive]
pub struct Wait {
    /// The reason.
    pub reason: WaitReason,
    /// The earliest scheduled retry; not a prediction.
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub retry_at: Option<OffsetDateTime>,
}

impl Wait {
    /// Waiting for `reason`, with no retry scheduled.
    #[must_use]
    pub const fn new(reason: WaitReason) -> Self {
        Self {
            reason,
            retry_at: None,
        }
    }

    /// Sets the earliest scheduled retry.
    #[must_use]
    pub const fn retry_at(mut self, at: OffsetDateTime) -> Self {
        self.retry_at = Some(at);
        self
    }
}

/// How far the work is. A total is given only for the finite set `done` counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schema(as = BackgroundActivityProgress)]
#[non_exhaustive]
pub enum Progress {
    /// The total is unknown.
    Indeterminate {
        /// How much is done, if counted.
        #[serde(skip_serializing_if = "Option::is_none")]
        processed: Option<Count>,
    },
    /// `done` of `total`, with `0 <= done <= total` and `total > 0`.
    Determinate {
        /// Done.
        done: u64,
        /// All of it.
        total: u64,
        /// Of what.
        unit: Unit,
    },
}

/// The work of one phase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = BackgroundActivityRow)]
#[non_exhaustive]
pub struct ActivityRow {
    /// The phase, one row each.
    pub phase: Phase,
    /// A key of the provider's `phase_labels`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The unfinished work in this phase.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backlog: Option<Count>,
    /// Why it waits, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<Wait>,
    /// How far it is, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

impl ActivityRow {
    /// A row that says nothing but its phase.
    #[must_use]
    pub const fn new(phase: Phase) -> Self {
        Self {
            phase,
            label: None,
            backlog: None,
            wait: None,
            progress: None,
        }
    }

    /// Selects a phase label by key.
    #[must_use]
    pub fn label(mut self, key: impl Into<String>) -> Self {
        self.label = Some(key.into());
        self
    }

    /// Sets the unfinished work.
    #[must_use]
    pub const fn backlog(mut self, backlog: Count) -> Self {
        self.backlog = Some(backlog);
        self
    }

    /// Sets why the work waits.
    #[must_use]
    pub const fn wait(mut self, wait: Wait) -> Self {
        self.wait = Some(wait);
        self
    }

    /// Sets the progress.
    #[must_use]
    pub const fn progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }
}

/// Why rows do not make a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SnapshotError {
    /// Two rows of one phase.
    #[error("a snapshot has one row per phase")]
    DuplicatePhase,
    /// A total of zero, or more done than the total.
    #[error("progress needs a positive total and no more done than that")]
    Progress,
    /// A label key that is not a short slug.
    #[error("a label key is a short lowercase slug")]
    Label,
}

/// The live work of one provider that the caller may inspect. Authorize before counting:
/// hidden objects contribute no count, reason or time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[non_exhaustive]
pub struct BackgroundActivitySnapshot {
    /// [`SNAPSHOT_VERSION`]; a shell skips versions it does not know.
    pub version: u32,
    /// When the server observed the work.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub observed_at: OffsetDateTime,
    /// The household's ACL epoch the counts were authorized at.
    pub acl_epoch: u64,
    /// One row per phase with work; empty when there is none.
    pub rows: Vec<ActivityRow>,
}

impl BackgroundActivitySnapshot {
    /// A snapshot of `rows`, ordered by phase.
    ///
    /// # Errors
    ///
    /// Two rows of a phase, impossible progress, or a label key that is not a slug.
    pub fn new(
        observed_at: OffsetDateTime,
        acl_epoch: u64,
        mut rows: Vec<ActivityRow>,
    ) -> Result<Self, SnapshotError> {
        rows.sort_by_key(|row| row.phase);
        if rows.windows(2).any(|pair| pair[0].phase == pair[1].phase) {
            return Err(SnapshotError::DuplicatePhase);
        }
        for row in &rows {
            if let Some(Progress::Determinate { done, total, .. }) = row.progress
                && (total == 0 || done > total)
            {
                return Err(SnapshotError::Progress);
            }
            if row
                .label
                .as_ref()
                .is_some_and(|key| !is_slug(key, MAX_KEY_BYTES))
            {
                return Err(SnapshotError::Label);
            }
        }
        Ok(Self {
            version: SNAPSHOT_VERSION,
            observed_at,
            acl_epoch,
            rows,
        })
    }
}

/// A REST read that any signed-in reader of the module may make from the shell.
fn is_session_read(route: &RouteSpec) -> bool {
    route.method == Method::GET
        && needs_no_input(&route.op)
        && !route.instance_admin
        && !route.meta.streaming
        && route.meta.scope.resolve(&route.method) == ScopeLevel::Read
        && route.meta.extra_scopes.is_empty()
        && route.meta.auth == AuthMethods::BearerOrWebSession
}

/// Whether a client requests `path` as written: unreserved characters only, so nothing
/// is decoded or stripped and no placeholder is left open, and no `.` or `..` segment
/// that would resolve to another route.
fn is_literal_path(path: &str) -> bool {
    path.split('/').all(|segment| {
        !matches!(segment, "." | "..")
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
    })
}

/// Whether a call with no parameter and no body satisfies `operation`. A `$ref` cannot
/// be looked into here, so it counts as required.
fn needs_no_input(operation: &Operation) -> bool {
    let parameters = operation.parameters.iter().flatten().all(|parameter| {
        matches!(parameter, RefOr::T(parameter) if matches!(parameter.required, Required::False))
    });
    let body = match &operation.request_body {
        None => true,
        Some(RefOr::T(body)) => !matches!(body.required, Some(Required::True)),
        Some(_) => false,
    };
    parameters && body
}

/// Short text a shell shows as it is.
fn is_label(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= MAX_LABEL_BYTES
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>'))
}

/// `[a-z][a-z0-9-]*`, at most `max` bytes.
fn is_slug(text: &str, max: usize) -> bool {
    text.len() <= max
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use axum::routing::MethodRouter;
    use http::Method;
    use serde_json::{Value, json};
    use time::OffsetDateTime;

    use super::*;
    use crate::contributions::{Validators, collect};
    use crate::mcp::{ToolAnnotations, ToolSpec};
    use crate::openapi::openapi::Ref;
    use crate::openapi::openapi::path::{OperationBuilder, ParameterBuilder, ParameterIn};
    use crate::openapi::openapi::request_body::RequestBodyBuilder;
    use crate::surface::ClientSurface;
    use crate::{Manifest, Module, ModuleError, ModulesConfig, Registry, RouteSpec};

    /// Routes and tools are validated by core crates; these tests only need them known.
    struct Known;

    impl ContributionValidator for Known {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    struct Part {
        id: &'static str,
        providers: Vec<BackgroundActivityProvider>,
    }

    fn leak(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    impl Module for Part {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.id, "0.1.0").contract("^1")
        }

        fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
            for (method, path) in [
                (Method::GET, "/status"),
                (Method::GET, "/items/{id}"),
                (Method::POST, "/scan"),
            ] {
                contributions.add(RouteSpec::new(
                    1,
                    method,
                    path,
                    MethodRouter::new(),
                    Operation::new(),
                ));
            }
            let tool = ToolSpec::builder("status", "Status", "Reads the status")
                .input_schema(json!({"type": "object"}))
                .output_schema(json!({"type": "object"}))
                .annotations(ToolAnnotations::new(true, false, true, false))
                .rest_counterpart("GET", "/status")
                .build()
                .map_err(|e| ModuleError(e.to_string()))?;
            contributions.add(tool);
            for (action, path, operation) in extra_reads() {
                contributions.add(RouteSpec::new(
                    1,
                    Method::GET,
                    path,
                    MethodRouter::new(),
                    operation,
                ));
                let tool = ToolSpec::builder(action, "Status", "Reads the status")
                    .input_schema(json!({"type": "object"}))
                    .output_schema(json!({"type": "object"}))
                    .annotations(ToolAnnotations::new(true, false, true, false))
                    .rest_counterpart("GET", path)
                    .build()
                    .map_err(|e| ModuleError(e.to_string()))?;
                contributions.add(tool);
            }
            let mut surface = ClientSurface::new()
                .route(leak(format!("/{}/jobs", self.id)))
                .route(leak(format!("/{}/item/{{id}}", self.id)));
            for path in ["/..", "/./jobs", "/../files/jobs"] {
                surface = surface.route(leak(format!("/{}{path}", self.id)));
            }
            contributions.add(surface);
            for provider in &self.providers {
                contributions.add(provider.clone());
            }
            Ok(())
        }
    }

    fn input(location: ParameterIn, required: Required) -> Operation {
        OperationBuilder::new()
            .parameter(
                ParameterBuilder::new()
                    .name("since")
                    .parameter_in(location)
                    .required(required),
            )
            .build()
    }

    fn body(required: Required) -> Operation {
        OperationBuilder::new()
            .request_body(Some(
                RequestBodyBuilder::new().required(Some(required)).build(),
            ))
            .build()
    }

    /// `(tool action, route path, operation)` of the reads beside `/status`.
    fn extra_reads() -> Vec<(&'static str, &'static str, Operation)> {
        let plain = Operation::new;
        vec![
            ("parent", "/../../files/v1/status", plain()),
            ("current", "/./status", plain()),
            ("trailing", "/status/..", plain()),
            ("encoded", "/%2e%2e/status", plain()),
            ("backslash", "/a\\..\\status", plain()),
            ("query_mark", "/status/..?x", plain()),
            ("tab", "/.\t./status", plain()),
            ("query", "/query", input(ParameterIn::Query, Required::True)),
            (
                "header",
                "/header",
                input(ParameterIn::Header, Required::True),
            ),
            (
                "cookie",
                "/cookie",
                input(ParameterIn::Cookie, Required::True),
            ),
            ("body", "/body", body(Required::True)),
            (
                "parameter_ref",
                "/parameter-ref",
                OperationBuilder::new()
                    .parameter_ref(Ref::from_response_name("since"))
                    .build(),
            ),
            (
                "body_ref",
                "/body-ref",
                OperationBuilder::new()
                    .request_body_ref(Some(Ref::from_response_name("filter")))
                    .build(),
            ),
            (
                "optional_query",
                "/optional-query",
                input(ParameterIn::Query, Required::False),
            ),
            ("optional_body", "/optional-body", body(Required::False)),
        ]
    }

    fn reading(module: &str, action: &str, path: &str) -> BackgroundActivityProvider {
        let mut provider = valid(module);
        provider.read = format!("/api/{module}/v1{path}");
        provider.tool = format!("{module}_{action}");
        provider
    }

    fn valid(module: &str) -> BackgroundActivityProvider {
        BackgroundActivityProvider::new(
            format!("{module}.scan"),
            "Scans",
            "folder",
            Audience::ModuleReader,
            format!("/api/{module}/v1/status"),
            format!("{module}_status"),
        )
        .details(format!("/{module}/jobs"))
    }

    /// Accepted providers, and refused modules with the reason.
    fn admit(
        parts: Vec<Part>,
    ) -> (
        Vec<BackgroundActivityProvider>,
        Vec<(&'static str, &'static str)>,
    ) {
        let mut registry = Registry::default();
        for part in parts {
            registry.register(Box::new(part)).unwrap();
        }
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        validators.register::<RouteSpec>(Box::new(Known)).unwrap();
        validators.register::<ToolSpec>(Box::new(Known)).unwrap();
        let collected = collect(&order, &validators).unwrap();
        let accepted = collected
            .contributions
            .get::<BackgroundActivityProvider>()
            .map(|(_, provider)| provider.clone())
            .collect();
        let refused = collected
            .refused
            .iter()
            .map(|refused| (refused.module, refused.reason))
            .collect();
        (accepted, refused)
    }

    fn ids(providers: &[BackgroundActivityProvider]) -> Vec<&str> {
        providers.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn activity_provider_rejects_foreign_read_and_route() {
        type Break = fn(&mut BackgroundActivityProvider);
        let cases: [(Break, &str); 12] = [
            (|p| p.read = "/api/files/v1/status".into(), BAD_READ),
            (|p| p.read = "https://example.com/status".into(), BAD_READ),
            (|p| p.read = "/api/photos/v1/items/{id}".into(), BAD_READ),
            (|p| p.read = "/api/photos/v1/scan".into(), BAD_READ),
            (|p| p.tool = "files_status".into(), BAD_TOOL),
            (|p| p.details = Some("/files/jobs".into()), BAD_DETAILS),
            (
                |p| p.details = Some("https://example.com".into()),
                BAD_DETAILS,
            ),
            (
                |p| p.details = Some("/photos/item/{id}".into()),
                BAD_DETAILS,
            ),
            (|p| p.id = "files.scan".into(), BAD_ID),
            (|p| p.label = "<b>Scans</b>".into(), BAD_LABEL),
            (|p| p.icon = "rocket".into(), BAD_ICON),
            (
                |p| {
                    p.phase_labels.insert("scanning".into(), "<i>x</i>".into());
                },
                BAD_PHASE_LABELS,
            ),
        ];
        let mut providers: Vec<_> = cases
            .iter()
            .map(|(broken, _)| {
                let mut provider = valid("photos");
                broken(&mut provider);
                provider
            })
            .collect();
        providers.push(valid("photos"));

        let (accepted, refused) = admit(vec![
            Part {
                id: "files",
                providers: vec![valid("files")],
            },
            Part {
                id: "photos",
                providers,
            },
        ]);

        // The valid provider beside the refused ones, and its neighbour, stay.
        assert_eq!(ids(&accepted), ["files.scan", "photos.scan"]);
        let expected: Vec<_> = cases.iter().map(|(_, why)| ("photos", *why)).collect();
        assert_eq!(refused, expected);
    }

    #[test]
    fn activity_provider_refuses_references_a_client_would_rewrite() {
        let reads: Vec<_> = extra_reads()
            .into_iter()
            .filter(|(_, path, _)| path.contains(['.', '\\']))
            .collect();
        let details = ["/photos/..", "/photos/./jobs", "/photos/../files/jobs"];
        let mut providers: Vec<_> = reads
            .iter()
            .map(|(action, path, _)| reading("photos", action, path))
            .collect();
        providers.extend(details.map(|route| valid("photos").details(route)));
        providers.push(valid("photos"));

        let (accepted, refused) = admit(vec![Part {
            id: "photos",
            providers,
        }]);

        assert_eq!(ids(&accepted), ["photos.scan"]);
        let expected: Vec<_> = reads
            .iter()
            .map(|_| ("photos", BAD_READ))
            .chain(details.map(|_| ("photos", BAD_DETAILS)))
            .collect();
        assert_eq!(refused, expected);
    }

    #[test]
    fn activity_provider_refuses_reads_with_required_inputs() {
        let required = [
            "query",
            "header",
            "cookie",
            "body",
            "parameter_ref",
            "body_ref",
        ];
        let providers = required
            .iter()
            .map(|action| reading("photos", action, &format!("/{}", action.replace('_', "-"))))
            .collect();

        let (accepted, refused) = admit(vec![
            Part {
                id: "files",
                providers: vec![reading("files", "optional_query", "/optional-query")],
            },
            Part {
                id: "music",
                providers: vec![reading("music", "optional_body", "/optional-body")],
            },
            Part {
                id: "photos",
                providers,
            },
        ]);

        assert_eq!(ids(&accepted), ["files.scan", "music.scan"]);
        assert_eq!(refused, required.map(|_| ("photos", BAD_READ)));
    }

    #[test]
    fn activity_provider_rejects_oversized_manifest() {
        const IDS: [&str; 17] = [
            "m00", "m01", "m02", "m03", "m04", "m05", "m06", "m07", "m08", "m09", "m10", "m11",
            "m12", "m13", "m14", "m15", "m16",
        ];
        let parts = |provider: fn(&str) -> BackgroundActivityProvider| {
            IDS.iter()
                .map(|id| Part {
                    id,
                    providers: vec![provider(id)],
                })
                .collect()
        };

        let (accepted, refused) = admit(parts(valid));
        assert_eq!(accepted.len(), MAX_PROVIDERS);
        assert_eq!(refused, [("m16", TOO_MANY)]);

        let (accepted, refused) = admit(parts(|id| {
            (0..MAX_PHASE_LABELS).fold(valid(id), |p, i| {
                p.phase_label(format!("phase-{i}"), "x".repeat(MAX_LABEL_BYTES))
            })
        }));
        let bytes: usize = accepted
            .iter()
            .map(|provider| serde_json::to_vec(provider).unwrap().len())
            .sum();
        assert!(bytes <= MAX_DESCRIPTOR_BYTES, "{bytes}");
        assert!(accepted.len() < MAX_PROVIDERS, "{}", accepted.len());
        assert_eq!(accepted.len() + refused.len(), IDS.len());
        assert!(
            refused.iter().all(|(_, why)| *why == TOO_LARGE),
            "{refused:?}"
        );

        let (accepted, refused) = admit(vec![Part {
            id: "files",
            providers: vec![valid("files"), valid("files")],
        }]);
        assert_eq!(ids(&accepted), ["files.scan"]);
        assert_eq!(refused, [("files", SECOND_PROVIDER)]);
    }

    #[test]
    fn module_contract_round_trips_activity_contribution() {
        assert_eq!(BackgroundActivityProvider::KIND, "background-activity");
        let mut provider = valid("files").phase_label("scanning", "Scanning mounts");
        provider.audience = Audience::HouseholdManager;

        let payload = serde_json::to_string(&provider).unwrap();

        assert_eq!(
            serde_json::from_str::<Value>(&payload).unwrap(),
            json!({
                "id": "files.scan",
                "label": "Scans",
                "icon": "folder",
                "audience": "household_manager",
                "read": "/api/files/v1/status",
                "tool": "files_status",
                "details": "/files/jobs",
                "phase_labels": {"scanning": "Scanning mounts"},
            })
        );
        assert_eq!(
            serde_json::from_str::<BackgroundActivityProvider>(&payload).unwrap(),
            provider
        );
        // A module cannot smuggle in markup or a URL of its own.
        let mut extra: Value = serde_json::from_str(&payload).unwrap();
        extra["markup"] = "<b/>".into();
        assert!(serde_json::from_value::<BackgroundActivityProvider>(extra).is_err());
    }

    #[test]
    fn snapshot_orders_rows_and_keeps_unknown_values_absent() {
        let snapshot = BackgroundActivitySnapshot::new(
            OffsetDateTime::UNIX_EPOCH,
            7,
            vec![
                ActivityRow::new(Phase::Queued).backlog(Count::new(0, Unit::Photos)),
                ActivityRow::new(Phase::Running)
                    .label("scanning")
                    .progress(Progress::Indeterminate { processed: None }),
                ActivityRow::new(Phase::Blocked),
                ActivityRow::new(Phase::RetryWait)
                    .wait(Wait::new(WaitReason::RetryBackoff).retry_at(OffsetDateTime::UNIX_EPOCH)),
            ],
        )
        .unwrap();

        assert_eq!(
            serde_json::to_value(&snapshot).unwrap(),
            json!({
                "version": 1,
                "observed_at": "1970-01-01T00:00:00Z",
                "acl_epoch": 7,
                "rows": [
                    {"phase": "blocked"},
                    {"phase": "retry_wait", "wait": {
                        "reason": "retry_backoff", "retry_at": "1970-01-01T00:00:00Z"}},
                    {"phase": "running", "label": "scanning",
                        "progress": {"kind": "indeterminate"}},
                    {"phase": "queued", "backlog": {"count": 0, "unit": "photos"}},
                ],
            })
        );
    }

    #[test]
    fn snapshot_refuses_impossible_rows_and_stays_within_budget() {
        let new = |rows| BackgroundActivitySnapshot::new(OffsetDateTime::UNIX_EPOCH, 0, rows);
        let progress = |done, total| {
            ActivityRow::new(Phase::Running).progress(Progress::Determinate {
                done,
                total,
                unit: Unit::Items,
            })
        };
        let running = ActivityRow::new(Phase::Running);
        assert_eq!(
            new(vec![running.clone(), running.clone()]),
            Err(SnapshotError::DuplicatePhase)
        );
        assert_eq!(new(vec![progress(3, 2)]), Err(SnapshotError::Progress));
        assert_eq!(new(vec![progress(0, 0)]), Err(SnapshotError::Progress));
        assert_eq!(new(vec![running.label("<b>")]), Err(SnapshotError::Label));

        let fullest = [
            Phase::Blocked,
            Phase::RetryWait,
            Phase::Running,
            Phase::Queued,
        ]
        .map(|phase| {
            let mut count = Count::new(u64::MAX, Unit::Mounts);
            count.at_least = true;
            ActivityRow::new(phase)
                .label("x".repeat(MAX_KEY_BYTES))
                .backlog(count)
                .wait(Wait::new(WaitReason::SourceUnavailable).retry_at(OffsetDateTime::UNIX_EPOCH))
                .progress(Progress::Determinate {
                    done: u64::MAX,
                    total: u64::MAX,
                    unit: Unit::Photos,
                })
        });
        let snapshot = new(fullest.to_vec()).unwrap();
        assert!(serde_json::to_vec(&snapshot).unwrap().len() <= MAX_SNAPSHOT_BYTES);
    }
}
