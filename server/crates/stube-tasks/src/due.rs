//! The weekly tasks that are due up to a day, in all the lists that the caller can see.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use axum::{
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use stube_sdk::{
    AccountId, Contributions, ModuleCtx, ModuleError, Page, PageRequest, Principal, Problem,
    RouteSpec,
    db::sqlx,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    query_fingerprint,
    time::Date,
};
use uuid::Uuid;

use crate::{
    api::{chore_schema, invalid, operation},
    chores::{Chore, date},
    lists::originals,
    phone::OnPhone,
    store::{Store, failed},
};

const PATH: &str = "/chores/due";

#[derive(Deserialize, Serialize)]
pub(super) struct Until {
    #[serde(flatten)]
    page: PageRequest,
    /// The last day, as `YYYY-MM-DD`.
    by: String,
}

/// A weekly task and the list it is in.
#[derive(Debug, Serialize)]
pub(super) struct Due {
    #[serde(flatten)]
    chore: Chore,
    list_id: Uuid,
    list_name: String,
}

/// ID, title, day, assignee, revision, what a phone added, whether it repeats there, and the list.
type Row = (Uuid, String, Date, Uuid, i64, bool, bool, Uuid, String);

/// The longest due first. Access is that of [`crate::chores::selected`], for every list at once.
pub(super) async fn page(
    ctx: &ModuleCtx,
    p: &Principal,
    until: &Until,
) -> Result<Page<Due>, Problem> {
    const OP: &str = "tasks_list_due_chores";
    let by = date(&until.by, "/by")?;
    let mut store = Store::open(ctx, p).await?;
    let fingerprint = query_fingerprint(until)?;
    let after: Option<(String, Uuid)> = match &until.page.cursor {
        None => None,
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fingerprint, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let (day, id) = match after {
        Some((day, id)) => (Some(date(&day, "/cursor")?), id),
        None => (None, Uuid::nil()),
    };
    // A task in the household's first list does not name it, so the list has to be there. One
    // that is made here is not among `lists` yet.
    if store.household {
        originals(ctx, &mut store.tx).await?;
    }
    let limit = until.page.limit();
    let lists = store.lists().to_vec();
    let mut rows: Vec<Row> = sqlx::query_as(
        "SELECT t.id,t.title,t.due_on,t.assignee,t.revision,coalesce(p.has_more,false),
             coalesce(p.repeats,false),l.id,l.name
         FROM chores AS t
         JOIN lists AS l ON l.id=t.list_id OR (t.list_id IS NULL AND l.legacy='chores')
         LEFT JOIN phone_tasks AS p ON p.chore_id=t.id
         WHERE t.due_on<=$1 AND t.deleted_at IS NULL AND l.deleted_at IS NULL
             AND (l.id=ANY($2) OR (t.list_id IS NULL AND $6))
             AND ($3::date IS NULL OR (t.due_on,t.id)>($3,$4))
         ORDER BY t.due_on,t.id LIMIT $5",
    )
    .bind(by)
    .bind(lists)
    .bind(day)
    .bind(id)
    .bind(i64::from(limit) + 1)
    .bind(store.household)
    .fetch_all(store.tx.conn())
    .await
    .map_err(failed)?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|row| {
                let last = json!((row.2.to_string(), row.0));
                ctx.cursors().seal(p, OP, fingerprint, &last)
            })
            .transpose()?
    } else {
        None
    };
    // The same people do the tasks of all the household's lists.
    let whose = |store: &Store, list: Uuid| store.is_own(list).then_some(list);
    let mut people: BTreeMap<Option<Uuid>, BTreeSet<Uuid>> = BTreeMap::new();
    for row in &rows {
        let list = whose(&store, row.7);
        if let Entry::Vacant(unread) = people.entry(list) {
            unread.insert(store.people(ctx, list).await?);
        }
    }
    let items = rows
        .into_iter()
        .map(
            |(id, title, due, account, revision, more, repeats, list_id, list_name)| Due {
                chore: Chore {
                    id,
                    title,
                    due_on: due.to_string(),
                    assignee: people
                        .get(&whose(&store, list_id))
                        .and_then(|people| people.get(&account))
                        .and_then(|id| AccountId::from_uuid(*id).ok()),
                    revision,
                    phone: OnPhone::new(more, repeats),
                },
                list_id,
                list_name,
            },
        )
        .collect();
    store.into_transaction().commit().await?;
    Ok(Page { items, next_cursor })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<Until>, QueryRejection>,
) -> Result<Json<Page<Due>>, Problem> {
    let Query(until) = query.map_err(|e| invalid(&e))?;
    page(&ctx, &p, &until).await.map(Json)
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let by = json!({"type":"string","format":"date","description":"The last day to look at, as YYYY-MM-DD. What was due before it is there too."});
    let limit = json!({"type":"integer","minimum":0});
    let cursor = json!({"type":"string"});
    let mut due = chore_schema();
    due["required"] = json!(["id", "title", "due_on", "assignee", "list_id", "list_name"]);
    due["properties"]["list_id"] = json!({"type":"string","format":"uuid"});
    due["properties"]["list_name"] = json!({"type":"string"});
    let page = |items| {
        json!({"type":"object","required":["items","next_cursor"],"properties":{
            "items":{"type":"array","items":items},
            "next_cursor":{"type":["string","null"],"description":"Only when more are due."}}})
    };
    let components: Components = serde_json::from_value(json!({"schemas":{
        "DueChore":due,
        "DueChorePage":page(json!({"$ref":"#/components/schemas/DueChore"}))
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    let read = operation(
        json!({"operationId":"listDueChores","tags":["tasks"],"parameters":[
        {"in":"query","required":true,"name":"by","description":by["description"],"schema":{"type":"string","format":"date"}},
        {"in":"query","required":false,"name":"cursor","schema":cursor},
        {"in":"query","required":false,"name":"limit","schema":limit}],
        "responses":{
            "200":{"description":"Weekly chores due up to that day in every list that the caller can see, the longest due first","content":{"application/json":{"schema":{"$ref":"#/components/schemas/DueChorePage"}}}},
            "400":{"description":"No valid day"}}}),
    )?;
    out.add(RouteSpec::new(1, Method::GET, PATH, get(list), read).with_components(components));
    out.add(
        ToolSpec::builder(
            "list_due_chores",
            "Due weekly chores",
            "List the weekly tasks due up to the day in by, such as today, in every task list that the person can see, the longest due first. Each names its list. Pass next_cursor as cursor to continue.",
        ).title_in("de", "Fällige wöchentliche Hausarbeit anzeigen")
        .input_schema(json!({"type":"object","additionalProperties":false,"required":["by"],
            "properties":{"by":by,"limit":limit,"cursor":cursor}}))
        .output_schema(page(due))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}
