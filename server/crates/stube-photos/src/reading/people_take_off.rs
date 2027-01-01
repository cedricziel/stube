//! Says that photos do not show a person after all: every copy of each that the caller sees, in
//! one step (photo-intelligence design D11 and D12).

use std::collections::{BTreeSet, HashMap};

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse as _;
use axum::routing::post;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::route::{IdempotencyMode, RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use super::people;
use super::people_api::{distinct, faces_are_on, gate, global, id_parameter};
use super::people_correct::{hold, hold_people, refusals, take};
use super::people_edit::{again, faces_disabled, json_body};
use crate::http::json_response;
use crate::intelligence::PhotosStore;

const MAX_PHOTOS: usize = 500;
/// How often it starts again because the person got a face in these photos meanwhile.
const ATTEMPTS: u32 = 5;

/// Which photos do not show a person.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PhotosTakeOffPerson {
    /// The global ids, `stube:photos:asset:<uuid>`, of 1 to 500 photos.
    #[schema(min_items = 1, max_items = 500)]
    assets: Vec<String>,
}

impl PhotosTakeOffPerson {
    pub(super) fn parse(body: &[u8]) -> Result<Vec<Uuid>, Problem> {
        let body: Self = serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        distinct(&body.assets, "assets", "asset", MAX_PHOTOS)
    }
}

/// The photos that showed the person until now.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosTakenOffPerson {
    /// Those of the named photos that are changed, by their global ids. Any other did not show
    /// the person, or the caller does not see it.
    assets: Vec<String>,
}

/// The faces of `person` in `photos`.
async fn faces_of(
    tx: &mut HouseholdTx,
    person: Uuid,
    photos: &[Uuid],
) -> Result<Vec<Uuid>, Problem> {
    sqlx::query_scalar(
        "SELECT id FROM m_photos.ml_faces \
         WHERE household_id = $1 AND person_id = $2 AND asset_id = ANY($3)",
    )
    .bind(tx.household())
    .bind(person)
    .bind(photos)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Takes the faces of `person` in the photos `named` away, for good. A photo stands for all its
/// copies that the caller sees; of one that only others see, nothing is said.
pub(super) async fn take_off(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
    named: &[Uuid],
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosTakenOffPerson, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    for _ in 0..ATTEMPTS {
        let mut tx = ctx.begin(scope).await?;
        gate(ctx, &mut tx, principal, "edit").await?;
        if !is_on {
            return Err(faces_disabled());
        }
        let (_, seen) = store.seen(&mut tx, principal).await?;
        let first = faces_of(&mut tx, person, &seen.copies_of(named)).await?;
        let held = hold(&mut tx, &first).await?;
        let before = hold_people(&mut tx, &[person]).await?;
        // Read again: what the caller sees, what is a copy of what, and whose the faces are may
        // have changed while this waited. Nobody gets a face while they are locked.
        let (_, seen) = store.seen(&mut tx, principal).await?;
        let faces = faces_of(&mut tx, person, &seen.copies_of(named)).await?;
        let photos: HashMap<Uuid, Uuid> =
            held.iter().map(|face| (face.id, face.asset_id)).collect();
        // One that joined is locked from the start of the next attempt, in the order of D11.
        let Some(photos) = faces
            .iter()
            .map(|face| photos.get(face).map(|photo| seen.shown_of(*photo)))
            .collect::<Option<BTreeSet<Uuid>>>()
        else {
            continue;
        };
        let Some((_, revision, hidden)) = before.get(&person) else {
            return Err(Problem::core(CoreProblem::NotFound));
        };
        people::all_seen(&mut tx, &seen.seen().0, &[person]).await?;
        if !faces.is_empty() {
            take(&mut tx, &faces, person).await?;
            people::lost_faces(ctx, &mut tx, person, (*revision, *hidden)).await?;
        }
        let changed = named
            .iter()
            .filter(|id| photos.contains(&seen.shown_of(**id)))
            .map(|id| global("asset", *id));
        let answer = PhotosTakenOffPerson {
            assets: changed.collect::<Result<_, _>>()?,
        };
        if let Some(completion) = completion {
            completion.complete(tx.conn(), &stored(&answer)?).await?;
        }
        tx.commit().await?;
        return Ok(answer);
    }
    Err(Problem::core(CoreProblem::Conflict).not_replayable())
}

fn stored(answer: &PhotosTakenOffPerson) -> Result<StoredResponse, Problem> {
    let body = serde_json::to_vec(answer).map_err(|error| Problem::internal(&error))?;
    Ok(StoredResponse {
        status: StatusCode::OK.as_u16(),
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body: body.into(),
    })
}

/// Refuses a caller who may not change people any more. An earlier answer names only photos that
/// they named, and the person may be gone with the last of them.
pub(super) async fn still_allowed(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
) -> Result<(), Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "edit").await?;
    tx.commit().await?;
    if is_on { Ok(()) } else { Err(faces_disabled()) }
}

pub(super) fn route(store: &PhotosStore) -> RouteSpec {
    let store = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        completion: Option<Extension<IdempotencyCompletion>>,
                        replay: Option<Extension<StoredResponse>>,
                        Path(id): Path<Uuid>,
                        body: Bytes| {
        let store = store.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            if let Some(Extension(stored)) = replay {
                still_allowed(&store, &scope, &principal).await?;
                return again(stored, None);
            }
            let photos = PhotosTakeOffPerson::parse(&body)?;
            let completion = completion.map(|Extension(completion)| completion);
            let completion = completion.as_ref();
            let answer = take_off(&store, &scope, &principal, id, &photos, completion).await?;
            Ok::<_, Problem>(Json(answer).into_response())
        }
    };
    let mut components = Components::new();
    components.schemas.insert(
        "PhotosTakeOffPerson".to_owned(),
        PhotosTakeOffPerson::schema(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("takeOffPerson"))
        .description(Some(
            "Says that photos do not show a person, for the whole household: the person's faces \
             in them, and in every copy of them that the caller sees, are not theirs, and Stube \
             never gives them back. Photos that did not show the person, or that the caller does \
             not see, are left out of the answer. A person without a name who has no face left \
             is gone.",
        ))
        .parameter(id_parameter("The local UUID of the person"))
        .request_body(Some(json_body("PhotosTakeOffPerson")))
        .response(
            "200",
            json_response("The photos that are changed", "PhotosTakenOffPerson"),
        );
    RouteSpec::new(
        1,
        Method::POST,
        "/persons/{id}/assets/remove",
        post(handler),
        refusals(operation, "`not-found`: the caller does not see the person"),
    )
    .with_components(components)
    .with_meta(
        RouteMeta::rest(&Method::POST)
            .with_scope(ScopeLevel::Write)
            .with_idempotency(IdempotencyMode::ReplayAuthorized),
    )
}
