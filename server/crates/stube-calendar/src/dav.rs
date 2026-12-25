//! `CalDAV` discovery and household collection properties.
use crate::Store;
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
use stube_sdk::{ModuleCtx, Principal, PrincipalKind, ProtocolSpec};

const HOME: &str = "/dav/calendar/";
const ME: &str = "/dav/calendar/me/";
const COLLECTION: &str = "/dav/calendar/household/";
const CAL: &str = "urn:ietf:params:xml:ns:caldav";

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
    headers: HeaderMap,
    body: Body,
) -> Response {
    if principal.kind() != PrincipalKind::User {
        return Status::FORBIDDEN.into_response();
    }
    let Ok(bytes) = to_bytes(body, 4096).await else {
        return Status::PAYLOAD_TOO_LARGE.into_response();
    };
    let store = match Store::open(&ctx, &principal, false).await {
        Ok(s) => s,
        Err(e) => return e.status().into_response(),
    };
    let result = match method.as_str() {
        "OPTIONS" => Ok((
            Status::NO_CONTENT,
            [
                ("dav", "1, calendar-access"),
                ("allow", "OPTIONS, PROPFIND"),
            ],
        )
            .into_response()),
        "PROPFIND" => find(uri.path(), &headers, &bytes),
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
    let (label, kind) = match path {
        COLLECTION => (
            "Household",
            r#"<D:collection/><C:calendar xmlns:C="urn:ietf:params:xml:ns:caldav"/>"#,
        ),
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
    if path == COLLECTION {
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

fn find(path: &str, headers: &HeaderMap, body: &[u8]) -> Result<Response, Status> {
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
    if !matches!(path, HOME | ME | COLLECTION) {
        return Err(Status::NOT_FOUND);
    }
    result.push(entry(path, collection(path), &mode));
    if depth == Depth::One && path == HOME {
        result.push(entry(COLLECTION, collection(COLLECTION), &mode));
    }
    Ok(xml(&result))
}
