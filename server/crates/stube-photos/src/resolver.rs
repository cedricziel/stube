//! The `photos/album` object resolver (photos-family-albums design, decision 2). It is what
//! lets the core's share routes name an album; a single photo's is in `assets::link`.
//!
//! MCP parity exemption: sharing an album is REST only until authorization group 15 ships
//! `core_share`. `ParityExemption` names a tool without a route, so it cannot record this.

use stube_sdk::db::sqlx;
use stube_sdk::{
    Actor, BoxFuture, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary, Problem, TxScope,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// The resolver for `photos/album`.
pub(crate) struct AlbumResolver;

impl ObjectResolver for AlbumResolver {
    fn object_type(&self) -> &'static str {
        "photos/album"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let caller = match scope.actor() {
                Actor::Principal(principal) => principal.account_id().map(|id| id.uuid()),
                _ => None,
            };
            let uuids: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime, Uuid)> = sqlx::query_as(
                "SELECT id, title, updated_at, owner_account FROM m_photos.albums \
                 WHERE household_id = core.current_household() AND id = ANY($1)",
            )
            .bind(uuids)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, title, updated_at, owner)| {
                    let id = GlobalId::from_parts("photos", "album", id)
                        .map_err(|error| Problem::internal(&error))?;
                    let deep_link = format!("/photos/album/{id}");
                    Ok(ObjectSummary::new(
                        id,
                        "photos/album",
                        title,
                        "photos",
                        updated_at,
                        deep_link,
                    )
                    // Only its owner can name an album.
                    .with_by_others(caller.is_some_and(|caller| caller != owner)))
                })
                .collect()
        })
    }
}
