//! Whole-event multiget, and collection queries for all events or a time range.
use super::{CAL, Folder, Response, Status, Store, calendar_error, entry, properties, xml};
use crate::{import::MAX_EVENTS, occurrences::budget};
use futures_util::TryStreamExt as _;
use quick_xml::{
    NsReader,
    events::Event,
    name::{Namespace, ResolveResult},
};
use stube_dav::{DAV, Multistatus, PropFindMode, PropName, Property, Response as Entry};
use stube_ical::{Window, occurrences};

#[derive(PartialEq, Eq)]
enum Node {
    Query,
    Multi,
    Props,
    Field,
    Href,
    Filter,
    Calendar,
    Event,
    Range,
}

/// Why a report is not answered.
enum Refused {
    Unreadable,
    /// RFC 4791, section 7.8: say so instead of answering another question.
    Filter,
}

/// What a report asks for.
struct Request {
    mode: PropFindMode,
    /// The names in a multiget. `None` for a query.
    names: Option<Vec<String>>,
    range: Option<Window>,
}

const MAX_PATHS: usize = 200;

fn parse(folder: &Folder, body: &[u8]) -> Result<Request, Refused> {
    use Refused::{Filter, Unreadable};
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = Vec::new();
    let mut started = false;
    let mut filter = false;
    let mut calendar = false;
    let mut event = false;
    let mut prop = false;
    let mut range = None;
    let mut names = Vec::new();
    let mut paths = Vec::new();
    let mut href = String::new();
    loop {
        let (ns, e) = reader.read_resolved_event().map_err(|_| Unreadable)?;
        match e {
            Event::Start(el) => {
                let ResolveResult::Bound(Namespace(uri)) = ns else {
                    return Err(Unreadable);
                };
                let local = el.local_name();
                let name = local.as_ref();
                let node = match (stack.last(), uri, name) {
                    (None, CAL, "calendar-query") if !started => Node::Query,
                    (None, CAL, "calendar-multiget") if !started => Node::Multi,
                    (Some(Node::Query | Node::Multi), DAV, "prop") if !prop => {
                        prop = true;
                        Node::Props
                    }
                    (Some(Node::Props), _, _)
                        if names.len() < 16 && name.len() + uri.len() <= 256 =>
                    {
                        names.push(PropName::new(uri, name));
                        Node::Field
                    }
                    (Some(Node::Multi), DAV, "href") if paths.len() < MAX_PATHS => Node::Href,
                    (Some(Node::Query), CAL, "filter") if !filter => {
                        filter = true;
                        Node::Filter
                    }
                    (Some(Node::Filter), CAL, "comp-filter") if !calendar => {
                        calendar = true;
                        Node::Calendar
                    }
                    (Some(Node::Calendar), CAL, "comp-filter") if !event => {
                        event = true;
                        Node::Event
                    }
                    (Some(Node::Event), CAL, "time-range") if range.is_none() => Node::Range,
                    (Some(Node::Filter | Node::Calendar | Node::Event | Node::Range), _, _) => {
                        return Err(Filter);
                    }
                    _ => return Err(Unreadable),
                };
                let attribute = |name| {
                    let value = el.try_get_attribute(name).map_err(|_| Unreadable)?;
                    Ok(value.map(|value| value.value.as_ref().to_owned()))
                };
                match node {
                    Node::Calendar if attribute("name")?.as_deref() != Some("VCALENDAR") => {
                        return Err(Filter);
                    }
                    Node::Event if attribute("name")?.as_deref() != Some("VEVENT") => {
                        return Err(Filter);
                    }
                    Node::Range => {
                        let (start, end) = (attribute("start")?, attribute("end")?);
                        // One side is required (RFC 4791, section 9.9).
                        let window = Window::between(start.as_deref(), end.as_deref())
                            .filter(|_| start.is_some() || end.is_some());
                        range = Some(window.ok_or(Unreadable)?);
                    }
                    _ => {}
                }
                started = true;
                stack.push(node);
            }
            Event::End(_) => {
                if stack.pop().ok_or(Unreadable)? == Node::Href {
                    paths.push(folder.name(&href).ok_or(Unreadable)?.to_owned());
                    href.clear();
                }
            }
            Event::Text(s) if stack.last() == Some(&Node::Href) => {
                href.push_str(&s.xml10_content());
            }
            Event::Text(s) if s.xml10_content().trim().is_empty() => {}
            Event::Decl(_) if !started => {}
            Event::Comment(_) => {}
            Event::Eof
                if stack.is_empty() && !names.is_empty() && (calendar || !paths.is_empty()) =>
            {
                return Ok(Request {
                    mode: PropFindMode::Prop(names),
                    names: (!calendar).then_some(paths),
                    range,
                });
            }
            _ => return Err(Unreadable),
        }
    }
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
    let request = match parse(folder, body) {
        Ok(request) => request,
        Err(Refused::Filter) => return Ok(calendar_error("<C:supported-filter/>")),
        Err(Refused::Unreadable) => return Err(Status::BAD_REQUEST),
    };
    let mode = request.mode;
    // A name that a multiget asks for gets an answer, also when nothing is there.
    let answer_missing = request.names.is_some();
    let requested = match (request.names, request.range) {
        (None, Some(window)) => Some(in_range(store, folder, &window).await?),
        (names, _) => names,
    };
    let data = PropName::new(CAL, "calendar-data");
    let include = matches!(&mode,PropFindMode::Prop(names) if names.contains(&data));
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
            let mut props = properties(tag);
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
                // XML normalizes physical CRLF. Keep CR as a character reference.
                let mut field = Property::text(data.clone(), source);
                field.value = field.value.map(|s| s.replace('\r', "&#13;"));
                props.push(field);
            }
            result.push(entry(&path, props, &mode));
        } else if answer_missing {
            result.push(Entry::status(path, Status::NOT_FOUND));
        }
    }
    Ok(xml(&result))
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
