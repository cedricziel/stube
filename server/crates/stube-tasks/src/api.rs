use crate::batch::{self, AddMany};
use crate::chores::{self, Chore};
use crate::deletions::{self, Kind};
use crate::due;
use crate::lists::{self, List, Selection, Which};
use crate::moves::{self, Move};
use crate::recent;
use crate::search::{self, Indexed};
use crate::shopping::{self, Item};
use crate::store::{ADDED, Hold, Store, Target};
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
    Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::openapi::{Components, path::Operation},
    route::IdempotencyMode,
};

use uuid::Uuid;

const CHECK: &str = "/shopping/{id}/checked";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    checked: bool,
    revision: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    #[serde(default, deserialize_with = "present_id")]
    list_id: Option<Uuid>,
    title: String,
    due_on: String,
    assignee: stube_sdk::AccountId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Completion {
    due_on: String,
    take_over: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateList {
    name: String,
    #[serde(default)]
    kind: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RenameList {
    name: String,
    revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RenameItem {
    label: String,
    revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EditChore {
    title: String,
    due_on: String,
    assignee: stube_sdk::AccountId,
    revision: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    pub revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clear {
    #[serde(default, deserialize_with = "present_id")]
    list_id: Option<Uuid>,
}

pub(super) enum Write {
    Create(CreateList),
    Rename(Uuid, RenameList),
    Complete(Uuid, Completion),
    Assign(Assignment),
    Add(Add),
    AddMany(AddMany),
    Check(Uuid, Check),
    RenameItem(Uuid, RenameItem),
    EditChore(Uuid, EditChore),
    Delete(Kind, Uuid, Revision),
    Clear(Clear),
    Restore(Uuid),
    DeleteList(Uuid, Revision),
    RestoreList(Uuid),
    TakeOver(Uuid),
    Move(Kind, Uuid, Move),
}

fn parse<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, Problem> {
    serde_json::from_value(args).map_err(|e| invalid(&e))
}

/// The object that a tool names, and its other arguments.
fn take_id(mut args: Value) -> Result<(Uuid, Value), Problem> {
    let id = args
        .as_object_mut()
        .and_then(|obj| obj.remove("id"))
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    Ok((id, args))
}

impl Write {
    fn from_tool(action: &str, args: Value) -> Result<Self, Problem> {
        match action {
            "create_list" => {
                let input: CreateList = parse(args)?;
                // An app of before sends no kind. An assistant has to say who will see it.
                if input.kind.is_none() {
                    let error = FieldError::new("/kind", "Choose shared or added.");
                    return Err(Problem::validation([error]));
                }
                return Ok(Self::Create(input));
            }
            "add_chore" => return parse(args).map(Self::Assign),
            "add_item" => return parse(args).map(Self::Add),
            "add_items" => return parse(args).map(Self::AddMany),
            "clear_completed" => return parse(args).map(Self::Clear),
            _ => {}
        }
        let (id, args) = take_id(args)?;
        Ok(match action {
            "rename_list" => Self::Rename(id, parse(args)?),
            "complete_chore" => Self::Complete(id, parse(args)?),
            "set_checked" => Self::Check(id, parse(args)?),
            "rename_item" => Self::RenameItem(id, parse(args)?),
            "edit_chore" => Self::EditChore(id, parse(args)?),
            "delete_item" => Self::Delete(Kind::Item, id, parse(args)?),
            "delete_chore" => Self::Delete(Kind::Chore, id, parse(args)?),
            "move_item" => Self::Move(Kind::Item, id, parse(args)?),
            "move_chore" => Self::Move(Kind::Chore, id, parse(args)?),
            "undo_delete" => Self::Restore(id),
            "restore_list" => Self::RestoreList(id),
            "take_over_list" => Self::TakeOver(id),
            "delete_list" => Self::DeleteList(id, parse(args)?),
            _ => return Err(Problem::core(CoreProblem::NotFound)),
        })
    }

    /// Adding, deleting, restoring and taking over a list changes who has access. Only the
    /// list itself says whether it is the household's, whose access stays, so those are held
    /// alone too.
    fn hold(&self) -> Hold {
        match self {
            Self::Create(input) if input.kind.as_deref() == Some(ADDED.name()) => Hold::Alone,
            Self::DeleteList(..) | Self::RestoreList(_) | Self::TakeOver(_) => Hold::Alone,
            _ => Hold::Together,
        }
    }

    /// What it is about, to check again before a stored answer is repeated.
    fn target(&self) -> Target {
        match self {
            Self::Create(_) => Target::NewList,
            Self::Rename(id, _) | Self::RestoreList(id) | Self::TakeOver(id) => Target::List(*id),
            Self::DeleteList(id, _) => Target::DeletedList(*id),
            Self::Assign(input) => Target::In(input.list_id),
            Self::Add(input) => Target::In(input.list_id),
            Self::AddMany(input) => Target::In(input.list_id),
            Self::Clear(input) => Target::In(input.list_id),
            Self::Complete(id, _) | Self::EditChore(id, _) => Target::Task(Kind::Chore, *id),
            Self::Check(id, _) | Self::RenameItem(id, _) => Target::Task(Kind::Item, *id),
            Self::Delete(kind, id, _) => Target::Task(*kind, *id),
            Self::Restore(id) => Target::Deletion(*id),
            // The old ID names nothing any more, and the answer is about the new list.
            Self::Move(_, _, input) => Target::In(Some(input.list_id)),
        }
    }

    async fn apply(
        self,
        ctx: &ModuleCtx,
        p: &Principal,
        store: &mut Store,
    ) -> Result<Value, Problem> {
        Ok(match self {
            Self::Create(input) => {
                let list = lists::create(ctx, p, store, &input.name, input.kind.as_deref()).await?;
                search::sync(ctx, &mut store.tx, Indexed::List, list.id).await?;
                json!(list)
            }
            Self::Rename(id, input) => {
                let list = lists::rename(ctx, store, id, &input.name, input.revision).await?;
                search::sync(ctx, &mut store.tx, Indexed::List, id).await?;
                json!(list)
            }
            Self::Complete(id, input) => json!(
                store
                    .complete_chore(ctx, id, &input.due_on, input.take_over)
                    .await?
            ),
            Self::Assign(input) => {
                let chore = store
                    .add_chore_to(
                        ctx,
                        &input.title,
                        &input.due_on,
                        input.assignee.uuid(),
                        input.list_id,
                    )
                    .await?;
                search::sync(ctx, &mut store.tx, Indexed::Chore, chore.id).await?;
                json!(chore)
            }
            Self::Add(input) => {
                let item = store.add_item_to(&input.label, input.list_id).await?;
                search::sync(ctx, &mut store.tx, Indexed::Item, item.id).await?;
                json!(item)
            }
            Self::AddMany(input) => {
                let added = batch::add(store, &input).await?;
                for item in &added.items {
                    search::sync(ctx, &mut store.tx, Indexed::Item, item.id).await?;
                }
                json!(added)
            }
            Self::Check(id, input) => {
                json!(store.set_checked(id, input.checked, input.revision).await?)
            }
            Self::RenameItem(id, input) => {
                let item = store.rename_item(id, &input.label, input.revision).await?;
                search::sync(ctx, &mut store.tx, Indexed::Item, id).await?;
                json!(item)
            }
            Self::EditChore(id, input) => {
                let chore = store
                    .edit_chore(
                        ctx,
                        id,
                        &input.title,
                        &input.due_on,
                        input.assignee,
                        input.revision,
                    )
                    .await?;
                search::sync(ctx, &mut store.tx, Indexed::Chore, id).await?;
                json!(chore)
            }
            Self::Delete(Kind::Chore, id, input) => {
                let deleted = store.delete_chore(ctx, id, input.revision).await?;
                search::sync(ctx, &mut store.tx, Indexed::Chore, id).await?;
                json!(deleted)
            }
            Self::Delete(Kind::Item, id, input) => {
                let deleted =
                    deletions::delete(ctx, store, (Kind::Item, id), input.revision).await?;
                search::sync(ctx, &mut store.tx, Indexed::Item, id).await?;
                json!(deleted)
            }
            Self::Clear(input) => {
                let cleared = deletions::clear_completed(ctx, store, input.list_id).await?;
                search::sync_deletion(ctx, &mut store.tx, cleared.deletion_id).await?;
                json!(cleared)
            }
            Self::DeleteList(id, input) => {
                let deleted = lists::delete(ctx, p, store, id, input.revision).await?;
                search::sync(ctx, &mut store.tx, Indexed::List, id).await?;
                json!(deleted)
            }
            Self::TakeOver(id) => json!(lists::take_over(ctx, p, store, id).await?),
            Self::RestoreList(id) => json!(lists::restore(ctx, p, store, id).await?),
            Self::Move(kind, id, input) => moves::apply(ctx, store, (kind, id), &input).await?,
            Self::Restore(id) => {
                let restored = store.restore(ctx, id).await?;
                search::sync_deletion(ctx, &mut store.tx, id).await?;
                json!(restored)
            }
        })
    }
}

const PATH: &str = "/shopping";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Add {
    #[serde(default, deserialize_with = "present_id")]
    list_id: Option<Uuid>,
    label: String,
}

pub(super) fn present_id<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Uuid>, D::Error> {
    Uuid::deserialize(input).map(Some)
}

pub(super) fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<Selection>, QueryRejection>,
) -> Result<Json<Page<Item>>, Problem> {
    shopping::selected(&ctx, &p, &query.map_err(|e| invalid(&e))?.0)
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

pub(super) async fn write(
    ctx: ModuleCtx,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    input: Write,
) -> Result<Response, Problem> {
    let mut store = Store::holding(&ctx, &p, input.hold()).await?;
    if let Some(Extension(stored)) = saved {
        // A body that is no JSON names no list.
        let answer = serde_json::from_slice(&stored.body).unwrap_or_default();
        store.replay(&ctx, &p, input.target(), &answer).await?;
        store.into_transaction().commit().await?;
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
        Write::Create(_) | Write::Add(_) | Write::AddMany(_) | Write::Assign(_) => {
            StatusCode::CREATED
        }
        Write::Rename(..)
        | Write::Check(..)
        | Write::Complete(..)
        | Write::RenameItem(..)
        | Write::EditChore(..)
        | Write::Delete(..)
        | Write::Clear(..)
        | Write::Restore(..)
        | Write::Move(..)
        | Write::RestoreList(..)
        | Write::DeleteList(..)
        | Write::TakeOver(..) => StatusCode::OK,
    };
    let item = input.apply(&ctx, &p, &mut store).await?;
    let mut tx = store.into_transaction();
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
        "list_lists" => {
            let page = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            Ok(json!(lists::page(ctx, p, &page).await?))
        }
        "list_shopping" => {
            let page: Selection = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            Ok(json!(shopping::selected(ctx, p, &page).await?))
        }
        "list_chores" => {
            let page: Selection = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            Ok(json!(chores::selected(ctx, p, &page).await?))
        }
        "list_due_chores" => Ok(json!(due::page(ctx, p, &parse(args)?).await?)),
        "list_deletions" => {
            let (id, args) = take_id(args)?;
            Ok(json!(recent::page(ctx, p, id, &parse(args)?).await?))
        }
        "create_list" | "rename_list" | "add_item" | "add_items" | "set_checked" | "add_chore"
        | "complete_chore" | "rename_item" | "edit_chore" | "delete_item" | "delete_chore"
        | "clear_completed" | "undo_delete" | "delete_list" | "restore_list" | "take_over_list"
        | "move_item" | "move_chore" => {
            let input = Write::from_tool(action, args)?;
            let mut store = Store::holding(ctx, p, input.hold()).await?;
            if let Some(ToolReplay::Stored(value)) = call.replay() {
                store.replay(ctx, p, input.target(), value).await?;
                store.into_transaction().commit().await?;
                return Ok(value.clone());
            }
            let value = input.apply(ctx, p, &mut store).await?;
            let mut tx = store.into_transaction();
            if let Some(replay) = call.replay() {
                replay.complete(&mut tx, &value).await?;
            }
            tx.commit().await?;
            Ok(value)
        }
        _ => Err(Problem::core(CoreProblem::NotFound)),
    }
}

pub(super) fn operation(value: Value) -> Result<Operation, ModuleError> {
    serde_json::from_value(value).map_err(|e| ModuleError(e.to_string()))
}

pub(super) fn item_schema() -> Value {
    json!({"type":"object","required":["id","label","checked","revision"],"properties":{
        "id":{"type":"string","format":"uuid"},"label":{"type":"string"},"checked":{"type":"boolean"},"revision":{"type":"integer","format":"int64"},
        "has_phone_notes":phone_notes(),
        "repeats_on_phone":phone_repeats()}})
}

fn phone_repeats() -> Value {
    json!({"type":"boolean","description":"True when it repeats in a way that only the phone's own app can go on with. It cannot be ticked off here."})
}

fn phone_notes() -> Value {
    json!({"type":"boolean","description":"True when a phone added something that is not shown here, such as notes, a place or a reminder. It goes along when the task moves."})
}

/// Servers before corrections send no `revision`, so clients must not require it.
pub(super) fn chore_schema() -> Value {
    json!({"type":"object","required":["id","title","due_on","assignee"],"properties":{
        "id":{"type":"string","format":"uuid"},"title":{"type":"string"},
        "due_on":{"type":"string","format":"date"},
        "assignee":{"type":["string","null"],"description":"Global account ID from the household member list."},
        "revision":{"type":"integer","format":"int64"},
        "has_phone_notes":phone_notes(),"repeats_on_phone":phone_repeats()}})
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let item = item_schema();
    let input = json!({"type":"object","additionalProperties":false,"required":["label"],"properties":{"label":{"type":"string"},"list_id":{"type":"string","format":"uuid"}}});
    let page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":item},"next_cursor":{"type":["string","null"]}}});
    let mut query = json!({"type":"object","additionalProperties":false,"properties":{"limit":{"type":"integer","minimum":0},"cursor":{"type":"string"}}});
    list_routes(out, &query)?;
    query["properties"]["list_id"] = json!({"type":"string","format":"uuid"});
    let mut list_schema = page.clone();
    list_schema["properties"]["items"]["items"] =
        json!({"$ref":"#/components/schemas/ShoppingItem"});
    checked_routes(out, &item)?;
    chore_routes(out, &query)?;
    crate::corrections::contribute(out)?;
    recent::contribute(out)?;
    due::contribute(out)?;
    batch::contribute(out)?;
    let components: Components = serde_json::from_value(json!({"schemas":{
        "ShoppingItem":item,"ShoppingPage":list_schema,"AddShoppingItem":input
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    let get_op = operation(
        json!({"operationId":"listShopping","tags":["tasks"],"parameters":[
 {"in":"query","required":false,"name":"list_id","schema":query["properties"]["list_id"]},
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
    out.add(ToolSpec::builder("list_shopping","Shopping list","List simple tasks in list_id or the default Shopping list. Pass next_cursor as cursor to continue.").title_in("de", "Einkaufsliste anzeigen")
        .input_schema(query).output_schema(page).output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true,false,true,false)).rest_counterpart("GET",PATH)
        .build().map_err(|e|ModuleError(e.to_string()))?);
    out.add(
        ToolSpec::builder(
            "add_item",
            "Add simple task",
            "Add an unchecked task to list_id or the default Shopping list.",
        )
        .title_in("de", "Einfache Aufgabe hinzufügen")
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
    out.add(ToolSpec::builder("set_checked","Mark a purchase","Set checked using the item ID and revision from the shopping list. Refresh on conflict.").title_in("de", "Einkauf abhaken")
        .input_schema(input).output_schema(item.clone()).output_trust(OutputTrust::UserControlled)
        .transactional_replay().annotations(ToolAnnotations::new(false,false,true,false))
        .rest_counterpart("PUT",CHECK).build().map_err(|e|ModuleError(e.to_string()))?);
    Ok(())
}

const CHORES: &str = "/chores";

async fn list_chores(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<Selection>, QueryRejection>,
) -> Result<Json<Page<Chore>>, Problem> {
    chores::selected(&ctx, &p, &query.map_err(|e| invalid(&e))?.0)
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
    let mut input = json!({"type":"object","additionalProperties":false,"required":["title","due_on","assignee"],"properties":{
 "title":{"type":"string"},"due_on":{"type":"string","format":"date"},"assignee":{"type":"string","description":"Global account ID from the household member list."}}});
    let item = chore_schema();
    input["properties"]["list_id"] = query["properties"]["list_id"].clone();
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
 {"in":"query","required":false,"name":"list_id","schema":query["properties"]["list_id"]},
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
    out.add(ToolSpec::builder("list_chores","Weekly chores","Read weekly tasks in list_id or the default Chores list. Pass next_cursor as cursor to continue.").title_in("de", "Wöchentliche Hausarbeit anzeigen")
 .input_schema(query.clone()).output_schema(page).output_trust(OutputTrust::UserControlled)
 .annotations(ToolAnnotations::new(true,false,true,false)).rest_counterpart("GET",CHORES)
 .build().map_err(|e|ModuleError(e.to_string()))?);
    out.add(
        ToolSpec::builder(
            "add_chore",
            "Assign a weekly chore",
            "Assign a weekly chore to a household editor by global account ID and YYYY-MM-DD due date.",
        ).title_in("de", "Wöchentliche Hausarbeit zuweisen")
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
    out.add(ToolSpec::builder("complete_chore","Complete a weekly chore","Advance the listed due date by one week. Set take_over only to accept an unassigned chore.").title_in("de", "Wöchentliche Hausarbeit erledigen")
 .input_schema(input).output_schema(item.clone()).output_trust(OutputTrust::UserControlled).transactional_replay()
 .annotations(ToolAnnotations::new(false,false,false,false)).rest_counterpart("POST",COMPLETE)
 .build().map_err(|e|ModuleError(e.to_string()))?);
    Ok(())
}

async fn list_lists(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<Which>, QueryRejection>,
) -> Result<Json<Page<List>>, Problem> {
    lists::page(&ctx, &p, &query.map_err(|e| invalid(&e))?.0)
        .await
        .map(Json)
}

async fn create_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<CreateList>,
) -> Result<Response, Problem> {
    write(ctx, p, completion, saved, Write::Create(input)).await
}

async fn rename_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<RenameList>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    write(ctx, p, completion, saved, Write::Rename(id, input)).await
}

pub(super) fn list_schema() -> Value {
    json!({"type":"object","required":["id","name","revision","legacy"],"properties":{
        "id":{"type":"string","format":"uuid"},
        "name":{"type":"string","description":"1 to 80 characters after trimming whitespace."},
        "revision":{"type":"integer","format":"int64"},"legacy":{"type":["string","null"]},
        // Optional: older servers send none of these.
        "deletable":{"type":"boolean"},
        "kind":{"type":"string","description":"shared: everyone in the household except guests reads and changes the list. private: only the caller does. added: a person added it, and seen_by says who sees it. Treat others as unknown."},
        "can_change":{"type":"boolean","description":"Whether the caller can change the tasks in it."},
        "seen_by":{"type":"string","description":"Who sees the list now. you: only the caller. household: everyone in the household except guests, also who joins later. people: the caller and others that its owner chose."},
        "owner":{"type":"string","description":"Only for an added list: the account whose it is. Missing once that is gone."},
        "can_take_over":{"type":"boolean","description":"Only for an added list without an owner, and only when true: the caller can become its owner."},
        "people":{"type":"array","items":{"type":"string"},"description":"The other accounts that see it. Only when seen_by is people, and only for a caller who can change it."},
        "tasks":{"type":"integer","format":"int64","description":"Number of tasks in the list, completed ones too."},
        "restorable_until":{"type":"string","format":"date-time","description":"Only for a deleted list: until when it can be restored."}}})
}

/// A client generator needs a name for a choice of texts. A tool has it inline.
fn with_named_kind(mut create: Value) -> (Value, Value) {
    let kind = std::mem::replace(
        &mut create["properties"]["kind"],
        json!({"$ref":"#/components/schemas/NewTaskListKind"}),
    );
    (create, kind)
}

fn list_routes(out: &mut Contributions, query: &Value) -> Result<(), ModuleError> {
    const LISTS: &str = "/lists";
    const RENAME: &str = "/lists/{id}";
    let id = json!({"type":"string","format":"uuid"});
    let name =
        json!({"type":"string","description":"1 to 80 characters after trimming whitespace."});
    let revision = json!({"type":"integer","format":"int64"});
    let deleted = json!({"type":"boolean","description":"True for only the lists that the caller deleted in the last 30 days."});
    let mut query = query.clone();
    query["properties"]["deleted"] = deleted.clone();
    let list = list_schema();
    let create = json!({"type":"object","additionalProperties":false,"required":["name"],"properties":{"name":name,
        "kind":{"type":"string","enum":["shared","added"],"description":"added: only the caller sees the list, until they share it. shared, also when left out: everyone in the household except guests reads and changes it."}}});
    let mut rename = json!({"type":"object","additionalProperties":false,"required":["name","revision"],"properties":{"name":name,"revision":revision}});
    let mut page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":{"$ref":"#/components/schemas/TaskList"}},"next_cursor":{"type":["string","null"]}}});
    let (made, kind) = with_named_kind(create.clone());
    let components: Components = serde_json::from_value(json!({"schemas":{
        "TaskList":list, "TaskListPage":page, "CreateTaskList":made, "RenameTaskList":rename,
        "NewTaskListKind":kind
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    let read = operation(
        json!({"operationId":"listTaskLists","tags":["tasks"],"parameters":[
        {"in":"query","required":false,"name":"cursor","schema":query["properties"]["cursor"]},
        {"in":"query","required":false,"name":"limit","schema":query["properties"]["limit"]},
        {"in":"query","required":false,"name":"deleted","description":deleted["description"],"schema":{"type":"boolean"}}],
        "responses":{"200":{"description":"The task lists that the caller can use, the household's first","content":{"application/json":{"schema":{"$ref":"#/components/schemas/TaskListPage"}}}}}}),
    )?;
    out.add(
        RouteSpec::new(1, Method::GET, LISTS, get(list_lists), read).with_components(components),
    );
    page["properties"]["items"]["items"] = list.clone();
    out.add(
        ToolSpec::builder(
            "list_lists",
            "Task lists",
            "List the task lists that the person can use. Everyone in the household except guests reads and changes the shared ones, and nobody else sees the private one. For an added one, seen_by says who sees it and can_change whether the person can change its tasks. Its owner shares it with core_share, as stube:tasks:added:ID. One that has no owner any more can be taken over when can_take_over is true. With deleted true it lists those that tasks_restore_list brings back. Pass next_cursor as cursor to continue.",
        ).title_in("de", "Aufgabenlisten anzeigen")
        .input_schema(query)
        .output_schema(page)
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", LISTS)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    let mut chosen = create.clone();
    chosen["required"] = json!(["name", "kind"]);
    rename["properties"]["id"] = id.clone();
    rename["required"] = json!(["id", "name", "revision"]);
    for (method, path, handler, op, schema, status, action, title, input) in [
        (
            Method::POST,
            LISTS,
            post(create_list),
            "createTaskList",
            "CreateTaskList",
            "201",
            "create_list",
            "Create a task list that only the person sees, or one for the household",
            chosen,
        ),
        (
            Method::PUT,
            RENAME,
            put(rename_list),
            "renameTaskList",
            "RenameTaskList",
            "200",
            "rename_list",
            "Rename a task list using its current revision. An added one is renamed only by its owner",
            rename,
        ),
    ] {
        let mut spec = json!({"operationId":op,"tags":["tasks"],
            "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":format!("#/components/schemas/{schema}")}}}},
            "responses":{(status):{"description":"Saved task list","content":{"application/json":{"schema":{"$ref":"#/components/schemas/TaskList"}}}}}});
        if method == Method::PUT {
            spec["parameters"] = json!([{"in":"path","name":"id","description":"Module-local task list UUID.","required":true,"schema":id}]);
        }
        out.add(
            RouteSpec::new(1, method.clone(), path, handler, operation(spec)?).with_meta(
                RouteMeta::rest(&method).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
        );
        out.add(
            ToolSpec::builder(action, title, title)
                .title_in("de", german_title(action))
                .input_schema(input)
                .output_schema(list.clone())
                .output_trust(OutputTrust::UserControlled)
                .transactional_replay()
                .annotations(ToolAnnotations::new(false, false, false, false))
                .rest_counterpart(method.as_str(), path)
                .build()
                .map_err(|e| ModuleError(e.to_string()))?,
        );
    }
    Ok(())
}

/// The title on the German consent page; `consent_words` fails for a tool without one.
fn german_title(action: &str) -> &'static str {
    match action {
        "create_list" => "Private oder gemeinsame Aufgabenliste anlegen",
        "rename_list" => {
            "Aufgabenliste umbenennen. Eine zusätzliche Liste benennt nur um, wem sie gehört"
        }
        _ => "",
    }
}
