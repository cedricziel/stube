//! The tool-call pipeline (mcp-host design D2 step 8, tasks 5.3 and 5.4): validate the
//! arguments, dispatch to the owning module, and check that the result matches the tool's
//! output schema before anything reaches the client.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures_util::FutureExt as _;
use rmcp::model::{
    Annotations, CallToolResponse, CallToolResult, ContentBlock, ErrorData, MetaObject, Role,
    TextContent,
};
use serde_json::Value;
use stube_sdk::mcp::{CallConfirmation, OutputTrust, ToolCallCtx, ToolReplay};
use stube_sdk::{BoxFuture, CoreProblem, FieldError, Principal, Problem, TxScope};

/// The `_meta` key of the RFC 9457 problem a failed call carries.
pub const PROBLEM_META: &str = "dev.stube/problem";

/// The `_meta` key marking content the user or an outside party controls (design D11).
pub const PROVENANCE_META: &str = "dev.stube/provenance";

use crate::audit::Verdict;
use crate::catalog::{Catalog, View};
use crate::confirm::{
    Caller, Confirm, Decision, Request, Target, always_asks, needs_confirmation, required,
};

/// What a tool returned: the structured value, and the same value as the mirrored text
/// block MCP requires next to `structuredContent`.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// The value to send as `structuredContent`.
    pub structured: Value,
    /// Its pretty-printed mirror.
    pub text: String,
    /// Whether the tool's output is the host's own.
    pub trust: OutputTrust,
}

/// Routes a tool call to the module that contributed it.
pub trait Dispatch: Send + Sync {
    /// Read a registered resource after checking view in the caller's household.
    fn read_resource<'a>(
        &'a self,
        _ctx: &'a dyn ToolCallCtx,
        _id: stube_sdk::GlobalId,
    ) -> BoxFuture<'a, Result<stube_sdk::mcp::ResourceContents, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    /// What the module `owner` calls the object that `action` changes.
    fn target<'a>(
        &'a self,
        _owner: &'a str,
        _action: &'a str,
        _ctx: &'a dyn ToolCallCtx,
        _args: &'a Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// Whether the module `owner` wants this call of `action` approved whatever the person
    /// allowed before.
    fn confirmation<'a>(
        &'a self,
        _owner: &'a str,
        _action: &'a str,
        _ctx: &'a dyn ToolCallCtx,
        _args: &'a Value,
    ) -> BoxFuture<'a, CallConfirmation> {
        Box::pin(async { CallConfirmation::Always })
    }

    /// Calls `action` of the module `owner`.
    fn call<'a>(
        &'a self,
        owner: &'a str,
        action: &'a str,
        ctx: &'a dyn ToolCallCtx,
        args: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>>;
}

/// Why a call did not produce a result.
#[derive(Debug, Clone)]
pub enum PipelineError {
    /// The tool is not in the request's view: unknown to the client.
    Unknown(String),
    /// The tool itself failed.
    Problem(Problem),
    /// The dispatch or the output schema failed; the detail is logged, never sent.
    Internal,
    /// The person has to confirm first; nothing ran.
    Ask(Box<rmcp::model::InputRequiredResult>),
}

/// What decides whether a call needs the person's confirmation.
#[derive(Debug, Clone, Copy)]
pub struct Gate<'a> {
    /// Seals questions and checks answers.
    pub confirm: &'a Confirm,
    /// Who calls and what they answered.
    pub caller: Caller<'a>,
    /// Hashes the arguments a confirmation is bound to.
    pub audit: &'a crate::audit::Audit,
}

impl std::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(name) => write!(f, "unknown tool `{name}`"),
            Self::Problem(problem) => f.write_str(problem.type_uri()),
            Self::Internal => f.write_str("internal error"),
            Self::Ask(_) => f.write_str("confirmation needed"),
        }
    }
}

impl std::error::Error for PipelineError {}

/// The catalog and the dispatcher a call runs through.
#[derive(Clone)]
pub struct Pipeline {
    pub(crate) catalog: Arc<Catalog>,
    pub(crate) dispatch: Arc<dyn Dispatch>,
}

impl std::fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pipeline").finish_non_exhaustive()
    }
}

impl Pipeline {
    /// A pipeline over `catalog` that dispatches through `dispatch`.
    #[must_use]
    pub fn new(catalog: Arc<Catalog>, dispatch: Arc<dyn Dispatch>) -> Self {
        Self { catalog, dispatch }
    }

    /// Calls the tool `name` for `view`, after validating `args` against its input schema
    /// and its result against the output schema. `gate` decides whether a destructive tool
    /// may run; without one it never does. A stored replay is not asked about
    /// again, but needs the approval that the call itself would.
    ///
    /// # Errors
    ///
    /// [`PipelineError::Unknown`] when `view` may not see the tool,
    /// [`PipelineError::Problem`] with the tool's own problem (or the argument validation),
    /// [`PipelineError::Ask`] when the person has to confirm first, and
    /// [`PipelineError::Internal`] when the output does not match its schema.
    pub async fn call(
        &self,
        name: &str,
        view: &View,
        ctx: &dyn ToolCallCtx,
        gate: Option<Gate<'_>>,
        args: Value,
    ) -> Result<Output, PipelineError> {
        let entry = self
            .catalog
            .resolve(name, view)
            .ok_or_else(|| PipelineError::Unknown(name.to_owned()))?;
        let tool = entry.tool().ok_or(PipelineError::Internal)?;
        if !args.is_object() {
            return Err(PipelineError::Problem(Problem::validation([
                FieldError::new("", "the arguments must be a JSON object"),
            ])));
        }
        if let Some(validator) = entry.input() {
            let found: Vec<_> = if tool.first_violation_only {
                validator.validate(&args).err().into_iter().collect()
            } else {
                validator.iter_errors(&args).collect()
            };
            let errors: Vec<FieldError> = found
                .iter()
                // Invalid input may itself be a bearer URL pasted instead of an ID.
                .map(|error| FieldError::new(pointer(error), error.masked().to_string()))
                .collect();
            if !errors.is_empty() {
                return Err(PipelineError::Problem(Problem::validation(errors)));
            }
        }
        if let Some(problem) = crate::core_tools::refuse_subject(name, &args) {
            return Err(PipelineError::Problem(problem));
        }
        let confirmed = admit(entry, tool, gate, &args, (self.dispatch.as_ref(), ctx)).await?;
        let result = self
            .dispatch
            .call(entry.owner(), &tool.action, ctx, args)
            .await;
        // Only a refusal (not found, conflict, validation) says that nothing happened. After
        // any other failure the tool may have taken effect, so the answer stays used and the
        // next try asks again.
        if let Err(problem) = &result
            && problem.status().is_client_error()
            && let (Some(nonce), Some(gate)) = (confirmed, gate)
            && let Some(household) = ctx.principal().household_id()
        {
            gate.confirm.release(household, nonce).await;
        }
        let structured = result.map_err(PipelineError::Problem)?;
        let Some(validator) = entry.output() else {
            return Err(PipelineError::Internal);
        };
        if let Err(error) = validator.validate(&structured) {
            tracing::error!(%error, tool = name, "a tool result does not match its output schema");
            return Err(PipelineError::Internal);
        }
        let text =
            serde_json::to_string_pretty(&structured).map_err(|_| PipelineError::Internal)?;
        Ok(Output {
            structured,
            text,
            trust: tool.output_trust,
        })
    }
}

/// Passes a call that may run, with the confirmation it used up, if any.
async fn admit(
    entry: &crate::catalog::Entry,
    tool: &stube_sdk::mcp::ToolSpec,
    gate: Option<Gate<'_>>,
    args: &Value,
    (dispatch, ctx): (&dyn Dispatch, &dyn ToolCallCtx),
) -> Result<Option<uuid::Uuid>, PipelineError> {
    let Some(gate) = gate else {
        let always = always_asks(tool, entry.owner(), args, Some(Target { dispatch, ctx })).await;
        return if always || needs_confirmation(tool) {
            Err(PipelineError::Problem(required(tool, None, always, None)))
        } else {
            Ok(None)
        };
    };
    let request = Request {
        name: entry.name(),
        owner: entry.owner(),
        scopes: entry.scopes(),
        tool,
        args,
        args_hmac: gate
            .audit
            .arguments_hmac(args)
            .ok_or(PipelineError::Internal)?,
        replayed: matches!(ctx.replay(), Some(ToolReplay::Stored(_))),
        target: Some(Target { dispatch, ctx }),
    };
    match gate
        .confirm
        .decide(request, gate.caller, std::time::SystemTime::now())
        .await
        .map_err(PipelineError::Problem)?
    {
        Decision::Run => Ok(None),
        Decision::Confirmed(nonce) => Ok(Some(nonce)),
        Decision::Ask(question) => Err(PipelineError::Ask(question)),
        Decision::Refuse(problem) => Err(PipelineError::Problem(problem)),
        Decision::Unapproved => Err(PipelineError::Unknown(entry.name().to_owned())),
    }
}

/// The call context the host hands a module: its principal, the transaction scope the
/// call runs in, and the request's cancellation token.
#[derive(Debug, Clone)]
pub struct CallCtx {
    pub(crate) replay: Option<ToolReplay>,
    principal: Principal,
    scope: TxScope,
    cancelled: tokio_util::sync::CancellationToken,
}

impl CallCtx {
    /// The context of one call.
    #[must_use]
    pub fn new(
        principal: Principal,
        scope: TxScope,
        cancelled: tokio_util::sync::CancellationToken,
    ) -> Self {
        Self {
            principal,
            scope,
            cancelled,
            replay: None,
        }
    }
}

impl ToolCallCtx for CallCtx {
    fn replay(&self) -> Option<&ToolReplay> {
        self.replay.as_ref()
    }
    fn principal(&self) -> &Principal {
        &self.principal
    }

    fn scope(&self) -> &TxScope {
        &self.scope
    }

    fn progress(&self, done: f64, total: Option<f64>, message: Option<&str>) {
        tracing::debug!(done, ?total, ?message, "tool progress");
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.is_cancelled()
    }
}

/// The successful result, with the mirrored text block and, for untrusted output, its
/// provenance and assistant-only audience.
#[must_use]
pub fn success(output: &Output) -> CallToolResult {
    let mut block = TextContent::new(output.text.clone());
    let mut result = CallToolResult::structured(output.structured.clone());
    if output.trust == OutputTrust::UserControlled {
        let sources = provenance_sources(&output.structured);
        let mut meta = MetaObject::new();
        meta.insert(
            PROVENANCE_META.to_owned(),
            serde_json::json!({"trust": "untrusted", "sources": sources}),
        );
        result.meta = Some(meta);
        let mut annotations = Annotations::default();
        annotations.audience = Some(vec![Role::Assistant]);
        block = block.with_annotations(annotations);
    }
    result.content = vec![ContentBlock::Text(block)];
    result
}

/// The tool-level error result: the problem in the text block and in `_meta`.
#[must_use]
pub fn failure(problem: &Problem) -> CallToolResult {
    let text = problem
        .detail()
        .or_else(|| full_storage(problem))
        .unwrap_or_else(|| problem.title());
    let mut result = CallToolResult::error(vec![ContentBlock::text(text)]);
    let mut meta = MetaObject::new();
    meta.insert(
        PROBLEM_META.to_owned(),
        serde_json::to_value(problem).unwrap_or(Value::Null),
    );
    result.meta = Some(meta);
    result
}

/// Which storage an `insufficient-storage` with a `scope` found full, in the words the
/// apps use. A client that shows only the text would otherwise not learn it.
fn full_storage(problem: &Problem) -> Option<&'static str> {
    if problem.type_uri() != CoreProblem::InsufficientStorage.type_uri() {
        return None;
    }
    match problem.extensions().get("scope")?.as_str()? {
        "account" => Some(
            "Your storage is full. Delete files for good or ask a household admin for more space.",
        ),
        "household" => {
            Some("This household's storage is full. Ask a household admin for more space.")
        }
        "instance" => Some("The server is out of space. Ask whoever runs it to make room."),
        _ => None,
    }
}

/// The type `stube-search` answers with when the worker that reads the query is away.
const SEMANTIC_UNAVAILABLE: &str = "urn:stube:problem:search:semantic-unavailable";

/// Whether the client can act on a problem, so the call ends as a tool error that carries
/// it (design D7). Three have server statuses, but say what to do: `not-ready` to try again,
/// `insufficient-storage` to make room, and `search:semantic-unavailable` to search by words.
pub(crate) fn is_tool_problem(problem: &Problem) -> bool {
    let known = [CoreProblem::NotReady, CoreProblem::InsufficientStorage];
    !problem.status().is_server_error()
        || problem.type_uri() == SEMANTIC_UNAVAILABLE
        || known
            .iter()
            .any(|known| problem.type_uri() == known.type_uri())
}

/// The JSON-RPC error a pipeline failure becomes, if it is the server's and not the
/// tool's: an unknown tool is `-32602` and an internal failure is `-32603` (design D2).
#[must_use]
pub fn jsonrpc_error(error: &PipelineError) -> Option<ErrorData> {
    match error {
        PipelineError::Unknown(name) => Some(ErrorData::invalid_params(
            format!("Unknown tool: {name}"),
            None,
        )),
        PipelineError::Internal => Some(ErrorData::internal_error("Internal error", None)),
        PipelineError::Problem(problem) if !is_tool_problem(problem) => {
            Some(ErrorData::internal_error("Internal error", None))
        }
        PipelineError::Problem(_) | PipelineError::Ask(_) => None,
    }
}

/// Runs a call, mapping its outcome to the MCP result: a success with its mirrored block,
/// a tool-level error for the tool's own problems, and a protocol error for anything the
/// client cannot act on. A panic is caught, logged, and replaced by a generic `-32603`
/// (task 5.4).
///
/// Alongside the result comes the [`Verdict`] to audit, or `None` for a tool the caller may
/// not see.
pub async fn settle(
    call: impl Future<Output = Result<Output, PipelineError>>,
) -> (Result<CallToolResponse, ErrorData>, Option<Verdict>) {
    // A tool call may run on a task of its own, outside the request that brought it.
    let call = stube_sdk::database::watch(call);
    match AssertUnwindSafe(call).catch_unwind().await {
        Ok(result) => {
            let verdict = Verdict::of(&result);
            let mapped = match result {
                Ok(output) => Ok(success(&output).into()),
                Err(PipelineError::Problem(problem)) if is_tool_problem(&problem) => {
                    Ok(failure(&problem).into())
                }
                Err(PipelineError::Ask(question)) => Ok((*question).into()),
                Err(error) => Err(jsonrpc_error(&error)
                    .unwrap_or_else(|| ErrorData::internal_error("Internal error", None))),
            };
            (mapped, verdict)
        }
        Err(payload) => {
            let detail = payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic".to_owned());
            tracing::error!(detail, "a tool call panicked");
            (
                Err(ErrorData::internal_error("Internal error", None)),
                Some(Verdict::panicked()),
            )
        }
    }
}

/// The identifiers untrusted output names: every `id` string and `uri` in it.
fn provenance_sources(value: &Value) -> Vec<String> {
    fn walk(value: &Value, sources: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    if matches!(key.as_str(), "id" | "uri")
                        && let Some(text) = value.as_str()
                    {
                        sources.push(text.to_owned());
                    }
                    walk(value, sources);
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk(item, sources);
                }
            }
            _ => {}
        }
    }
    let mut sources = Vec::new();
    walk(value, &mut sources);
    sources
}

/// The JSON pointer an argument error points at.
///
/// `jsonschema` reports a missing required property against the object itself and names
/// the property only in its message (`"name" is a required property`), so that case is
/// turned back into the property's pointer.
fn pointer(error: &jsonschema::ValidationError<'_>) -> String {
    let instance = error.instance_path().to_string();
    if !instance.is_empty() {
        return instance;
    }
    if error.schema_path().to_string() == "/required"
        && let Some(name) = error
            .to_string()
            .strip_prefix('"')
            .and_then(|rest| rest.split('"').next())
    {
        return format!("/{}", name.replace('~', "~0").replace('/', "~1"));
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use stube_sdk::mcp::{ToolAnnotations, ToolSpec};
    use stube_sdk::principal::Scopes;
    use stube_sdk::{Jti, Principal, PrincipalKind, TxScope};

    use super::*;
    use crate::catalog::Entry;

    fn tool() -> ToolSpec {
        ToolSpec::builder("create", "Create", "Creates an item")
            .input_schema(serde_json::json!({
                "type": "object",
                "properties": {"name": {"type": "string"}},
                "required": ["name"],
                "additionalProperties": false,
            }))
            .output_schema(serde_json::json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "name": {"type": "string"},
                },
                "required": ["id", "name"],
                "additionalProperties": false,
            }))
            .annotations(ToolAnnotations::new(false, false, false, false))
            .build()
            .unwrap()
    }

    fn catalog() -> Arc<Catalog> {
        Arc::new(Catalog::new([("demo_create".to_owned(), tool())]))
    }

    fn view() -> View {
        View::new(
            Scopes::from_iter(["demo:write"]),
            ["demo".to_owned()].into_iter().collect(),
            vec!["demo_create".to_owned()],
        )
    }

    struct Ctx {
        principal: Principal,
        scope: TxScope,
    }

    impl Ctx {
        fn new() -> Self {
            let household = stube_sdk::HouseholdId::new();
            Self {
                principal: Principal::mint(
                    PrincipalKind::Agent,
                    Jti::new("t"),
                    Scopes::from_iter(["demo:write"]),
                )
                .with_household_id(household)
                .with_account_id(stube_sdk::AccountId::new()),
                scope: TxScope::for_job(household, "mcp.demo_create"),
            }
        }
    }

    impl ToolCallCtx for Ctx {
        fn principal(&self) -> &Principal {
            &self.principal
        }

        fn scope(&self) -> &TxScope {
            &self.scope
        }

        fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}

        fn is_cancelled(&self) -> bool {
            false
        }
    }

    /// A dispatcher that counts calls and answers what it was told.
    struct Spy {
        answer: Value,
        calls: AtomicUsize,
        says: CallConfirmation,
    }

    impl Dispatch for Spy {
        fn confirmation<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a dyn ToolCallCtx,
            _: &'a Value,
        ) -> BoxFuture<'a, CallConfirmation> {
            let says = self.says;
            Box::pin(async move { says })
        }

        fn call<'a>(
            &'a self,
            owner: &'a str,
            action: &'a str,
            _: &'a dyn ToolCallCtx,
            _: Value,
        ) -> BoxFuture<'a, Result<Value, Problem>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let answer = self.answer.clone();
            Box::pin(async move {
                assert_eq!(owner, "demo");
                assert_eq!(action, "create");
                Ok(answer)
            })
        }
    }

    fn pipeline(answer: Value) -> (Pipeline, Arc<Spy>) {
        let spy = Arc::new(Spy {
            answer,
            calls: AtomicUsize::new(0),
            says: CallConfirmation::AsTool,
        });
        (Pipeline::new(catalog(), spy.clone()), spy)
    }

    #[tokio::test]
    async fn invalid_arguments_do_not_dispatch() {
        let (pipeline, spy) =
            pipeline(serde_json::json!({"id": "stube:demo:item:x", "name": "Box"}));

        let error = pipeline
            .call(
                "demo_create",
                &view(),
                &Ctx::new(),
                None,
                serde_json::json!({}),
            )
            .await
            .unwrap_err();

        let PipelineError::Problem(problem) = error else {
            panic!("not a problem: {error:?}");
        };
        let errors = problem
            .extensions()
            .get("errors")
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(errors[0]["pointer"], "/name");
        assert_eq!(spy.calls.load(Ordering::SeqCst), 0, "the tool was called");
    }

    #[tokio::test]
    async fn a_call_that_always_asks_is_refused_without_a_gate() {
        let mut marked = tool();
        marked.may_always_confirm = Some("when it rings for other people".to_owned());
        for (says, runs) in [(CallConfirmation::Always, 0), (CallConfirmation::AsTool, 1)] {
            let spy = Arc::new(Spy {
                answer: serde_json::json!({"id": "stube:demo:item:x", "name": "Box"}),
                calls: AtomicUsize::new(0),
                says,
            });
            let catalog = Arc::new(Catalog::new([("demo_create".to_owned(), marked.clone())]));

            let result = Pipeline::new(catalog, spy.clone())
                .call(
                    "demo_create",
                    &view(),
                    &Ctx::new(),
                    None,
                    serde_json::json!({"name": "Box"}),
                )
                .await;

            assert_eq!(spy.calls.load(Ordering::SeqCst), runs);
            if says == CallConfirmation::Always {
                let Err(PipelineError::Problem(problem)) = result else {
                    panic!("not refused: {result:?}");
                };
                assert_eq!(problem.type_uri(), crate::confirm::REQUIRED);
            }
        }
    }

    #[tokio::test]
    async fn result_is_structured_and_mirrored() {
        let answer = serde_json::json!({"id": "stube:demo:item:x", "name": "Box"});
        let (pipeline, _) = pipeline(answer.clone());

        let output = pipeline
            .call(
                "demo_create",
                &view(),
                &Ctx::new(),
                None,
                serde_json::json!({"name": "Box"}),
            )
            .await
            .unwrap();

        assert_eq!(output.structured, answer);
        assert_eq!(output.text, serde_json::to_string_pretty(&answer).unwrap());
    }

    #[tokio::test]
    async fn non_conforming_output_is_internal_error() {
        let (pipeline, _) = pipeline(serde_json::json!({"unexpected": true}));

        let error = pipeline
            .call(
                "demo_create",
                &view(),
                &Ctx::new(),
                None,
                serde_json::json!({"name": "Box"}),
            )
            .await
            .unwrap_err();

        assert!(matches!(error, PipelineError::Internal), "{error:?}");
    }

    fn problem_meta(result: &CallToolResult) -> &Value {
        &result.meta.as_ref().unwrap()[PROBLEM_META]
    }

    #[test]
    fn a_tool_that_finds_no_room_says_which_storage_is_full() {
        let text = |problem: &Problem| {
            let result = failure(problem);
            result.content[0].as_text().unwrap().text.clone()
        };
        let full = || Problem::core(CoreProblem::InsufficientStorage);
        for (scope, words) in [
            ("account", "Your storage is full."),
            ("household", "This household's storage is full."),
            ("instance", "The server is out of space."),
        ] {
            let said = text(&full().with_extension("scope", scope));
            assert!(said.starts_with(words), "{scope}: {said}");
        }
        assert_eq!(text(&full()), full().title());
        assert_eq!(
            text(&full().with_extension("scope", "moon")),
            full().title()
        );
        let detailed = full()
            .with_extension("scope", "household")
            .with_detail("the import needs 3 MB more");
        assert_eq!(text(&detailed), "the import needs 3 MB more");
    }

    #[test]
    fn precondition_failed_maps_to_tool_error() {
        let result = failure(&Problem::core(CoreProblem::PreconditionFailed));

        assert_eq!(result.is_error, Some(true));
        assert_eq!(
            problem_meta(&result)["type"],
            "urn:stube:problem:precondition-failed"
        );
        assert!(
            result.content[0]
                .as_text()
                .is_some_and(|text| !text.text.is_empty()),
            "{result:?}"
        );
    }

    #[test]
    fn hidden_object_is_not_found() {
        let result = failure(&Problem::core(CoreProblem::NotFound));

        assert_eq!(result.is_error, Some(true));
        assert_eq!(problem_meta(&result)["type"], "urn:stube:problem:not-found");
    }

    #[test]
    fn visible_readonly_object_is_forbidden() {
        let result = failure(&Problem::core(CoreProblem::Forbidden));

        assert_eq!(result.is_error, Some(true));
        assert_eq!(problem_meta(&result)["type"], "urn:stube:problem:forbidden");
    }

    #[test]
    fn user_controlled_output_carries_provenance() {
        let output = Output {
            structured: serde_json::json!({"id": "stube:demo:item:x", "name": "Box"}),
            text: "{}".to_owned(),
            trust: OutputTrust::UserControlled,
        };

        let result = success(&output);

        let provenance = &result.meta.as_ref().unwrap()[PROVENANCE_META];
        assert_eq!(provenance["trust"], "untrusted");
        assert_eq!(
            provenance["sources"],
            serde_json::json!(["stube:demo:item:x"])
        );
        assert_eq!(
            result.content[0]
                .as_text()
                .unwrap()
                .annotations
                .as_ref()
                .unwrap()
                .audience,
            Some(vec![Role::Assistant])
        );
    }

    #[tokio::test]
    async fn a_busy_or_full_server_is_a_tool_error_and_a_fault_is_not() {
        let settled = |problem| settle(async { Err(PipelineError::Problem(problem)) });
        let unavailable = |name| {
            let status = http::StatusCode::SERVICE_UNAVAILABLE;
            Problem::module("search", name, status, "Unavailable")
        };

        for (problem, name) in [
            (Problem::core(CoreProblem::NotReady), "not-ready"),
            (
                Problem::core(CoreProblem::InsufficientStorage),
                "insufficient-storage",
            ),
            (
                unavailable("semantic-unavailable"),
                "search:semantic-unavailable",
            ),
        ] {
            let (result, verdict) = settled(problem).await;
            let Ok(CallToolResponse::Complete(result)) = result else {
                panic!("not a tool result: {result:?}");
            };
            assert_eq!(result.is_error, Some(true));
            let type_uri = format!("urn:stube:problem:{name}");
            assert_eq!(problem_meta(&result)["type"], type_uri);
            assert_eq!(verdict.unwrap().outcome, crate::audit::Outcome::ToolError);
        }

        for problem in [Problem::core(CoreProblem::Internal), unavailable("other")] {
            let (result, verdict) = settled(problem).await;
            assert_eq!(
                result.unwrap_err().code,
                rmcp::model::ErrorCode::INTERNAL_ERROR
            );
            assert_eq!(
                verdict.unwrap().outcome,
                crate::audit::Outcome::InternalError
            );
        }
    }

    #[tokio::test]
    async fn unknown_tool_is_32602() {
        let error = jsonrpc_error(&PipelineError::Unknown("demo_nope".to_owned())).unwrap();

        assert_eq!(error.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        assert!(error.message.contains("demo_nope"));
    }

    #[tokio::test]
    async fn panic_hides_detail() {
        let (result, verdict) =
            settle(async { panic!("the secret is in the panic message") }).await;

        assert_eq!(verdict, Some(Verdict::panicked()));
        let error = result.unwrap_err();
        assert_eq!(error.code, rmcp::model::ErrorCode::INTERNAL_ERROR);
        assert!(!error.message.contains("secret"), "{}", error.message);
    }

    /// The catalog's entries are reachable for the pipeline, which keeps `Entry` useful.
    #[test]
    fn the_catalog_exposes_its_entry() {
        let catalog = catalog();
        let entry: &Entry = catalog.entry("demo_create").unwrap();
        assert!(entry.input().is_some());
        assert!(entry.output().is_some());
    }
}
