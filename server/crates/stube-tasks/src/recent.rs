//! What was deleted from a list in the last 30 days, so that a person can bring it back.

use axum::{
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    routing::get,
};
use http::Method;
use serde::Serialize;
use serde_json::json;
use stube_sdk::{
    Contributions, CoreProblem, ModuleCtx, ModuleError, Page, PageRequest, Principal, Problem,
    RouteSpec,
    db::sqlx,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    query_fingerprint,
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
};
use uuid::Uuid;

use crate::{
    api::{invalid, operation},
    deletions::Kind,
    store::{Store, failed},
};

const PATH: &str = "/lists/{id}/deletions";

/// What one delete or clear removed. All of it was in one list.
#[derive(Debug, Serialize)]
pub(super) struct Recent {
    /// The ID that brings it back.
    id: Uuid,
    /// The first tasks of it.
    names: Vec<String>,
    count: i64,
    restorable_until: String,
}

/// The deletions of a list, the newest first. A phone moves a task by deleting it here and
/// adding it there, so one is left out while its tasks live in lists that the caller can use.
/// Lists of others are not looked at: that would tell what is in them. Who can only see a list
/// brings nothing back, and nobody but its owner learns what was deleted before they saw it.
pub(super) async fn page(
    ctx: &ModuleCtx,
    p: &Principal,
    list: Uuid,
    request: &PageRequest,
) -> Result<Page<Recent>, Problem> {
    const OP: &str = "tasks_list_deletions";
    let mut store = Store::open(ctx, p).await?;
    let items = store.list_to_change(Some(list), Kind::Item).await?;
    let chores = store.list_to_change(Some(list), Kind::Chore).await?;
    let fingerprint = query_fingerprint(&json!({"list": list}))?;
    let before: Option<Uuid> = match &request.cursor {
        None => None,
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fingerprint, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let limit = request.limit();
    let lists = store.lists().to_vec();
    let all = !store.is_others(Some(list));
    // Who took it over learns nothing that was deleted before they saw it.
    let since: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT taken_over_at FROM lists WHERE id=$1")
            .bind(list)
            .fetch_optional(store.tx.conn())
            .await
            .map_err(failed)?
            .flatten();
    let mut rows: Vec<(Uuid, Vec<String>, i64, OffsetDateTime)> = sqlx::query_as(
        "WITH live AS (
             SELECT coalesce(p.uid,t.id::text) AS uid
             FROM shopping_items AS t LEFT JOIN phone_tasks AS p ON p.item_id=t.id
             WHERE t.deleted_at IS NULL AND (t.list_id=ANY($1) OR (t.list_id IS NULL AND $2))
             UNION ALL SELECT coalesce(p.uid,t.id::text)
             FROM chores AS t LEFT JOIN phone_tasks AS p ON p.chore_id=t.id
             WHERE t.deleted_at IS NULL AND (t.list_id=ANY($1) OR (t.list_id IS NULL AND $2))
         ), gone AS (
             SELECT t.id,t.deletion_id,t.deleted_at,t.label AS task,
                 coalesce(p.uid,t.id::text) AS uid
             FROM shopping_items AS t LEFT JOIN phone_tasks AS p ON p.item_id=t.id
             WHERE t.list_id IS NOT DISTINCT FROM $3
                 AND (($7 AND t.deleted_at>$9) OR $8=ANY(t.deletion_seen_by))
             UNION ALL SELECT t.id,t.deletion_id,t.deleted_at,t.title,coalesce(p.uid,t.id::text)
             FROM chores AS t LEFT JOIN phone_tasks AS p ON p.chore_id=t.id
             WHERE t.list_id IS NOT DISTINCT FROM $4
                 AND (($7 AND t.deleted_at>$9) OR $8=ANY(t.deletion_seen_by))
         )
         SELECT deletion_id,(array_agg(task ORDER BY id))[1:3],count(*),
             min(deleted_at)+interval '30 days'
         FROM gone
         WHERE deleted_at > now() - interval '30 days' AND ($5::uuid IS NULL OR deletion_id<$5)
         GROUP BY deletion_id HAVING NOT bool_and(uid IN (SELECT uid FROM live))
         ORDER BY deletion_id DESC LIMIT $6",
    )
    .bind(lists)
    .bind(store.household)
    .bind(items)
    .bind(chores)
    .bind(before)
    .bind(i64::from(limit) + 1)
    .bind(all)
    .bind(store.caller)
    .bind(since.unwrap_or(OffsetDateTime::UNIX_EPOCH))
    .fetch_all(store.tx.conn())
    .await
    .map_err(failed)?;
    store.into_transaction().commit().await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|row| ctx.cursors().seal(p, OP, fingerprint, &json!(row.0)))
            .transpose()?
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|(id, names, count, until)| {
            Ok(Recent {
                id,
                names,
                count,
                restorable_until: until.format(&Rfc3339).map_err(|e| Problem::internal(&e))?,
            })
        })
        .collect::<Result<_, Problem>>()?;
    Ok(Page { items, next_cursor })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<Recent>>, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let Query(request) = query.map_err(|e| invalid(&e))?;
    page(&ctx, &p, id, &request).await.map(Json)
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let id = json!({"type":"string","format":"uuid"});
    let limit = json!({"type":"integer","minimum":0});
    let cursor = json!({"type":"string"});
    let recent = json!({"type":"object","required":["id","names","count","restorable_until"],"properties":{
        "id":{"type":"string","format":"uuid","description":"The deletion ID that brings it back."},
        "names":{"type":"array","items":{"type":"string"},"description":"The names of up to three of its tasks."},
        "count":{"type":"integer","format":"int64","description":"Number of tasks that it removed."},
        "restorable_until":{"type":"string","format":"date-time"}}});
    let page = |items| {
        json!({"type":"object","required":["items","next_cursor"],"properties":{
            "items":{"type":"array","items":items},"next_cursor":{"type":["string","null"]}}})
    };
    let components: Components = serde_json::from_value(json!({"schemas":{
        "RecentDeletion":recent,
        "RecentDeletionPage":page(json!({"$ref":"#/components/schemas/RecentDeletion"}))
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    let read = operation(
        json!({"operationId":"listTaskDeletions","tags":["tasks"],"parameters":[
        {"in":"path","required":true,"name":"id","description":"Module-local task list UUID.","schema":id},
        {"in":"query","required":false,"name":"cursor","schema":cursor},
        {"in":"query","required":false,"name":"limit","schema":limit}],
        "responses":{
            "200":{"description":"What was deleted from the list in the last 30 days, the newest first","content":{"application/json":{"schema":{"$ref":"#/components/schemas/RecentDeletionPage"}}}},
            "404":{"description":"Unknown or deleted list"}}}),
    )?;
    out.add(RouteSpec::new(1, Method::GET, PATH, get(list), read).with_components(components));
    out.add(
        ToolSpec::builder(
            "list_deletions",
            "Recently deleted tasks",
            "List what was deleted from a task list in the last 30 days, the newest first. id is the list from tasks_list_lists. Each row is one deletion, which tasks_undo_delete brings back by its id. Pass next_cursor as cursor to continue.",
        ).title_in("de", "Kürzlich gelöschte Aufgaben anzeigen")
        .input_schema(json!({"type":"object","additionalProperties":false,"required":["id"],
            "properties":{"id":id,"limit":limit,"cursor":cursor}}))
        .output_schema(page(recent))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}
