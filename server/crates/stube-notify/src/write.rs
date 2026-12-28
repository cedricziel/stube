//! `POST /api/v1/notifications/read` and `DELETE /api/v1/notifications/{id}`: both act
//! only on what the list would show the same token.

use std::collections::BTreeSet;

use axum::Extension;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::routing::{delete, post};
use serde::{Deserialize, Serialize};
use stube_sdk::http::{HouseholdPrincipal, Json};
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta,
    RouteSpec, ScopeLevel, StoredResponse,
};
use uuid::Uuid;

use crate::http::{Answer, ApiHandle, Inbox, Replay, Seen, walk};

/// The most ids one request may name.
const MAX_IDS: usize = 100;
/// What a notification's id starts with.
const PREFIX: &str = "stube:core:notification:";

/// Which notifications to mark read: exactly one of the three.
#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRead {
    /// These, at most 100. One the caller cannot see is skipped.
    #[schema(max_items = 100)]
    pub ids: Option<Vec<String>>,
    /// This one and every older one.
    pub before: Option<String>,
    /// Every one; only `true` is a choice.
    pub all: Option<bool>,
}

/// What marking read did.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct MarkedRead {
    /// How many went from unread to read.
    pub updated: u64,
    /// Unread notifications of every category, at most 100; 100 means 100 or more.
    pub unread_count: u32,
}

enum Selector {
    Ids(Vec<Uuid>),
    Before(Uuid),
    All,
}

impl MarkRead {
    fn selector(&self) -> Result<Selector, Problem> {
        let refused = |pointer: &str, why: &str| {
            Problem::validation([FieldError::new(pointer.to_owned(), why.to_owned())])
        };
        let id = |pointer: &str, text: &str| {
            parse_id(text).ok_or_else(|| refused(pointer, "is not a notification id"))
        };
        match (&self.ids, &self.before, self.all) {
            (Some(ids), None, None) => {
                if ids.len() > MAX_IDS {
                    return Err(refused("/ids", "names more than 100"));
                }
                ids.iter()
                    .map(|text| id("/ids", text))
                    .collect::<Result<_, _>>()
                    .map(Selector::Ids)
            }
            (None, Some(before), None) => id("/before", before).map(Selector::Before),
            (None, None, Some(true)) => Ok(Selector::All),
            _ => Err(refused(
                "",
                "give exactly one of `ids`, `before` or `all: true`",
            )),
        }
    }
}

fn parse_id(text: &str) -> Option<Uuid> {
    text.strip_prefix(PREFIX)?.parse().ok()
}

/// Marks read what `request` selects among the notifications the caller can see. With
/// `completion`, the replay record of the answer commits together with the change.
///
/// # Errors
///
/// As [`crate::http::list`], and `validation` unless exactly one selector is given.
pub async fn mark_read(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    request: &MarkRead,
    completion: Option<&IdempotencyCompletion>,
) -> Result<MarkedRead, Problem> {
    let api = handle.get()?;
    let inbox = Inbox::open(ctx, principal).await?;
    let selector = request.selector()?;
    let mut seen = Seen::new(api.subjects.as_ref(), principal);
    let rows = match selector {
        Selector::Ids(ids) => inbox.named(&ids).await?,
        Selector::Before(id) => {
            let mut rows = inbox.named(&[id]).await?;
            seen.ask(&rows).await?;
            // One the caller cannot see says nothing about what is older than it.
            if rows.iter().any(|row| seen.visible(row)) {
                rows.extend(unread_after(&inbox, &mut seen, Some(id)).await?);
            }
            rows
        }
        Selector::All => unread_after(&inbox, &mut seen, None).await?,
    };
    seen.ask(&rows).await?;
    let ids: BTreeSet<Uuid> = rows
        .iter()
        .filter(|row| seen.visible(*row))
        .map(|(id, _)| *id)
        .collect();
    // Counted before the change, so that the whole answer can commit with it.
    let unread_count = inbox.unread_count_without(&mut seen, &ids).await?;
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let replay: Option<Replay<'_>> = completion.map(|completion| {
        let answer: Answer<'_> = Box::new(move |updated| {
            let marked = MarkedRead {
                updated,
                unread_count,
            };
            let body = serde_json::to_vec(&marked).map_err(|error| Problem::internal(&error))?;
            Ok(Some(StoredResponse {
                status: StatusCode::OK.as_u16(),
                headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                body: body.into(),
            }))
        });
        (completion, answer)
    });
    Ok(MarkedRead {
        updated: inbox.stamp("read_at", &ids, replay).await?,
        unread_count,
    })
}

/// Every visible unread notification older than `after`.
async fn unread_after(
    inbox: &Inbox<'_>,
    seen: &mut Seen<'_>,
    after: Option<Uuid>,
) -> Result<Vec<(Uuid, Option<String>)>, Problem> {
    walk(seen, usize::MAX, after, |after| {
        Box::pin(inbox.rows("id, subject", true, None, after))
    })
    .await
}

/// Takes one notification out of the caller's inbox. It is kept, unseen, so its event
/// does not deliver it again. `completion` as for [`mark_read`].
///
/// # Errors
///
/// `not-found` for any id the caller's list would not show, and otherwise as
/// [`crate::http::list`].
pub async fn dismiss(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    id: &str,
    completion: Option<&IdempotencyCompletion>,
) -> Result<(), Problem> {
    let api = handle.get()?;
    let inbox = Inbox::open(ctx, principal).await?;
    let not_found = || Problem::core(CoreProblem::NotFound);
    let id = parse_id(id).ok_or_else(not_found)?;
    let rows = inbox.named(&[id]).await?;
    let mut seen = Seen::new(api.subjects.as_ref(), principal);
    seen.ask(&rows).await?;
    if !rows.iter().any(|row| seen.visible(row)) {
        return Err(not_found());
    }
    let replay: Option<Replay<'_>> = completion.map(|completion| {
        let answer: Answer<'_> = Box::new(|dismissed: u64| {
            Ok((dismissed > 0).then(|| StoredResponse {
                status: StatusCode::NO_CONTENT.as_u16(),
                headers: Vec::new(),
                body: Vec::new().into(),
            }))
        });
        (completion, answer)
    });
    if inbox.stamp("dismissed_at", &[id], replay).await? == 0 {
        return Err(not_found());
    }
    Ok(())
}

async fn mark_read_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Json(request): Json<MarkRead>,
) -> Result<axum::Json<MarkedRead>, Problem> {
    let completion = completion.as_ref().map(|Extension(completion)| completion);
    let marked = mark_read(&ctx, &handle, &principal, &request, completion).await?;
    Ok(axum::Json(marked))
}

async fn dismiss_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let completion = completion.as_ref().map(|Extension(completion)| completion);
    dismiss(&ctx, &handle, &principal, &id, completion).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn meta(method: &Method) -> RouteMeta {
    RouteMeta::rest(method)
        .with_scope(ScopeLevel::Write)
        .with_extra_scope("core:write")
}

/// The routes that change the inbox. Neither has an MCP tool yet: design D13 leaves
/// marking read and dismissal to a later slice.
pub(crate) fn routes(handle: &ApiHandle) -> [RouteSpec; 2] {
    let json = |name: &str| Content::new(Some(RefOr::Ref(Ref::from_schema_name(name))));
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content
        .insert("application/json".to_owned(), json("MarkRead").into());
    let mut marked = Response::new("How many were marked");
    marked
        .content
        .insert("application/json".to_owned(), json("MarkedRead").into());
    let mark = OperationBuilder::new()
        .operation_id(Some("markNotificationsRead"))
        .tag("notifications")
        .request_body(Some(body))
        .response("200", marked)
        .response(
            "400",
            crate::http::problem_response("Not exactly one selector, or not an id"),
        )
        .build();
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some(format!(
        "The notification's full ID, `{PREFIX}<uuid>`; the UUID alone is not found"
    ));
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    let dismissal = OperationBuilder::new()
        .operation_id(Some("dismissNotification"))
        .tag("notifications")
        .parameter(id)
        .response("204", Response::new("The notification is out of the inbox"))
        .build();
    let mut components = Components::new();
    for (name, schema) in [
        ("MarkRead", <MarkRead as utoipa::PartialSchema>::schema()),
        (
            "MarkedRead",
            <MarkedRead as utoipa::PartialSchema>::schema(),
        ),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    [
        RouteSpec::new(
            1,
            Method::POST,
            "/notifications/read",
            post(mark_read_route).layer(Extension(handle.clone())),
            mark,
        )
        .with_meta(meta(&Method::POST))
        .with_components(components),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/notifications/{id}",
            delete(dismiss_route).layer(Extension(handle.clone())),
            dismissal,
        )
        .with_meta(meta(&Method::DELETE)),
    ]
}
