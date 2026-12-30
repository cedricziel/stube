//! Principal, home and address book discovery.

use super::{
    Books, CONTENT_TYPE, Folder, HOME, IntoResponse, ME, Request, Response, Status, VCARD, resource,
};
use stube_dav::{
    Depth, Multistatus, PropFindMode, PropName, PropStat, Property, Response as Entry, parse_depth,
    parse_propfind, privileges,
};
use stube_sdk::AccountId;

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

/// Changes with every name and `ETag` in a book, so a phone need not list one that is as it
/// was. A vendor extension that many clients read; the standard one is RFC 6578.
fn ctag_name() -> PropName {
    PropName::new("http://calendarserver.org/ns/", "getctag")
}

fn asks_ctag(mode: &PropFindMode) -> bool {
    matches!(mode, PropFindMode::Prop(names) if names.contains(&ctag_name()))
}

/// A book, with its tag when the phone asks for it.
async fn book(
    books: &mut Books,
    folder: &Folder,
    account: Option<AccountId>,
    mode: &PropFindMode,
) -> Result<Entry, Response> {
    let mut props = collection(books.name(folder.place), BOOK);
    props.extend(limits());
    props.push(privileges(books.edits(folder.place)));
    if asks_ctag(mode) {
        let tag = books.ctag(folder.place, account).await;
        let tag = tag.map_err(|p| p.status().into_response())?;
        props.push(Property::text(ctag_name(), tag));
    }
    Ok(entry(&folder.path, props, mode))
}

const BOOK: &str = r#"<D:collection/><C:addressbook xmlns:C="urn:ietf:params:xml:ns:carddav"/>"#;

fn collection(name: &str, kind: &str) -> Vec<Property> {
    vec![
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
    ]
}

/// What a phone may ask of a book and send to it.
fn limits() -> [Property; 3] {
    [
        Property::xml(
            PropName::dav("supported-report-set"),
            r#"<D:supported-report><D:report><C:addressbook-multiget xmlns:C="urn:ietf:params:xml:ns:carddav"/></D:report></D:supported-report>"#,
        ),
        Property::xml(
            PropName::new(CARD, "supported-address-data"),
            r#"<C:address-data-type xmlns:C="urn:ietf:params:xml:ns:carddav" content-type="text/vcard" version="3.0"/>"#,
        ),
        Property::text(
            PropName::new(CARD, "max-resource-size"),
            crate::MAX_CARD_BYTES.to_string(),
        ),
    ]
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
    account: Option<AccountId>,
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
    match &folder {
        Some(folder) if folder.path == path => {
            result.push(book(books, folder, account, &mode).await?);
        }
        None if path == ME => result.push(entry(path, collection("Me", "<D:principal/>"), &mode)),
        None => {
            let home = collection("Contacts", "<D:collection/>");
            result.push(entry(path, home, &mode));
        }
        Some(_) => {
            let (folder, href) = resource(folder.as_ref(), path)?;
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
        let places: Vec<_> = books.places().collect();
        for place in places {
            result.push(book(books, &Folder::new(place), account, &mode).await?);
        }
    }
    Ok(xml(&result))
}
