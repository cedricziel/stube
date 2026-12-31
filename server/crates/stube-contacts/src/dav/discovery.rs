//! Principal, home and address book discovery.

use super::{Books, Folder, HOME, IntoResponse, ME, Request, Response, Status, VCARD, resource};
use stube_dav::{
    Asked, Multistatus, PropFindMode, PropName, Property, Response as Entry, asked, ctag_name,
    file, privileges,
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
    if mode.asks(&ctag_name()) {
        let tag = books.ctag(folder.place, account).await;
        let tag = tag.map_err(|p| p.status().into_response())?;
        props.push(Property::text(ctag_name(), tag));
    }
    Ok(Entry::selected(&folder.path, props, mode))
}

const BOOK: &str = r#"<D:collection/><C:addressbook xmlns:C="urn:ietf:params:xml:ns:carddav"/>"#;

fn collection(name: &str, kind: &str) -> Vec<Property> {
    vec![
        Property::xml(PropName::dav("resourcetype"), kind),
        Property::text(PropName::dav("displayname"), name),
        Property::href(PropName::dav("current-user-principal"), ME),
        Property::href(PropName::new(CARD, "addressbook-home-set"), HOME),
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
    file(&id.to_string(), VCARD)
}

pub(super) async fn find(
    books: &mut Books,
    folder: Option<Folder>,
    account: Option<AccountId>,
    req: &Request,
    body: &[u8],
) -> Result<Response, Response> {
    if body.len() > 4096 {
        return Err(Status::PAYLOAD_TOO_LARGE.into_response());
    }
    let depth = req.headers.get("depth").and_then(|v| v.to_str().ok());
    let Asked { mode, deep } = asked(depth, body).map_err(IntoResponse::into_response)?;
    let path = req.uri.path();
    let mut result = Multistatus::new();
    match &folder {
        Some(folder) if folder.path == path => {
            result.push(book(books, folder, account, &mode).await?);
        }
        None if path == ME => result.push(Entry::selected(
            path,
            collection("Me", "<D:principal/>"),
            &mode,
        )),
        None => {
            let home = collection("Contacts", "<D:collection/>");
            result.push(Entry::selected(path, home, &mode));
        }
        Some(_) => {
            let (folder, href) = resource(folder.as_ref(), path)?;
            let (id, _) = books
                .get(folder.place, href)
                .await
                .map_err(|p| p.status().into_response())?
                .ok_or_else(|| Status::NOT_FOUND.into_response())?;
            result.push(Entry::selected(path, card_props(id), &mode));
        }
    }
    if let Some(folder) = folder.filter(|folder| deep && folder.path == path) {
        let cards = books
            .listing(folder.place)
            .await
            .map_err(|p| p.status().into_response())?;
        if cards.len() > usize::try_from(crate::storage::MOST_CARDS).unwrap_or(usize::MAX) {
            return Err(Status::INSUFFICIENT_STORAGE.into_response());
        }
        for (href, id) in cards {
            result.push(Entry::selected(
                &format!("{path}{href}"),
                card_props(id),
                &mode,
            ));
        }
    }
    if deep && path == HOME {
        let places: Vec<_> = books.places().collect();
        for place in places {
            result.push(book(books, &Folder::new(place), account, &mode).await?);
        }
    }
    Ok(result.answer().into_response())
}
