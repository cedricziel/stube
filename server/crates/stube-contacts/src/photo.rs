//! `GET /cards/{name}/photo`: the picture inside a contact, for a screen.
//!
//! Only a picture that the card itself holds is served, named by its first bytes. A picture
//! that is only an address is never fetched, because that would tell its server who looks at
//! whom.
//!
//! MCP parity exemption: a picture for a screen says nothing to an agent, which reads
//! `has_photo` with `contacts_get_card`. `ParityExemption` names a tool without a route, so
//! it cannot record this.
use crate::{
    Books, Card,
    api::missing,
    books,
    details::{self, In},
};
use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::get,
};
use http::{
    HeaderName, HeaderValue, Method,
    header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE},
};
use stube_sdk::{
    CoreProblem, ETag, ModuleCtx, Problem, RouteSpec,
    conditional::{IfNoneMatch, IfNoneMatchFailed},
    http::HouseholdPrincipal,
    openapi::openapi::{Content, Response as ApiResponse, path::OperationBuilder},
};

const PATH: &str = "/cards/{name}/photo";

/// Keeps a stored picture from running in the origin of the shell, and asks again on every
/// use so that a cache shows nothing to someone who lost access.
const HEADERS: [(HeaderName, &str); 4] = [
    (HeaderName::from_static("x-content-type-options"), "nosniff"),
    (CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'"),
    (
        HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    ),
    (CACHE_CONTROL, "private, no-cache"),
];

/// Why there is no new picture to send.
enum Refused {
    Problem(Problem),
    Unchanged(IfNoneMatchFailed),
}

impl From<Problem> for Refused {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        match self {
            Self::Problem(problem) => problem.into_response(),
            Self::Unchanged(answer) => answer.into_response(),
        }
    }
}

async fn show(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(name): Path<String>,
    In { book }: In,
    known: IfNoneMatch,
) -> Result<Response, Refused> {
    let mut books = Books::open(&ctx, &p, false).await?;
    let place = books.asked(book.as_deref())?;
    let (revision, source) = books.get(place, &name).await?.ok_or_else(missing)?;
    books.commit().await?;
    let etag =
        ETag::new(revision.to_string()).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    known.check(&etag).map_err(Refused::Unchanged)?;
    let card = Card::parse(&source).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let photo = card.photo().ok_or_else(missing)?;
    let mut answer = (etag, photo.bytes).into_response();
    let headers = answer.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(photo.media_type));
    for (name, value) in HEADERS {
        headers.insert(name, HeaderValue::from_static(value));
    }
    Ok(answer)
}

pub(super) fn route() -> RouteSpec {
    let mut picture = ApiResponse::new("The picture that the contact holds");
    for kind in ["image/jpeg", "image/png", "image/gif", "image/webp"] {
        picture
            .content
            .insert(kind.into(), Content::default().into());
    }
    let operation = OperationBuilder::new()
        .operation_id(Some("getContactPhoto"))
        .tag("contacts")
        .description(Some(
            "The JPEG, PNG, GIF or WebP picture inside the contact. A picture that the contact names by its address is not fetched and answers 404.",
        ))
        .parameter(details::name())
        .parameter(books::parameter())
        .response("200", picture)
        .response(
            "304",
            ApiResponse::new("The contact has not changed since `If-None-Match`"),
        )
        .build();
    RouteSpec::new(1, Method::GET, PATH, get(show), operation)
}
