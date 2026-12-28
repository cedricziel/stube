//! `CalDAV` discovery, and the calendars as collections of files.
mod report;
use crate::{Store, calendars::Place, import::MAX_EVENTS};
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
use stube_sdk::{CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem, ProtocolSpec};

const HOME: &str = "/dav/calendar/";
const ME: &str = "/dav/calendar/me/";
const HOUSEHOLD: &str = "/dav/calendar/household/";
/// Everyone's own calendar has this address. Whose it is depends on who asks.
const PRIVATE: &str = "/dav/calendar/private/";
const CAL: &str = "urn:ietf:params:xml:ns:caldav";

/// A calendar that the caller may use, at its address.
#[derive(Clone, Copy)]
struct Folder {
    place: Place,
    path: &'static str,
}

impl Folder {
    /// The calendar that `path` is in. `None` for the pages above the calendars.
    fn of(store: &Store, path: &str) -> Result<Option<Self>, Status> {
        let (path, place) = if path.starts_with(HOUSEHOLD) {
            (HOUSEHOLD, store.shared)
        } else if path.starts_with(PRIVATE) {
            (PRIVATE, store.private)
        } else {
            return Ok(None);
        };
        let place = place.ok_or(Status::FORBIDDEN)?;
        Ok(Some(Self { place, path }))
    }

    /// The name of an event in this calendar.
    fn name(self, path: &str) -> Option<&str> {
        let name = path.strip_prefix(self.path)?;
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
    let write = matches!(method, Method::PUT | Method::DELETE);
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
    let folder = match Folder::of(&store, uri.path()) {
        Ok(folder) => folder,
        Err(status) => return status.into_response(),
    };
    let result = match method.as_str() {
        "OPTIONS" => Ok((
            Status::NO_CONTENT,
            [
                ("dav", "1, calendar-access"),
                ("allow", "OPTIONS, PROPFIND, REPORT, GET, HEAD, PUT, DELETE"),
            ],
        )
            .into_response()),
        "PROPFIND" => find(&mut store, folder, uri.path(), &headers, &bytes).await,
        "REPORT" => match folder.filter(|folder| folder.path == uri.path()) {
            Some(folder) => report::report(&mut store, folder, &bytes).await,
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

fn collection(path: &str) -> Vec<Property> {
    let calendar = r#"<D:collection/><C:calendar xmlns:C="urn:ietf:params:xml:ns:caldav"/>"#;
    let (label, kind) = match path {
        HOUSEHOLD => ("Household", calendar),
        PRIVATE => ("Private", calendar),
        ME => ("Me", "<D:principal/>"),
        _ => ("Calendar", "<D:collection/>"),
    };
    let mut props = vec![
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
    ];
    if matches!(path, HOUSEHOLD | PRIVATE) {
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
    }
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
    folder: Option<Folder>,
    path: &str,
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
    if matches!(path, HOME | ME | HOUSEHOLD | PRIVATE) {
        result.push(entry(path, collection(path), &mode));
    } else {
        let (folder, name) = resource(folder, path)?;
        let (_, tag, _) = store.lookup(folder, name).await?.ok_or(Status::NOT_FOUND)?;
        result.push(entry(path, properties(tag), &mode));
    }
    if let Some(folder) = folder.filter(|folder| depth == Depth::One && folder.path == path) {
        for (href, tag) in store.listing(folder).await? {
            let path = format!("{path}{href}");
            result.push(entry(&path, properties(tag), &mode));
        }
    }
    if depth == Depth::One && path == HOME {
        for (path, place) in [(HOUSEHOLD, store.shared), (PRIVATE, store.private)] {
            if place.is_some() {
                result.push(entry(path, collection(path), &mode));
            }
        }
    }
    Ok(xml(&result))
}

fn resource(folder: Option<Folder>, path: &str) -> Result<(Folder, &str), Status> {
    folder
        .and_then(|folder| Some((folder, folder.name(path)?)))
        .ok_or(Status::NOT_FOUND)
}

fn properties(tag: Uuid) -> Vec<Property> {
    vec![
        Property::empty(PropName::dav("resourcetype")),
        Property::text(PropName::dav("getetag"), format!("\"{tag}\"")),
        Property::text(PropName::dav("getcontenttype"), ICAL),
    ]
}

impl Store {
    async fn lookup(
        &mut self,
        folder: Folder,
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
    async fn listing(&mut self, folder: Folder) -> Result<Vec<(String, Uuid)>, Status> {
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
    let (_, tag, source) = store.lookup(folder, href).await?.ok_or(Status::NOT_FOUND)?;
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
                .lookup(folder, href)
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
    if matches!(path, HOME | ME | HOUSEHOLD | PRIVATE) {
        return Err(Status::FORBIDDEN);
    }
    let (folder, href) = resource(folder, path)?;
    let mut tags = headers.get_all(http::header::IF_MATCH).iter();
    if tags.next().and_then(ETag::parse).is_none() || tags.next().is_some() {
        return Err(Status::PRECONDITION_REQUIRED);
    }
    // A phone that repeats a deletion after a lost answer learns that nothing is left.
    let missing = store.refusal(Problem::core(CoreProblem::NotFound)).status();
    let (id, tag, _) = store.lookup(folder, href).await?.ok_or(missing)?;
    let current = ETag::new(tag.to_string()).ok_or(Status::INTERNAL_SERVER_ERROR)?;
    matching.check(&current).map_err(|e| e.status())?;
    store.delete(id, tag).await.map_err(|e| e.status())?;
    Ok(Status::NO_CONTENT.into_response())
}

fn calendar_error(element: &str) -> Response {
    (
        Status::FORBIDDEN,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        format!(r#"<D:error xmlns:D="DAV:" xmlns:C="{CAL}">{element}</D:error>"#),
    )
        .into_response()
}
