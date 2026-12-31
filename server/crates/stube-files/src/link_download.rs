//! Downloads a share link's guest starts with a form post, which the browser saves
//! itself (client-architecture D27). Each runs the handler's checks of the `GET` it
//! mirrors; the gateway takes the token from the body and answers every refusal with a page.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::post;
use http::header::ACCEPT_RANGES;
use http::{HeaderMap, Method};
use stube_sdk::conditional::{IfMatch, IfNoneMatch};
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::openapi::openapi::request_body::RequestBodyBuilder;
use stube_sdk::openapi::openapi::{
    Content, ObjectBuilder, Required, ResponseBuilder, ResponsesBuilder, Schema, Type,
};
use stube_sdk::{ModuleCtx, Principal, Problem, RouteMeta, RouteSpec};
use uuid::Uuid;

use crate::archive::archive_route;
use crate::download::{DownloadQuery, download};

async fn file_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
    if_match: IfMatch,
    if_none_match: IfNoneMatch,
) -> Result<Response<Body>, Problem> {
    let query = DownloadQuery::default();
    // A form download is the whole file: a `206` would be refused as not being it, so no
    // `Range` is read and none is offered.
    let whole = HeaderMap::new();
    let mut response = download(
        &ctx,
        &principal,
        id,
        &query,
        &whole,
        &if_match,
        &if_none_match,
    )
    .await?;
    response.headers_mut().remove(ACCEPT_RANGES);
    Ok(response)
}

/// The two routes, beside the `GET` of each download.
pub(crate) fn routes() -> Vec<RouteSpec> {
    [
        (
            "/files/{id}/link-download",
            post(file_route),
            operation("downloadFileByForm", "The file"),
        ),
        (
            "/folders/{id}/link-download",
            post(archive_route),
            operation("downloadFolderByForm", "The folder as a ZIP archive"),
        ),
    ]
    .into_iter()
    .map(|(path, handler, operation)| {
        RouteSpec::new(1, Method::POST, path, handler, operation)
            .with_meta(RouteMeta::link_download())
    })
    .collect()
}

fn operation(id: &str, what: &str) -> Operation {
    let token = ObjectBuilder::new().schema_type(Type::String);
    let form = ObjectBuilder::new()
        .schema_type(Type::Object)
        .property("access_token", token)
        .required("access_token");
    let body = RequestBodyBuilder::new()
        .description(Some("The access token of a share link; no header is read."))
        .content(
            "application/x-www-form-urlencoded",
            Content::new(Some(Schema::Object(form.build()))),
        )
        .required(Some(Required::True))
        .build();
    let saved = ResponseBuilder::new().description(format!("{what}, as an attachment"));
    let refused =
        ResponseBuilder::new().description("Posted from another site. The answer is empty.");
    let page = ResponseBuilder::new()
        .description("Refused. A page in the browser's language says why.")
        .content("text/html", Content::new(None::<Schema>));
    OperationBuilder::new()
        .operation_id(Some(id))
        .tag("files")
        .description(Some(
            "For a share link's guest page: a form post whose answer the browser saves.",
        ))
        .request_body(Some(body))
        .responses(
            ResponsesBuilder::new()
                .response("200", saved.build())
                .response("204", refused.build())
                .response("default", page.build())
                .build(),
        )
        .build()
}
