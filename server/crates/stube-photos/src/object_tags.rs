//! Photos and videos have the tags of their files (object-tags design D4).

use stube_sdk::db::sqlx;
use stube_sdk::{BoxFuture, GlobalId, ModuleCtx, ObjectSummary, Problem, TagSubject, TxScope};
use uuid::Uuid;

/// Tags on `photos/asset` are on its file.
pub(crate) struct AssetTags;

impl TagSubject for AssetTags {
    fn object_type(&self) -> &'static str {
        "photos/asset"
    }

    fn original_type(&self) -> &'static str {
        "files/file"
    }

    fn originals<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>> {
        let statement = "SELECT id, file_id FROM m_photos.assets \
                          WHERE household_id = core.current_household() AND id = ANY($1)";
        Box::pin(pairs(
            ctx,
            scope,
            statement,
            ids,
            [("photos", "asset"), ("files", "file")],
        ))
    }

    fn made_from<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        originals: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>> {
        let statement = "SELECT file_id, id FROM m_photos.assets \
                          WHERE household_id = core.current_household() AND file_id = ANY($1)";
        Box::pin(pairs(
            ctx,
            scope,
            statement,
            originals,
            [("files", "file"), ("photos", "asset")],
        ))
    }

    fn unresolved<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(crate::assets::link::named(ctx, scope, ids, "video"))
    }
}

/// The pairs that `statement` finds for `ids`, as IDs of these two types.
async fn pairs(
    ctx: &ModuleCtx,
    scope: &TxScope,
    statement: &'static str,
    ids: &[GlobalId],
    types: [(&str, &str); 2],
) -> Result<Vec<(GlobalId, GlobalId)>, Problem> {
    let ids: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(statement)
        .bind(ids)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let global = |(module, kind), id| {
        GlobalId::from_parts(module, kind, id).map_err(|error| Problem::internal(&error))
    };
    rows.into_iter()
        .map(|(one, other)| Ok((global(types[0], one)?, global(types[1], other)?)))
        .collect()
}
