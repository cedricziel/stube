//! The tags of a notebook (notes-app D5), counted over the notes the caller may view.

use axum::Json;
use axum::extract::{Path, State};
use axum::routing::get;
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::{HouseholdTx, ModuleCtx, Principal, Problem, RouteSpec, TxScope};
use uuid::Uuid;

use crate::notebooks::{answer, inside, levels, require};
use crate::scan::problem_response;

const PATH: &str = "/notebooks/{id}/tags";

/// The most tags in one answer.
const LIMIT: usize = 500;

/// A tag and how many notes hold it.
#[derive(Debug, Serialize, ToSchema)]
pub struct NoteTag {
    /// The tag without `#`, as most notes write it.
    pub tag: String,
    /// How many notes of the notebook hold it, however often each does.
    pub notes: i64,
}

/// The tags of a notebook.
#[derive(Debug, Serialize, ToSchema)]
pub struct NoteTags {
    /// The most used first.
    pub items: Vec<NoteTag>,
    /// There are more than fit.
    pub truncated: bool,
}

/// Whoever may view the notebook may view every note in it, so one check answers for all.
async fn tags(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<NoteTags, Problem> {
    require(ctx, tx, principal, id).await?;
    let mut items: Vec<NoteTag> = sqlx::query_as::<_, (String, i64)>(concat!(
        inside!(),
        "SELECT mode() WITHIN GROUP (ORDER BY m.text), count(DISTINCT m.note_id) \
           FROM inside i JOIN m_files.note_marks m \
             ON m.household_id = core.current_household() AND m.note_id = i.id \
          WHERE m.kind = 'tag' GROUP BY m.key ORDER BY 2 DESC, m.key LIMIT $3"
    ))
    .bind(id)
    .bind(levels())
    .bind(i64::try_from(LIMIT + 1).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .into_iter()
    .map(|(tag, notes)| NoteTag { tag, notes })
    .collect();
    let truncated = items.len() > LIMIT;
    items.truncate(LIMIT);
    Ok(NoteTags { items, truncated })
}

async fn route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<NoteTags>, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    let body = tags(&ctx, &mut tx, &principal, id).await?;
    tx.commit().await?;
    Ok(Json(body))
}

pub(crate) fn spec() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("NoteTag".into(), NoteTag::schema());
    components
        .schemas
        .insert("NoteTags".into(), NoteTags::schema());
    let operation = OperationBuilder::new()
        .operation_id(Some("listNoteTags"))
        .tag("files")
        .description(Some(
            "The `#tags` written in the notes of a notebook, with the number of notes that hold \
             each. `GET /notebooks/{id}/notes?tag=` lists those notes. A note saved a moment ago \
             may be missing for some seconds.",
        ))
        .response("200", answer("The tags", "NoteTags"))
        .response("404", problem_response("No such notebook"))
        .build();
    RouteSpec::new(1, Method::GET, PATH, get(route), operation).with_components(components)
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut output = json!(NoteTags::schema());
    output["properties"]["items"]["items"] = json!(NoteTag::schema());
    ToolSpec::builder(
        "list_note_tags",
        "Tags in a notebook",
        "Lists the #tags of a notebook and how many notes hold each. files_list_notes with tag lists those notes.",
    ).title_in("de", "Schlagwörter eines Notizbuchs anzeigen")
    .input_schema(json!({"type":"object","required":["id"],"additionalProperties":false,
        "properties":{"id":{"type":"string","description":"The notebook's global folder ID"}}}))
    .output_schema(output)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", PATH)
    .build()
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let id = crate::nodes::node_id(args["id"].as_str().unwrap_or_default())?;
    let mut tx = ctx.begin(call.scope()).await?;
    let body = tags(ctx, &mut tx, call.principal(), id).await?;
    tx.commit().await?;
    Ok(json!(body))
}
