//! The `core` pseudo-module: how the core crates contribute routes, types, jobs, events
//! and tools, through the same contributions and validators as any module (R26).

use std::fmt;
use std::sync::Arc;

use serde_json::Value;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::{
    BoxFuture, Capability, Contributions, CoreProblem, FieldError, Manifest, Module, ModuleError,
    Problem,
};

/// One core crate's contributions.
pub type CorePart = Box<dyn Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync>;

/// The built-in module with id `core`, assembled from the core crates' parts. It is
/// registered with `Registry::register_core`, starts first and passes the same
/// contribution validators as every module.
#[derive(Default)]
pub struct CoreModule {
    parts: Vec<(&'static str, CorePart)>,
    tools: Option<Arc<CoreTools>>,
}

/// The services the core's tools answer from.
#[derive(Clone)]
pub(crate) struct CoreTools {
    authz: stube_authz::http::ApiHandle,
    context: std::sync::OnceLock<stube_sdk::ModuleCtx>,
    identity: stube_identity::api::ApiHandle,
    objects: crate::objects::ApiHandle,
    search: stube_search::ApiHandle,
    instance: crate::household_jobs::InstanceApiHandle,
    notify: stube_notify::http::ApiHandle,
    tags: stube_tags::ApiHandle,
    settings: crate::settings::ApiHandle,
    activity_public_url: String,
}

impl fmt::Debug for CoreTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreTools").finish_non_exhaustive()
    }
}

impl CoreTools {
    /// The tools over identity's and the object resolver's handles.
    #[expect(
        clippy::too_many_arguments,
        reason = "one handle for each core service behind a tool"
    )]
    pub(crate) fn new(
        authz: stube_authz::http::ApiHandle,
        identity: stube_identity::api::ApiHandle,
        objects: crate::objects::ApiHandle,
        search: stube_search::ApiHandle,
        instance: crate::household_jobs::InstanceApiHandle,
        notify: stube_notify::http::ApiHandle,
        tags: stube_tags::ApiHandle,
        settings: crate::settings::ApiHandle,
        activity_public_url: String,
    ) -> Self {
        Self {
            authz,
            context: std::sync::OnceLock::new(),
            identity,
            objects,
            search,
            instance,
            notify,
            tags,
            settings,
            activity_public_url,
        }
    }

    fn context(&self) -> Result<&stube_sdk::ModuleCtx, Problem> {
        self.context
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    async fn file_shares(
        &self,
        principal: &stube_sdk::Principal,
        args: &Value,
    ) -> Result<Value, Problem> {
        let page = self
            .authz
            .file_shares(
                self.context()?,
                principal,
                args["object"].as_str().unwrap_or_default(),
                args["cursor"].as_str().map(str::to_owned),
            )
            .await?;
        serde_json::to_value(page).map_err(|error| Problem::internal(&error))
    }

    async fn my_links(
        &self,
        principal: &stube_sdk::Principal,
        args: &Value,
    ) -> Result<Value, Problem> {
        let context = self.context()?;
        let cursor = args
            .get("cursor")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let page = self
            .authz
            .my_links(context, principal, cursor, |module| {
                stube_mcp::catalog::satisfies(principal.scopes(), &format!("{module}:read"))
            })
            .await?;
        serde_json::to_value(page).map_err(|error| Problem::internal(&error))
    }

    async fn share(&self, ctx: &dyn ToolCallCtx, args: Value) -> Result<Value, Problem> {
        let request = serde_json::from_value(args)
            .map_err(|_| Problem::validation([FieldError::new("", "expected a grant")]))?;
        let replay = ctx
            .replay()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let item = self
            .authz
            .share(self.context()?, ctx.principal(), &request, replay)
            .await?;
        serde_json::to_value(item).map_err(|error| Problem::internal(&error))
    }

    async fn update_share(&self, ctx: &dyn ToolCallCtx, args: Value) -> Result<Value, Problem> {
        let request = serde_json::from_value(args)
            .map_err(|_| Problem::validation([FieldError::new("", "expected a role change")]))?;
        let replay = ctx
            .replay()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let item = self
            .authz
            .update_share(self.context()?, ctx.principal(), &request, replay)
            .await?;
        serde_json::to_value(item).map_err(|error| Problem::internal(&error))
    }

    async fn unshare(&self, ctx: &dyn ToolCallCtx, args: Value) -> Result<Value, Problem> {
        let grant = serde_json::from_value(args)
            .map_err(|_| Problem::validation([FieldError::new("", "expected a direct grant")]))?;
        let replay = ctx
            .replay()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        self.authz
            .unshare(self.context()?, ctx.principal(), &grant, replay)
            .await
    }

    async fn revoke_link(&self, ctx: &dyn ToolCallCtx, args: &Value) -> Result<Value, Problem> {
        let context = self
            .context
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let id = args["id"]
            .as_str()
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        let replay = ctx
            .replay()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        self.authz
            .revoke_share_link(context, ctx.principal(), id, replay)
            .await
    }

    async fn activity(
        &self,
        principal: &stube_sdk::Principal,
        args: Value,
    ) -> Result<Value, Problem> {
        let query = crate::activity::parse_json(args)?;
        let response =
            crate::activity::execute(&self.search, principal, query, &self.activity_public_url)
                .await?;
        serde_json::to_value(response).map_err(|error| Problem::internal(&error))
    }

    async fn notifications(
        &self,
        principal: &stube_sdk::Principal,
        args: Value,
    ) -> Result<Value, Problem> {
        let query = serde_json::from_value(args)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        let list = stube_notify::http::list(self.context()?, &self.notify, principal, &query, None)
            .await?;
        serde_json::to_value(list).map_err(|error| Problem::internal(&error))
    }

    async fn read_settings(
        &self,
        principal: &stube_sdk::Principal,
        args: &Value,
    ) -> Result<Value, Problem> {
        let document =
            crate::settings::read_tool(self.context()?, &self.settings, principal, args).await?;
        serde_json::to_value(document).map_err(|error| Problem::internal(&error))
    }

    async fn update_settings(&self, ctx: &dyn ToolCallCtx, args: &Value) -> Result<Value, Problem> {
        let document =
            crate::settings::update_tool(self.context()?, &self.settings, ctx, args).await?;
        serde_json::to_value(document).map_err(|error| Problem::internal(&error))
    }

    async fn tags(
        &self,
        ctx: &dyn ToolCallCtx,
        action: &str,
        args: Value,
    ) -> Result<Value, Problem> {
        stube_tags::tools::call(self.context()?, &self.tags, ctx, action, args).await
    }

    /// Answers one core tool call.
    fn call<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        action: &'a str,
        args: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let principal = ctx.principal();
            match action {
                stube_mcp::core_tools::BACKUP_STATUS => {
                    let report = crate::system::report(
                        &self.instance,
                        principal,
                        stube_sdk::PrincipalKind::Agent,
                    )
                    .await?;
                    serde_json::to_value(report).map_err(|error| Problem::internal(&error))
                }
                stube_mcp::core_tools::WHOAMI => self.identity.session(principal).await,
                stube_mcp::core_tools::SET_LANGUAGE => {
                    self.identity.set_language(principal, &args).await
                }
                stube_mcp::core_tools::LIST_HOUSEHOLDS => self.identity.households(principal).await,
                stube_mcp::core_tools::LIST_HOUSEHOLD_MEMBERS => {
                    self.identity
                        .household_members(self.context()?, principal)
                        .await
                }
                stube_mcp::core_tools::RESOLVE => {
                    let ids: Vec<String> = args
                        .get("ids")
                        .cloned()
                        .ok_or_else(|| {
                            Problem::validation([FieldError::new("/ids", "is required")])
                        })
                        .and_then(|ids| {
                            serde_json::from_value(ids).map_err(|_| {
                                Problem::validation([FieldError::new(
                                    "/ids",
                                    "must be a list of global ids",
                                )])
                            })
                        })?;
                    let requested = ids
                        .iter()
                        .enumerate()
                        .map(|(index, id)| {
                            id.parse::<stube_sdk::GlobalId>().map_err(|_| {
                                Problem::validation([FieldError::new(
                                    format!("/ids/{index}"),
                                    "not a global id",
                                )])
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    // An agent sees only modules its token holds, as its tools do.
                    let (visible, denied): (Vec<_>, Vec<_>) = requested.iter().partition(|id| {
                        stube_mcp::catalog::satisfies(
                            principal.scopes(),
                            &format!("{}:read", id.module()),
                        )
                    });
                    let mut not_found: Vec<String> =
                        denied.iter().map(ToString::to_string).collect();
                    let items = if visible.is_empty() {
                        Vec::new()
                    } else {
                        let resolved = crate::objects::resolve(
                            &self.objects,
                            principal,
                            &crate::objects::ResolveRequest {
                                ids: visible.iter().map(ToString::to_string).collect(),
                            },
                        )
                        .await?;
                        not_found.extend(resolved.not_found);
                        resolved.items
                    };
                    let order: Vec<String> = requested.iter().map(ToString::to_string).collect();
                    not_found.sort_by_key(|id| order.iter().position(|asked| asked == id));
                    serde_json::to_value(crate::objects::ResolveResult { items, not_found })
                        .map_err(|error| Problem::internal(&error))
                }
                stube_mcp::core_tools::SHARE => self.share(ctx, args).await,
                stube_mcp::core_tools::UPDATE_SHARE => self.update_share(ctx, args).await,
                stube_mcp::core_tools::UNSHARE => self.unshare(ctx, args).await,
                stube_mcp::core_tools::LIST_SHARES => self.file_shares(principal, &args).await,
                stube_mcp::core_tools::LIST_MY_LINKS => self.my_links(principal, &args).await,
                stube_mcp::core_tools::REVOKE_SHARE_LINK => self.revoke_link(ctx, &args).await,
                stube_mcp::core_tools::SEARCH => {
                    let query = crate::search::parse_json(args)?;
                    let response =
                        crate::search::execute(&self.search, &self.objects, principal, query)
                            .await?;
                    serde_json::to_value(response).map_err(|error| Problem::internal(&error))
                }
                stube_mcp::core_tools::ACTIVITY => self.activity(principal, args).await,
                stube_mcp::core_tools::LIST_NOTIFICATIONS => {
                    self.notifications(principal, args).await
                }
                stube_mcp::core_tools::GET_SETTINGS => self.read_settings(principal, &args).await,
                stube_mcp::core_tools::UPDATE_SETTINGS => self.update_settings(ctx, &args).await,
                _ if stube_tags::tools::has(action) => self.tags(ctx, action, args).await,
                _ => Err(Problem::core(CoreProblem::NotFound)),
            }
        })
    }
}

impl CoreModule {
    /// A core module without parts.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Gives the core module the services its tools answer from.
    #[must_use]
    pub(crate) fn with_tools(mut self, tools: CoreTools) -> Self {
        self.tools = Some(Arc::new(tools));
        self
    }

    /// Adds the contributions of core crate `name` (e.g. `identity`).
    #[must_use]
    pub fn with_part(
        mut self,
        name: &'static str,
        part: impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static,
    ) -> Self {
        self.parts.push((name, Box::new(part)));
        self
    }
}

impl fmt::Debug for CoreModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.parts.iter().map(|(name, _)| name))
            .finish()
    }
}

impl Module for CoreModule {
    fn manifest(&self) -> Manifest {
        // Identity's household routes check `core/household` permissions in
        // household transactions; the job runtime publishes the core's events.
        Manifest::new("core", env!("CARGO_PKG_VERSION"))
            .contract("^1")
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Events,
                Capability::Jobs,
                Capability::Mcp,
                Capability::Scratch,
            ])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for (name, part) in &self.parts {
            part(contributions).map_err(|e| ModuleError(format!("core part `{name}`: {e}")))?;
        }
        Ok(())
    }

    fn start(&self, ctx: stube_sdk::ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        if let Some(tools) = &self.tools {
            let _ = tools.context.set(ctx);
        }
        Box::pin(async { Ok(()) })
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        action: &'a str,
        args: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        match &self.tools {
            Some(tools) => tools.call(ctx, action, args),
            None => Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) }),
        }
    }
    fn call_target<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        action: &'a str,
        args: &'a Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            match action {
                stube_mcp::core_tools::UPDATE_SETTINGS => crate::settings::change_in_words(args),
                _ if stube_tags::tools::has(action) => {
                    let context = self.tools.as_ref()?.context().ok()?;
                    stube_tags::tools::target(context, ctx, args).await
                }
                _ => None,
            }
        })
    }
}
