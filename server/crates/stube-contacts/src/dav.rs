//! Conditional transfers at the native address book endpoint.

use crate::{Books, Card, MAX_CARD_BYTES, Place};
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
use stube_sdk::{ETag, IfMatch, IfNoneMatch, ModuleCtx, Principal, ProtocolSpec};
use uuid::Uuid;

const BOOK: &str = "/dav/contacts/household/";
const VCARD: &str = "text/vcard; charset=utf-8";

pub(super) fn routes() -> Vec<ProtocolSpec> {
    vec![
        ProtocolSpec::new("/dav/contacts/", any(handle)),
        ProtocolSpec::new("/dav/contacts/{*path}", any(handle)),
    ]
}

fn resource(path: &str) -> Option<&str> {
    let name = path.strip_prefix(BOOK)?;
    (name.len() <= 255
        && !matches!(name, "" | "." | "..")
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c)))
    .then_some(name)
}

fn error(element: &str) -> Response {
    (Status::FORBIDDEN,[(CONTENT_TYPE,"application/xml; charset=utf-8")],
        format!(r#"<D:error xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav">{element}</D:error>"#)).into_response()
}

fn conflict(href: &str) -> Response {
    error(&format!(
        "<C:no-uid-conflict><D:href>{BOOK}{href}</D:href></C:no-uid-conflict>"
    ))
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
    let place = match books.shared() {
        Ok(place) => place,
        Err(p) => return p.status().into_response(),
    };
    // The conditions of a PUT and its conflicts tell which contacts exist.
    if request.method == Method::PUT
        && let Err(p) = books.readable()
    {
        return p.status().into_response();
    }
    let result = match request.method.as_str() {
        "OPTIONS" => Ok(discovery::options()),
        "REPORT" if request.uri.path() == BOOK => report::multiget(&mut books, place, &bytes).await,
        "PROPFIND" => discovery::find(&mut books, place, &request, &bytes).await,
        _ => transfer(&mut books, place, &request, &bytes).await,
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
    place: Place,
    req: &Request,
    body: &[u8],
) -> Result<Response, Response> {
    let href = resource(req.uri.path()).ok_or_else(|| Status::NOT_FOUND.into_response())?;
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
    let create = req.method == Method::PUT
        && req.headers.get(IF_NONE_MATCH).is_some_and(|v| v == "*")
        && !req.headers.contains_key(IF_MATCH);
    let expected = if create {
        if current.is_some() {
            return Err(Status::PRECONDITION_FAILED.into_response());
        }
        None
    } else {
        if req.headers.get(IF_MATCH).and_then(ETag::parse).is_none()
            || req.headers.get_all(IF_MATCH).iter().count() != 1
            || req.headers.contains_key(IF_NONE_MATCH)
        {
            return Err(Status::PRECONDITION_REQUIRED.into_response());
        }
        let (id, _) = current.ok_or_else(|| Status::PRECONDITION_FAILED.into_response())?;
        req.matching
            .check(&tag(id))
            .map_err(|p| p.status().into_response())?;
        Some(id)
    };
    if req.method == Method::DELETE
        && let Some(id) = expected
    {
        books
            .delete(place, href, id)
            .await
            .map_err(|p| p.status().into_response())?;
        return Ok(Status::NO_CONTENT.into_response());
    }
    let card = std::str::from_utf8(body)
        .ok()
        .and_then(Card::parse)
        .ok_or_else(|| error("<C:valid-address-data/>"))?;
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
                .filter(|name| resource(&format!("{BOOK}{name}")).is_some())
                .unwrap_or(href);
            return Err(conflict(target));
        }
        Err(p) => return Err(p.status().into_response()),
    };
    Ok((status, tag(id), ()).into_response())
}
mod discovery;
mod report;
