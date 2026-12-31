//! The people that faces belong to: who sees them, what is said about them, and when they go.

use std::collections::BTreeSet;

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::events::{EventType, NewEvent};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, CoreProblem, GlobalId, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use crate::intelligence::{PersonPhotos, PhotosStore};

pub(super) const CREATED: &str = "dev.stube.photos.person.created";
pub(super) const UPDATED: &str = "dev.stube.photos.person.updated";
/// Instead of `deleted`, for somebody whose faces another person got.
pub(super) const MERGED: &str = "dev.stube.photos.person.merged";
pub(super) const DELETED: &str = "dev.stube.photos.person.deleted";

/// Declares people and the events about them. Clients do not get them: they could learn of people in
/// photos that they may not see.
pub(super) fn contribute(contributions: &mut Contributions) {
    contributions.add(crate::authz::person());
    for event in [CREATED, UPDATED, MERGED, DELETED] {
        contributions.add(EventType::new(event));
    }
}

/// Whether `principal` may `view`, `edit` or `delete` people at all. Everybody of the household but guests may, each
/// only those in photos they see. No single person has rights of its own, so any will do.
pub(super) async fn may(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    permission: &str,
) -> Result<bool, Problem> {
    let anybody = ObjectRef::new("photos/person", Uuid::nil());
    Ok(ctx
        .authz()?
        .check(tx, principal, permission, &anybody)
        .await?)
}

/// The photos in which `principal` sees `person`, or the person is not found.
/// The answer is the same for a person who does not exist, so nobody learns of someone who is
/// only in photos that others keep to themselves.
pub(super) async fn photos_of(
    store: &PhotosStore,
    tx: &mut HouseholdTx,
    principal: &Principal,
    person: Uuid,
) -> Result<PersonPhotos, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    if !may(store.ctx()?, tx, principal, "view").await? {
        return Err(not_found());
    }
    let photos: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT asset_id FROM m_photos.ml_faces \
         WHERE household_id = $1 AND person_id = $2",
    )
    .bind(tx.household())
    .bind(person)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let (visible, seen) = store.seen(tx, principal).await?;
    let photos: BTreeSet<Uuid> = photos
        .into_iter()
        .filter_map(|id| seen.seen_as(id))
        .collect();
    if photos.is_empty() {
        return Err(not_found());
    }
    let photos: Vec<Uuid> = photos.into_iter().collect();
    let listed = seen.only(&photos);
    Ok(PersonPhotos { visible, listed })
}

/// Publishes `event` about `person`. `data` never holds a name.
pub(super) async fn publish(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &'static str,
    person: Uuid,
    data: &serde_json::Value,
) -> Result<(), Problem> {
    let subject = GlobalId::from_parts(crate::MODULE_ID, "person", person)
        .map_err(|error| Problem::internal(&error))?;
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(tx, NewEvent::new(event, subject, data.to_string()))
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// What `created` and `updated` say.
pub(super) fn state(revision: i64, hidden: bool) -> serde_json::Value {
    serde_json::json!({"revision": revision, "hidden": hidden})
}

/// Finds that the caller, who sees the photos `seen`, does not see one of `people`.
pub(super) async fn all_seen(
    tx: &mut HouseholdTx,
    seen: &[Uuid],
    people: &[Uuid],
) -> Result<(), Problem> {
    let visible: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT person_id) FROM m_photos.ml_faces \
         WHERE household_id = $1 AND person_id = ANY($2) AND asset_id = ANY($3)",
    )
    .persistent(false)
    .bind(tx.household())
    .bind(people)
    .bind(seen)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if usize::try_from(visible) == Ok(people.len()) {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::NotFound))
    }
}

/// Says that `person`, who is locked, lost faces, or that they are gone with the last one.
pub(super) async fn lost_faces(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    person: Uuid,
    (revision, hidden): (i64, bool),
) -> Result<(), Problem> {
    delete_emptied(ctx, tx, &[person]).await?;
    let is_there: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM m_photos.ml_persons WHERE household_id = $1 AND id = $2)",
    )
    .bind(tx.household())
    .bind(person)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if is_there {
        publish(ctx, tx, UPDATED, person, &state(revision, hidden)).await?;
    }
    Ok(())
}

/// Deletes those of `people` who have no name and no face any more. A name is something that
/// somebody entered, so who has one stays.
pub(super) async fn delete_emptied(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    people: &[Uuid],
) -> Result<(), Problem> {
    if people.is_empty() {
        return Ok(());
    }
    // Locked first and judged by the next statement, which sees who was given a face, or lost
    // a name, while this one waited.
    sqlx::query(
        "SELECT FROM m_photos.ml_persons WHERE household_id = $1 AND id = ANY($2) \
         ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(people)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut deleted: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM m_photos.ml_persons p WHERE household_id = $1 AND id = ANY($2) \
           AND name IS NULL AND NOT EXISTS (SELECT FROM m_photos.ml_faces f \
                           WHERE f.household_id = p.household_id AND f.person_id = p.id) \
         RETURNING id",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    deleted.sort_unstable();
    for person in deleted {
        publish(ctx, tx, DELETED, person, &serde_json::json!({})).await?;
    }
    Ok(())
}
