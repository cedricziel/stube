mod contribute;
pub(crate) mod transfer;
pub(crate) mod write;
use crate::{
    Place, books, details, import, manage, photo, save,
    summaries::{self, Summary},
};
use axum::{
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use http::{HeaderMap, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, FieldError, Language, ModuleCtx, ModuleError, Page, PageRequest,
    Principal, Problem, RouteSpec,
    http::{HouseholdPrincipal, Json},
    language::{VARY_BY_LANGUAGE, VaryByLanguage},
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
    book: Option<String>,
}

pub(crate) fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn item(place: Place, href: &str, revision: Uuid, summary: &Summary) -> Value {
    json!({"href":href,"book":place.global(),"revision":revision,"name":summary.name,"sort_name":summary.sort_name,"phone":summary.phones.first(),
        "phones":summary.phones,"emails":summary.emails,"company":summary.company,"has_photo":summary.has_photo})
}

async fn directory(
    ctx: &ModuleCtx,
    p: &Principal,
    search: Search,
    language: Language,
) -> Result<Page<Value>, Problem> {
    const OP: &str = "contacts_list_cards";
    // Access comes before a problem with the question.
    let mut rows = summaries::find(ctx, p, search.book.as_deref(), &search.q, language).await?;
    if search.q.chars().count() > LONGEST_SEARCH {
        return Err(Problem::validation([FieldError::new(
            "/q",
            "Look for a shorter text.",
        )]));
    }
    let fp = query_fingerprint(&search)?;
    if let Some(cursor) = &search.page.cursor {
        let after: (String, String, Uuid) =
            serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
                .map_err(|e| invalid(&e))?;
        rows.retain(|row| row.key() > (&after.0, &after.1, after.2));
    }
    let limit = search.page.limit() as usize;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|row| ctx.cursors().seal(p, OP, fp, &json!(row.key())))
        .transpose()?;
    let items = rows
        .iter()
        .map(|row| item(row.place, &row.href, row.revision, &row.summary))
        .collect();
    Ok(Page { items, next_cursor })
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    asked: HeaderMap,
    query: Result<Query<Search>, QueryRejection>,
) -> Result<(VaryByLanguage, Json<Page<Value>>), Problem> {
    let search = query.map_err(|e| invalid(&e))?.0;
    let language = ctx.reader_language(&p, &asked).await;
    let page = directory(&ctx, &p, search, language).await?;
    Ok((VARY_BY_LANGUAGE, Json(page)))
}

/// The book of the contact that a tool changes and who sees it, then its name. The name comes
/// last, so that it cannot stand in for the rest. Who may not read it, and who names none, gets
/// back only the name that they sent.
pub(super) async fn target(
    ctx: &ModuleCtx,
    p: &Principal,
    action: &str,
    args: &Value,
) -> Option<String> {
    if action == "import_cards" {
        return Some(import::target(ctx, p, args).await);
    }
    if matches!(action, "core_share" | "core_update_share") {
        return Some(manage::gained(ctx, p, args).await);
    }
    if let Some(question) = manage::question(ctx, p, action, args).await {
        return Some(question);
    }
    if action == "restore_card" {
        return crate::deletions::question(ctx, p, args).await;
    }
    let href = args["card"].as_str().or_else(|| args["href"].as_str())?;
    let found = details::name_of(ctx, p, args["book"].as_str(), href).await;
    if action == "delete_card" {
        return Some(found.map_or_else(
            || format!("Restorable for 30 days: {href}"),
            |(book, name)| format!("{book}, restorable for 30 days: {name}"),
        ));
    }
    if action == "move_card" {
        let to = transfer::destination(ctx, p, args).await;
        let name = found.map_or_else(|| href.to_owned(), |(_, name)| name);
        return Some(format!(
            "To {}: {name}",
            to.unwrap_or_else(|| "another book".to_owned())
        ));
    }
    Some(found.map_or_else(|| href.to_owned(), |(book, name)| format!("{book}: {name}")))
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Result<Value, Problem> {
    if let Some(done) = manage::call(ctx, call, action, &mut args).await {
        return done;
    }
    if let Some(done) = crate::deletions::call(ctx, call, action, &mut args).await {
        return done;
    }
    match action {
        "list_cards" => {
            let search = serde_json::from_value(args).map_err(|e| invalid(&e))?;
            // A tool gets the stored English, as it does in notices.
            let english = Language::English;
            Ok(json!(
                directory(ctx, call.principal(), search, english).await?
            ))
        }
        "list_books" => books::call(ctx, call.principal(), args).await,
        "get_card" => details::call(ctx, call.principal(), &args).await,
        "import_cards" => import::call(ctx, call, args).await,
        "move_card" => transfer::call(ctx, call, args).await,
        _ => write::tool(ctx, call, action, args).await,
    }
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let item = json!({"type":"object","required":["href","book","revision","name","sort_name","phone","phones","emails","company","has_photo"],"properties":{
        "href":{"type":"string","description":"The contact's name in its book"},
        "book":{"type":"string","description":"The global ID of the address book that the contact is in"},"revision":{"type":"string","format":"uuid"},"name":{"type":"string"},
        "sort_name":{"type":"string","description":"The name without its title. The list is in this order"},
        "phone":{"type":["string","null"],"description":"The first of phones"},
        "phones":{"type":"array","items":{"type":"string"}},"emails":{"type":"array","items":{"type":"string"}},
        "company":{"type":["string","null"]},"has_photo":{"type":"boolean"}}});
    contribute::contribute(out, &item)?;
    crate::deletions::contribute(out)?;
    transfer::contribute(out)?;
    import::contribute(out)?;
    let page = json!({"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":item},"next_cursor":{"type":["string","null"]}}});
    let query = json!({"type":"object","additionalProperties":false,"properties":{"limit":{"type":"integer","minimum":0},"cursor":{"type":"string"},
        "q":{"type":"string","maxLength":LONGEST_SEARCH,"description":"Finds this in names, numbers, emails and companies. A number is found however it is written"},
        "book":{"type":"string","description":"The global ID of the address book, from contacts_list_books, or all for every book of the caller. Without it, the shared book"}}});
    let op=serde_json::from_value(json!({"operationId":"listSharedContacts","tags":["contacts"],"parameters":[
        {"in":"query","required":false,"name":"cursor","schema":query["properties"]["cursor"]},
        {"in":"query","required":false,"name":"limit","schema":query["properties"]["limit"]},
        {"in":"query","required":false,"name":"q","schema":query["properties"]["q"]},
        {"in":"query","required":false,"name":"book","schema":query["properties"]["book"]}],
        "responses":{"200":{"description":"The contacts by name, each with its address book","content":{"application/json":{"schema":page}}}}}))
        .map_err(|e|ModuleError(e.to_string()))?;
    out.add(RouteSpec::new(1, Method::GET, PATH, get(list), op));
    out.add(books::route());
    out.add(books::tool().map_err(|e| ModuleError(e.to_string()))?);
    manage::contribute(out)?;
    out.add(details::route());
    out.add(photo::route());
    out.add(save::route()?);
    out.add(details::tool().map_err(|e| ModuleError(e.to_string()))?);
    out.add(
        ToolSpec::builder(
            "list_cards",
            "Contacts",
            "List contacts by name, or find them with q by any name, number, email or company. With all as book, it reads every address book of the person; without book, only the household's shared one. Each contact names its book. Pass next_cursor as cursor to continue. contacts_get_card reads a whole contact.",
        ).title_in("de", "Kontakte auflisten")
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
