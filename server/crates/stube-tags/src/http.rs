//! `GET` and `POST /api/v1/tags`, `PATCH` and `DELETE /api/v1/tags/{id}`, `GET
//! /api/v1/tags/{id}/objects`, `GET` and `POST /api/v1/tag-assignments`.

use std::collections::HashMap;

use axum::Extension;
use axum::extract::{Path, Query, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse as _, Response as HttpResponse};
use axum::routing::{MethodRouter, delete, get, patch, post};
use stube_sdk::http::{HouseholdPrincipal, Json};
use stube_sdk::openapi::PartialSchema;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::route::IdempotencyMode;
use stube_sdk::{IdempotencyCompletion, ModuleCtx, Problem, RouteMeta, RouteSpec, StoredResponse};

use crate::items::{self, ApiHandle, TagAssignmentChange, TagAssignments, TaggedObject};
use crate::list::{self, ListQuery, TaggedItem, TaggedList};
use crate::service::{Colour, NewTag, Replay, Tag, TagChange, TagList, Tags};

const PATH: &str = "/tags";
const ONE: &str = "/tags/{id}";
const ON: &str = "/tag-assignments";
const LISTED: &str = "/tags/{id}/objects";

type Completion = Option<Extension<IdempotencyCompletion>>;

fn replay(completion: &Completion) -> Replay<'_> {
    Replay::Route(completion.as_ref().map(|Extension(completion)| completion))
}

async fn list(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<TagList>, Problem> {
    Ok(Json(Tags::open(&ctx, &principal).await?.list().await?))
}

async fn create(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Completion,
    Json(new): Json<NewTag>,
) -> Result<(StatusCode, Json<Tag>), Problem> {
    let tags = Tags::open(&ctx, &principal).await?;
    let tag = tags.create(new, replay(&completion)).await?;
    Ok((StatusCode::CREATED, Json(tag)))
}

async fn update(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    completion: Completion,
    Json(change): Json<TagChange>,
) -> Result<Json<Tag>, Problem> {
    let tags = Tags::open(&ctx, &principal).await?;
    Ok(Json(tags.update(&id, change, replay(&completion)).await?))
}

async fn remove(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    completion: Completion,
) -> Result<StatusCode, Problem> {
    let tags = Tags::open(&ctx, &principal).await?;
    tags.delete(&id, replay(&completion)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn objects_of(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    Query(query): Query<ListQuery>,
) -> Result<Json<TaggedList>, Problem> {
    Ok(Json(
        list::list(&ctx, &handle, &principal, &id, &query).await?,
    ))
}

async fn read_on(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<TagAssignments>, Problem> {
    let objects: Vec<String> = query
        .get("objects")
        .into_iter()
        .flat_map(|objects| objects.split(',').map(str::to_owned))
        .collect();
    Ok(Json(
        items::read(&ctx, &handle, &principal, &objects).await?,
    ))
}

async fn change_on(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    completion: Completion,
    stored: Option<Extension<StoredResponse>>,
    Json(change): Json<TagAssignmentChange>,
) -> Result<HttpResponse, Problem> {
    if let Some(Extension(stored)) = stored {
        // A refusal names no object, so it is repeated as it is.
        if stored.status != 200 {
            return refusal(stored);
        }
        let stored =
            serde_json::from_slice(&stored.body).map_err(|error| Problem::internal(&error))?;
        let answer = items::again(&handle, &principal, stored).await?;
        return Ok(Json(answer).into_response());
    }
    let replay = replay(&completion);
    let answer = items::change(&ctx, &handle, &principal, change, replay).await?;
    Ok(Json(answer).into_response())
}

fn refusal(stored: StoredResponse) -> Result<HttpResponse, Problem> {
    let mut refusal = HttpResponse::builder().status(stored.status);
    for (name, value) in stored.headers {
        refusal = refusal.header(name, value);
    }
    refusal
        .body(stored.body.into())
        .map_err(|error| Problem::internal(&error))
}

fn content(schema: &str) -> Content {
    Content::new(Some(RefOr::Ref(Ref::from_schema_name(schema))))
}

fn response(description: &str, media: &str, schema: &str) -> Response {
    let mut response = Response::new(description);
    let content = content(schema).into();
    response.content.insert(media.to_owned(), content);
    response
}

fn answer(description: &str, schema: &str) -> Response {
    response(description, "application/json", schema)
}

fn problem(description: &str) -> Response {
    response(description, "application/problem+json", "Problem")
}

fn body(schema: &str) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content
        .insert("application/json".to_owned(), content(schema).into());
    body
}

fn query(name: &str, kind: Type, required: Required, description: &str) -> Parameter {
    let mut query = Parameter::new(name);
    query.parameter_in = ParameterIn::Query;
    query.required = required;
    query.description = Some(description.to_owned());
    let schema = ObjectBuilder::new().schema_type(kind).build();
    query.schema = Some(Schema::Object(schema).into());
    query
}

fn id() -> Parameter {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description =
        Some("The tag's full ID, `stube:core:tag:<uuid>`; the UUID alone is not found".to_owned());
    let text = ObjectBuilder::new().schema_type(Type::String).build();
    id.schema = Some(Schema::Object(text).into());
    id
}

fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("TagColour", Colour::schema()),
        ("Tag", Tag::schema()),
        ("TagList", TagList::schema()),
        ("NewTag", NewTag::schema()),
        ("TagChange", TagChange::schema()),
        ("TaggedItem", TaggedItem::schema()),
        ("TaggedList", TaggedList::schema()),
        ("TaggedObject", TaggedObject::schema()),
        ("TagAssignments", TagAssignments::schema()),
        ("TagAssignmentChange", TagAssignmentChange::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

fn operation(name: &str) -> OperationBuilder {
    OperationBuilder::new().operation_id(Some(name)).tag("tags")
}

fn route(
    method: Method,
    path: &'static str,
    handler: MethodRouter<ModuleCtx>,
    operation: OperationBuilder,
) -> RouteSpec {
    let meta = RouteMeta::rest(&method);
    RouteSpec::new(1, method, path, handler, operation.build())
        .with_meta(meta)
        .with_components(components())
}

/// The routes for the tags themselves.
pub(crate) fn tags() -> [RouteSpec; 4] {
    let changes = |name: &str| {
        operation(name)
            .parameter(id())
            .response("403", problem("The caller may not change this tag"))
            .response("404", problem("No tag with this ID exists for the caller"))
    };
    let invalid = || problem("The name or the colour is not valid");
    let taken = || problem("The caller or the household has a tag with this name");
    [
        route(
            Method::GET,
            PATH,
            get(list),
            operation("listTags").response("200", answer("The tags", "TagList")),
        ),
        route(
            Method::POST,
            PATH,
            post(create),
            operation("createTag")
                .request_body(Some(body("NewTag")))
                .response("201", answer("The new tag", "Tag"))
                .response("400", invalid())
                .response("403", problem("A guest makes private tags only"))
                .response("409", taken())
                .response("507", problem("There are 200 tags of this kind")),
        ),
        route(
            Method::PATCH,
            ONE,
            patch(update),
            changes("updateTag")
                .request_body(Some(body("TagChange")))
                .response("200", answer("The changed tag", "Tag"))
                .response("400", invalid())
                .response("409", taken()),
        ),
        route(
            Method::DELETE,
            ONE,
            delete(remove),
            changes("deleteTag").response("204", Response::new("The tag is gone")),
        ),
    ]
}

/// The routes for what has a tag.
pub(crate) fn items(handle: &ApiHandle) -> [RouteSpec; 3] {
    [
        route(
            Method::GET,
            LISTED,
            get(objects_of).layer(Extension(handle.clone())),
            operation("listTagged")
                .parameter(id())
                .parameter(query(
                    "type",
                    Type::String,
                    Required::False,
                    "Only objects of this type, such as files/file",
                ))
                .parameter(query(
                    "cursor",
                    Type::String,
                    Required::False,
                    "The next_cursor of the page before",
                ))
                .parameter(query(
                    "limit",
                    Type::Integer,
                    Required::False,
                    "The length of the page, 1 to 200; 50 without it",
                ))
                .response(
                    "200",
                    answer(
                        "What has the tag, without what the caller cannot open",
                        "TaggedList",
                    ),
                )
                .response("400", problem("The type or the cursor is not valid"))
                .response("404", problem("The tag does not exist for the caller")),
        ),
        route(
            Method::GET,
            ON,
            get(read_on).layer(Extension(handle.clone())),
            operation("readTagAssignments")
                .parameter(query(
                    "objects",
                    Type::String,
                    Required::True,
                    "1 to 100 global IDs of any kind, with commas between",
                ))
                .response("200", answer("The tags on each object", "TagAssignments"))
                .response("400", problem("Not 1 to 100 global IDs")),
        ),
        route(
            Method::POST,
            ON,
            post(change_on).layer(Extension(handle.clone())),
            operation("changeTagAssignments")
                .request_body(Some(body("TagAssignmentChange")))
                .response(
                    "200",
                    answer("The tags on each object now", "TagAssignments"),
                )
                .response("400", problem("The objects or tags are not valid"))
                .response("403", problem("A guest uses private tags only"))
                .response("404", problem("A tag does not exist for the caller"))
                .response("507", problem("The caller has 5,000 items under one tag")),
        )
        // A retry may come after the caller lost an object, so the route looks again.
        .with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    ]
}
