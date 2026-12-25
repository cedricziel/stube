use crate::chores::{self, Chore, Chores};
use crate::shopping::{self, Item, Shopping};
use axum::{
    Extension,
    extract::{Path, Query, State, rejection::QueryRejection},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use http::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, ModuleError, Page,
    PageRequest, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::openapi::{Components, path::Operation},
    route::IdempotencyMode,
};

use uuid::Uuid;

const CHECK: &str = "/shopping/{id}/checked";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    checked: bool,
    revision: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    title: String,
    due_on: String,
    assignee: stube_sdk::AccountId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Completion {
    due_on: String,
    take_over: bool,
}
enum Write {
    Complete(Uuid, Completion),
    Assign(Assignment),
    Add(Add),
    Check(Uuid, Check),
}

impl Write {
    async fn apply(
        self,
        ctx: &ModuleCtx,
        mut shop: Shopping,
    ) -> Result<(Value, stube_sdk::HouseholdTx), Problem> {
        let result = match self {
            Self::Complete(id, input) => {
                let mut service = Chores::from(shop);
                let chore = service
                    .complete(ctx, id, &input.due_on, input.take_over)
                    .await?;
                return Ok((json!(chore), service.into_transaction()));
            }
            Self::Assign(input) => {
                let mut service = Chores::from(shop);
                let chore = service
                    .add(ctx, &input.title, &input.due_on, input.assignee.uuid())
                    .await?;
                return Ok((json!(chore), service.into_transaction()));
            }
            Self::Add(input) => shop.add(&input.label).await?,
            Self::Check(id, input) => shop.set_checked(id, input.checked, input.revision).await?,
        };
        Ok((json!(result), shop.into_transaction()))
    }
}

const PATH: &str = "/shopping";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    label: String,
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<Item>>, Problem> {
    shopping::list(&ctx, &p, &query.map_err(|e| invalid(&e))?.0)
        .await
        .map(Json)
}

async fn add(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Add>,
) -> Result<Response, Problem> {
    write(ctx, p, completion, saved, Write::Add(input)).await
}

async fn check(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Check>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    write(ctx, p, completion, saved, Write::Check(id, input)).await
}

async fn write(
    ctx: ModuleCtx,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    input: Write,
) -> Result<Response, Problem> {
    let shop = Shopping::open(&ctx, &p).await?;
    if let Some(Extension(stored)) = saved {
        shop.into_transaction().commit().await?;
        let mut response = Response::builder().status(stored.status);
        for (name, value) in &stored.headers {
            response = response.header(name, value);
        }
        let mut response = response
            .body(axum::body::Body::from(stored.body.clone()))
            .map_err(|e| Problem::internal(&e))?;
        response.extensions_mut().insert(stored);
        return Ok(response);
    }
    let status = match input {
        Write::Add(_) | Write::Assign(_) => StatusCode::CREATED,
        Write::Check(..) | Write::Complete(..) => StatusCode::OK,
    };
    let (item, mut tx) = input.apply(&ctx, shop).await?;
    if let Some(Extension(ticket)) = completion {
        let reply = StoredResponse {
            status: status.as_u16(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::to_vec(&item)
                .map_err(|e| Problem::internal(&e))?
                .into(),
        };
        ticket.complete(tx.conn(), &reply).await?;
    }
    tx.commit().await?;
    Ok((status, Json(item)).into_response())
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    match action {
        "list_shopping" => {
            let page: PageRequest = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            Ok(json!(shopping::list(ctx, p, &page).await?))
        }
        "list_chores" => {
            let page: PageRequest = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            Ok(json!(chores::list(ctx, p, &page).await?))
        }
        "add_item" | "set_checked" | "add_chore" | "complete_chore" => {
            let input = if action == "add_chore" {
                Write::Assign(serde_json::from_value(args).map_err(|e| invalid(&e))?)
            } else if action == "add_item" {
                Write::Add(serde_json::from_value(args).map_err(|e| invalid(&e))?)
            } else {
                let mut args = args;
                let id = args
                    .as_object_mut()
                    .and_then(|obj| obj.remove("id"))
                    .and_then(|v| serde_json::from_value(v).ok())
                    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
                if action == "complete_chore" {
                    Write::Complete(id, serde_json::from_value(args).map_err(|e| invalid(&e))?)
                } else {
                    Write::Check(id, serde_json::from_value(args).map_err(|e| invalid(&e))?)
                }
            };
            let shop = Shopping::open(ctx, p).await?;
            if let Some(ToolReplay::Stored(value)) = call.replay() {
                shop.into_transaction().commit().await?;
                return Ok(value.clone());
            }
            let (value, mut tx) = input.apply(ctx, shop).await?;
            if let Some(replay) = call.replay() {
                replay.complete(&mut tx, &value).await?;
            }
            tx.commit().await?;
            Ok(value)
        }
        _ => Err(Problem::core(CoreProblem::NotFound)),
    }
}

fn operation(value: Value) -> Result<Operation, ModuleError> {
    serde_json::from_value(value).map_err(|e| ModuleError(e.to_string()))
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let item = json!({"type":"object","required":["id","label","checked","revision"],"properties":{
        "id":{"type":"string","format":"uuid"},"label":{"type":"string"},"checked":{"type":"boolean"},"revision":{"type":"integer","format":"int64"}}});
    let input = json!({"type":"object","additionalProperties":false,"required":["label"],"properties":{"label":{"type":"string"}}});
    let page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":item},"next_cursor":{"type":["string","null"]}}});
    let query = json!({"type":"object","additionalProperties":false,"properties":{"limit":{"type":"integer","minimum":0},"cursor":{"type":"string"}}});
    let mut list_schema = page.clone();
    list_schema["properties"]["items"]["items"] =
        json!({"$ref":"#/components/schemas/ShoppingItem"});
    checked_routes(out, &item)?;
    chore_routes(out, &query)?;
    let components: Components = serde_json::from_value(json!({"schemas":{
        "ShoppingItem":item,"ShoppingPage":list_schema,"AddShoppingItem":input
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    let get_op = operation(
        json!({"operationId":"listShopping","tags":["tasks"],"parameters":[
        {"in":"query","required":false,"name":"cursor","schema":query["properties"]["cursor"]},
        {"in":"query","required":false,"name":"limit","schema":query["properties"]["limit"]}],
        "responses":{"200":{"description":"Household shopping items","content":{"application/json":{"schema":{"$ref":"#/components/schemas/ShoppingPage"}}}}}}),
    )?;
    let post_op = operation(json!({"operationId":"addShoppingItem","tags":["tasks"],
        "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/AddShoppingItem"}}}},
        "responses":{"201":{"description":"New unchecked item","content":{"application/json":{"schema":{"$ref":"#/components/schemas/ShoppingItem"}}}}}}))?;
    out.add(RouteSpec::new(1, Method::GET, PATH, get(list), get_op).with_components(components));
    out.add(
        RouteSpec::new(1, Method::POST, PATH, post(add), post_op).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    out.add(ToolSpec::builder("list_shopping","Shopping list","List groceries shared with non-guest household members. Pass next_cursor as cursor to continue.")
        .input_schema(query).output_schema(page).output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true,false,true,false)).rest_counterpart("GET",PATH)
        .build().map_err(|e|ModuleError(e.to_string()))?);
    out.add(
        ToolSpec::builder(
            "add_item",
            "Add grocery",
            "Add one unchecked item visible to all non-guest members of this household.",
        )
        .input_schema(input)
        .output_schema(item)
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .rest_counterpart("POST", PATH)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}

fn checked_routes(out: &mut Contributions, item: &Value) -> Result<(), ModuleError> {
    let mut input = json!({"type":"object","additionalProperties":false,"required":["checked","revision"],
        "properties":{"checked":{"type":"boolean"},"revision":{"type":"integer","format":"int64"}}});
    let components: Components =
        serde_json::from_value(json!({"schemas":{"SetShoppingChecked":input}}))
            .map_err(|e| ModuleError(e.to_string()))?;
    let op = operation(json!({"operationId":"setShoppingChecked","tags":["tasks"],
        "parameters":[{"in":"path","name":"id","description":"Module-local shopping item UUID.","required":true,"schema":{"type":"string","format":"uuid"}}],
        "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/SetShoppingChecked"}}}},
        "responses":{"200":{"description":"Confirmed item","content":{"application/json":{"schema":{"$ref":"#/components/schemas/ShoppingItem"}}}},
        "404":{"description":"Unknown item"},"409":{"description":"Refresh the list before correcting the item"}}}))?;
    out.add(
        RouteSpec::new(1, Method::PUT, CHECK, put(check), op)
            .with_components(components)
            .with_meta(
                RouteMeta::rest(&Method::PUT).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
    );
    input["properties"]["id"] = json!({"type":"string","format":"uuid"});
    input["required"] = json!(["id", "checked", "revision"]);
    out.add(ToolSpec::builder("set_checked","Mark a purchase","Set checked using the item ID and revision from the shopping list. Refresh on conflict.")
        .input_schema(input).output_schema(item.clone()).output_trust(OutputTrust::UserControlled)
        .transactional_replay().annotations(ToolAnnotations::new(false,false,true,false))
        .rest_counterpart("PUT",CHECK).build().map_err(|e|ModuleError(e.to_string()))?);
    Ok(())
}

const CHORES: &str = "/chores";

async fn list_chores(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<Chore>>, Problem> {
    chores::list(&ctx, &p, &query.map_err(|e| invalid(&e))?.0)
        .await
        .map(Json)
}

async fn assign(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Assignment>,
) -> Result<Response, Problem> {
    write(ctx, p, completion, saved, Write::Assign(input)).await
}

fn chore_routes(out: &mut Contributions, query: &Value) -> Result<(), ModuleError> {
    let input = json!({"type":"object","additionalProperties":false,"required":["title","due_on","assignee"],"properties":{
 "title":{"type":"string"},"due_on":{"type":"string","format":"date"},"assignee":{"type":"string","description":"Global account ID from the household member list."}}});
    let mut item = input.clone();
    item["required"] = json!(["id", "title", "due_on", "assignee"]);
    item["properties"]["id"] = json!({"type":"string","format":"uuid"});
    item["properties"]["assignee"]["type"] = json!(["string", "null"]);
    completion_routes(out, &item)?;
    let page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":item},"next_cursor":{"type":["string","null"]}}});
    let mut schema = page.clone();
    schema["properties"]["items"]["items"] = json!({"$ref":"#/components/schemas/WeeklyChore"});
    let components: Components = serde_json::from_value(
        json!({"schemas":{"WeeklyChore":item,"ChorePage":schema,"AddChore":input}}),
    )
    .map_err(|e| ModuleError(e.to_string()))?;
    let read = operation(
        json!({"operationId":"listChores","tags":["tasks"],"parameters":[
 {"in":"query","required":false,"name":"cursor","schema":query["properties"]["cursor"]},
 {"in":"query","required":false,"name":"limit","schema":query["properties"]["limit"]}],
 "responses":{"200":{"description":"Weekly chores","content":{"application/json":{"schema":{"$ref":"#/components/schemas/ChorePage"}}}}}}),
    )?;
    let create = operation(json!({"operationId":"addChore","tags":["tasks"],
 "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/AddChore"}}}},
 "responses":{"201":{"description":"Weekly assignment","content":{"application/json":{"schema":{"$ref":"#/components/schemas/WeeklyChore"}}}}}}))?;
    out.add(
        RouteSpec::new(1, Method::GET, CHORES, get(list_chores), read).with_components(components),
    );
    out.add(
        RouteSpec::new(1, Method::POST, CHORES, post(assign), create).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    out.add(ToolSpec::builder("list_chores","Weekly chores","Read the next due dates and current assignees. Pass next_cursor as cursor to continue.")
 .input_schema(query.clone()).output_schema(page).output_trust(OutputTrust::UserControlled)
 .annotations(ToolAnnotations::new(true,false,true,false)).rest_counterpart("GET",CHORES)
 .build().map_err(|e|ModuleError(e.to_string()))?);
    out.add(
        ToolSpec::builder(
            "add_chore",
            "Assign a weekly chore",
            "Assign a weekly chore to a household editor by global account ID and YYYY-MM-DD due date.",
        )
        .input_schema(input)
        .output_schema(item)
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .rest_counterpart("POST", CHORES)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}

async fn complete(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Completion>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    write(ctx, p, completion, saved, Write::Complete(id, input)).await
}

fn completion_routes(out: &mut Contributions, item: &Value) -> Result<(), ModuleError> {
    const COMPLETE: &str = "/chores/{id}/complete";
    let mut input = json!({"type":"object","additionalProperties":false,"required":["due_on","take_over"],"properties":{
 "due_on":{"type":"string","format":"date"},"take_over":{"type":"boolean","description":"Explicitly accept next week when unassigned."}}});
    let components: Components = serde_json::from_value(json!({"schemas":{"CompleteChore":input}}))
        .map_err(|e| ModuleError(e.to_string()))?;
    let op = operation(json!({"operationId":"completeChore","tags":["tasks"],
 "parameters":[{"in":"path","name":"id","description":"Module-local chore UUID.","required":true,"schema":{"type":"string","format":"uuid"}}],
 "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/CompleteChore"}}}},
 "responses":{"200":{"description":"Next occurrence","content":{"application/json":{"schema":{"$ref":"#/components/schemas/WeeklyChore"}}}},
 "400":{"description":"Invalid due date or next occurrence outside the supported years","content":{"application/problem+json":{"schema":{"$ref":"#/components/schemas/Problem"}}}},
 "404":{"description":"Unknown chore"},"409":{"description":"Refresh the date and assignee before completing"}}}))?;
    out.add(
        RouteSpec::new(1, Method::POST, COMPLETE, post(complete), op)
            .with_components(components)
            .with_meta(
                RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
    );
    input["properties"]["id"] = json!({"type":"string","format":"uuid"});
    input["required"] = json!(["id", "due_on", "take_over"]);
    out.add(ToolSpec::builder("complete_chore","Complete a weekly chore","Advance the listed due date by one week. Set take_over only to accept an unassigned chore.")
 .input_schema(input).output_schema(item.clone()).output_trust(OutputTrust::UserControlled).transactional_replay()
 .annotations(ToolAnnotations::new(false,false,false,false)).rest_counterpart("POST",COMPLETE)
 .build().map_err(|e|ModuleError(e.to_string()))?);
    Ok(())
}
