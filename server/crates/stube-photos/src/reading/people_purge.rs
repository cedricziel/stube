//! Deletes everything that was found about faces in a household's photos, once it has switched
//! face recognition off (photo-intelligence design D14).
//!
//! It is REST only, and no tool names it: an assistant should not delete what a household cannot
//! get back. `ParityExemption` names a tool without a route, so it cannot record this.

use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::routing::delete;
use axum::{Extension, Json};
use serde::Serialize;
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobError, JobHandler, JobOutcome};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    BoxFuture, CoreProblem, IdempotencyCompletion, ModuleCtx, Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::{self, DELETED};
use super::people_api::faces_are_on;
use super::people_search;
use super::{Reading, database};
use crate::derive::cancellation_requested;
use crate::extract::{permanent, retry};
use crate::http::{json_response, problem_response};
use crate::intelligence::PhotosStore;
use crate::status::PhotosFaceData;

pub(super) const PURGE: &str = "photos.faces-purge";

/// How many rows one transaction deletes.
const ROWS: i64 = 1000;

/// The deletion that was asked for.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosFacesDeletion {
    /// The global id of the job that deletes, `stube:core:job:<uuid>`.
    job: String,
}

/// Queues the deletion for the household of `principal`, who must manage it. From here on
/// nothing about faces is stored any more. `completion` keeps the answer for a retry.
async fn ask(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosFacesDeletion, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    let household = ObjectRef::new("core/household", tx.household().uuid());
    let manages = ctx.authz()?;
    let manages = manages.check(&mut tx, principal, "manage", &household);
    if !manages.await? {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if is_on {
        return Err(faces_enabled());
    }
    // `photos.ml-kick` may not have seen yet that faces are off. A batch that still runs looks at
    // this row before it stores anything.
    sqlx::query(
        "INSERT INTO m_photos.ml_face_household_state (household_id, purging) VALUES ($1, true) \
         ON CONFLICT (household_id) DO UPDATE \
           SET is_on = false, purging = true, updated_at = now()",
    )
    .bind(tx.household())
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let jobs = ctx.jobs().map_err(|error| Problem::internal(&error))?;
    let job = jobs.enqueue(&mut tx, request()).await;
    let answer = PhotosFacesDeletion {
        job: job.map_err(JobError::into_problem)?.to_string(),
    };
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&answer).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::ACCEPTED.as_u16(),
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(answer)
}

fn request() -> EnqueueRequest {
    EnqueueRequest::new(PURGE, "{}").dedup_key("faces-purge")
}

fn faces_enabled() -> Problem {
    Problem::module(
        crate::MODULE_ID,
        "faces-enabled",
        StatusCode::CONFLICT,
        "Face recognition is on",
    )
    .with_detail("Switch face recognition off first. Then all face data can be deleted.")
    .not_replayable()
}

/// Whether all faces of the household are being deleted. Then the job that does it is queued
/// again, in case an earlier one was cancelled or gave up.
pub(super) async fn goes_on(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<bool, JobOutcome> {
    let purging = is_purging(tx, "FOR SHARE").await?;
    if purging {
        super::enqueue(ctx, tx, request()).await?;
    }
    Ok(purging)
}

async fn is_purging(tx: &mut HouseholdTx, lock: &'static str) -> Result<bool, JobOutcome> {
    let query = format!(
        "SELECT purging FROM m_photos.ml_face_household_state WHERE household_id = $1 {lock}"
    );
    let purging: Option<bool> = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
        .bind(tx.household())
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| database())?;
    Ok(purging == Some(true))
}

/// What is stored about faces in the household.
pub(super) async fn what_is_stored(tx: &mut HouseholdTx) -> Result<PhotosFaceData, Problem> {
    let (deleting, stored): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT FROM m_photos.ml_face_household_state \
             WHERE household_id = $1 AND purging), \
           EXISTS (SELECT FROM m_photos.ml_faces WHERE household_id = $1) \
             OR EXISTS (SELECT FROM m_photos.ml_persons WHERE household_id = $1)",
    )
    .bind(tx.household())
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(match (deleting, stored) {
        (true, _) => PhotosFaceData::Deleting,
        (false, true) => PhotosFaceData::Stored,
        (false, false) => PhotosFaceData::None,
    })
}

pub(super) struct Handler(pub(super) Reading);

impl JobHandler for Handler {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let reading = self.0.clone();
        Box::pin(async move {
            match purge(&reading, &job).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Deletes step by step: the faces, then the people, then which photos were looked at, so that
/// all are looked at again if the household ever wants that. The places of the faces of deleted
/// people stay: they say of nobody who it is, and keep these people from coming back.
async fn purge(reading: &Reading, job: &JobCtx) -> Result<(), JobOutcome> {
    let ctx = reading.ctx()?;
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    while !cancellation_requested(job) {
        let mut tx = ctx.begin(&scope).await.map_err(|_| database())?;
        // Two of these jobs wait for each other here.
        if !is_purging(&mut tx, "FOR UPDATE").await? {
            return Ok(());
        }
        let is_done = step(ctx, &mut tx).await?;
        tx.commit().await.map_err(|_| database())?;
        if is_done {
            return Ok(());
        }
    }
    Ok(())
}

/// Deletes the next rows. Returns whether nothing is left.
async fn step(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<bool, JobOutcome> {
    // Locked in the order in which everything locks faces (D11).
    let faces = "WITH next AS MATERIALIZED ( \
                   SELECT id FROM m_photos.ml_faces WHERE household_id = $1 \
                   ORDER BY asset_id, id LIMIT $2 FOR UPDATE) \
                 DELETE FROM m_photos.ml_faces WHERE household_id = $1 \
                   AND id IN (SELECT id FROM next) RETURNING id";
    if !delete_rows(tx, faces).await?.is_empty() {
        return Ok(false);
    }
    let people = "WITH next AS MATERIALIZED ( \
                    SELECT id FROM m_photos.ml_persons WHERE household_id = $1 \
                    ORDER BY id LIMIT $2 FOR UPDATE) \
                  DELETE FROM m_photos.ml_persons WHERE household_id = $1 \
                    AND id IN (SELECT id FROM next) RETURNING id";
    let people = delete_rows(tx, people).await?;
    for person in &people {
        people::publish(ctx, tx, DELETED, *person, &serde_json::json!({}))
            .await
            .map_err(|_| retry("event-publish"))?;
    }
    if !people.is_empty() {
        people_search::follow(ctx, tx, &people)
            .await
            .map_err(|_| retry("search"))?;
        return Ok(false);
    }
    let photos = "DELETE FROM m_photos.ml_face_asset_state \
                  WHERE household_id = $1 AND asset_id IN ( \
                    SELECT asset_id FROM m_photos.ml_face_asset_state \
                    WHERE household_id = $1 ORDER BY asset_id LIMIT $2) RETURNING asset_id";
    if !delete_rows(tx, photos).await?.is_empty() {
        return Ok(false);
    }
    sqlx::query("DELETE FROM m_photos.ml_face_household_state WHERE household_id = $1")
        .bind(tx.household())
        .execute(tx.conn())
        .await
        .map_err(|_| database())?;
    Ok(true)
}

async fn delete_rows(
    tx: &mut HouseholdTx,
    statement: &'static str,
) -> Result<Vec<Uuid>, JobOutcome> {
    sqlx::query_scalar(statement)
        .bind(tx.household())
        .bind(ROWS)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| database())
}

pub(super) fn route(store: &PhotosStore) -> RouteSpec {
    let store = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        completion: Option<Extension<IdempotencyCompletion>>| {
        let store = store.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            let completion = completion.map(|Extension(completion)| completion);
            let answer = ask(&store, &scope, &principal, completion.as_ref()).await?;
            Ok::<_, Problem>((StatusCode::ACCEPTED, Json(answer)))
        }
    };
    let method = Method::DELETE;
    let meta = RouteMeta::rest(&method)
        .with_scope(ScopeLevel::Write)
        .with_extra_scope("core:admin");
    let mut components = Components::new();
    let name = "PhotosFacesDeletion".to_owned();
    components
        .schemas
        .insert(name, PhotosFacesDeletion::schema());
    RouteSpec::new(1, method, "/faces", delete(handler), operation())
        .with_meta(meta)
        .with_components(components)
}

fn operation() -> Operation {
    OperationBuilder::new()
        .operation_id(Some("deleteAllFaces"))
        .tag("photos")
        .description(Some(
            "Deletes all faces, people and names of the household, also those that the caller \
             does not see. The photos stay. This cannot be undone. Face recognition must be off. \
             It can be switched on again at any time, but no photo is looked at before the \
             deletion has ended. Only who manages the household may do it.",
        ))
        .response(
            "202",
            json_response("The deletion is queued", "PhotosFacesDeletion"),
        )
        .response(
            "403",
            problem_response("`forbidden`: the caller does not manage the household"),
        )
        .response(
            "409",
            problem_response("`faces-enabled`: face recognition is on"),
        )
        .build()
}
