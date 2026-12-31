//! The people that faces belong to: what is said about them, and when they go.

use stube_sdk::db::sqlx;
use stube_sdk::events::{EventType, NewEvent};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, GlobalId, ModuleCtx, Problem};
use uuid::Uuid;

pub(super) const CREATED: &str = "dev.stube.photos.person.created";
pub(super) const UPDATED: &str = "dev.stube.photos.person.updated";
pub(super) const DELETED: &str = "dev.stube.photos.person.deleted";

/// Declares the events about people. Clients do not get them: they could learn of people in
/// photos that they may not see.
pub(super) fn contribute(contributions: &mut Contributions) {
    for event in [CREATED, UPDATED, DELETED] {
        contributions.add(EventType::new(event));
    }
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
    // Locked first, so that the faces are counted after somebody has given them one.
    let unnamed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) AND name IS NULL ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut deleted: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM m_photos.ml_persons p WHERE household_id = $1 AND id = ANY($2) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_faces f \
                           WHERE f.household_id = p.household_id AND f.person_id = p.id) \
         RETURNING id",
    )
    .bind(tx.household())
    .bind(unnamed)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    deleted.sort_unstable();
    for person in deleted {
        publish(ctx, tx, DELETED, person, &serde_json::json!({})).await?;
    }
    Ok(())
}
