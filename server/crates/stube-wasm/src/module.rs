//! Makes a package a module like any other (design D3 and D7).

use std::fmt::Write as _;
use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use axum::extract::{Extension, State};
use axum::http::Method;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use nix::fcntl::OFlag;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use stube_sdk::http::{HouseholdPrincipal, Json};
use stube_sdk::mcp::{Exposure, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec};
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::openapi::openapi::{RefOr, Schema};
use stube_sdk::records::{Records, Role};
use stube_sdk::route::{IdempotencyMode, ScopeLevel};
use stube_sdk::{
    BoxFuture, Capability, Contributions, CoreProblem, FieldError, IdempotencyCompletion, Manifest,
    Module, ModuleCtx, ModuleError, Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
};
use uuid::Uuid;

use crate::records::rank;
use crate::schema::ObjectSchema;
use crate::{CallError, Caller, Host, LoadError, Loaded, Rights, Tool};

/// Why a package was left out.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PackageError {
    /// A file is missing or cannot be read.
    #[error("cannot read `{file}`: {error}")]
    Read {
        /// The name of the file in the package.
        file: &'static str,
        /// What went wrong.
        error: std::io::Error,
    },
    /// `module.toml` is not valid.
    #[error("`module.toml` is not valid: {0}")]
    Manifest(#[from] toml::de::Error),
    /// The folder has another name than the module.
    #[error("the folder must have the name of its module, `{0}`")]
    Folder(String),
    /// The name is empty, long or has control characters.
    #[error("`name` needs 1 to 40 characters on one line, without spaces around them")]
    Name,
    /// The component cannot run here.
    #[error(transparent)]
    Load(#[from] LoadError),
    /// The component did not say what it offers.
    #[error("the component did not list its actions: {0}")]
    Tools(String),
    /// An action declares something that a component may not have.
    #[error("the action `{action}` {reason}")]
    Action {
        /// The action.
        action: String,
        /// What is wrong with it.
        reason: String,
    },
}

/// `module.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Described {
    id: String,
    name: String,
    version: String,
    contract: String,
}

impl Described {
    fn read(manifest: &[u8]) -> Result<Self, PackageError> {
        let described: Self = toml::from_slice(manifest)?;
        let length = described.name.chars().count();
        if !(1..=40).contains(&length)
            || described.name.trim() != described.name
            || described.name.chars().any(char::is_control)
        {
            return Err(PackageError::Name);
        }
        Ok(described)
    }
}

/// What an action can do, for the person who decides whether to install its module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer<'a> {
    /// The action's name.
    pub action: &'a str,
    /// Its title in English.
    pub title: &'a str,
    /// What assistants are told about it.
    pub description: &'a str,
    /// What it does to records.
    pub effect: Rights,
    /// Whether an assistant asks the member before every call.
    pub asks: bool,
}

struct Action {
    spec: ToolSpec,
    input: ObjectSchema,
    output: ObjectSchema,
    rights: Rights,
}

struct Inner {
    id: &'static str,
    name: &'static str,
    version: &'static str,
    contract: &'static str,
    digest: String,
    component: Loaded,
    actions: Vec<Action>,
}

/// A package that was read, compiled and asked for its actions. Each clone is a module that
/// can be registered once.
pub struct Package {
    inner: Arc<Inner>,
    ctx: OnceLock<ModuleCtx>,
}

impl Clone for Package {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            ctx: OnceLock::new(),
        }
    }
}

impl std::fmt::Debug for Package {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Package")
            .field("id", &self.inner.id)
            .field("version", &self.inner.version)
            .finish_non_exhaustive()
    }
}

/// The contract wants names that live as long as the server. Packages are read at startup and
/// when an administrator asks for a version, so this stays small.
fn keep(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// Most bytes of `module.toml`.
pub const MANIFEST: usize = 64 << 10;

/// The bytes of one file. A device or a pipe could keep the server from starting, so only a
/// regular file is read, and never more than `limit` of it. Opening never waits, and the open
/// file is checked again, because the path can change after the first check.
fn bounded(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    let regular = |found: std::fs::Metadata| {
        let error = || std::io::Error::other("it is not a file");
        found.is_file().then_some(()).ok_or_else(error)
    };
    regular(std::fs::metadata(path)?)?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(OFlag::O_NONBLOCK.bits())
        .open(path)?;
    regular(file.metadata()?)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        let error = format!("it has more than {limit} bytes");
        return Err(std::io::Error::other(error));
    }
    Ok(bytes)
}

async fn read(folder: &Path, file: &'static str, limit: usize) -> Result<Vec<u8>, PackageError> {
    let path = folder.join(file);
    tokio::task::spawn_blocking(move || bounded(&path, limit))
        .await
        .unwrap_or_else(|error| Err(error.into()))
        .map_err(|error| PackageError::Read { file, error })
}

impl Package {
    /// The ID that `module.toml` in `folder` gives, even where the package cannot run.
    #[must_use]
    pub fn claimed_id(folder: &Path) -> Option<String> {
        let bytes = bounded(&folder.join("module.toml"), MANIFEST).ok()?;
        let described: toml::Table = toml::from_slice(&bytes).ok()?;
        Some(described.get("id")?.as_str()?.to_owned())
    }

    /// Reads the package in `folder`. Whether the module fits beside the others is for the
    /// registry to say.
    ///
    /// # Errors
    ///
    /// See [`PackageError`].
    pub async fn read(host: &Host, folder: &Path) -> Result<Self, PackageError> {
        let described = Described::read(&read(folder, "module.toml", MANIFEST).await?)?;
        if folder.file_name() != Some(described.id.as_ref()) {
            return Err(PackageError::Folder(described.id));
        }
        let component = read(folder, "module.wasm", host.limits.component).await?;
        Self::build(host, described, &component).await
    }

    /// The package made of the bytes of `module.toml` and `module.wasm`. Nothing says yet
    /// whether its ID is a valid one.
    ///
    /// # Errors
    ///
    /// See [`PackageError`].
    pub async fn from_files(
        host: &Host,
        manifest: &[u8],
        component: &[u8],
    ) -> Result<Self, PackageError> {
        Self::build(host, Described::read(manifest)?, component).await
    }

    async fn build(host: &Host, described: Described, bytes: &[u8]) -> Result<Self, PackageError> {
        let component = host.load(bytes)?;
        let actions = component.tools().await.map_err(PackageError::Tools)?;
        let actions = actions.into_iter().map(action).collect::<Result<_, _>>()?;
        Ok(Self {
            inner: Arc::new(Inner {
                id: keep(described.id),
                name: keep(described.name),
                version: keep(described.version),
                contract: keep(described.contract),
                digest: Sha256::digest(bytes)
                    .iter()
                    .fold(String::new(), |mut hex, byte| {
                        let _ = write!(hex, "{byte:02x}");
                        hex
                    }),
                component,
                actions,
            }),
            ctx: OnceLock::new(),
        })
    }

    /// The module's ID.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.inner.id
    }

    /// The module's name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.inner.name
    }

    /// What its actions can do, in the order of the component.
    pub fn offers(&self) -> impl Iterator<Item = Offer<'_>> {
        self.inner.actions.iter().map(|action| Offer {
            action: &action.spec.action,
            title: &action.spec.title,
            description: &action.spec.description,
            effect: action.rights,
            asks: action.spec.always_confirm,
        })
    }

    /// The module's version.
    #[must_use]
    pub fn version(&self) -> &'static str {
        self.inner.version
    }

    /// The SHA-256 of the component, in hexadecimal, to compare with a release.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.inner.digest
    }
}

/// Takes from a declaration what the host relies on, and refuses what it cannot grant (D6).
fn action(tool: Tool) -> Result<Action, PackageError> {
    let name = tool.action;
    let refuse = |reason: String| PackageError::Action {
        action: name.clone(),
        reason,
    };
    let slug = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_';
    if name.is_empty() || !name.bytes().all(slug) {
        return Err(refuse("may only have a-z, 0-9 and _ in its name".into()));
    }
    let stored = |text: &str| !text.contains(|c: char| c.is_control() && !"\n\r\t".contains(c));
    let mut titles = tool.title_in.iter().map(|(_, title)| title);
    if !(stored(&tool.title) && stored(&tool.description) && titles.all(|title| stored(title))) {
        return Err(refuse("has control characters in its texts".into()));
    }
    if !tool.extra_scopes.is_empty() {
        return Err(refuse("asks for scopes of its own".into()));
    }
    let schema = |text: &str, which: &str| {
        ObjectSchema::read(text)
            .map_err(|reason| refuse(format!("has an {which} schema that {reason}")))
    };
    let (input, output) = (
        schema(&tool.input_schema, "input")?,
        schema(&tool.output_schema, "output")?,
    );
    let hints = tool.annotations;
    let rights = match (hints.read_only, hints.destructive) {
        (true, true) => return Err(refuse("is both read-only and destructive".into())),
        (true, false) => Rights::Read,
        (false, false) => Rights::Write,
        (false, true) => Rights::Delete,
    };
    let mut spec = ToolSpec::builder(&name, tool.title, tool.description)
        .input_schema(input.document.clone())
        .output_schema(output.document.clone())
        .annotations(ToolAnnotations::new(
            hints.read_only,
            hints.destructive,
            hints.idempotent,
            false,
        ))
        .exposure(if rights == Rights::Delete {
            Exposure::DeletesData
        } else {
            Exposure::Internal
        })
        .output_trust(OutputTrust::UserControlled)
        .first_violation_only()
        .rest_counterpart("POST", path(&name));
    if rights != Rights::Read {
        spec = spec.transactional_replay();
    }
    for (tag, title) in tool.title_in {
        spec = spec.title_in(tag, title);
    }
    // The host does not ask the component about single calls, so it asks the person every time.
    // An update can make an allowed action delete, so a deletion always asks.
    if rights == Rights::Delete || tool.always_confirm || tool.may_always_confirm.is_some() {
        spec = spec.always_confirm();
    }
    let spec = spec.build().map_err(|error| refuse(error.to_string()))?;
    Ok(Action {
        spec,
        input,
        output,
        rights,
    })
}

fn path(action: &str) -> String {
    format!("/actions/{action}")
}

impl Inner {
    /// The one way into the component, for both transports. A refusal is never kept for a
    /// repeat: nothing would say whose data it was made with.
    async fn run(
        &self,
        ctx: &ModuleCtx,
        actor: &Principal,
        action: &str,
        input: Value,
        replay: Option<&ToolReplay>,
    ) -> Result<Value, Problem> {
        self.answer(ctx, actor, action, input, replay)
            .await
            .map_err(Problem::not_replayable)
    }

    async fn answer(
        &self,
        ctx: &ModuleCtx,
        actor: &Principal,
        action: &str,
        input: Value,
        replay: Option<&ToolReplay>,
    ) -> Result<Value, Problem> {
        let action = self
            .actions
            .iter()
            .find(|known| known.spec.action == action)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        let records = ctx
            .shared_records()
            .map_err(|error| Problem::internal(&error))?;
        if let Some(ToolReplay::Stored(stored)) = replay {
            return again(&*records, actor, stored).await;
        }
        action.input.check(&input).map_err(|error| {
            let field = error.instance_path().to_string();
            Problem::validation([FieldError::new(field, error.masked().to_string())])
        })?;
        let caller = Caller {
            records,
            actor: actor.clone(),
            rights: action.rights,
        };
        let output = self
            .component
            .call(caller, &action.spec.action, &input.to_string())
            .await
            .map_err(|error| refused(self.id, &action.spec.action, &error))?;
        let result: Value = serde_json::from_str(&output.result)
            .map_err(|error| error.to_string())
            .and_then(|result| match action.output.check(&result) {
                Ok(()) => Ok(result),
                Err(error) => Err(error.masked().to_string()),
            })
            .map_err(|error| {
                tracing::warn!(module = self.id, action = %action.spec.action, error, "the result does not match its schema");
                Problem::core(CoreProblem::Internal)
            })?;
        if let Some(ToolReplay::Execute(completion)) = replay {
            let seen: Vec<_> = output
                .seen
                .0
                .iter()
                .map(|(id, role)| json!({"id": id, "role": role}))
                .collect();
            keep_answer(completion, &json!({"result": result, "collections": seen})).await?;
        }
        Ok(result)
    }
}

async fn keep_answer(completion: &IdempotencyCompletion, answer: &Value) -> Result<(), Problem> {
    let body = serde_json::to_vec(answer).map_err(|error| Problem::internal(&error))?;
    completion
        .complete_after_response(&StoredResponse {
            status: 200,
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.into(),
        })
        .await
}

/// A stored answer, for a member who still has the access it was made with (design D9).
async fn again(records: &dyn Records, actor: &Principal, stored: &Value) -> Result<Value, Problem> {
    #[derive(Deserialize)]
    struct Stored {
        result: Value,
        collections: Vec<Then>,
    }
    #[derive(Deserialize)]
    struct Then {
        id: Uuid,
        role: Role,
    }
    let stored = Stored::deserialize(stored).map_err(|error| Problem::internal(&error))?;
    for then in stored.collections {
        if rank(records.open(actor, then.id).await?.role) < rank(then.role) {
            return Err(Problem::core(CoreProblem::NotFound));
        }
    }
    Ok(stored.result)
}

/// A component may answer with the core's problems. Anything else is its own failure.
fn refused(module: &str, action: &str, error: &CallError) -> Problem {
    if matches!(error, CallError::TooLarge) {
        return Problem::core(CoreProblem::PayloadTooLarge);
    }
    if let CallError::Refused {
        type_uri,
        detail,
        changed,
        ..
    } = error
    {
        // A refusal says that nothing happened: MCP then lets the member's confirmation be
        // used again.
        if *changed {
            tracing::warn!(
                module,
                action,
                type_uri,
                detail,
                "a component refused a call after it had changed something"
            );
            return Problem::core(CoreProblem::Internal);
        }
        let known = CoreProblem::ALL
            .into_iter()
            .find(|problem| problem.type_uri() == type_uri && problem.status().is_client_error());
        if let Some(problem) = known {
            tracing::debug!(
                module,
                action,
                type_uri,
                detail,
                "a component refused a call"
            );
            return Problem::core(problem);
        }
        tracing::warn!(module, action, %error, type_uri, detail, "a component answered with an unknown problem");
    } else {
        tracing::warn!(module, action, %error, "an action of a component failed");
    }
    Problem::core(CoreProblem::Internal)
}

async fn serve(
    State(ctx): State<ModuleCtx>,
    actor: HouseholdPrincipal,
    Extension(served): Extension<Served>,
    ticket: Option<Extension<IdempotencyCompletion>>,
    stored: Option<Extension<StoredResponse>>,
    Json(input): Json<Value>,
) -> Result<Response, Problem> {
    let replay = match (&stored, ticket) {
        (Some(Extension(stored)), _) => Some(ToolReplay::Stored(
            serde_json::from_slice(&stored.body).map_err(|error| Problem::internal(&error))?,
        )),
        (None, Some(Extension(ticket))) => Some(ToolReplay::Execute(ticket)),
        (None, None) => None,
    };
    let result = served
        .module
        .run(&ctx, &actor, served.action, input, replay.as_ref())
        .await?;
    let mut response = Json(result).into_response();
    if let Some(Extension(stored)) = stored {
        response.extensions_mut().insert(stored);
    }
    Ok(response)
}

/// The route in the API document. Its library does not know every valid JSON Schema, for example
/// an `enum` without a `type`. Such a schema stands there as any object.
fn operation(module: &str, spec: &ToolSpec) -> serde_json::Result<Operation> {
    let shown = |schema: &Value| {
        if serde_json::from_value::<RefOr<Schema>>(schema.clone()).is_ok() {
            schema.clone()
        } else {
            json!({"type": "object"})
        }
    };
    serde_json::from_value(json!({
        "operationId": format!("{module}_{}", spec.action),
        "tags": [module],
        "summary": spec.title,
        "description": spec.description,
        "requestBody": {"required": true, "content": {"application/json": {
            "schema": shown(&spec.input_schema)
        }}},
        "responses": {"200": {"description": spec.title, "content": {"application/json": {
            "schema": shown(&spec.output_schema)
        }}}},
    }))
}

/// What a route serves.
#[derive(Clone)]
struct Served {
    module: Arc<Inner>,
    action: &'static str,
}

impl Module for Package {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.inner.id, self.inner.version)
            .contract(self.inner.contract)
            .name(self.inner.name)
            .default_enabled(false)
            .capabilities(&[Capability::Records, Capability::Mcp])
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        for action in &self.inner.actions {
            let spec = &action.spec;
            let operation = operation(self.inner.id, spec)
                .map_err(|error| ModuleError(format!("{}: {error}", spec.action)))?;
            let read = action.rights == Rights::Read;
            let meta = RouteMeta::rest(&Method::POST)
                .with_scope(if read {
                    ScopeLevel::Read
                } else {
                    ScopeLevel::Write
                })
                .with_idempotency(if read {
                    IdempotencyMode::None
                } else {
                    IdempotencyMode::ReplayAuthorized
                });
            let handler = post(serve).layer(Extension(Served {
                module: Arc::clone(&self.inner),
                action: keep(spec.action.clone()),
            }));
            let path = keep(path(&spec.action));
            out.add(RouteSpec::new(1, Method::POST, path, handler, operation).with_meta(meta));
            out.add(spec.clone());
        }
        Ok(())
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.ctx
                .set(ctx)
                .map_err(|_| ModuleError("started twice".to_owned()))
        })
    }

    fn call_tool<'a>(
        &'a self,
        call: &'a dyn ToolCallCtx,
        action: &'a str,
        input: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let ctx = self
                .ctx
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
            self.inner
                .run(ctx, call.principal(), action, input, call.replay())
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::stube::core::mcp_types as wit;

    #[test]
    fn refusal_after_a_change_is_a_failure() {
        let refusal = |changed| CallError::Refused {
            status: 409,
            type_uri: CoreProblem::Conflict.type_uri().to_owned(),
            detail: None,
            changed,
        };
        let status = |changed| refused("shelf", "add", &refusal(changed)).status().as_u16();
        assert_eq!(status(false), 409);
        assert_eq!(status(true), 500);
    }

    fn add_item() -> Tool {
        Tool {
            always_confirm: false,
            may_always_confirm: None,
            transactional_replay: false,
            action: "add_item".into(),
            title: "Add an item".into(),
            title_in: vec![("de".into(), "Artikel hinzufügen".into())],
            may_always_confirm_in: Vec::new(),
            description: "Adds an item.".into(),
            input_schema: r#"{"type": "object"}"#.into(),
            output_schema: r#"{"type": "object"}"#.into(),
            annotations: wit::ToolAnnotations {
                read_only: false,
                destructive: false,
                idempotent: false,
                open_world: false,
            },
            extra_scopes: Vec::new(),
            exposure: wit::Exposure::Internal,
            output_trust: wit::OutputTrust::Trusted,
            rest_counterpart: None,
        }
    }

    #[test]
    fn text_that_cannot_be_stored_is_refused() {
        let german = vec![("de".into(), "Artikel\0".into())];
        for tool in [
            Tool {
                title: "Add\0".into(),
                ..add_item()
            },
            Tool {
                description: "Adds.\u{1b}[2J".into(),
                ..add_item()
            },
            Tool {
                title_in: german,
                ..add_item()
            },
        ] {
            assert!(matches!(action(tool), Err(PackageError::Action { .. })));
        }
        let lines = "Adds an item.\n\tAsks for its name.".into();
        assert!(
            action(Tool {
                description: lines,
                ..add_item()
            })
            .is_ok()
        );
    }

    #[test]
    fn translated_title_reaches_the_consent_page() {
        let action = action(add_item()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(action.spec.title_in["de"], "Artikel hinzufügen");
    }
}
