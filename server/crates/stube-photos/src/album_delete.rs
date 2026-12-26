//! Deleting an album (photo-albums, owner-only phase). Only the album goes: its row, its item
//! rows, its tuples and its share links. The photos and their files stay.

use axum::http::StatusCode;
use stube_sdk::authz::ObjectRef;
use stube_sdk::events::NewEvent;
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ChangeKind, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal, Problem,
    StoredResponse,
};
use uuid::Uuid;

use crate::album_items::own_album;
use crate::albums::{COLLECTION, global_id};

/// The event type published when an album is deleted.
pub(crate) const ALBUM_DELETED: &str = "dev.stube.photos.album.deleted";

/// [`delete`] in its own household transaction. A route that holds an idempotency
/// `completion` has the replay stored in that transaction, so a retry is told the album is
/// deleted rather than unknown.
pub(crate) async fn delete_album(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    completion: Option<&IdempotencyCompletion>,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    delete(ctx, &mut tx, principal, id).await?;
    if let Some(completion) = completion {
        let stored = StoredResponse {
            status: StatusCode::NO_CONTENT.as_u16(),
            headers: Vec::new(),
            body: Vec::new().into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Deletes the row of album `id`, its items with it, and publishes that it is gone. The
/// caller removes its tuples and records the change of the returned id.
pub(crate) async fn delete_row(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<GlobalId, Problem> {
    let revision: i64 = sqlx::query_scalar(
        "DELETE FROM albums WHERE id = $1 RETURNING core.next_version(revision)",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let global = global_id(id)?;
    crate::album_search::remove(ctx, tx, &global, revision).await?;
    let data = serde_json::json!({ "revision": revision });
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(
            tx,
            NewEvent::new(ALBUM_DELETED, global.clone(), data.to_string())
                .subject_version(revision),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(global)
}

/// Deletes the caller's own album `id`, behind the gate an edit has: everyone else, and an
/// unknown id, gets the same `404`; a link principal gets `403`. The row is locked first, so a
/// racing edit or add finishes before it or finds no album.
async fn delete(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    own_album(ctx, tx, principal, id, true).await?;
    ctx.authz()?
        .remove_object(tx, principal, &ObjectRef::new("photos/album", id))
        .await?;
    let global = delete_row(ctx, tx, id).await?;
    // Last: the collection's counter stays locked until commit.
    ctx.changes()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, COLLECTION, &[(global, ChangeKind::Destroyed)])
        .await
}
