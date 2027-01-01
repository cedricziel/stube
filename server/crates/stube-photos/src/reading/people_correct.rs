//! Corrects whose face one is: some faces of a person are somebody new, or one face is
//! somebody else's or nobody's (photo-intelligence design D11 and D12).

use std::collections::{BTreeSet, HashMap};

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode, header};
use axum::response::IntoResponse as _;
use axum::routing::{post, put};
use axum::{Extension, Json};
use serde::Deserialize;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::route::{IdempotencyMode, RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::{self, CREATED, UPDATED};
use super::people_api::{
    PhotosAssetFace, PhotosPerson, TOO_LARGE, distinct, face, faces_are_on, gate, id_parameter,
    row_of, uuid_of,
};
use super::people_edit::{
    NAME_FAULT, again, faces_disabled, json_body, still_theirs, stored, tag, trimmed,
};
use super::people_search;
use crate::albums_rest::with_etag;
use crate::http::{json_response, problem_response};
use crate::intelligence::PhotosStore;

const MAX_FACES: usize = 500;

/// Which faces of a person are somebody else.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PhotosSplitPerson {
    /// The global ids, `stube:photos:face:<uuid>`, of 1 to 500 faces of the person.
    #[schema(min_items = 1, max_items = 500)]
    faces: Vec<String>,
    /// The name of the new person: 1 to 100 characters, trimmed.
    name: Option<String>,
}

impl PhotosSplitPerson {
    /// The faces as they are named, also twice, so that a fault can point at each.
    pub(super) fn parse(body: &[u8]) -> Result<(Vec<Uuid>, Option<String>), Problem> {
        let body: Self = serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        distinct(&body.faces, "faces", "face", MAX_FACES)?;
        let faces = body.faces.iter().filter_map(|id| uuid_of(id, "face"));
        let faces = faces.collect();
        let name = body.name.as_deref().map(|name| {
            trimmed(name).ok_or_else(|| Problem::validation([FieldError::new("/name", NAME_FAULT)]))
        });
        Ok((faces, name.transpose()?))
    }
}

/// Whose face it is.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PhotosAssignFace {
    /// The global id, `stube:photos:person:<uuid>`; `null` when it is not the person it was
    /// given to, nor anybody the caller could name.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schema(required = true)]
    person: Option<String>,
    /// With `person` as `null`: it is somebody new, called so. 1 to 100 characters, trimmed.
    name: Option<String>,
}

/// What somebody says about a face.
pub(super) enum Whose {
    Person(Uuid),
    /// Somebody new with this name.
    New(String),
    /// Not the person it was given to.
    Nobody,
}

impl PhotosAssignFace {
    pub(super) fn parse(body: &[u8]) -> Result<Whose, Problem> {
        let fault = |pointer, what: String| Problem::validation([FieldError::new(pointer, what)]);
        let body: Self =
            serde_json::from_slice(body).map_err(|error| fault("", error.to_string()))?;
        let Some(person) = body.person else {
            return match body.name.as_deref().map(trimmed) {
                None => Ok(Whose::Nobody),
                Some(Some(name)) => Ok(Whose::New(name)),
                Some(None) => Err(fault("/name", NAME_FAULT.to_owned())),
            };
        };
        if body.name.is_some() {
            return Err(fault("/name", "only somebody new gets a name".to_owned()));
        }
        let what = "a person is `stube:photos:person:<uuid>`";
        let person = uuid_of(&person, "person").ok_or_else(|| fault("/person", what.to_owned()))?;
        Ok(Whose::Person(person))
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Held {
    pub id: Uuid,
    pub asset_id: Uuid,
    #[sqlx(rename = "box")]
    place: Vec<f32>,
    pub person_id: Option<Uuid>,
    assignment: String,
}

pub(super) async fn hold(tx: &mut HouseholdTx, faces: &[Uuid]) -> Result<Vec<Held>, Problem> {
    sqlx::query_as(
        "SELECT id, asset_id, box, person_id, assignment FROM m_photos.ml_faces \
         WHERE household_id = $1 AND id = ANY($2) ORDER BY asset_id, id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(faces)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Finds that one of the `count` faces is not there, or not in the photos `seen`.
fn all_in(seen: &[Uuid], held: &[Held], count: usize) -> Result<(), Problem> {
    let seen: BTreeSet<&Uuid> = seen.iter().collect();
    if held.len() == count && held.iter().all(|face| seen.contains(&face.asset_id)) {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::NotFound))
    }
}

/// Locks `people` after the faces (D11); the names of those who are there.
pub(super) async fn hold_people(
    tx: &mut HouseholdTx,
    people: &[Uuid],
) -> Result<HashMap<Uuid, (Option<String>, i64, bool)>, Problem> {
    let people: Vec<(Uuid, Option<String>, i64, bool)> = sqlx::query_as(
        "SELECT id, name, revision, hidden FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(people
        .into_iter()
        .map(|(id, name, revision, hidden)| (id, (name, revision, hidden)))
        .collect())
}

/// Makes somebody new, called `name`, of the faces `named`, which are `person`'s so far.
pub(super) async fn split(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
    (named, name): (&[Uuid], Option<&str>),
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosPerson, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "edit").await?;
    if !is_on {
        return Err(faces_disabled());
    }
    let faces: BTreeSet<Uuid> = named.iter().copied().collect();
    let faces = Vec::from_iter(faces);
    let held = hold(&mut tx, &faces).await?;
    let before = hold_people(&mut tx, &[person]).await?;
    // Read last: what the caller sees may have changed while this waited.
    let (_, seen) = store.seen(&mut tx, principal).await?;
    let photos = seen.seen().0;
    all_in(&photos, &held, faces.len())?;
    let Some((_, revision, hidden)) = before.get(&person) else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    people::all_seen(&mut tx, &photos, &[person]).await?;
    let theirs: BTreeSet<Uuid> = held
        .iter()
        .filter(|face| face.person_id == Some(person))
        .map(|face| face.id)
        .collect();
    let faults: Vec<FieldError> = named
        .iter()
        .enumerate()
        .filter(|(_, face)| !theirs.contains(face))
        .map(|(index, _)| FieldError::new(format!("/faces/{index}"), "not a face of this person"))
        .collect();
    if !faults.is_empty() {
        return Err(Problem::validation(faults));
    }

    let new = somebody_new(ctx, &mut tx, &faces, name).await?;
    let row = row_of(&mut tx, &seen, new).await?;
    people::lost_faces(ctx, &mut tx, person, (*revision, *hidden)).await?;
    let new = row.into_person()?;
    if let Some(completion) = completion {
        completion
            .complete(tx.conn(), &created_answer(&new)?)
            .await?;
    }
    tx.commit().await?;
    Ok(new)
}

/// Makes somebody new, called `name`, of `faces`.
async fn somebody_new(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    faces: &[Uuid],
    name: Option<&str>,
) -> Result<Uuid, Problem> {
    let new = Uuid::now_v7();
    let (revision, hidden) = sqlx::query_as(
        "INSERT INTO m_photos.ml_persons (household_id, id, name) VALUES ($1, $2, $3) \
         RETURNING revision, hidden",
    )
    .bind(tx.household())
    .bind(new)
    .bind(name)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    give(tx, faces, new).await?;
    people::publish(ctx, tx, CREATED, new, &people::state(revision, hidden)).await?;
    if name.is_some() {
        people_search::follow(ctx, tx, &[new]).await?;
    }
    Ok(new)
}

fn location(person: &PhotosPerson) -> String {
    let id = person.id.rsplit(':').next().unwrap_or_default();
    format!("/api/photos/v1/persons/{id}")
}

fn created_answer(person: &PhotosPerson) -> Result<StoredResponse, Problem> {
    let mut answer = stored(person)?;
    answer.status = StatusCode::CREATED.as_u16();
    answer
        .headers
        .push(("location".to_owned(), location(person)));
    Ok(answer)
}

/// Gives `faces` to `person` by hand. What was said before, that one is not them, is over.
async fn give(tx: &mut HouseholdTx, faces: &[Uuid], person: Uuid) -> Result<(), Problem> {
    for statement in [
        "DELETE FROM m_photos.ml_face_rejections \
         WHERE household_id = $1 AND face_id = ANY($2) AND person_id = $3",
        "UPDATE m_photos.ml_faces SET person_id = $3, assignment = 'manual', settled = false, \
           updated_at = now() WHERE household_id = $1 AND id = ANY($2)",
    ] {
        sqlx::query(statement)
            .bind(tx.household())
            .bind(faces)
            .bind(person)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    Ok(())
}

/// Takes `faces` from `person`, whom they are not. They are compared with everybody else again.
pub(super) async fn take(
    tx: &mut HouseholdTx,
    faces: &[Uuid],
    person: Uuid,
) -> Result<(), Problem> {
    for statement in [
        "INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
         SELECT $1, face, $3 FROM unnest($2) AS taken (face) ON CONFLICT DO NOTHING",
        "UPDATE m_photos.ml_faces SET person_id = NULL, assignment = 'pending', settled = false, \
           seed_tried = false, updated_at = now() \
         WHERE household_id = $1 AND id = ANY($2) AND person_id = $3",
    ] {
        sqlx::query(statement)
            .bind(tx.household())
            .bind(faces)
            .bind(person)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    Ok(())
}

/// Says whose face `id` is.
pub(super) async fn assign(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    whose: &Whose,
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosAssetFace, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "edit").await?;
    if !is_on {
        return Err(faces_disabled());
    }
    let person = match whose {
        Whose::Person(person) => Some(*person),
        Whose::New(_) | Whose::Nobody => None,
    };
    let faces = hold(&mut tx, &[id]).await?;
    let before = faces.first().and_then(|face| face.person_id);
    let involved: Vec<Uuid> = before.into_iter().chain(person).collect();
    let people = hold_people(&mut tx, &involved).await?;
    let photos = store.seen(&mut tx, principal).await?.1.seen().0;
    all_in(&photos, &faces, 1)?;
    let held = faces
        .first()
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if let Some(person) = person {
        people::all_seen(&mut tx, &photos, &[person]).await?;
    }

    let owner = match (whose, before) {
        // Said before: a repeated request adds nobody, also without a key.
        (Whose::New(name), Some(before))
            if held.assignment == "manual"
                && people.get(&before).and_then(|(name, ..)| name.as_ref()) == Some(name) =>
        {
            Some((before, Some(name.clone())))
        }
        (Whose::New(name), _) => {
            let new = somebody_new(ctx, &mut tx, &[id], Some(name)).await?;
            Some((new, Some(name.clone())))
        }
        (Whose::Person(person), _) => {
            let state = people.get(person);
            if before != Some(*person) || held.assignment != "manual" {
                give(&mut tx, &[id], *person).await?;
                if let Some((_, revision, hidden)) = state {
                    let data = people::state(*revision, *hidden);
                    people::publish(ctx, &mut tx, UPDATED, *person, &data).await?;
                }
            }
            Some((*person, state.and_then(|(name, ..)| name.clone())))
        }
        (Whose::Nobody, Some(before)) => {
            take(&mut tx, &[id], before).await?;
            None
        }
        (Whose::Nobody, None) => None,
    };
    let now = owner.as_ref().map(|(person, _)| *person);
    if let Some(before) = before.filter(|before| Some(*before) != now)
        && let Some((_, revision, hidden)) = people.get(&before)
    {
        people::lost_faces(ctx, &mut tx, before, (*revision, *hidden)).await?;
    }
    let answer = face(id, &held.place, owner)?;
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&answer).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::OK.as_u16(),
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(answer)
}

/// The global id at `pointer` of an answer that was stored.
fn named_in(stored: &StoredResponse, pointer: &str) -> Option<Uuid> {
    let body: serde_json::Value = serde_json::from_slice(&stored.body).ok()?;
    uuid_of(body.pointer(pointer)?.as_str()?, "person")
}

/// Refuses a caller who may not change the face any more, or does not see the person `named` in
/// the earlier answer.
pub(super) async fn still_assigned(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    face: Uuid,
    named: Option<Uuid>,
) -> Result<(), Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "edit").await?;
    if !is_on {
        return Err(faces_disabled());
    }
    let faces = hold(&mut tx, &[face]).await?;
    let photos = store.seen(&mut tx, principal).await?.1.seen().0;
    all_in(&photos, &faces, 1)?;
    if let Some(person) = named {
        people::all_seen(&mut tx, &photos, &[person]).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) fn routes(store: &PhotosStore) -> Vec<RouteSpec> {
    let meta = |method: &Method| {
        RouteMeta::rest(method)
            .with_scope(ScopeLevel::Write)
            .with_idempotency(IdempotencyMode::ReplayAuthorized)
    };
    let with_store = store.clone();
    let split = move |State(_): State<ModuleCtx>,
                      principal: HouseholdPrincipal,
                      completion: Option<Extension<IdempotencyCompletion>>,
                      replay: Option<Extension<StoredResponse>>,
                      Path(id): Path<Uuid>,
                      body: Bytes| {
        let store = with_store.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            if let Some(Extension(stored)) = replay {
                let person = named_in(&stored, "/id").unwrap_or(id);
                let now = still_theirs(&store, &scope, &principal, person).await?;
                return again(stored, Some(&now));
            }
            let (faces, name) = PhotosSplitPerson::parse(&body)?;
            let completion = completion.map(|Extension(completion)| completion);
            let what = (faces.as_slice(), name.as_deref());
            let new = split(&store, &scope, &principal, id, what, completion.as_ref()).await?;
            let headers = [(header::LOCATION, location(&new))];
            let answer = (StatusCode::CREATED, tag(new.revision)?, headers, Json(new));
            Ok::<_, Problem>(answer.into_response())
        }
    };
    let store = store.clone();
    let assign = move |State(_): State<ModuleCtx>,
                       principal: HouseholdPrincipal,
                       completion: Option<Extension<IdempotencyCompletion>>,
                       replay: Option<Extension<StoredResponse>>,
                       Path(id): Path<Uuid>,
                       body: Bytes| {
        let store = store.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            if let Some(Extension(stored)) = replay {
                let named = named_in(&stored, "/person/id");
                still_assigned(&store, &scope, &principal, id, named).await?;
                return again(stored, None);
            }
            let whose = PhotosAssignFace::parse(&body)?;
            let completion = completion.map(|Extension(completion)| completion);
            let completion = completion.as_ref();
            let face = assign(&store, &scope, &principal, id, &whose, completion).await?;
            Ok::<_, Problem>(Json(face).into_response())
        }
    };
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosSplitPerson", PhotosSplitPerson::schema()),
        ("PhotosAssignFace", PhotosAssignFace::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    let path = "/persons/{id}/split";
    vec![
        RouteSpec::new(1, Method::POST, path, post(split), split_operation())
            .with_components(components)
            .with_meta(meta(&Method::POST)),
        RouteSpec::new(
            1,
            Method::PUT,
            "/faces/{id}/person",
            put(assign),
            assign_operation(),
        )
        .with_meta(meta(&Method::PUT)),
    ]
}

pub(super) fn refusals(operation: OperationBuilder, not_found: &str) -> Operation {
    operation
        .tag("photos")
        .response(
            "400",
            problem_response("`validation`: the pointer names the field"),
        )
        .response("403", problem_response("`forbidden`: guests change nobody"))
        .response("404", problem_response(not_found))
        .response(
            "409",
            problem_response("`faces-disabled`: faces are not recognised in this household"),
        )
        .response("503", problem_response(TOO_LARGE))
        .build()
}

fn split_operation() -> Operation {
    let operation = OperationBuilder::new()
        .operation_id(Some("splitPerson"))
        .description(Some(
            "Makes a new person of some faces of a person, for the whole household, and answers \
             them. A person without a name who has no face left is gone.",
        ))
        .parameter(id_parameter("The local UUID of the person"))
        .request_body(Some(json_body("PhotosSplitPerson")))
        .response(
            "201",
            with_etag(json_response("The new person", "PhotosPerson")),
        );
    refusals(
        operation,
        "`not-found`: the caller does not see the person or one of the faces",
    )
}

fn assign_operation() -> Operation {
    let operation = OperationBuilder::new()
        .operation_id(Some("assignFace"))
        .description(Some(
            "Says whose face it is, for the whole household. With `null` alone it is not the \
             person it was given to, and Stube never gives it to them again. With `null` and a \
             `name` it is somebody new, called so. A person without a name who has no face left is gone.",
        ))
        .parameter(id_parameter("The local UUID of the face"))
        .request_body(Some(json_body("PhotosAssignFace")))
        .response("200", json_response("The face", "PhotosAssetFace"));
    refusals(
        operation,
        "`not-found`: the caller does not see the face or the person",
    )
}
