//! Saving a calendar as the one file that other programs import.
//!
//! `ParityExemption` for GET export. A file with every event does not fit in the answer of a
//! tool, and an assistant has no place to save it. It reads the same events with
//! `calendar_list_occurrences` and `calendar_get_event`.
use crate::{
    Store,
    api::{operation, parameter},
    calendars::global,
    database_error,
};
use axum::{
    body::Body,
    extract::{Path, State},
    response::Response,
    routing::get,
};
use futures_util::{Stream, stream};
use http::{
    HeaderValue, Method,
    header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE},
};
use std::io;
use stube_ical::{JoinedFile, Timestamp};
use stube_sdk::{
    BoxFuture, CoreProblem, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary, Principal, Problem,
    RouteMeta, RouteSpec, TxScope,
    db::sqlx,
    http::HouseholdPrincipal,
    openapi::openapi::{
        Content, RefOr, Required,
        path::ParameterIn,
        response::ResponseBuilder,
        schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type},
    },
    time::OffsetDateTime,
};
use uuid::Uuid;

const PATH: &str = "/calendars/{id}/export";
/// One step reads so many events, or so many bytes. No connection to the database waits
/// for a slow download.
const PAGE_EVENTS: i64 = 500;
const PAGE_BYTES: i64 = 8 << 20;

/// What a calendar is called where it stands alone.
const fn title(private: bool) -> &'static str {
    if private {
        "Private calendar"
    } else {
        "Household calendar"
    }
}

/// A walk through every event of one calendar, in the order of their IDs.
struct Walk {
    ctx: ModuleCtx,
    principal: Principal,
    calendar: String,
    after: Uuid,
}

impl Walk {
    /// The next events, none at the end. It asks each time whether the caller may still
    /// read them.
    async fn next(&mut self) -> Result<Vec<String>, Problem> {
        let mut store = Store::open(&self.ctx, &self.principal, false).await?;
        let place = store.named(&self.calendar)?;
        store
            .still(&self.ctx, &self.principal, place, "view")
            .await?;
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id,payload FROM (
               SELECT id,payload,
                      sum(octet_length(payload)) OVER (ORDER BY id) - octet_length(payload) AS before
               FROM (SELECT id,payload FROM events
                     WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND id > $3
                     ORDER BY id LIMIT $4) AS page
             ) AS sized WHERE before < $5 ORDER BY id",
        )
        .bind(store.tx.household().uuid())
        .bind(place.column())
        .bind(self.after)
        .bind(PAGE_EVENTS)
        .bind(PAGE_BYTES)
        .fetch_all(store.tx.conn())
        .await
        .map_err(database_error)?;
        store.commit().await?;
        if let Some((last, _)) = rows.last() {
            self.after = *last;
        }
        Ok(rows.into_iter().map(|(_, payload)| payload).collect())
    }
}

/// Work on stored text, off the threads that answer requests.
async fn work<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Problem> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// What comes next in the file.
enum Step {
    Head,
    Events,
    Done,
}

/// The file, piece by piece. When a piece fails the download ends without the last line,
/// so that no program takes a part of the calendar for all of it.
fn file(walk: Walk) -> impl Stream<Item = Result<String, io::Error>> {
    let joined = JoinedFile::new(Timestamp::now());
    stream::try_unfold(
        (walk, joined, Step::Head),
        |(walk, joined, step)| async move {
            piece(walk, joined, step).await.map_err(|error| {
                tracing::warn!(problem = error.type_uri(), "saving a calendar stopped");
                io::Error::other("the calendar could not be read")
            })
        },
    )
}

type Piece = Option<(String, (Walk, JoinedFile, Step))>;

async fn piece(mut walk: Walk, mut joined: JoinedFile, step: Step) -> Result<Piece, Problem> {
    Ok(match step {
        Step::Head => {
            let start = walk.after;
            loop {
                let page = walk.next().await?;
                if page.is_empty() {
                    break;
                }
                joined = work(move || {
                    for event in &page {
                        joined.note(event);
                    }
                    joined
                })
                .await?;
            }
            walk.after = start;
            Some((joined.head(), (walk, joined, Step::Events)))
        }
        Step::Events => {
            let page = walk.next().await?;
            if page.is_empty() {
                let end = JoinedFile::END.to_owned();
                return Ok(Some((end, (walk, joined, Step::Done))));
            }
            let (text, joined) = work(move || {
                let text: String = page.iter().map(|event| joined.event(event)).collect();
                (text, joined)
            })
            .await?;
            Some((text, (walk, joined, Step::Events)))
        }
        Step::Done => None,
    })
}

async fn save(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Response, Problem> {
    let calendar = global(id);
    let store = Store::open(&ctx, &p, false).await?;
    let private = store.named(&calendar)?.column().is_some();
    store.commit().await?;
    let walk = Walk {
        ctx,
        principal: Principal::clone(&p),
        calendar,
        after: Uuid::nil(),
    };
    let mut response = Response::new(Body::from_stream(file(walk)));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    let name = format!("attachment; filename=\"{}.ics\"", title(private));
    let name = HeaderValue::from_str(&name).map_err(|e| Problem::internal(&e))?;
    headers.insert(CONTENT_DISPOSITION, name);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

pub(crate) fn route() -> RouteSpec {
    let mut id = parameter("id", ParameterIn::Path, Required::True);
    id.description = Some("The calendar's UUIDv7, the last part of its global ID".into());
    let bytes = ObjectBuilder::new()
        .schema_type(Type::String)
        .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
        .build();
    let content = Content::new(Some(RefOr::T(Schema::Object(bytes))));
    let answer = ResponseBuilder::new()
        .description("An iCalendar file (RFC 5545) with every event of the calendar")
        .content("text/calendar", content);
    let operation = operation("exportCalendar", "CalendarCollections", "", false)
        .description(Some(
            "Saves a calendar as one file that other calendar programs import",
        ))
        .parameter(id)
        .response("200", answer);
    RouteSpec::new(1, Method::GET, PATH, get(save), operation.build())
        .with_meta(RouteMeta::rest(&Method::GET).streaming())
}

/// Names a calendar for Hub, which then reads the file itself.
#[derive(Debug)]
pub(crate) struct Resolver;

impl ObjectResolver for Resolver {
    fn object_type(&self) -> &'static str {
        "calendar/calendar"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, bool, Option<Uuid>)> = sqlx::query_as(
                "SELECT id,account_id IS NOT NULL,
                        (SELECT etag FROM events AS e
                         WHERE e.household_id=c.household_id AND e.calendar_id IS NOT DISTINCT FROM
                               CASE WHEN c.account_id IS NOT NULL THEN c.id END
                         ORDER BY etag DESC LIMIT 1)
                 FROM calendars AS c WHERE household_id=$1 AND id = ANY($2)",
            )
            .bind(tx.household().uuid())
            .bind(ids.iter().map(GlobalId::uuid).collect::<Vec<_>>())
            .fetch_all(tx.conn())
            .await
            .map_err(database_error)?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, private, newest)| {
                    let id = GlobalId::from_parts("calendar", "calendar", id)
                        .map_err(|e| Problem::internal(&e))?;
                    Ok(ObjectSummary::new(
                        id,
                        self.object_type(),
                        title(private),
                        "calendar",
                        newest
                            .and_then(saved_at)
                            .unwrap_or(OffsetDateTime::UNIX_EPOCH),
                        "/calendar/agenda",
                    )
                    .with_mime("text/calendar"))
                })
                .collect()
        })
    }
}

/// When the revision with this tag was saved.
fn saved_at(etag: Uuid) -> Option<OffsetDateTime> {
    let (seconds, _) = etag.get_timestamp()?.to_unix();
    OffsetDateTime::from_unix_timestamp(i64::try_from(seconds).ok()?).ok()
}
