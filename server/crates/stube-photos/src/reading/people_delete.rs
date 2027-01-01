//! Removes a person and their faces for good (photo-intelligence design D11 and D14).

use axum::Extension;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::routing::delete;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::Response;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::{IdempotencyCompletion, ModuleCtx, Principal, Problem, StoredResponse};
use uuid::Uuid;

use super::people::{self, DELETED};
use super::people_api::{TOO_LARGE, id_parameter};
use super::people_merge::begin_with_faces;
use super::people_search;
use crate::http::problem_response;
use crate::intelligence::PhotosStore;

/// Deletes `person`, whom the caller must see, with all their faces, also those in photos that
/// the caller does not see. Only the places stay, so that the faces are not found there again.
/// `completion` keeps `answer` for a retry.
pub(super) async fn remove(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
    completion: Option<&IdempotencyCompletion>,
    answer: &StoredResponse,
) -> Result<(), Problem> {
    let ctx = store.ctx()?;
    let who = [person];
    let (mut tx, _) = begin_with_faces(ctx, scope, principal, "delete", (&who, &who), true).await?;
    // Read last: what the caller sees may have changed while this waited.
    let photos = store.seen(&mut tx, principal).await?.1.seen().0;
    people::all_seen(&mut tx, &photos, &who).await?;
    for statement in [
        "WITH gone AS (DELETE FROM m_photos.ml_faces \
           WHERE household_id = $1 AND person_id = $2 \
           RETURNING household_id, asset_id, id, box, asset_revision) \
         INSERT INTO m_photos.ml_face_suppressions \
           (household_id, asset_id, id, box, asset_revision) SELECT * FROM gone",
        "DELETE FROM m_photos.ml_persons WHERE household_id = $1 AND id = $2",
    ] {
        sqlx::query(statement)
            .bind(tx.household())
            .bind(person)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    people::publish(ctx, &mut tx, DELETED, person, &serde_json::json!({})).await?;
    people_search::follow(ctx, &mut tx, &who).await?;
    if let Some(completion) = completion {
        completion.complete(tx.conn(), answer).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) fn route(store: &PhotosStore) -> RouteSpec {
    let store = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        completion: Option<Extension<IdempotencyCompletion>>,
                        Path(id): Path<Uuid>| {
        let store = store.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            let completion = completion.map(|Extension(completion)| completion);
            let answer = StoredResponse {
                status: StatusCode::NO_CONTENT.as_u16(),
                headers: Vec::new(),
                body: Vec::new().into(),
            };
            let completion = completion.as_ref();
            remove(&store, &scope, &principal, id, completion, &answer).await?;
            Ok::<_, Problem>(StatusCode::NO_CONTENT)
        }
    };
    let method = Method::DELETE;
    let meta = RouteMeta::rest(&method).with_scope(ScopeLevel::Write);
    RouteSpec::new(1, method, "/persons/{id}", delete(handler), operation()).with_meta(meta)
}

fn operation() -> Operation {
    OperationBuilder::new()
        .operation_id(Some("deletePerson"))
        .tag("photos")
        .description(Some(
            "Deletes a person with the name and all faces, for the whole household. The photos \
             stay, and Stube does not look for these faces in them again. This cannot be undone. \
             Only who manages the household may do it.",
        ))
        .parameter(id_parameter("The local UUID of the person"))
        .response("204", Response::new("The person is deleted"))
        .response(
            "403",
            problem_response("`forbidden`: the caller does not manage the household"),
        )
        .response(
            "404",
            problem_response("`not-found`: the caller does not see the person"),
        )
        .response(
            "409",
            problem_response(
                "`faces-disabled`: faces are not recognised in this household; `conflict`: the \
                 person got faces all the time, so try again",
            ),
        )
        .response("503", problem_response(TOO_LARGE))
        .build()
}
