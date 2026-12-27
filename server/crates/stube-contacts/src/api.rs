mod write;
use crate::{Book, Card};
use axum::{
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use http::Method;
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, FieldError, ModuleCtx, ModuleError, Page, PageRequest, Principal,
    Problem, RouteSpec,
    db::sqlx,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec},
    query_fingerprint,
};
use uuid::Uuid;

const PATH: &str = "/cards";

fn display(value: &str) -> String {
    let mut chars = value.chars();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('N' | 'n') => result.push(' '),
                Some(c @ (',' | ';' | '\\')) => result.push(c),
                other => {
                    result.push(c);
                    result.extend(other);
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

// Clients collect every page to filter locally. A single imported field can
// otherwise be almost as large as an entire vCard, even without a photo.
fn preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut result: String = chars.by_ref().take(256).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

fn summary(href: &str, revision: Uuid, card: &Card<'_>) -> Value {
    json!({"href":href,"revision":revision,"name":preview(&display(&card.name)),"phone":card.phone.as_deref().map(preview)})
}

async fn directory(
    ctx: &ModuleCtx,
    p: &Principal,
    request: &PageRequest,
) -> Result<Page<Value>, Problem> {
    const OP: &str = "contacts_list_cards";
    let mut book = Book::open(ctx, p).await?;
    let fp = query_fingerprint(request)?;
    let after: String = match &request.cursor {
        None => String::new(),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    // Each payload can include a 1 MiB photo.
    let limit = request.limit().min(15);
    let mut rows: Vec<(String, Uuid, String)> = sqlx::query_as(
        "SELECT href, etag, payload FROM cards
         WHERE household_id=$1 AND href > $2 ORDER BY href LIMIT $3",
    )
    .bind(book.0.household().uuid())
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(book.0.conn())
    .await
    .map_err(|_| Problem::core(CoreProblem::Internal))?;
    book.commit().await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|row| ctx.cursors().seal(p, OP, fp, &json!(row.0)))
            .transpose()?
    } else {
        None
    };
    let mut items = Vec::new();
    for (href, revision, source) in rows {
        let card = Card::parse(&source).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        items.push(summary(&href, revision, &card));
    }
    Ok(Page { items, next_cursor })
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<Value>>, Problem> {
    directory(&ctx, &p, &query.map_err(|e| invalid(&e))?.0)
        .await
        .map(Json)
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    if action != "list_cards" {
        return write::tool(ctx, call, action, args).await;
    }
    let request = serde_json::from_value(args).map_err(|e| invalid(&e))?;
    Ok(json!(directory(ctx, call.principal(), &request).await?))
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let item = json!({"type":"object","required":["href","revision","name","phone"],"properties":{
        "href":{"type":"string"},"revision":{"type":"string","format":"uuid"},"name":{"type":"string"},"phone":{"type":["string","null"]}}});
    write::contribute(out, &item)?;
    let page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":item},"next_cursor":{"type":["string","null"]}}});
    let query = json!({"type":"object","additionalProperties":false,"properties":{"limit":{"type":"integer","minimum":0},"cursor":{"type":"string"}}});
    let op=serde_json::from_value(json!({"operationId":"listSharedContacts","tags":["contacts"],"parameters":[
        {"in":"query","required":false,"name":"cursor","schema":query["properties"]["cursor"]},
        {"in":"query","required":false,"name":"limit","schema":query["properties"]["limit"]}],
        "responses":{"200":{"description":"Shared contact names and first numbers","content":{"application/json":{"schema":page}}}}}))
        .map_err(|e|ModuleError(e.to_string()))?;
    out.add(RouteSpec::new(1, Method::GET, PATH, get(list), op));
    out.add(
        ToolSpec::builder(
            "list_cards",
            "Shared contacts",
            "List household names and first phone numbers. Pass next_cursor as cursor to continue.",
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

#[test]
fn bounds_imported_previews_without_splitting_characters() {
    assert_eq!(preview(&"é".repeat(257)), format!("{}…", "é".repeat(256)));
}
