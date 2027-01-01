//! Makes one person of several who are the same (photo-intelligence design D11 and D12).

use std::collections::BTreeSet;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::Method;
use axum::response::IntoResponse as _;
use axum::routing::post;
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

use super::people::{self, MERGED, UPDATED};
use super::people_api::{
    PhotosPerson, TOO_LARGE, distinct, faces_are_on, gate, global, id_parameter, row_of, uuid_of,
};
use super::people_edit::{again, faces_disabled, json_body, still_theirs, stored, tag};
use super::people_search;
use crate::albums_rest::with_etag;
use crate::http::{json_response, problem_response};
use crate::intelligence::PhotosStore;

pub(super) const MAX_SOURCES: usize = 50;
/// How often a change of all faces of somebody starts because faces joined while it waited.
const ATTEMPTS: u32 = 5;

/// Who is the same person.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PhotosMergePersons {
    /// The global ids, `stube:photos:person:<uuid>`, of 1 to 50 people whose faces the person
    /// gets. They are gone afterwards.
    #[schema(min_items = 1, max_items = 50)]
    sources: Vec<String>,
}

impl PhotosMergePersons {
    /// The people to merge into `target`, each once, in the order they are named.
    pub(super) fn parse(body: &[u8], target: Uuid) -> Result<Vec<Uuid>, Problem> {
        let body: Self = serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        let sources = distinct(&body.sources, "sources", "person", MAX_SOURCES)?;
        let own = body
            .sources
            .iter()
            .position(|id| uuid_of(id, "person") == Some(target));
        match own {
            None => Ok(sources),
            Some(index) => Err(Problem::validation([FieldError::new(
                format!("/sources/{index}"),
                "a person cannot be merged into themselves",
            )])),
        }
    }
}

/// Gives `target` the faces of `sources`, also those in photos that the caller does not see,
/// and removes `sources`. The caller must see every one of them.
pub(super) async fn merge(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    target: Uuid,
    sources: &[Uuid],
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosPerson, Problem> {
    let ctx = store.ctx()?;
    let everybody: BTreeSet<Uuid> = sources.iter().copied().chain([target]).collect();
    let everybody = Vec::from_iter(everybody);
    let (mut tx, names) =
        begin_with_faces(ctx, scope, principal, "edit", (sources, &everybody), false).await?;
    // Read last: what the caller sees may have changed while this waited.
    let (_, seen) = store.seen(&mut tx, principal).await?;
    people::all_seen(&mut tx, &seen.seen().0, &everybody).await?;
    let name_of = |person: &Uuid| {
        let (_, name) = names.iter().find(|(id, _)| id == person)?;
        name.as_deref()
    };
    let name = name_of(&target).or_else(|| sources.iter().find_map(name_of));
    move_faces(&mut tx, target, sources, name)
        .await
        .map_err(|error| Problem::internal(&error))?;

    let into = serde_json::json!({"into": global("person", target)?});
    for source in everybody.iter().filter(|person| **person != target) {
        people::publish(ctx, &mut tx, MERGED, *source, &into).await?;
    }
    let row = row_of(&mut tx, &seen, target).await?;
    let data = people::state(row.revision, row.hidden);
    people::publish(ctx, &mut tx, UPDATED, target, &data).await?;
    people_search::follow(ctx, &mut tx, &everybody).await?;
    let person = row.into_person()?;
    if let Some(completion) = completion {
        completion.complete(tx.conn(), &stored(&person)?).await?;
    }
    tx.commit().await?;
    Ok(person)
}

/// The names of people who are locked, as far as they have one.
type Names = Vec<(Uuid, Option<String>)>;

/// Begins a change of all faces of `sources` by a caller with `permission`: these faces and
/// `everybody` are locked. `with_photos` locks the photos of the faces of `sources` before them,
/// for a change that refers to these photos. Whether the caller sees them is not known yet.
pub(super) async fn begin_with_faces(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    permission: &str,
    (sources, everybody): (&[Uuid], &[Uuid]),
    with_photos: bool,
) -> Result<(HouseholdTx, Names), Problem> {
    let is_on = faces_are_on(ctx, scope).await?;
    for _ in 0..ATTEMPTS {
        let mut tx = ctx.begin(scope).await?;
        gate(ctx, &mut tx, principal, permission).await?;
        if !is_on {
            return Err(faces_disabled());
        }
        let failed = |error| Problem::internal(&error);
        let photos = if with_photos {
            Some(lock_photos(&mut tx, sources).await.map_err(failed)?)
        } else {
            None
        };
        let locked = lock(&mut tx, sources, everybody).await;
        let (names, are_all) = locked.map_err(failed)?;
        let is_in_these = match &photos {
            Some(photos) => is_only_in(&mut tx, sources, photos).await.map_err(failed)?,
            None => true,
        };
        if are_all && is_in_these {
            return Ok((tx, names));
        }
    }
    Err(Problem::core(CoreProblem::Conflict).not_replayable())
}

/// Locks the photos with a face of `people`. Not `FOR KEY SHARE`, which whoever deletes a photo
/// does not wait for until they already hold its faces.
async fn lock_photos(tx: &mut HouseholdTx, people: &[Uuid]) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM m_photos.assets WHERE household_id = $1 AND id IN ( \
           SELECT asset_id FROM m_photos.ml_faces \
           WHERE household_id = $1 AND person_id = ANY($2)) \
         ORDER BY id FOR SHARE",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
}

/// Whether `people`, who are locked, have no face outside of `photos`.
async fn is_only_in(
    tx: &mut HouseholdTx,
    people: &[Uuid],
    photos: &[Uuid],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT FROM m_photos.ml_faces \
           WHERE household_id = $1 AND person_id = ANY($2) AND asset_id <> ALL($3))",
    )
    .bind(tx.household())
    .bind(people)
    .bind(photos)
    .fetch_one(tx.conn())
    .await
}

/// Locks the faces that a merge changes or that were said not to be one of `sources`, and then
/// `everybody`, in this order (D11). Gives their names, and whether that were all faces: one may
/// have joined while this waited. Locking that one now could end in a deadlock.
async fn lock(
    tx: &mut HouseholdTx,
    sources: &[Uuid],
    everybody: &[Uuid],
) -> Result<(Names, bool), sqlx::Error> {
    macro_rules! faces {
        ($lock:literal) => {
            concat!(
                "SELECT id FROM m_photos.ml_faces WHERE household_id = $1 \
                   AND (person_id = ANY($2) OR id IN ( \
                     SELECT face_id FROM m_photos.ml_face_rejections \
                     WHERE household_id = $1 AND person_id = ANY($2)))",
                $lock
            )
        };
    }
    let faces: Vec<Uuid> = sqlx::query_scalar(faces!(" ORDER BY asset_id, id FOR UPDATE"))
        .bind(tx.household())
        .bind(sources)
        .fetch_all(tx.conn())
        .await?;
    let names = sqlx::query_as(
        "SELECT id, name FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(everybody)
    .fetch_all(tx.conn())
    .await?;
    let now: Vec<Uuid> = sqlx::query_scalar(faces!(""))
        .bind(tx.household())
        .bind(sources)
        .fetch_all(tx.conn())
        .await?;
    let faces: BTreeSet<Uuid> = faces.into_iter().collect();
    Ok((names, now.iter().all(|face| faces.contains(face))))
}

async fn move_faces(
    tx: &mut HouseholdTx,
    target: Uuid,
    sources: &[Uuid],
    name: Option<&str>,
) -> Result<(), sqlx::Error> {
    for statement in [
        // Whoever merges them says that these faces are the target after all.
        "DELETE FROM m_photos.ml_face_rejections r USING m_photos.ml_faces f \
         WHERE r.household_id = $1 AND r.person_id = $2 \
           AND f.household_id = r.household_id AND f.id = r.face_id AND f.person_id = ANY($3)",
        // And who is not one of the sources is not the target either. Changed, so that a grouping
        // that has already chosen the target for them starts again.
        "WITH others AS (INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
         SELECT DISTINCT r.household_id, r.face_id, $2 FROM m_photos.ml_face_rejections r \
         JOIN m_photos.ml_faces f ON f.household_id = r.household_id AND f.id = r.face_id \
         WHERE r.household_id = $1 AND r.person_id = ANY($3) \
           AND (f.person_id IS NULL OR f.person_id <> ALL($3 || $2)) \
         ON CONFLICT DO NOTHING RETURNING face_id) \
         UPDATE m_photos.ml_faces SET settled = false, updated_at = now() \
         WHERE household_id = $1 AND id IN (SELECT face_id FROM others)",
        "UPDATE m_photos.ml_faces SET person_id = $2, settled = false, updated_at = now() \
         WHERE household_id = $1 AND person_id = ANY($3)",
        "DELETE FROM m_photos.ml_persons WHERE household_id = $1 AND id = ANY($3) AND id <> $2",
    ] {
        sqlx::query(statement)
            .bind(tx.household())
            .bind(target)
            .bind(sources)
            .execute(tx.conn())
            .await?;
    }
    sqlx::query(
        "UPDATE m_photos.ml_persons SET name = $3, updated_at = now(), \
           revision = core.next_version(revision) \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(tx.household())
    .bind(target)
    .bind(name)
    .execute(tx.conn())
    .await?;
    Ok(())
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
                let now = still_theirs(&store, &scope, &principal, id).await?;
                return again(stored, Some(&now));
            }
            let sources = PhotosMergePersons::parse(&body, id)?;
            let completion = completion.map(|Extension(completion)| completion);
            let completion = completion.as_ref();
            let person = merge(&store, &scope, &principal, id, &sources, completion).await?;
            Ok::<_, Problem>((tag(person.revision)?, Json(person)).into_response())
        }
    };
    let mut components = Components::new();
    let schema = PhotosMergePersons::schema();
    components
        .schemas
        .insert("PhotosMergePersons".to_owned(), schema);
    RouteSpec::new(
        1,
        Method::POST,
        "/persons/{id}/merge",
        post(handler),
        operation(),
    )
    .with_components(components)
    .with_meta(
        RouteMeta::rest(&Method::POST)
            .with_scope(ScopeLevel::Write)
            .with_idempotency(IdempotencyMode::ReplayAuthorized),
    )
}

fn operation() -> Operation {
    OperationBuilder::new()
        .operation_id(Some("mergePersons"))
        .tag("photos")
        .description(Some(
            "Makes one person of several, for the whole household: the person of the path gets \
             all faces of the others, who are gone afterwards. The person keeps their name, or \
             takes that of the first of the others who has one. This cannot be undone.",
        ))
        .parameter(id_parameter("The local UUID of the person who stays"))
        .request_body(Some(json_body("PhotosMergePersons")))
        .response(
            "200",
            with_etag(json_response("The person who stays", "PhotosPerson")),
        )
        .response(
            "400",
            problem_response("`validation`: the pointer names the field"),
        )
        .response("403", problem_response("`forbidden`: guests change nobody"))
        .response(
            "404",
            problem_response("`not-found`: the caller does not see one of the people"),
        )
        .response(
            "409",
            problem_response(
                "`faces-disabled`: faces are not recognised in this household; `conflict`: the \
                 people got faces all the time, so try again",
            ),
        )
        .response("503", problem_response(TOO_LARGE))
        .build()
}
