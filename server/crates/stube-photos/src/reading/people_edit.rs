//! Changes that members make to people (photo-intelligence design D12).

use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use axum::routing::patch;
use axum::{Extension, Json};
use bytes::Bytes;
use serde::Serialize;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::route::{IdempotencyMode, RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ETag, FieldError, IdempotencyCompletion, IfMatch, ModuleCtx, Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::{self, UPDATED};
use super::people_api::{PhotosPerson, TOO_LARGE, faces_are_on, find, gate, id_parameter};
use super::people_search;
use crate::album_edit::precondition_required;
use crate::albums_rest::with_etag;
use crate::http::{json_response, problem_response, string_schema};
use crate::intelligence::PhotosStore;

const MAX_NAME: usize = 100;
pub(super) const NAME_FAULT: &str = "a name is 1 to 100 characters in one line";

/// What to change about a person (RFC 7396); what is left out stays as it is.
#[derive(Debug, Default, PartialEq, Eq, ToSchema)]
pub(super) struct PhotosUpdatePerson {
    /// 1 to 100 characters, trimmed; `null` takes the name away.
    #[schema(value_type = Option<String>)]
    name: Option<NewName>,
    /// Leaves them out of the list. Their faces are still recognised, so that they do not come
    /// back as somebody new.
    #[schema(nullable = false)]
    hidden: Option<bool>,
}

#[derive(Debug, PartialEq, Eq)]
enum NewName {
    Set(String),
    Clear,
}

impl PhotosUpdatePerson {
    pub(super) fn parse(body: &[u8]) -> Result<Self, Problem> {
        let fields: BTreeMap<String, serde_json::Value> = serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        let mut update = Self::default();
        let mut faults = Vec::new();
        for (field, value) in fields {
            match (field.as_str(), value) {
                ("name", serde_json::Value::Null) => update.name = Some(NewName::Clear),
                ("name", serde_json::Value::String(name)) => match trimmed(&name) {
                    Some(name) => update.name = Some(NewName::Set(name)),
                    None => faults.push(FieldError::new("/name", NAME_FAULT)),
                },
                ("name", _) => faults.push(FieldError::new("/name", "must be a string or null")),
                ("hidden", serde_json::Value::Bool(hidden)) => update.hidden = Some(hidden),
                ("hidden", _) => faults.push(FieldError::new("/hidden", "must be true or false")),
                _ => faults.push(FieldError::new(
                    format!("/{}", crate::state::escape(&field)),
                    "not a field an update can change",
                )),
            }
        }
        if faults.is_empty() && update == Self::default() {
            faults.push(FieldError::new(
                "",
                "name at least one of `name` and `hidden`",
            ));
        }
        if faults.is_empty() {
            Ok(update)
        } else {
            Err(Problem::validation(faults))
        }
    }
}

/// `name` as it is stored, or `None` when it cannot be one.
pub(super) fn trimmed(name: &str) -> Option<String> {
    let name = name.trim();
    let fits = name.chars().any(is_visible)
        && name.chars().count() <= MAX_NAME
        && !name.chars().any(breaks_line);
    fits.then(|| name.to_owned())
}

/// Whether `c` ends the line, or turns the text around it.
fn breaks_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Whether `c` leaves something to see. A name may hold some that do not: Persian names and
/// joined emoji need them.
fn is_visible(c: char) -> bool {
    !c.is_whitespace()
        && !matches!(
            c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{206f}'
                | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

pub(super) fn faces_disabled() -> Problem {
    Problem::module(
        crate::MODULE_ID,
        "faces-disabled",
        StatusCode::CONFLICT,
        "Face recognition is off",
    )
    .not_replayable()
}

/// Changes a person whom the caller sees. `precondition` judges the revision that the change
/// replaces, after it is known that the caller may change it.
pub(super) async fn update(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
    precondition: impl FnOnce(i64) -> Result<(), Problem>,
    update: PhotosUpdatePerson,
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosPerson, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "edit").await?;
    if !is_on {
        return Err(faces_disabled());
    }
    // Locked before they are read: whoever deletes their last photo meanwhile waits, or is
    // seen here.
    sqlx::query("SELECT FROM m_photos.ml_persons WHERE household_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.household())
        .bind(person)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let (mut row, _) = find(store, &mut tx, principal, is_on, person).await?;
    let (name, hidden) = (row.name.clone(), row.hidden);
    precondition(row.revision)?;
    row.name = match update.name {
        Some(NewName::Set(new)) => Some(new),
        Some(NewName::Clear) => None,
        None => name.clone(),
    };
    row.hidden = update.hidden.unwrap_or(hidden);
    if (&row.name, row.hidden) != (&name, hidden) {
        row.revision = sqlx::query_scalar(
            "UPDATE m_photos.ml_persons SET name = $3, hidden = $4, updated_at = now(), \
               revision = core.next_version(revision) \
             WHERE household_id = $1 AND id = $2 RETURNING revision",
        )
        .bind(tx.household())
        .bind(person)
        .bind(&row.name)
        .bind(row.hidden)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let data = people::state(row.revision, row.hidden);
        people::publish(ctx, &mut tx, UPDATED, person, &data).await?;
        people_search::follow(ctx, &mut tx, &[person]).await?;
    }
    let person = row.into_person()?;
    if let Some(completion) = completion {
        completion.complete(tx.conn(), &stored(&person)?).await?;
    }
    tx.commit().await?;
    Ok(person)
}

/// `person` as the caller sees them now, or the refusal of one who may not change them any more,
/// before an earlier answer is given again.
pub(super) async fn still_theirs(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
) -> Result<PhotosPerson, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "edit").await?;
    if !is_on {
        return Err(faces_disabled());
    }
    let (row, _) = find(store, &mut tx, principal, is_on, person).await?;
    tx.commit().await?;
    row.into_person()
}

pub(super) fn stored(person: &PhotosPerson) -> Result<StoredResponse, Problem> {
    let body = serde_json::to_vec(person).map_err(|error| Problem::internal(&error))?;
    Ok(StoredResponse {
        status: StatusCode::OK.as_u16(),
        headers: vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("etag".to_owned(), format!("\"{}\"", person.revision)),
        ],
        body: body.into(),
    })
}

/// `answer` as the routes write it: `to_value` would widen a box's 0.4 to 0.4000000059604645.
pub(super) fn as_json<T: Serialize>(answer: &T) -> Result<serde_json::Value, Problem> {
    serde_json::to_vec(answer)
        .and_then(|json| serde_json::from_slice(&json))
        .map_err(|error| Problem::internal(&error))
}

/// The stored answer, marked so that the gateway says it is an earlier one. When it is a person,
/// the cover is that of `now`: the caller may not see the photo of the earlier one any more.
pub(super) fn again(
    stored: StoredResponse,
    now: Option<&PhotosPerson>,
) -> Result<Response, Problem> {
    let mut body = stored.body.to_vec();
    if let Some(now) = now
        && stored.status < 300
    {
        let mut person: serde_json::Value =
            serde_json::from_slice(&body).map_err(|error| Problem::internal(&error))?;
        person["cover"] = as_json(&now.cover)?;
        body = serde_json::to_vec(&person).map_err(|error| Problem::internal(&error))?;
    }
    let mut response = Response::builder().status(stored.status);
    for (name, value) in &stored.headers {
        response = response.header(name, value);
    }
    let mut response = response
        .body(Body::from(body))
        .map_err(|error| Problem::internal(&error))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

pub(super) fn routes(store: &PhotosStore) -> Vec<RouteSpec> {
    let store = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        completion: Option<Extension<IdempotencyCompletion>>,
                        replay: Option<Extension<StoredResponse>>,
                        Path(id): Path<Uuid>,
                        headers: HeaderMap,
                        if_match: IfMatch,
                        body: Bytes| {
        let store = store.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            if let Some(Extension(stored)) = replay {
                let now = still_theirs(&store, &scope, &principal, id).await?;
                return again(stored, Some(&now));
            }
            let change = PhotosUpdatePerson::parse(&body)?;
            let completion = completion.map(|Extension(completion)| completion);
            let precondition = |revision: i64| {
                if !headers.contains_key(header::IF_MATCH) {
                    return Err(precondition_required());
                }
                if_match.check(&tag(revision)?)
            };
            let completion = completion.as_ref();
            let person = update(
                &store,
                &scope,
                &principal,
                id,
                precondition,
                change,
                completion,
            )
            .await?;
            Ok::<_, Problem>((tag(person.revision)?, Json(person)).into_response())
        }
    };
    let mut components = Components::new();
    components.schemas.insert(
        "PhotosUpdatePerson".to_owned(),
        PhotosUpdatePerson::schema(),
    );
    vec![
        RouteSpec::new(
            1,
            Method::PATCH,
            "/persons/{id}",
            patch(handler),
            update_operation(),
        )
        .with_components(components)
        .with_meta(
            RouteMeta::rest(&Method::PATCH)
                .with_scope(ScopeLevel::Write)
                .with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    ]
}

/// The `ETag` of a person at `revision`.
pub(super) fn tag(revision: i64) -> Result<ETag, Problem> {
    let revision = u64::try_from(revision).map_err(|error| Problem::internal(&error))?;
    Ok(ETag::strong(revision))
}

pub(super) fn json_body(schema: &str) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    let content = Content::new(Some(RefOr::Ref(Ref::from_schema_name(schema))));
    body.content
        .insert("application/json".to_owned(), content.into());
    body
}

fn update_operation() -> Operation {
    let mut if_match = Parameter::new("If-Match");
    if_match.parameter_in = ParameterIn::Header;
    if_match.required = Required::True;
    if_match.description = Some("The `ETag` of the person as last read; `*` takes any".to_owned());
    if_match.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("updatePerson"))
        .tag("photos")
        .description(Some(
            "Names or hides a person for the whole household, and answers them with the new \
             `ETag`. A request that changes nothing answers them as they are.",
        ))
        .parameter(id_parameter("The local UUID of the person"))
        .parameter(if_match)
        .request_body(Some(json_body("PhotosUpdatePerson")))
        .response(
            "200",
            with_etag(json_response("The person", "PhotosPerson")),
        )
        .response(
            "400",
            problem_response("`validation`: the pointer names the field"),
        )
        .response("403", problem_response("`forbidden`: guests change nobody"))
        .response(
            "404",
            problem_response("`not-found`: the caller sees no such person"),
        )
        .response(
            "409",
            problem_response("`faces-disabled`: faces are not recognised in this household"),
        )
        .response(
            "412",
            problem_response("`precondition-failed`: somebody has changed the person"),
        )
        .response(
            "428",
            problem_response("`precondition-required`: `If-Match` is missing"),
        )
        .response("503", problem_response(TOO_LARGE))
        .build()
}
