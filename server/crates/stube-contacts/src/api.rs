mod contribute;
mod write;
use crate::{
    details, photo,
    summaries::{self, Summary},
};
use axum::{
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, FieldError, ModuleCtx, ModuleError, Page, PageRequest, Principal,
    Problem, RouteSpec,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec},
    query_fingerprint,
};
use uuid::Uuid;

const PATH: &str = "/cards";

/// The longest text to look for.
const LONGEST_SEARCH: usize = 200;

/// Which contacts a list is about.
#[derive(Serialize, Deserialize)]
struct Search {
    #[serde(flatten)]
    page: PageRequest,
    #[serde(default)]
    q: String,
}

pub(crate) fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn item(href: &str, revision: Uuid, summary: &Summary) -> Value {
    json!({"href":href,"revision":revision,"name":summary.name,"sort_name":summary.sort_name,"phone":summary.phones.first(),
        "phones":summary.phones,"emails":summary.emails,"company":summary.company,"has_photo":summary.has_photo})
}

async fn directory(ctx: &ModuleCtx, p: &Principal, search: Search) -> Result<Page<Value>, Problem> {
    const OP: &str = "contacts_list_cards";
    // Access comes before a problem with the question.
    let mut rows = summaries::find(ctx, p, &search.q).await?;
    if search.q.chars().count() > LONGEST_SEARCH {
        return Err(Problem::validation([FieldError::new(
            "/q",
            "Look for a shorter text.",
        )]));
    }
    let fp = query_fingerprint(&search)?;
    if let Some(cursor) = &search.page.cursor {
        let after: (String, String) =
            serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
                .map_err(|e| Problem::internal(&e))?;
        rows.retain(|row| (&row.order, &row.href) > (&after.0, &after.1));
    }
    let limit = search.page.limit() as usize;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|row| {
            ctx.cursors()
                .seal(p, OP, fp, &json!((&row.order, &row.href)))
        })
        .transpose()?;
    let items = rows
        .iter()
        .map(|row| item(&row.href, row.revision, &row.summary))
        .collect();
    Ok(Page { items, next_cursor })
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<Search>, QueryRejection>,
) -> Result<Json<Page<Value>>, Problem> {
    directory(&ctx, &p, query.map_err(|e| invalid(&e))?.0)
        .await
        .map(Json)
}

/// The name of the contact that a tool changes. Who may not read it, and who names none,
/// gets back the place that they sent.
pub(super) async fn target(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Option<String> {
    let href = args["card"].as_str().or_else(|| args["href"].as_str())?;
    let name = details::name_of(ctx, p, href).await;
    Some(name.unwrap_or_else(|| href.to_owned()))
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    match action {
        "list_cards" => {
            let search = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            Ok(json!(directory(ctx, call.principal(), search).await?))
        }
        "get_card" => details::call(ctx, call.principal(), &args).await,
        _ => write::tool(ctx, call, action, args).await,
    }
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let item = json!({"type":"object","required":["href","revision","name","sort_name","phone","phones","emails","company","has_photo"],"properties":{
        "href":{"type":"string"},"revision":{"type":"string","format":"uuid"},"name":{"type":"string"},
        "sort_name":{"type":"string","description":"The name without its title. The list is in this order"},
        "phone":{"type":["string","null"],"description":"The first of phones"},
        "phones":{"type":"array","items":{"type":"string"}},"emails":{"type":"array","items":{"type":"string"}},
        "company":{"type":["string","null"]},"has_photo":{"type":"boolean"}}});
    contribute::contribute(out, &item)?;
    let page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":item},"next_cursor":{"type":["string","null"]}}});
    let query = json!({"type":"object","additionalProperties":false,"properties":{"limit":{"type":"integer","minimum":0},"cursor":{"type":"string"},
        "q":{"type":"string","maxLength":LONGEST_SEARCH,"description":"Finds this in names, numbers, emails and companies. A number is found however it is written"}}});
    let op=serde_json::from_value(json!({"operationId":"listSharedContacts","tags":["contacts"],"parameters":[
        {"in":"query","required":false,"name":"cursor","schema":query["properties"]["cursor"]},
        {"in":"query","required":false,"name":"limit","schema":query["properties"]["limit"]},
        {"in":"query","required":false,"name":"q","schema":query["properties"]["q"]}],
        "responses":{"200":{"description":"Shared contacts by name","content":{"application/json":{"schema":page}}}}}))
        .map_err(|e|ModuleError(e.to_string()))?;
    out.add(RouteSpec::new(1, Method::GET, PATH, get(list), op));
    out.add(details::route());
    out.add(photo::route());
    out.add(details::tool().map_err(|e| ModuleError(e.to_string()))?);
    out.add(
        ToolSpec::builder(
            "list_cards",
            "Shared contacts",
            "List household contacts by name, or find them with q by any name, number, email or company. Pass next_cursor as cursor to continue. contacts_get_card reads a whole contact.",
        )
        .input_schema(query)
        .output_schema(page)
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}
