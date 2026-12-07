//! The `demo` module: items over REST and MCP, both through the same service. It is the
//! fixture the MCP host's catalog, pipeline and parity tests drive, and the first module
//! that serves a tool.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::Path;
use axum::http::{Method, StatusCode};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::AuthzTypeDef;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{OutputTrust, ResourceSpec, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::objects::{ObjectResolver, ObjectSummary};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::{
    BoxFuture, Capability, Contributions, CoreProblem, FieldError, GlobalId, HouseholdId, Manifest,
    Module, ModuleCtx, ModuleError, Problem, RouteSpec, TxScope,
};
use uuid::Uuid;

/// The module id, also the `<module>` segment of an item's global id.
pub const MODULE_ID: &str = "demo";

/// One item, as both REST and the tools return it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// The item's global id, `stube:demo:item:<uuid>`.
    pub id: GlobalId,
    /// Its name.
    pub name: String,
}

/// The items a household created, in memory: the demo needs no schema or migrations.
#[derive(Debug, Default)]
pub struct DemoService {
    items: Mutex<HashMap<HouseholdId, HashMap<Uuid, Item>>>,
}

impl DemoService {
    /// An empty service.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an item named `name`.
    ///
    /// # Errors
    ///
    /// `400 validation` at `/name` when the name is blank.
    pub fn create(&self, household: HouseholdId, name: &str) -> Result<Item, Problem> {
        let name = checked_name(name)?;
        let item = Item {
            id: GlobalId::from_parts(MODULE_ID, "item", Uuid::now_v7())
                .map_err(|error| Problem::internal(&error))?,
            name,
        };
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(household)
            .or_default()
            .insert(item.id.uuid(), item.clone());
        Ok(item)
    }

    /// The item `id` of `household`.
    ///
    /// # Errors
    ///
    /// `404 not-found` when the household has no such item.
    pub fn get(&self, household: HouseholdId, id: &GlobalId) -> Result<Item, Problem> {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&household)
            .and_then(|items| items.get(&id.uuid()))
            .cloned()
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// Renames the item `id` of `household`.
    ///
    /// # Errors
    ///
    /// `400 validation` at `/name` when the name is blank; `404 not-found` when the
    /// household has no such item.
    pub fn rename(
        &self,
        household: HouseholdId,
        id: &GlobalId,
        name: &str,
    ) -> Result<Item, Problem> {
        let name = checked_name(name)?;
        let mut households = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        let item = households
            .get_mut(&household)
            .and_then(|items| items.get_mut(&id.uuid()))
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        item.name = name;
        Ok(item.clone())
    }

    /// Deletes the item `id` of `household`.
    ///
    /// # Errors
    ///
    /// `404 not-found` when the household has no such item.
    pub fn delete(&self, household: HouseholdId, id: &GlobalId) -> Result<(), Problem> {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&household)
            .and_then(|items| items.remove(&id.uuid()))
            .map(|_| ())
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }
}

/// `name`, trimmed, or the validation problem a blank one deserves.
fn checked_name(name: &str) -> Result<String, Problem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Problem::validation([FieldError::new(
            "/name",
            "must not be blank",
        )]));
    }
    Ok(name.to_owned())
}

/// An item's global id from its string form.
fn item_id(raw: &str) -> Result<GlobalId, Problem> {
    raw.parse::<GlobalId>()
        .map_err(|_| Problem::validation([FieldError::new("/id", "not an item id")]))
}

/// The demo module.
#[derive(Debug, Clone)]
pub struct Demo {
    service: Arc<DemoService>,
}

impl Demo {
    /// A module over a fresh service.
    #[must_use]
    pub fn new() -> Self {
        Self {
            service: Arc::new(DemoService::new()),
        }
    }

    /// The service the routes and the tools share.
    #[must_use]
    pub fn service(&self) -> Arc<DemoService> {
        Arc::clone(&self.service)
    }
}

impl DemoService {
    /// The household's items, for the resolver.
    #[must_use]
    pub fn items(&self, household: HouseholdId) -> Vec<Item> {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&household)
            .map(|items| items.values().cloned().collect())
            .unwrap_or_default()
    }
}

/// Resolves `demo/item` global IDs into summaries (core-foundation D15).
struct DemoResolver {
    service: Arc<DemoService>,
}

impl ObjectResolver for DemoResolver {
    fn object_type(&self) -> &'static str {
        "demo/item"
    }

    fn resolve<'a>(
        &'a self,
        _: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let items = self.service.items(scope.household());
            Ok(ids
                .iter()
                .filter_map(|id| {
                    items.iter().find(|item| item.id == *id).map(|item| {
                        ObjectSummary::new(
                            item.id.clone(),
                            "demo/item",
                            item.name.clone(),
                            "file-text",
                            stube_sdk::time::OffsetDateTime::now_utc(),
                            format!("/demo/items/{}", item.id.uuid()),
                        )
                    })
                })
                .collect())
        })
    }
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for Demo {
    fn manifest(&self) -> Manifest {
        Manifest::new(MODULE_ID, env!("CARGO_PKG_VERSION"))
            .contract("^1")
            .capabilities(&[Capability::Mcp, Capability::Authz])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(
            AuthzTypeDef::new("item")
                .permission("view", ["household:view"])
                .visibility("view"),
        );
        let resolver: Box<dyn ObjectResolver> = Box::new(DemoResolver {
            service: Arc::clone(&self.service),
        });
        contributions.add(resolver);
        for route in routes(self) {
            contributions.add(route);
        }
        for tool in tools().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        contributions.add(ResourceSpec::new("item", "application/json", false));
        Ok(())
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            let household = ctx
                .principal()
                .household_id()
                .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
            let result = match action {
                "get" => {
                    let id = item_id(argument(&args, "id")?)?;
                    serde_json::to_value(self.service.get(household, &id)?)
                }
                "create" => {
                    serde_json::to_value(self.service.create(household, argument(&args, "name")?)?)
                }
                "rename" => {
                    let id = item_id(argument(&args, "id")?)?;
                    serde_json::to_value(self.service.rename(
                        household,
                        &id,
                        argument(&args, "name")?,
                    )?)
                }
                "delete" => {
                    let id = item_id(argument(&args, "id")?)?;
                    self.service.delete(household, &id)?;
                    Ok(serde_json::json!({"deleted": true}))
                }
                _ => return Err(Problem::core(CoreProblem::NotFound)),
            };
            result.map_err(|error| Problem::internal(&error))
        })
    }
}

/// The string argument `name`, or the validation problem at its pointer.
fn argument<'a>(args: &'a serde_json::Value, name: &str) -> Result<&'a str, Problem> {
    args.get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            Problem::validation([FieldError::new(format!("/{name}"), "must be a string")])
        })
}

/// The module's REST routes, mounted at `/api/demo/v1`.
#[must_use]
pub fn routes(demo: &Demo) -> Vec<RouteSpec> {
    let service = demo.service();
    let operation = |id: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("demo")
            .build()
    };
    let get_item = {
        let service = Arc::clone(&service);
        move |principal: HouseholdPrincipal, Path(id): Path<String>| async move {
            let item = service.get(principal.household_id(), &item_id(&id)?)?;
            Ok::<Json<Item>, Problem>(Json(item))
        }
    };
    let create_item = {
        let service = Arc::clone(&service);
        move |principal: HouseholdPrincipal, body: Bytes| async move {
            let request: CreateItem = serde_json::from_slice(&body)
                .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
            let item = service.create(principal.household_id(), &request.name)?;
            Ok::<_, Problem>((StatusCode::CREATED, Json(item)))
        }
    };
    let rename_item = {
        let service = Arc::clone(&service);
        move |principal: HouseholdPrincipal, Path(id): Path<String>, body: Bytes| async move {
            let request: CreateItem = serde_json::from_slice(&body)
                .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
            let item = service.rename(principal.household_id(), &item_id(&id)?, &request.name)?;
            Ok::<Json<Item>, Problem>(Json(item))
        }
    };
    let delete_item = {
        let service = Arc::clone(&service);
        move |principal: HouseholdPrincipal, Path(id): Path<String>| async move {
            service.delete(principal.household_id(), &item_id(&id)?)?;
            Ok::<StatusCode, Problem>(StatusCode::NO_CONTENT)
        }
    };
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/items/{id}",
            get(get_item),
            operation("demoGetItem"),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/items",
            post(create_item),
            operation("demoCreateItem"),
        ),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/items/{id}",
            patch(rename_item),
            operation("demoRenameItem"),
        ),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/items/{id}",
            delete(delete_item),
            operation("demoDeleteItem"),
        ),
    ]
}

/// The body of `POST /items` and `PATCH /items/{id}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateItem {
    name: String,
}

/// The module's tools, named `demo_<action>` by the host.
///
/// # Errors
///
/// [`IncompleteTool`](stube_sdk::mcp::IncompleteTool) if a builder misses a schema; the
/// demo's are all complete.
pub fn tools() -> Result<Vec<ToolSpec>, stube_sdk::mcp::IncompleteTool> {
    let item = || {
        serde_json::json!({
            "type": "object",
            "properties": {
                "id": {"type": "string"},
                "name": {"type": "string"},
            },
            "required": ["id", "name"],
            "additionalProperties": false,
        })
    };
    let id = || {
        serde_json::json!({
            "type": "object",
            "properties": {"id": {"type": "string"}},
            "required": ["id"],
            "additionalProperties": false,
        })
    };
    let name = || {
        serde_json::json!({
            "type": "object",
            "properties": {"name": {"type": "string"}},
            "required": ["name"],
            "additionalProperties": false,
        })
    };
    let tool = |action: &str,
                title: &str,
                description: &str,
                input: serde_json::Value,
                output: serde_json::Value,
                annotations: ToolAnnotations,
                method: &str,
                path: &str| {
        ToolSpec::builder(action, title, description)
            .input_schema(input)
            .output_schema(output)
            .annotations(annotations)
            .output_trust(OutputTrust::Trusted)
            .rest_counterpart(method, path)
            .build()
    };
    Ok(vec![
        tool(
            "get",
            "Get item",
            "Reads one item.",
            id(),
            item(),
            ToolAnnotations::new(true, false, true, false),
            "GET",
            "/items/{id}",
        )?,
        tool(
            "create",
            "Create item",
            "Creates an item.",
            name(),
            item(),
            ToolAnnotations::new(false, false, false, false),
            "POST",
            "/items",
        )?,
        tool(
            "rename",
            "Rename item",
            "Renames an item.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "name": {"type": "string"},
                },
                "required": ["id", "name"],
                "additionalProperties": false,
            }),
            item(),
            ToolAnnotations::new(false, false, true, false),
            "PATCH",
            "/items/{id}",
        )?,
        tool(
            "delete",
            "Delete item",
            "Deletes an item.",
            id(),
            serde_json::json!({
                "type": "object",
                "properties": {"deleted": {"type": "boolean"}},
                "required": ["deleted"],
                "additionalProperties": false,
            }),
            ToolAnnotations::new(false, true, true, false),
            "DELETE",
            "/items/{id}",
        )?,
    ])
}

/// The router the tests drive: the module's contributed routes with `ctx` as their state.
pub fn app(demo: &Demo, ctx: ModuleCtx) -> Router {
    let mut router = Router::new();
    for route in routes(demo) {
        router = router.route(route.path, route.handler);
    }
    router.with_state(ctx)
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::header::CONTENT_TYPE;
    use http::Request;
    use stube_sdk::principal::Scopes;
    use stube_sdk::{Jti, Principal, PrincipalKind};
    use tower::ServiceExt as _;

    use super::*;

    /// A member's principal in `household`.
    fn member(household: HouseholdId) -> Principal {
        Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
            .with_household_id(household)
            .with_account_id(stube_sdk::AccountId::new())
    }

    #[tokio::test]
    async fn rest_and_service_agree_on_create() {
        let demo = Demo::new();
        let ctx = crate::fakes::context(&demo.manifest()).unwrap();
        let app = app(&demo, ctx);
        let household = HouseholdId::new();
        let mut request = Request::builder()
            .method("POST")
            .uri("/items")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"name":"Box"}"#))
            .unwrap();
        request.extensions_mut().insert(member(household));

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let over_rest: Item = serde_json::from_slice(&body).unwrap();
        let over_service = demo.service().get(household, &over_rest.id).unwrap();

        assert_eq!(over_rest, over_service);
        assert_eq!(over_rest.name, "Box");
    }
}
