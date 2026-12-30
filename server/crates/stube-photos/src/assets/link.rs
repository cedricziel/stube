//! What a single-photo share link needs: the answer a visitor gets, and the object
//! resolver that lets the core's share-link routes name one photo.

use serde::Serialize;
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::Problem;
use stube_sdk::scope::{Actor, TxScope};
use stube_sdk::{BoxFuture, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{download_name, visible_asset};

/// What `GET /assets/{id}` answers a share link instead of `PhotosAsset`: enough to show the
/// picture and nothing else, so a new field there never reaches a link.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosLinkAsset {
    /// The global asset id, `stube:photos:asset:<uuid>`.
    id: String,
    /// `photo` or `video`.
    kind: String,
    /// `pending`, `ready` or `failed`.
    state: String,
    /// Pixel size as displayed, after orientation.
    width: Option<i32>,
    height: Option<i32>,
}

/// The asset `id` as a share link may see it; see [`visible_asset`] for the refusals.
pub(crate) async fn get_link_asset(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    include_hidden: bool,
) -> Result<PhotosLinkAsset, Problem> {
    let (tx, row) = visible_asset(ctx, scope, principal, id, include_hidden).await?;
    tx.commit().await?;
    let id =
        GlobalId::from_parts("photos", "asset", id).map_err(|error| Problem::internal(&error))?;
    Ok(PhotosLinkAsset {
        id: id.to_string(),
        kind: row.kind,
        state: row.state,
        width: row.width,
        height: row.height,
    })
}

/// The resolver for `photos/asset`: photos only, so that no link to a video can be made.
///
/// Whoever may view a photo through an album can resolve it, so the title is never the
/// owner's file name. A share link resolves nothing: the title holds the capture date.
pub(crate) struct AssetResolver;

impl ObjectResolver for AssetResolver {
    fn object_type(&self) -> &'static str {
        "photos/asset"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            if matches!(scope.actor(), Actor::Principal(principal) if principal.kind() == PrincipalKind::Link)
            {
                return Ok(Vec::new());
            }
            let uuids: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(
                Uuid,
                time::PrimitiveDateTime,
                String,
                String,
                OffsetDateTime,
            )> = sqlx::query_as(
                "SELECT id, taken_local, file_name, media_type, updated_at \
                       FROM m_photos.assets \
                      WHERE household_id = core.current_household() AND id = ANY($1) \
                        AND kind = 'photo' AND trashed_at IS NULL",
            )
            .bind(uuids)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, taken, file_name, media_type, updated_at)| {
                    let id = GlobalId::from_parts("photos", "asset", id)
                        .map_err(|error| Problem::internal(&error))?;
                    let deep_link = format!("/photos/asset/{id}");
                    let mut summary = ObjectSummary::new(
                        id,
                        "photos/asset",
                        download_name(taken, &file_name),
                        "photos",
                        updated_at,
                        deep_link,
                    );
                    summary.mime = Some(media_type);
                    Ok(summary)
                })
                .collect()
        })
    }
}
