//! `GET /api/v1/notifications`: the caller's own inbox in the token's household, and
//! nothing of what the caller may no longer see (notifications-and-outbound design D13).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::extract::{RawQuery, State};
use axum::http::Method;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use stube_db::Db;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::page::{DEFAULT_LIMIT, query_fingerprint};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    AccountId, BoxFuture, CORE_ID, Contributions, CoreProblem, FieldError, GlobalId, HouseholdId,
    ModuleCtx, ModuleError, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec, ScopeLevel,
    TxScope,
};
use uuid::Uuid;

/// The list, under `/api/v1`.
const PATH: &str = "/notifications";
/// The operation its cursors are sealed for.
const LIST_OP: &str = "notifications.list";
/// The largest page.
const MAX_LIMIT: u32 = 100;
/// `unread_count` stops here: 100 means 100 or more.
const UNREAD_CAP: usize = 100;
/// How many rows one walk step reads.
const BATCH: i64 = 100;

/// The live summaries of the objects notifications are about.
pub trait Subjects: Send + Sync {
    /// The summaries, as `SummaryDto` JSON, of those `ids` that `principal` may view and
    /// whose module is on. The others are absent.
    fn summaries<'a>(
        &'a self,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<(GlobalId, Value)>, Problem>>;
}

/// The slot the server fills once the object resolvers run.
#[derive(Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Api>>);

struct Api {
    subjects: Arc<dyn Subjects>,
    /// For actor names: accounts are readable in instance scope only.
    db: Db,
}

impl std::fmt::Debug for ApiHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiHandle").finish_non_exhaustive()
    }
}

impl ApiHandle {
    /// Fills the slot.
    pub fn set(&self, subjects: Arc<dyn Subjects>, db: Db) {
        let _ = self.0.set(Api { subjects, db });
    }

    fn get(&self) -> Result<&Api, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The filters and page of one list request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    /// Only unread notifications.
    #[serde(default)]
    pub unread: bool,
    /// Only one category.
    pub category: Option<String>,
    /// Items per page, 1 to 100; 50 when absent.
    pub limit: Option<u32>,
    /// The `next_cursor` of the previous page.
    pub cursor: Option<String>,
}

impl ListQuery {
    fn parse(raw: Option<&str>) -> Result<Self, Problem> {
        let refused = |key: &str, why: &str| {
            Problem::validation([FieldError::new(format!("/{key}"), why.to_owned())])
        };
        let mut query = Self::default();
        let mut seen = BTreeSet::new();
        for (key, value) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
            if !seen.insert(key.to_string()) {
                return Err(refused(&key, "must be provided at most once"));
            }
            match key.as_ref() {
                "unread" => {
                    query.unread = value
                        .parse()
                        .map_err(|_| refused(&key, "must be true or false"))?;
                }
                "category" => query.category = Some(value.into_owned()),
                "limit" => {
                    query.limit = Some(
                        value
                            .parse()
                            .map_err(|_| refused(&key, "must be an integer"))?,
                    );
                }
                "cursor" => query.cursor = Some(value.into_owned()),
                _ => return Err(refused(&key, "is not a notification parameter")),
            }
        }
        Ok(query)
    }
}

/// Who did what a notification tells of.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct NotificationActor {
    /// `stube:core:account:<uuid>`.
    pub id: String,
    /// The display name; absent once the account left the household.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// One notification.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct NotificationItem {
    /// `stube:core:notification:<uuid>`.
    pub id: String,
    /// `<module>.<name>`.
    pub kind: String,
    /// The switch the kind falls under.
    pub category: String,
    /// Plain text naming no object and no person.
    pub title: String,
    /// Plain text naming no object and no person; may be empty.
    pub body: String,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339; absent while unread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_at: Option<String>,
    /// The object it is about, as it is now.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = subject_schema)]
    pub subject: Option<Value>,
    /// Who did it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<NotificationActor>,
}

fn subject_schema() -> RefOr<Schema> {
    RefOr::Ref(Ref::from_schema_name("SummaryDto"))
}

/// One page of the inbox.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct NotificationList {
    /// Newest first.
    pub items: Vec<NotificationItem>,
    /// Absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Unread notifications of every category, at most 100; 100 means 100 or more.
    pub unread_count: u32,
}

#[derive(Debug, FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    category: String,
    title: String,
    body: String,
    subject: Option<String>,
    actor: Option<Uuid>,
    created_at: OffsetDateTime,
    read_at: Option<OffsetDateTime>,
}

/// One row the walks look at.
trait Candidate {
    fn id(&self) -> Uuid;
    fn subject(&self) -> Option<&str>;
}

impl Candidate for Row {
    fn id(&self) -> Uuid {
        self.id
    }

    fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }
}

impl Candidate for (Uuid, Option<String>) {
    fn id(&self) -> Uuid {
        self.0
    }

    fn subject(&self) -> Option<&str> {
        self.1.as_deref()
    }
}

/// What one request has learned about subjects: each is asked about once.
struct Seen<'a> {
    subjects: &'a dyn Subjects,
    principal: &'a Principal,
    answers: HashMap<String, Option<Value>>,
}

impl<'a> Seen<'a> {
    fn new(subjects: &'a dyn Subjects, principal: &'a Principal) -> Self {
        Self {
            subjects,
            principal,
            answers: HashMap::new(),
        }
    }

    async fn ask(&mut self, rows: &[impl Candidate]) -> Result<(), Problem> {
        let unknown: BTreeSet<&str> = rows
            .iter()
            .filter_map(Candidate::subject)
            .filter(|subject| !self.answers.contains_key(*subject))
            .collect();
        let ids: Vec<GlobalId> = unknown.iter().filter_map(|id| id.parse().ok()).collect();
        if !ids.is_empty() {
            for (id, summary) in self.subjects.summaries(self.principal, &ids).await? {
                self.answers.insert(id.to_string(), Some(summary));
            }
        }
        for subject in unknown {
            self.answers.entry(subject.to_owned()).or_insert(None);
        }
        Ok(())
    }

    fn visible(&self, row: &impl Candidate) -> bool {
        row.subject()
            .is_none_or(|subject| matches!(self.answers.get(subject), Some(Some(_))))
    }
}

/// Walks rows newest first until `wanted` visible ones are found or none is left.
/// `fetch` returns the next [`BATCH`] rows older than the id it is given.
async fn walk<'f, R: Candidate + Send>(
    seen: &mut Seen<'_>,
    wanted: usize,
    mut after: Option<Uuid>,
    mut fetch: impl FnMut(Option<Uuid>) -> BoxFuture<'f, Result<Vec<R>, Problem>> + Send,
) -> Result<Vec<R>, Problem> {
    let mut found = Vec::new();
    loop {
        let rows = fetch(after).await?;
        let last = i64::try_from(rows.len()).unwrap_or(i64::MAX) < BATCH;
        after = rows.last().map(Candidate::id);
        seen.ask(&rows).await?;
        for row in rows {
            if seen.visible(&row) {
                found.push(row);
                if found.len() == wanted {
                    return Ok(found);
                }
            }
        }
        if last {
            return Ok(found);
        }
    }
}

/// Where a list reads: one account in one household, of the modules that are on.
struct Inbox<'a> {
    ctx: &'a ModuleCtx,
    scope: TxScope,
    household: HouseholdId,
    account: AccountId,
    modules: Vec<String>,
}

impl Inbox<'_> {
    async fn rows<R>(
        &self,
        columns: &'static str,
        unread: bool,
        category: Option<&str>,
        after: Option<Uuid>,
    ) -> Result<Vec<R>, Problem>
    where
        R: for<'r> FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
    {
        let mut tx = self.ctx.begin(&self.scope).await?;
        let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {columns} FROM core.notifications \
             WHERE household_id = $1 AND account_id = $2 \
             AND split_part(kind, '.', 1) = ANY($3) \
             AND (NOT $4 OR read_at IS NULL) \
             AND ($5::text IS NULL OR category = $5) \
             AND ($6::uuid IS NULL OR id < $6) \
             ORDER BY id DESC LIMIT $7"
        )))
        .bind(self.household.uuid())
        .bind(self.account.uuid())
        .bind(&self.modules)
        .bind(unread)
        .bind(category)
        .bind(after)
        .bind(BATCH)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        Ok(rows)
    }

    /// The names of those `rows`' actors who are still members.
    async fn names(&self, db: &Db, rows: &[Row]) -> Result<HashMap<Uuid, String>, Problem> {
        let actors: Vec<Uuid> = rows.iter().filter_map(|row| row.actor).collect();
        let mut tx = db
            .instance_tx()
            .await
            .map_err(|error| Problem::internal(&error))?;
        let names: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT a.id, a.display_name FROM core.accounts a \
             JOIN core.memberships m ON m.account_id = a.id \
             WHERE m.household_id = $1 AND a.id = ANY($2)",
        )
        .bind(self.household.uuid())
        .bind(actors)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        tx.commit()
            .await
            .map_err(|error| Problem::internal(&error))?;
        Ok(names.into_iter().collect())
    }
}

/// The caller's notifications, newest first; `GET /notifications` and the MCP tool
/// `core_list_notifications` both answer with it.
///
/// # Errors
///
/// `forbidden` for a share link or a caller without an account; `household-required`
/// for a token bound to no household; `validation` for another caller's or filter's
/// cursor; and `internal` when the database or a resolver fails.
pub async fn list(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    query: &ListQuery,
) -> Result<NotificationList, Problem> {
    let api = handle.get()?;
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let mut modules: Vec<String> = ctx
        .household_modules()
        .enabled_set(household)
        .await?
        .into_iter()
        .collect();
    modules.push(CORE_ID.to_owned());
    let inbox = Inbox {
        ctx,
        scope: TxScope::from_principal(principal)?,
        household,
        account,
        modules,
    };
    let fingerprint = query_fingerprint(&(query.unread, &query.category))?;
    let after = query
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx
                .cursors()
                .open(principal, LIST_OP, fingerprint, cursor)?;
            serde_json::from_value::<Uuid>(keyset).map_err(|_| {
                Problem::validation([FieldError::new("/cursor", "is not a cursor".to_owned())])
            })
        })
        .transpose()?;
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as usize;
    let mut seen = Seen::new(api.subjects.as_ref(), principal);
    // One more than the page, so a cursor is set only when a visible row follows.
    let columns = "id, kind, category, title, body, subject, actor, created_at, read_at";
    let mut rows: Vec<Row> = walk(&mut seen, limit + 1, after, |after| {
        Box::pin(inbox.rows(columns, query.unread, query.category.as_deref(), after))
    })
    .await?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|last| {
            ctx.cursors().seal(
                principal,
                LIST_OP,
                fingerprint,
                &Value::from(last.id.to_string()),
            )
        })
        .transpose()?;
    let unread: Vec<(Uuid, Option<String>)> = walk(&mut seen, UNREAD_CAP, None, |after| {
        Box::pin(inbox.rows("id, subject", true, None, after))
    })
    .await?;
    let names = inbox.names(&api.db, &rows).await?;
    let items = rows
        .into_iter()
        .map(|row| item(row, &seen, &names))
        .collect::<Result<_, _>>()?;
    Ok(NotificationList {
        items,
        next_cursor,
        unread_count: u32::try_from(unread.len()).unwrap_or(u32::MAX),
    })
}

fn item(
    row: Row,
    seen: &Seen<'_>,
    names: &HashMap<Uuid, String>,
) -> Result<NotificationItem, Problem> {
    let time = |at: OffsetDateTime| {
        at.format(&Rfc3339)
            .map_err(|error| Problem::internal(&error))
    };
    Ok(NotificationItem {
        id: format!("stube:core:notification:{}", row.id),
        subject: row
            .subject
            .as_deref()
            .and_then(|subject| seen.answers.get(subject).cloned().flatten()),
        actor: row.actor.map(|actor| NotificationActor {
            id: format!("stube:core:account:{actor}"),
            name: names.get(&actor).cloned(),
        }),
        created_at: time(row.created_at)?,
        read_at: row.read_at.map(time).transpose()?,
        kind: row.kind,
        category: row.category,
        title: row.title,
        body: row.body,
    })
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    RawQuery(raw): RawQuery,
) -> Result<axum::Json<NotificationList>, Problem> {
    let query = ListQuery::parse(raw.as_deref())?;
    Ok(axum::Json(list(&ctx, &handle, &principal, &query).await?))
}

fn parameter(name: &str, type_: Type, description: &str) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Query;
    parameter.required = Required::False;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(type_).build()).into());
    parameter
}

fn route(handle: &ApiHandle) -> RouteSpec {
    let mut response = Response::new("The caller's visible notifications");
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("NotificationList")))).into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("listNotifications"))
        .tag("notifications")
        .parameter(parameter(
            "unread",
            Type::Boolean,
            "Only unread notifications",
        ))
        .parameter(parameter("category", Type::String, "Only one category"))
        .parameter(parameter(
            "limit",
            Type::Integer,
            "1 to 100; 50 when absent",
        ))
        .parameter(parameter(
            "cursor",
            Type::String,
            "The `next_cursor` of the previous page",
        ))
        .response("200", response)
        .build();
    let mut components = Components::new();
    for (name, schema) in [
        (
            "NotificationActor",
            <NotificationActor as utoipa::PartialSchema>::schema(),
        ),
        (
            "NotificationItem",
            <NotificationItem as utoipa::PartialSchema>::schema(),
        ),
        (
            "NotificationList",
            <NotificationList as utoipa::PartialSchema>::schema(),
        ),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    RouteSpec::new(
        1,
        Method::GET,
        PATH,
        get(list_route).layer(Extension(handle.clone())),
        operation,
    )
    .with_meta(
        RouteMeta::rest(&Method::GET)
            .with_scope(ScopeLevel::Read)
            .with_extra_scope("core:read"),
    )
    .with_components(components)
}

/// The core part that contributes the inbox routes.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(route(&handle));
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use stube_sdk::principal::{Jti, Scopes};

    use super::*;

    /// Says yes to every subject and remembers what it was asked.
    #[derive(Default)]
    struct Asked(Mutex<Vec<GlobalId>>);

    impl Subjects for Asked {
        fn summaries<'a>(
            &'a self,
            _: &'a Principal,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<(GlobalId, Value)>, Problem>> {
            self.0.lock().unwrap().extend_from_slice(ids);
            Box::pin(async move { Ok(ids.iter().map(|id| (id.clone(), Value::Null)).collect()) })
        }
    }

    #[tokio::test]
    async fn unread_count_checks_each_subject_once_and_stops_at_100() {
        let albums: Vec<String> = (0..3)
            .map(|_| format!("stube:photos:album:{}", Uuid::now_v7()))
            .collect();
        let rows: Vec<(Uuid, Option<String>)> = (0..250)
            .map(|index| (Uuid::now_v7(), Some(albums[index % 3].clone())))
            .collect();
        let asked = Asked::default();
        let principal = Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default());
        let mut seen = Seen::new(&asked, &principal);
        let mut reads = 0;

        let found = walk(&mut seen, UNREAD_CAP, None, |_| {
            reads += 1;
            let page = rows.iter().take(100).cloned().collect();
            Box::pin(std::future::ready(Ok(page)))
        })
        .await
        .unwrap();

        assert_eq!((found.len(), reads), (100, 1));
        assert_eq!(asked.0.lock().unwrap().len(), 3);
    }
}
