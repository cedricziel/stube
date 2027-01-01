//! `CardDAV`: the address books as collections of files, with conditional transfers.

use crate::{Books, Card, MAX_CARD_BYTES, Place, books::ContactBookKind};
use axum::{
    Extension,
    body::{Body, to_bytes},
    extract::State,
    response::{IntoResponse, Response},
    routing::any,
};
use http::{
    HeaderMap, Method, StatusCode as Status, Uri,
    header::{CONTENT_LENGTH, CONTENT_TYPE, IF_MATCH, IF_NONE_MATCH},
};
use std::borrow::Cow;
use stube_dav::{Write, need_privileges, refusal};
use stube_sdk::{ETag, IfMatch, IfNoneMatch, ModuleCtx, Principal, Problem, ProtocolSpec};
use stube_vcard::{one_4_0, same_lines};
use uuid::Uuid;

const HOME: &str = "/dav/contacts/";
const ME: &str = "/dav/contacts/me/";
const HOUSEHOLD: &str = "/dav/contacts/household/";
/// Everyone's own book has this address. Whose it is depends on who asks.
const PRIVATE: &str = "/dav/contacts/private/";
const VCARD: &str = "text/vcard; charset=utf-8";

pub(super) fn routes() -> Vec<ProtocolSpec> {
    vec![
        ProtocolSpec::new(HOME, any(handle)),
        ProtocolSpec::new("/dav/contacts/{*path}", any(handle)),
    ]
}

/// An address book that the caller may use, at its address.
struct Folder {
    place: Place,
    path: String,
}

impl Folder {
    fn new(place: Place) -> Self {
        let path = match place.kind() {
            ContactBookKind::Shared => HOUSEHOLD.to_owned(),
            ContactBookKind::Private => PRIVATE.to_owned(),
            ContactBookKind::Added => format!("{HOME}{}/", place.id()),
        };
        Self { place, path }
    }

    /// The book that `path` is in. `None` for the pages above the books. An added book that the
    /// caller cannot use is missing, as if it had never been there.
    fn of(books: &Books, path: &str) -> Result<Option<Self>, Status> {
        let place = if path.starts_with(HOUSEHOLD) {
            books.shared.ok_or(Status::FORBIDDEN)?
        } else if path.starts_with(PRIVATE) {
            books.private.ok_or(Status::FORBIDDEN)?
        } else if matches!(path, HOME | ME) {
            return Ok(None);
        } else {
            let inside = path
                .strip_prefix(HOME)
                .and_then(|path| path.split_once('/'));
            let (id, _) = inside.ok_or(Status::NOT_FOUND)?;
            let added = |place: &Place| place.kind() == ContactBookKind::Added;
            let place = books.seen(id);
            place.filter(added).ok_or(Status::NOT_FOUND)?
        };
        Ok(Some(Self::new(place)))
    }

    /// The name of a contact in this book.
    fn name<'a>(&self, path: &'a str) -> Option<&'a str> {
        path.strip_prefix(self.path.as_str())
            .filter(|name| is_name(name))
    }
}

fn is_name(name: &str) -> bool {
    name.len() <= 255
        && !matches!(name, "" | "." | "..")
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c))
}

/// The book and the name in it that a request is about.
fn resource<'a>(
    folder: Option<&'a Folder>,
    path: &'a str,
) -> Result<(&'a Folder, &'a str), Response> {
    folder
        .and_then(|folder| Some((folder, folder.name(path)?)))
        .ok_or_else(|| Status::NOT_FOUND.into_response())
}

fn error(element: &str) -> Response {
    refusal(discovery::CARD, element).into_response()
}

fn conflict(folder: &Folder, href: &str) -> Response {
    error(&format!(
        "<C:no-uid-conflict><D:href>{}{href}</D:href></C:no-uid-conflict>",
        folder.path
    ))
}

/// Only vCard 3.0 is stored and served.
fn other_version() -> Response {
    error("<C:supported-address-data/>")
}

fn version(source: &str) -> Option<&str> {
    source.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("VERSION").then(|| value.trim())
    })
}

/// Why the body of a PUT is not saved.
fn unreadable(source: &str) -> Response {
    if version(source).is_some_and(|version| version != "3.0") {
        other_version()
    } else {
        error("<C:valid-address-data/>")
    }
}

fn tag(id: Uuid) -> ETag {
    ETag::new(id.to_string()).unwrap_or_else(|| unreachable!("UUID is a valid opaque tag"))
}

struct Request {
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    matching: IfMatch,
    none: IfNoneMatch,
}

impl Request {
    fn without_condition(&self) -> bool {
        matches!(self.method, Method::PUT | Method::DELETE)
            && !self.headers.contains_key(IF_MATCH)
            && !self.headers.contains_key(IF_NONE_MATCH)
    }

    fn expected(&self, current: Option<&(Uuid, String)>) -> Result<Option<Uuid>, Response> {
        let create = self.method == Method::PUT
            && self.headers.get(IF_NONE_MATCH).is_some_and(|v| v == "*")
            && !self.headers.contains_key(IF_MATCH);
        if create {
            if current.is_some() {
                return Err(Status::PRECONDITION_FAILED.into_response());
            }
            return Ok(None);
        }
        if self.headers.get(IF_MATCH).and_then(ETag::parse).is_none()
            || self.headers.get_all(IF_MATCH).iter().count() != 1
            || self.headers.contains_key(IF_NONE_MATCH)
        {
            return Err(Status::PRECONDITION_REQUIRED.into_response());
        }
        let id = current
            .map(|(id, _)| *id)
            .ok_or_else(|| Status::PRECONDITION_FAILED.into_response())?;
        self.matching
            .check(&tag(id))
            .map_err(|p| p.status().into_response())?;
        Ok(Some(id))
    }
}

async fn handle(
    State(ctx): State<ModuleCtx>,
    Extension(principal): Extension<Principal>,
    (method, uri, headers): (Method, Uri, HeaderMap),
    matching: IfMatch,
    none: IfNoneMatch,
    body: Body,
) -> Response {
    if principal.kind() != stube_sdk::PrincipalKind::User {
        return Status::FORBIDDEN.into_response();
    }
    let request = Request {
        method,
        uri,
        headers,
        matching,
        none,
    };
    let Ok(bytes) = to_bytes(body, MAX_CARD_BYTES).await else {
        return Status::PAYLOAD_TOO_LARGE.into_response();
    };
    let write = matches!(request.method, Method::PUT | Method::DELETE);
    let mut books = match Books::open(&ctx, &principal, write).await {
        Ok(books) => books,
        Err(p) => return p.status().into_response(),
    };
    // The same answer whether the address is taken or not, and by whom.
    if request.method.as_str() == "MKCOL" {
        return Status::FORBIDDEN.into_response();
    }
    let folder = match Folder::of(&books, request.uri.path()) {
        Ok(folder) => folder,
        Err(status) => return status.into_response(),
    };
    // The conditions of a PUT, its conflicts and a deletion without a condition tell which
    // contacts exist.
    let needs_read = request.method == Method::PUT
        || (request.method == Method::DELETE && request.without_condition());
    if needs_read && let Err(p) = books.readable() {
        return p.status().into_response();
    }
    let result = match request.method.as_str() {
        "OPTIONS" => Ok(discovery::options()),
        "REPORT" => match folder.filter(|folder| folder.path == request.uri.path()) {
            Some(folder) => report::multiget(&mut books, &folder, &bytes).await,
            None => Err(Status::METHOD_NOT_ALLOWED.into_response()),
        },
        "PROPFIND" => {
            let account = principal.account_id();
            discovery::find(&mut books, folder, account, &request, &bytes).await
        }
        // A book gets its name in Stube, and nothing else of it can change.
        "PROPPATCH" => Err(Status::FORBIDDEN.into_response()),
        _ => transfer(&mut books, folder, &request, &bytes).await,
    };
    match result {
        Ok(response) => match books.commit().await {
            Ok(()) => response,
            Err(p) => p.status().into_response(),
        },
        Err(response) => response,
    }
}

async fn transfer(
    books: &mut Books,
    folder: Option<Folder>,
    req: &Request,
    body: &[u8],
) -> Result<Response, Response> {
    let (folder, href) = resource(folder.as_ref(), req.uri.path())?;
    let place = folder.place;
    if !matches!(
        req.method,
        Method::GET | Method::HEAD | Method::PUT | Method::DELETE
    ) {
        return Err(Status::METHOD_NOT_ALLOWED.into_response());
    }
    let current = books
        .get(place, href)
        .await
        .map_err(|p| p.status().into_response())?;
    if matches!(req.method, Method::GET | Method::HEAD) {
        let (id, source) = current.ok_or_else(|| Status::NOT_FOUND.into_response())?;
        let etag = tag(id);
        req.matching
            .check(&etag)
            .map_err(|p| p.status().into_response())?;
        req.none.check(&etag).map_err(IntoResponse::into_response)?;
        let len = source.len().to_string();
        let data = if req.method == Method::HEAD {
            String::new()
        } else {
            source
        };
        return Ok((etag, [(CONTENT_TYPE, VCARD), (CONTENT_LENGTH, &len)], data).into_response());
    }
    if !books.edits(place) {
        let (write, at) = match (&req.method, current) {
            (&Method::DELETE, _) => (Write::Unbind, folder.path.as_str()),
            (_, Some(_)) => (Write::Content, req.uri.path()),
            (_, None) => (Write::Bind, folder.path.as_str()),
        };
        return Err(error(&need_privileges(write, at)));
    }
    if req.without_condition() {
        if req.method == Method::DELETE {
            let deleted = books
                .delete_without_condition(place, href)
                .await
                .map_err(|p| p.status().into_response())?;
            return if deleted {
                Ok(Status::NO_CONTENT.into_response())
            } else {
                Err(Status::NOT_FOUND.into_response())
            };
        }
        return put_without_condition(books, folder, href, body).await;
    }
    let expected = req.expected(current.as_ref())?;
    if req.method == Method::DELETE
        && let Some(id) = expected
    {
        books
            .delete(place, href, id)
            .await
            .map_err(|p| p.status().into_response())?;
        return Ok(Status::NO_CONTENT.into_response());
    }
    let source = std::str::from_utf8(body).map_err(|_| error("<C:valid-address-data/>"))?;
    let card = Card::parse(source).ok_or_else(|| unreadable(source))?;
    let (status, result) = match expected {
        Some(id) => (
            Status::NO_CONTENT,
            books.replace(place, href, id, &card).await,
        ),
        None => (Status::CREATED, books.create(place, href, &card).await),
    };
    let id = match result {
        Ok(id) => id,
        Err(p) if p.status() == Status::CONFLICT => {
            let existing = books
                .href_for_uid(place, card.uid())
                .await
                .map_err(|p| p.status().into_response())?;
            let target = existing
                .as_deref()
                .filter(|name| is_name(name))
                .unwrap_or(href);
            return Err(conflict(folder, target));
        }
        Err(p) => return Err(p.status().into_response()),
    };
    if status == Status::CREATED && card.source().as_bytes() != body {
        Ok(Status::CREATED.into_response())
    } else {
        Ok((status, tag(id), ()).into_response())
    }
}

/// A PUT without a condition replaces or creates the card under the book and row locks.
async fn put_without_condition(
    books: &mut Books,
    folder: &Folder,
    href: &str,
    body: &[u8],
) -> Result<Response, Response> {
    let place = folder.place;
    let source = std::str::from_utf8(body).map_err(|_| error("<C:valid-address-data/>"))?;
    let mut card_source: Cow<'_, str> = if version(source) == Some("4.0") {
        match one_4_0(body) {
            Ok(ready) => ready.source,
            Err(_) => return Err(error("<C:valid-address-data/>")),
        }
    } else {
        Cow::Borrowed(source)
    };
    let current = books
        .lock_card(place, href)
        .await
        .map_err(|p| p.status().into_response())?;
    let known = match &current {
        Some(current) => Some(Cow::Borrowed(current.payload.as_str())),
        None => books
            .last_deleted(place, &card_source)
            .await
            .map_err(|p| p.status().into_response())?
            .map(Cow::Owned),
    };
    if known.is_some_and(|known| needs_backslash_repair(&known)) {
        card_source = Cow::Owned(repair_backslash_escapes(&card_source));
    }
    let card = Card::parse(&card_source).ok_or_else(|| unreadable(source))?;
    if let Some(current) = current {
        if same_lines(&current.payload, card.source()) {
            return if current.payload.as_bytes() == body {
                Ok((Status::NO_CONTENT, tag(current.etag), ()).into_response())
            } else {
                Ok(Status::NO_CONTENT.into_response())
            };
        }
        let result = books.replace_over(place, href, current, &card).await;
        return finish_put(books, folder, href, &card, body, Status::NO_CONTENT, result).await;
    }
    let result = books.create(place, href, &card).await;
    finish_put(books, folder, href, &card, body, Status::CREATED, result).await
}

/// Answers a PUT without a condition, with an `ETag` only when the stored text is the sent bytes.
async fn finish_put(
    books: &mut Books,
    folder: &Folder,
    href: &str,
    card: &Card<'_>,
    body: &[u8],
    status: Status,
    result: Result<Uuid, Problem>,
) -> Result<Response, Response> {
    let id = match result {
        Ok(id) => id,
        Err(p) if p.status() == Status::CONFLICT => {
            let existing = books
                .href_for_uid(folder.place, card.uid())
                .await
                .map_err(|p| p.status().into_response())?;
            let target = existing
                .as_deref()
                .filter(|name| is_name(name))
                .unwrap_or(href);
            return Err(conflict(folder, target));
        }
        Err(p) => return Err(p.status().into_response()),
    };
    if card.source().as_bytes() == body {
        Ok((status, tag(id), ()).into_response())
    } else {
        Ok(status.into_response())
    }
}

/// Stube writes a semicolon in text as `\;`, and Thunderbird sends that as `\\;` on every
/// edit. Only a card that has `\;` and no `\\;` where it is stored, or was when it was last
/// deleted, is repaired, so a real backslash before a semicolon is left alone. The separators
/// of structured values have no backslash.
fn needs_backslash_repair(stored: &str) -> bool {
    stored
        .match_indices('\\')
        .any(|(at, _)| after_folds(&stored[at + 1..]).starts_with(';'))
        && !stored
            .match_indices('\\')
            .any(|(at, _)| is_doubled(&stored[at..]))
}

/// Takes one backslash out of each `\\;`.
fn repair_backslash_escapes(source: &str) -> String {
    let mut repaired = String::with_capacity(source.len());
    let mut from = 0;
    for (at, _) in source.match_indices('\\') {
        if is_doubled(&source[at..]) {
            repaired.push_str(&source[from..at]);
            from = at + 1;
        }
    }
    repaired.push_str(&source[from..]);
    repaired
}

/// Whether the text starts with `\\;`, also when a long line is folded in between.
fn is_doubled(text: &str) -> bool {
    text.strip_prefix('\\')
        .and_then(|rest| after_folds(rest).strip_prefix('\\'))
        .is_some_and(|rest| after_folds(rest).starts_with(';'))
}

/// The text behind the line breaks of a folded line, if it starts with some.
fn after_folds(mut text: &str) -> &str {
    while let Some(rest) = ["\r\n ", "\r\n\t", "\n ", "\n\t"]
        .iter()
        .find_map(|fold| text.strip_prefix(fold))
    {
        text = rest;
    }
    text
}

mod discovery;
mod report;
