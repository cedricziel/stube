//! Principal, home and address book discovery.

use super::{
    Books, CONTENT_TYPE, Folder, HOUSEHOLD, IntoResponse, PRIVATE, Request, Response, Status,
    VCARD, resource,
};
use stube_dav::{
    Depth, Multistatus, PropFindMode, PropName, PropStat, Property, Response as Entry, parse_depth,
    parse_propfind,
};

const HOME: &str = "/dav/contacts/";
const ME: &str = "/dav/contacts/me/";
pub(super) const CARD: &str = "urn:ietf:params:xml:ns:carddav";

pub(super) fn options() -> Response {
    (
        Status::NO_CONTENT,
        [
            ("dav", "1, addressbook"),
            ("allow", "OPTIONS, PROPFIND, REPORT, GET, HEAD, PUT, DELETE"),
        ],
    )
        .into_response()
}

pub(super) fn xml(result: &Multistatus) -> Response {
    (
        Status::MULTI_STATUS,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        result.render(),
    )
        .into_response()
}

fn collection(path: &str) -> Vec<Property> {
    let book = r#"<D:collection/><C:addressbook xmlns:C="urn:ietf:params:xml:ns:carddav"/>"#;
    let (name, kind) = match path {
        HOUSEHOLD => ("Household", book),
        PRIVATE => ("Private", book),
        ME => ("Me", "<D:principal/>"),
        _ => ("Contacts", "<D:collection/>"),
    };
    let mut props = vec![
        Property::xml(PropName::dav("resourcetype"), kind),
        Property::text(PropName::dav("displayname"), name),
        Property::xml(
            PropName::dav("current-user-principal"),
            format!("<D:href>{ME}</D:href>"),
        ),
        Property::xml(
            PropName::new(CARD, "addressbook-home-set"),
            format!("<D:href>{HOME}</D:href>"),
        ),
    ];
    if matches!(path, HOUSEHOLD | PRIVATE) {
        props.push(Property::xml(PropName::dav("supported-report-set"), r#"<D:supported-report><D:report><C:addressbook-multiget xmlns:C="urn:ietf:params:xml:ns:carddav"/></D:report></D:supported-report>"#));
        props.push(Property::xml(PropName::new(CARD,"supported-address-data"),r#"<C:address-data-type xmlns:C="urn:ietf:params:xml:ns:carddav" content-type="text/vcard" version="3.0"/>"#));
        props.push(Property::text(
            PropName::new(CARD, "max-resource-size"),
            crate::MAX_CARD_BYTES.to_string(),
        ));
    }
    props
}

pub(super) fn card_props(id: uuid::Uuid) -> Vec<Property> {
    vec![
        Property::empty(PropName::dav("resourcetype")),
        Property::text(PropName::dav("getetag"), format!("\"{id}\"")),
        Property::text(PropName::dav("getcontenttype"), VCARD),
    ]
}

pub(super) fn entry(path: &str, mut props: Vec<Property>, mode: &PropFindMode) -> Entry {
    let mut missing = Vec::new();
    match mode {
        PropFindMode::AllProp => {}
        PropFindMode::PropName => {
            for prop in &mut props {
                prop.value = None;
            }
        }
        PropFindMode::Prop(names) => {
            for name in names {
                if !props.iter().any(|p| p.name == *name) {
                    missing.push(Property::empty(name.clone()));
                }
            }
            props.retain(|p| names.contains(&p.name));
        }
    }
    let mut stats = Vec::new();
    if !props.is_empty() || missing.is_empty() {
        stats.push(PropStat::ok(props));
    }
    if !missing.is_empty() {
        stats.push(PropStat::failed(Status::NOT_FOUND, missing));
    }
    Entry::props(path, stats)
}

pub(super) async fn find(
    books: &mut Books,
    folder: Option<Folder>,
    req: &Request,
    body: &[u8],
) -> Result<Response, Response> {
    let depth = parse_depth(req.headers.get("depth").and_then(|v| v.to_str().ok()))
        .map_err(|_| Status::BAD_REQUEST.into_response())?;
    if depth == Depth::Infinity {
        return Err(Status::FORBIDDEN.into_response());
    }
    if body.len() > 4096 {
        return Err(Status::PAYLOAD_TOO_LARGE.into_response());
    }
    let mode = parse_propfind(body)
        .map_err(|_| Status::BAD_REQUEST.into_response())?
        .mode;
    if matches!(&mode,PropFindMode::Prop(names) if names.len()>32 || names.iter().any(|n|n.namespace.len()+n.name.len()>256))
    {
        return Err(Status::PAYLOAD_TOO_LARGE.into_response());
    }
    let path = req.uri.path();
    let mut result = Multistatus::new();
    match path {
        HOME | ME | HOUSEHOLD | PRIVATE => result.push(entry(path, collection(path), &mode)),
        _ => {
            let (folder, href) = resource(folder, path)?;
            let (id, _) = books
                .get(folder.place, href)
                .await
                .map_err(|p| p.status().into_response())?
                .ok_or_else(|| Status::NOT_FOUND.into_response())?;
            result.push(entry(path, card_props(id), &mode));
        }
    }
    if let Some(folder) = folder.filter(|folder| depth == Depth::One && folder.path == path) {
        let cards = books
            .listing(folder.place)
            .await
            .map_err(|p| p.status().into_response())?;
        if cards.len() > usize::try_from(crate::storage::MOST_CARDS).unwrap_or(usize::MAX) {
            return Err(Status::INSUFFICIENT_STORAGE.into_response());
        }
        for (href, id) in cards {
            result.push(entry(&format!("{path}{href}"), card_props(id), &mode));
        }
    }
    if depth == Depth::One && path == HOME {
        for (path, place) in [(HOUSEHOLD, books.shared), (PRIVATE, books.private)] {
            if place.is_some() {
                result.push(entry(path, collection(path), &mode));
            }
        }
    }
    Ok(xml(&result))
}
