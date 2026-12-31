//! Whole-event multiget, and collection queries for all events or a time range.
use super::{Folder, ICAL, IntoResponse, Response, Status, Store, calendar_error};
use crate::{import::MAX_EVENTS, occurrences::budget};
use futures_util::TryStreamExt as _;
use stube_dav::{
    Multistatus, Response as Entry,
    caldav::{self, Refused, TimeRange},
    file,
};
use stube_ical::{Window, occurrences};

/// The window that a query names. One side is required (RFC 4791, section 9.9).
fn window(range: &TimeRange) -> Result<Window, Status> {
    let (start, end) = (range.start.as_deref(), range.end.as_deref());
    Window::between(start, end)
        .filter(|_| start.is_some() || end.is_some())
        .ok_or(Status::BAD_REQUEST)
}

/// The names of the events with a day in the window. An event that cannot be read, or that
/// the budget does not reach, is included: a phone must not lose it.
async fn in_range(
    store: &mut Store,
    folder: &Folder,
    window: &Window,
) -> Result<Vec<String>, Status> {
    let scan = store
        .scan(
            &[folder.place],
            window,
            budget(),
            |event, window, budget| {
                let on =
                    occurrences(&event.payload, window, budget).is_none_or(|days| !days.is_empty());
                on.then_some(event.id).into_iter().collect()
            },
        )
        .await
        .map_err(|e| e.status())?;
    sqlx::query_scalar(
        "SELECT href FROM events WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $4
           AND (id = ANY($2) OR id > $3)",
    )
    .bind(store.tx.household().uuid())
    .bind(scan.found)
    .bind(scan.stopped_after)
    .bind(folder.place.column())
    .fetch_all(store.tx.conn())
    .await
    .map_err(|_| Status::INTERNAL_SERVER_ERROR)
}

const ALL: &str = "SELECT href,etag,CASE WHEN $3 THEN payload END FROM events
    WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
    ORDER BY href LIMIT $4";

/// Finds each name through the index, which `IS NOT DISTINCT FROM` cannot use. So the shared
/// calendar, which is null, has its own half.
const NAMED: &str = "SELECT s.href,e.etag,CASE WHEN $3 THEN e.payload END
    FROM unnest($5::text[]) AS s(href)
    LEFT JOIN LATERAL (
        SELECT etag,payload FROM events
        WHERE household_id=$1 AND calendar_id=$2 AND href=s.href
        UNION ALL
        SELECT etag,payload FROM events
        WHERE $2::uuid IS NULL AND household_id=$1 AND calendar_id IS NULL AND href=s.href
    ) AS e ON true
    ORDER BY s.href LIMIT $4";

pub(super) async fn report(
    store: &mut Store,
    folder: &Folder,
    body: &[u8],
) -> Result<Response, Status> {
    let request = match caldav::parse_report(body, "VEVENT") {
        Ok(request) => request,
        Err(Refused::Filter) => return Ok(calendar_error(Refused::FILTER)),
        Err(Refused::Unreadable) => return Err(Status::BAD_REQUEST),
    };
    let mode = request.mode;
    let range = request.range.as_ref().map(window).transpose()?;
    let read = |paths: Vec<String>| {
        let name = |path: &String| folder.name(path).map(str::to_owned);
        let names: Option<Vec<_>> = paths.iter().map(name).collect();
        names.ok_or(Status::BAD_REQUEST)
    };
    let names = request.paths.map(read).transpose()?;
    // A name that a multiget asks for gets an answer, also when nothing is there.
    let answer_missing = names.is_some();
    let requested = match (names, range) {
        (None, Some(window)) => Some(in_range(store, folder, &window).await?),
        (names, _) => names,
    };
    let include = mode.asks(&caldav::data_name());
    // One snapshot for the whole report. Omit payloads on ETag-only refreshes.
    let query =
        sqlx::query_as::<_, (String, Option<uuid::Uuid>, Option<String>)>(if requested.is_some() {
            NAMED
        } else {
            ALL
        })
        .bind(store.tx.household().uuid())
        .bind(folder.place.column())
        .bind(include)
        .bind(MAX_EVENTS + 1);
    let mut rows = match requested {
        Some(names) => query.bind(names),
        None => query,
    }
    .fetch(store.tx.conn());
    let mut result = Multistatus::new();
    let mut remaining = 8_usize << 20;
    let mut count = 0;
    while let Some((href, tag, source)) = rows
        .try_next()
        .await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?
    {
        count += 1;
        if count > MAX_EVENTS {
            return Err(Status::INSUFFICIENT_STORAGE);
        }
        let path = format!("{}{href}", folder.path);
        if let Some(tag) = tag {
            let mut props = file(&tag.to_string(), ICAL);
            if let Some(source) = source {
                let Some(left) = remaining.checked_sub(source.len()) else {
                    // A phone asks again for the names that did not fit. A query names
                    // none, so it is refused instead of answered in part.
                    if !answer_missing {
                        return Err(Status::INSUFFICIENT_STORAGE);
                    }
                    result.push(Entry::status(path, Status::INSUFFICIENT_STORAGE));
                    continue;
                };
                remaining = left;
                props.push(caldav::data(&source));
            }
            result.push(Entry::selected(&path, props, &mode));
        } else if answer_missing {
            result.push(Entry::status(path, Status::NOT_FOUND));
        }
    }
    Ok(result.answer().into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{joined, setup};
    use stube_db::households::Households;
    use stube_sdk::principal::Role;

    /// A phone loads a calendar in many calls. Each may read only what it names, however
    /// large the calendar and the others in the household are.
    #[tokio::test]
    async fn a_multiget_reads_only_what_it_names() {
        let (db, ctx) = setup().await;
        let home = Households::new(db.db().clone()).create("Home").await;
        let member = joined(&db, home.unwrap().id, Role::Member).await;
        let mut store = Store::open(&ctx, &member, true).await.unwrap();
        let household = store.tx.household().uuid();
        let private = store.private.unwrap().column();
        assert!(private.is_some());
        for calendar in [None, private] {
            sqlx::query(
                "INSERT INTO events (household_id,id,href,uid,etag,payload,calendar_id)
                 SELECT $1,gen_random_uuid(),n||'.ics',n::text,gen_random_uuid(),'x',$2
                 FROM generate_series(1,2000) AS n",
            )
            .bind(household)
            .bind(calendar)
            .execute(store.tx.conn())
            .await
            .unwrap();
        }
        // PostgreSQL does this by itself soon after an import.
        store.commit().await.unwrap();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query("ANALYZE m_calendar.events")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut store = Store::open(&ctx, &member, false).await.unwrap();
        let names = ["7.ics", "missing.ics", "1999.ics"].map(str::to_owned);
        for calendar in [None, private] {
            let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, COSTS OFF) {NAMED}"
            )))
            .bind(household)
            .bind(calendar)
            .bind(true)
            .bind(MAX_EVENTS + 1)
            .bind(names.to_vec())
            .fetch_all(store.tx.conn())
            .await
            .unwrap();
            let plan = plan.join("\n");
            assert!(!plan.contains("Seq Scan"), "{plan}");
            assert!(!plan.contains("Rows Removed"), "{plan}");
            let searched = plan.lines().filter(|line| line.contains("Index Cond"));
            assert!(searched.clone().count() > 0, "{plan}");
            for line in searched {
                assert!(
                    line.contains("calendar_id") && line.contains("href ="),
                    "{plan}"
                );
            }
        }
    }
}
