//! Adding many items at once, such as a pasted shopping list.

use axum::{Extension, extract::State, response::Response, routing::post};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use stube_sdk::{
    Contributions, FieldError, IdempotencyCompletion, ModuleCtx, ModuleError, Problem, RouteMeta,
    RouteSpec, StoredResponse,
    db::sqlx,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    route::IdempotencyMode,
};
use uuid::Uuid;

use crate::{
    api::{self, Write},
    deletions::Kind,
    phone::OnPhone,
    shopping::{Item, valid_text},
    store::{Store, failed},
};

const PATH: &str = "/shopping/batch";
const MOST: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddMany {
    #[serde(default, deserialize_with = "api::present_id")]
    pub(super) list_id: Option<Uuid>,
    labels: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct Added {
    pub(super) items: Vec<Item>,
}

/// Adds all items in their order, or none.
pub(super) async fn add(store: &mut Store, input: &AddMany) -> Result<Added, Problem> {
    if !(1..=MOST).contains(&input.labels.len()) {
        let error = FieldError::new("/labels", format!("Send 1 to {MOST} items."));
        return Err(Problem::validation([error]));
    }
    let list = store.list_to_change(input.list_id, Kind::Item).await?;
    let mut errors = Vec::new();
    let mut items = Vec::new();
    for (index, label) in input.labels.iter().enumerate() {
        match valid_text(label) {
            Ok(label) => items.push(Item {
                id: Uuid::now_v7(),
                label: label.to_owned(),
                checked: false,
                revision: 0,
                phone: OnPhone::default(),
            }),
            Err(why) => errors.push(FieldError::new(format!("/labels/{index}"), why)),
        }
    }
    if !errors.is_empty() {
        return Err(Problem::validation(errors));
    }
    sqlx::query(
        "INSERT INTO shopping_items (household_id,id,label,list_id)
         SELECT $1,id,label,$4 FROM unnest($2::uuid[],$3::text[]) AS n(id,label)",
    )
    .bind(store.tx.household())
    .bind(items.iter().map(|item| item.id).collect::<Vec<_>>())
    .bind(
        items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
    )
    .bind(list)
    .execute(store.tx.conn())
    .await
    .map_err(failed)?;
    Ok(Added { items })
}

async fn add_items(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<AddMany>,
) -> Result<Response, Problem> {
    api::write(ctx, p, completion, saved, Write::AddMany(input)).await
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let input = json!({"type":"object","additionalProperties":false,"required":["labels"],"properties":{
        "labels":{"type":"array","minItems":1,"maxItems":MOST,
            "description":"The text of each task, 1 to 200 characters after trimming whitespace.",
            "items":{"type":"string"}},
        "list_id":{"type":"string","format":"uuid"}}});
    let output = json!({"type":"object","required":["items"],
        "properties":{"items":{"type":"array","items":api::item_schema()}}});
    let mut added = output.clone();
    added["properties"]["items"]["items"] = json!({"$ref":"#/components/schemas/ShoppingItem"});
    let components: Components = serde_json::from_value(json!({"schemas":{
        "AddShoppingItems":input,"AddedShoppingItems":added
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    let op = api::operation(json!({"operationId":"addShoppingItems","tags":["tasks"],
        "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/AddShoppingItems"}}}},
        "responses":{
            "201":{"description":"New unchecked items in the given order","content":{"application/json":{"schema":{"$ref":"#/components/schemas/AddedShoppingItems"}}}},
            "404":{"description":"Unknown list"}}}))?;
    out.add(
        RouteSpec::new(1, Method::POST, PATH, post(add_items), op)
            .with_components(components)
            .with_meta(
                RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
    );
    out.add(
        ToolSpec::builder(
            "add_items",
            "Add many simple tasks",
            "Add 1 to 100 unchecked tasks to list_id or the default Shopping list, all or none. Use it for a whole shopping list.",
        ).title_in("de", "Viele einfache Aufgaben hinzufügen")
        .input_schema(input)
        .output_schema(output)
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .rest_counterpart("POST", PATH)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}
