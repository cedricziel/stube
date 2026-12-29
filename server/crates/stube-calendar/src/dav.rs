//! `CalDAV` discovery, and the calendars as collections of files.
mod colour;
mod report;
use crate::{
    Store,
    calendars::{CalendarColour, CalendarKind, Place},
    display::Display,
    import::MAX_EVENTS,
};
use std::collections::HashMap;
use stube_sdk::{ETag, IfMatch, IfNoneMatch, db::sqlx};
use uuid::Uuid;
const ICAL: &str = "text/calendar; charset=utf-8";
use axum::{
    Extension,
    body::{Body, to_bytes},
    extract::State,
    response::{IntoResponse, Response},
    routing::any,
};
use http::{HeaderMap, Method, StatusCode as Status, Uri, header::CONTENT_TYPE};
use stube_dav::{
    Depth, Multistatus, PropFindMode, PropName, PropStat, Property, Response as Entry, parse_depth,
    parse_propfind,
};
use stube_sdk::{
    AccountId, CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem, ProtocolSpec,
};

const HOME: &str = "/dav/calendar/";
const ME: &str = "/dav/calendar/me/";
const HOUSEHOLD: &str = "/dav/calendar/household/";
/// Everyone's own calendar has this address. Whose it is depends on who asks.
const PRIVATE: &str = "/dav/calendar/private/";
const CAL: &str = "urn:ietf:params:xml:ns:caldav";
/// Where phones look for the colour of a calendar. No standard has one.
const ICAL_NS: &str = "http://apple.com/ns/ical/";

/// A calendar that the caller may use, at its address.
struct Folder {
    place: Place,
    path: String,
}

impl Folder {
    fn new(place: Place) -> Self {
        let path = match place.kind() {
            CalendarKind::Shared => HOUSEHOLD.to_owned(),
            CalendarKind::Private => PRIVATE.to_owned(),
            // The same for everyone who sees it, whatever its name is.
            CalendarKind::Added => format!("{HOME}{}/", place.id()),
        };
        Self { place, path }
    }

    /// The calendar that `path` is in. `None` for the pages above the calendars. An added
    /// calendar that the caller cannot use is missing, as if it had never been there.
    fn of(store: &Store, path: &str) -> Result<Option<Self>, Status> {
        let place = if path.starts_with(HOUSEHOLD) {
            store.shared.ok_or(Status::FORBIDDEN)?
        } else if path.starts_with(PRIVATE) {
            store.private.ok_or(Status::FORBIDDEN)?
        } else if matches!(path, HOME | ME) {
            return Ok(None);
        } else {
            let name = path
                .strip_prefix(HOME)
                .and_then(|path| path.split_once('/'));
            let (name, _) = name.ok_or(Status::NOT_FOUND)?;
            let mut added = store.places();
            added
                .find(|place| place.kind() == CalendarKind::Added && place.id().to_string() == name)
                .ok_or(Status::NOT_FOUND)?
        };
        Ok(Some(Self::new(place)))
    }

    /// The name of an event in this calendar.
    fn name<'a>(&self, path: &'a str) -> Option<&'a str> {
        let name = path.strip_prefix(self.path.as_str())?;
        (name.len() <= 255
            && name.len() > 4
            && std::path::Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ics"))
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b)))
        .then_some(name)
    }
}

pub(super) fn routes() -> [ProtocolSpec; 2] {
    [
        ProtocolSpec::new(HOME, any(handle)),
        ProtocolSpec::new("/dav/calendar/{*path}", any(handle)),
    ]
}

async fn handle(
    State(ctx): State<ModuleCtx>,
    Extension(principal): Extension<Principal>,
    method: Method,
    uri: Uri,
    (headers, matching, none): (HeaderMap, IfMatch, IfNoneMatch),
    body: Body,
) -> Response {
    if principal.kind() != PrincipalKind::User {
        return Status::FORBIDDEN.into_response();
    }
    let write = matches!(method, Method::PUT | Method::DELETE) || method.as_str() == "PROPPATCH";
    let limit = match method.as_str() {
        "PUT" => stube_ical::MAX_BYTES,
        // Room for 200 names.
        "REPORT" => 64 << 10,
        _ => 4 << 10,
    };
    let Ok(bytes) = to_bytes(body, limit).await else {
        return Status::PAYLOAD_TOO_LARGE.into_response();
    };
    let mut store = match Store::open(&ctx, &principal, write).await {
        Ok(s) => s,
        Err(e) => return e.status().into_response(),
    };
    // Calendars are added in Stube, which says who sees them. The answer comes before the
    // address, so that it does not tell which ones are taken.
    if matches!(method.as_str(), "MKCALENDAR" | "MKCOL") {
        return Status::FORBIDDEN.into_response();
    }
    let folder = match Folder::of(&store, uri.path()) {
        Ok(folder) => folder,
        Err(status) => return status.into_response(),
    };
    let result = match method.as_str() {
        "OPTIONS" => Ok((
            Status::NO_CONTENT,
            [
                ("dav", "1, calendar-access"),
                (
                    "allow",
                    "OPTIONS, PROPFIND, REPORT, GET, HEAD, PUT, DELETE, PROPPATCH",
                ),
            ],
        )
            .into_response()),
        "PROPFIND" => {
            let account = principal.account_id();
            find(&mut store, (folder, uri.path()), account, &headers, &bytes).await
        }
        "REPORT" => match folder.filter(|folder| folder.path == uri.path()) {
            Some(folder) => report::report(&mut store, &folder, &bytes).await,
            None => Err(Status::METHOD_NOT_ALLOWED),
        },
        "PROPPATCH" => match folder.filter(|folder| folder.path == uri.path()) {
            Some(folder) => colour::recolour(&mut store, &folder, &bytes).await,
            None => Err(Status::METHOD_NOT_ALLOWED),
        },
        "PUT" => upload(&mut store, folder, uri.path(), &headers, matching, &bytes).await,
        "DELETE" => remove(&mut store, folder, uri.path(), &headers, matching).await,
        "GET" | "HEAD" => {
            download(
                &mut store,
                folder,
                uri.path(),
                method == Method::HEAD,
                matching,
                none,
            )
            .await
        }
        _ => Err(Status::METHOD_NOT_ALLOWED),
    };
    match result {
        Ok(response) => match store.commit().await {
            Ok(()) => response,
            Err(e) => e.status().into_response(),
        },
        Err(status) => status.into_response(),
    }
}

fn xml(result: &Multistatus) -> Response {
    (
        Status::MULTI_STATUS,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        result.render(),
    )
        .into_response()
}

/// What a phone needs to find its way, for a page or a calendar.
fn page(label: &str, kind: &str) -> Vec<Property> {
    vec![
        Property::xml(PropName::dav("resourcetype"), kind),
        Property::text(PropName::dav("displayname"), label),
        Property::xml(
            PropName::dav("current-user-principal"),
            format!("<D:href>{ME}</D:href>"),
        ),
        Property::xml(
            PropName::dav("principal-URL"),
            format!("<D:href>{ME}</D:href>"),
        ),
        Property::xml(
            PropName::new(CAL, "calendar-home-set"),
            format!("<D:href>{HOME}</D:href>"),
        ),
    ]
}

/// Changes with every name and `ETag` in a calendar, so a phone need not list one that is as it
/// was. A vendor extension that many clients read; the standard one is RFC 6578.
fn ctag_name() -> PropName {
    PropName::new("http://calendarserver.org/ns/", "getctag")
}

fn asks_ctag(mode: &PropFindMode) -> bool {
    matches!(mode, PropFindMode::Prop(names) if names.contains(&ctag_name()))
}

fn colour_name() -> PropName {
    PropName::new(ICAL_NS, "calendar-color")
}

/// A calendar with its `name`, the `colour` that the caller sees, and what they may do.
fn calendar(name: &str, colour: CalendarColour, edits: bool) -> Vec<Property> {
    let kind = r#"<D:collection/><C:calendar xmlns:C="urn:ietf:params:xml:ns:caldav"/>"#;
    let mut props = page(name, kind);
    props.push(Property::xml(PropName::dav("supported-report-set"),
        ["calendar-query","calendar-multiget"].map(|name|format!(r#"<D:supported-report><D:report><C:{name} xmlns:C="{CAL}"/></D:report></D:supported-report>"#)).join("")));
    props.push(Property::xml(
        PropName::new(CAL, "supported-calendar-component-set"),
        r#"<C:comp xmlns:C="urn:ietf:params:xml:ns:caldav" name="VEVENT"/>"#,
    ));
    props.push(Property::text(
        PropName::new(CAL, "max-resource-size"),
        stube_ical::MAX_BYTES.to_string(),
    ));
    props.push(Property::text(
        colour_name(),
        format!("#{:06X}FF", colour.edge()),
    ));
    // Some phones take `write-properties` alone for the right to change events.
    let writes: &[_] = if edits {
        &["write-content", "write-properties", "bind", "unbind"]
    } else {
        &[]
    };
    let held = ["read", "read-current-user-privilege-set"]
        .iter()
        .chain(writes);
    let held = held.map(|name| format!("<D:privilege><D:{name}/></D:privilege>"));
    props.push(Property::xml(
        PropName::dav("current-user-privilege-set"),
        held.collect::<String>(),
    ));
    props
}

fn entry(path: &str, mut props: Vec<Property>, mode: &PropFindMode) -> Entry {
    let mut absent = Vec::new();
    match mode {
        PropFindMode::AllProp => {}
        PropFindMode::PropName => {
            for p in &mut props {
                p.value = None;
            }
        }
        PropFindMode::Prop(names) => {
            for name in names {
                if !props.iter().any(|p| p.name == *name) {
                    absent.push(Property::empty(name.clone()));
                }
            }
            props.retain(|p| names.contains(&p.name));
        }
    }
    let mut stats = Vec::new();
    if !props.is_empty() || absent.is_empty() {
        stats.push(PropStat::ok(props));
    }
    if !absent.is_empty() {
        stats.push(PropStat::failed(Status::NOT_FOUND, absent));
    }
    Entry::props(path, stats)
}

async fn find(
    store: &mut Store,
    (folder, path): (Option<Folder>, &str),
    account: Option<AccountId>,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Response, Status> {
    let depth = parse_depth(headers.get("depth").and_then(|v| v.to_str().ok()))
        .map_err(|_| Status::BAD_REQUEST)?;
    if depth == Depth::Infinity {
        return Err(Status::FORBIDDEN);
    }
    let mode = parse_propfind(body).map_err(|_| Status::BAD_REQUEST)?.mode;
    if matches!(&mode,PropFindMode::Prop(names) if names.len()>32 || names.iter().any(|n|n.namespace.len()+n.name.len()>256))
    {
        return Err(Status::PAYLOAD_TOO_LARGE);
    }
    let mut result = Multistatus::new();
    let deep = depth == Depth::One;
    match folder {
        Some(folder) if folder.path == path => {
            let displays = store.displays().await.map_err(|e| e.status())?;
            let mut props = store.shown(&folder, &displays);
            if asks_ctag(&mode) {
                props.push(store.ctag(&folder, account).await?);
            }
            result.push(entry(path, props, &mode));
            if deep {
                for (href, tag) in store.listing(&folder).await? {
                    let path = format!("{path}{href}");
                    result.push(entry(&path, properties(tag), &mode));
                }
            }
        }
        Some(folder) => {
            let name = folder.name(path).ok_or(Status::NOT_FOUND)?;
            let found = store.lookup(&folder, name).await?;
            let (_, tag, _) = found.ok_or(Status::NOT_FOUND)?;
            result.push(entry(path, properties(tag), &mode));
        }
        None if path == ME => result.push(entry(path, page("Me", "<D:principal/>"), &mode)),
        None => {
            result.push(entry(path, page("Calendar", "<D:collection/>"), &mode));
            if deep {
                let displays = store.displays().await.map_err(|e| e.status())?;
                for folder in store.places().map(Folder::new).collect::<Vec<_>>() {
                    let mut props = store.shown(&folder, &displays);
                    if asks_ctag(&mode) {
                        props.push(store.ctag(&folder, account).await?);
                    }
                    result.push(entry(&folder.path, props, &mode));
                }
            }
        }
    }
    Ok(xml(&result))
}

fn resource(folder: Option<Folder>, path: &str) -> Result<(Folder, &str), Status> {
    let folder = folder.ok_or(Status::NOT_FOUND)?;
    let name = folder.name(path).ok_or(Status::NOT_FOUND)?;
    Ok((folder, name))
}

fn properties(tag: Uuid) -> Vec<Property> {
    vec![
        Property::empty(PropName::dav("resourcetype")),
        Property::text(PropName::dav("getetag"), format!("\"{tag}\"")),
        Property::text(PropName::dav("getcontenttype"), ICAL),
    ]
}

impl Store {
    fn shown(&self, folder: &Folder, displays: &HashMap<Uuid, Display>) -> Vec<Property> {
        let display = displays.get(&folder.place.id());
        let colour = display.map_or(CalendarColour::Grey, |display| display.colour);
        calendar(self.name(folder.place), colour, folder.place.edits())
    }

    async fn lookup(
        &mut self,
        folder: &Folder,
        href: &str,
    ) -> Result<Option<(Uuid, Uuid, String)>, Status> {
        sqlx::query_as(
            "SELECT id,etag,payload FROM events
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND href=$3",
        )
        .bind(self.tx.household().uuid())
        .bind(folder.place.column())
        .bind(href)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)
    }
    /// The account goes in, so that two people cannot compare what they see.
    async fn ctag(
        &mut self,
        folder: &Folder,
        account: Option<AccountId>,
    ) -> Result<Property, Status> {
        let tag: String = sqlx::query_scalar(
            "SELECT encode(sha256(convert_to(concat($3::text,
                    string_agg(etag::text || href, E'\\n' ORDER BY href)),'UTF8')),'hex')
             FROM events WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2",
        )
        .bind(self.tx.household().uuid())
        .bind(folder.place.column())
        .bind(account.map(|account| account.to_string()))
        .fetch_one(self.tx.conn())
        .await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?;
        Ok(Property::text(ctag_name(), tag))
    }

    async fn listing(&mut self, folder: &Folder) -> Result<Vec<(String, Uuid)>, Status> {
        let rows = sqlx::query_as(
            "SELECT href,etag FROM events
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
             ORDER BY href LIMIT $3",
        )
        .bind(self.tx.household().uuid())
        .bind(folder.place.column())
        .bind(MAX_EVENTS + 1)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?;
        if i64::try_from(rows.len()).is_ok_and(|rows| rows > MAX_EVENTS) {
            return Err(Status::INSUFFICIENT_STORAGE);
        }
        Ok(rows)
    }
}

async fn download(
    store: &mut Store,
    folder: Option<Folder>,
    path: &str,
    head: bool,
    matching: IfMatch,
    none: IfNoneMatch,
) -> Result<Response, Status> {
    let (folder, href) = resource(folder, path)?;
    let (_, tag, source) = store
        .lookup(&folder, href)
        .await?
        .ok_or(Status::NOT_FOUND)?;
    let tag = ETag::new(tag.to_string()).ok_or(Status::INTERNAL_SERVER_ERROR)?;
    matching.check(&tag).map_err(|e| e.status())?;
    if let Err(unchanged) = none.check(&tag) {
        return Ok(unchanged.into_response());
    }
    let len = source.len().to_string();
    Ok((
        tag,
        [(CONTENT_TYPE, ICAL), (http::header::CONTENT_LENGTH, &len)],
        if head { String::new() } else { source },
    )
        .into_response())
}

async fn upload(
    store: &mut Store,
    folder: Option<Folder>,
    path: &str,
    headers: &HeaderMap,
    matching: IfMatch,
    bytes: &[u8],
) -> Result<Response, Status> {
    use http::header::{IF_MATCH, IF_NONE_MATCH};
    let (folder, href) = resource(folder, path)?;
    if !folder.place.edits() {
        return Ok(match store.lookup(&folder, href).await? {
            Some(_) => needs("write-content", path),
            None => needs("bind", &folder.path),
        });
    }
    let media = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let mut parts = media.split(';').map(str::trim);
    if !parts
        .next()
        .is_some_and(|v| v.eq_ignore_ascii_case("text/calendar"))
        || !parts.all(|v| {
            v.eq_ignore_ascii_case("charset=utf-8") || v.eq_ignore_ascii_case("charset=\"utf-8\"")
        })
    {
        return Err(Status::UNSUPPORTED_MEDIA_TYPE);
    }
    let mut edits = headers.get_all(IF_MATCH).iter();
    let mut creates = headers.get_all(IF_NONE_MATCH).iter();
    let (id, expected, status) = match (edits.next(), creates.next()) {
        (None, Some(v)) if v == "*" && creates.next().is_none() => {
            (Uuid::now_v7(), None, Status::CREATED)
        }
        (Some(v), None) if ETag::parse(v).is_some() && edits.next().is_none() => {
            let (id, tag, _) = store
                .lookup(&folder, href)
                .await?
                .ok_or(Status::PRECONDITION_FAILED)?;
            let current = ETag::new(tag.to_string()).ok_or(Status::INTERNAL_SERVER_ERROR)?;
            matching.check(&current).map_err(|e| e.status())?;
            (id, Some(tag), Status::NO_CONTENT)
        }
        _ => return Err(Status::PRECONDITION_REQUIRED),
    };
    let source = std::str::from_utf8(bytes).map_err(|_| Status::BAD_REQUEST)?;
    let place = folder.place;
    match store.put_named(place, id, href, expected, source).await {
        Ok(tag) => {
            let tag = ETag::new(tag.to_string()).ok_or(Status::INTERNAL_SERVER_ERROR)?;
            Ok((status, tag, ()).into_response())
        }
        Err(e) if e.status() == Status::BAD_REQUEST => {
            Ok(calendar_error("<C:valid-calendar-object-resource/>"))
        }
        Err(e) if e.status() == Status::CONFLICT => {
            if !store.read {
                return Ok(calendar_error("<C:no-uid-conflict/>"));
            }
            // A replacement cannot change the UID at the requested href.
            // A create may instead collide with an event at a different href.
            let name = if expected.is_some() {
                href.to_owned()
            } else {
                let event =
                    stube_ical::Resource::parse(source).ok_or(Status::INTERNAL_SERVER_ERROR)?;
                sqlx::query_scalar(
                    "SELECT href FROM events
                     WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND uid=$3",
                )
                .bind(store.tx.household().uuid())
                .bind(place.column())
                .bind(event.uid())
                .fetch_one(store.tx.conn())
                .await
                .map_err(|_| Status::INTERNAL_SERVER_ERROR)?
            };
            Ok(calendar_error(&format!(
                "<C:no-uid-conflict><D:href>{}{name}</D:href></C:no-uid-conflict>",
                folder.path
            )))
        }
        Err(e) => Err(e.status()),
    }
}

async fn remove(
    store: &mut Store,
    folder: Option<Folder>,
    path: &str,
    headers: &HeaderMap,
    matching: IfMatch,
) -> Result<Response, Status> {
    if folder.as_ref().is_none_or(|folder| folder.path == path) {
        return Err(Status::FORBIDDEN);
    }
    let (folder, href) = resource(folder, path)?;
    if !folder.place.edits() {
        return Ok(needs("unbind", &folder.path));
    }
    let mut tags = headers.get_all(http::header::IF_MATCH).iter();
    if tags.next().and_then(ETag::parse).is_none() || tags.next().is_some() {
        return Err(Status::PRECONDITION_REQUIRED);
    }
    // A phone that repeats a deletion after a lost answer learns that nothing is left.
    let missing = store.refusal(Problem::core(CoreProblem::NotFound)).status();
    let (id, tag, _) = store.lookup(&folder, href).await?.ok_or(missing)?;
    let current = ETag::new(tag.to_string()).ok_or(Status::INTERNAL_SERVER_ERROR)?;
    matching.check(&current).map_err(|e| e.status())?;
    store.delete(id, tag).await.map_err(|e| e.status())?;
    Ok(Status::NO_CONTENT.into_response())
}

/// The refusal of RFC 3744, section 7.1.1, for a calendar that the caller can only see.
fn needs(privilege: &str, path: &str) -> Response {
    calendar_error(&format!(
        "<D:need-privileges><D:resource><D:href>{path}</D:href>\
         <D:privilege><D:{privilege}/></D:privilege></D:resource></D:need-privileges>"
    ))
}

fn calendar_error(element: &str) -> Response {
    (
        Status::FORBIDDEN,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        format!(r#"<D:error xmlns:D="DAV:" xmlns:C="{CAL}">{element}</D:error>"#),
    )
        .into_response()
}
