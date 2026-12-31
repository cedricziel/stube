//! The faces that the photo worker found in a photo (photo-intelligence design D11).

use stube_ml_proto::catalog::CatalogEntry;
use stube_ml_proto::wire::Face;
use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

/// From this overlap on, two boxes hold the same face.
const SAME: f32 = 0.5;

/// Stores `faces` instead of those that were found in `asset` before. A face that somebody
/// removed for good stays away.
pub(super) async fn store(
    tx: &mut HouseholdTx,
    model: &CatalogEntry,
    asset: Uuid,
    revision: i64,
    faces: &[Face],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM m_photos.ml_faces WHERE household_id = $1 AND asset_id = $2")
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await?;
    let removed: Vec<Vec<f32>> = sqlx::query_scalar(
        "SELECT box FROM m_photos.ml_face_suppressions WHERE household_id = $1 AND asset_id = $2",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_all(tx.conn())
    .await?;
    for face in faces {
        if removed.iter().any(|at| overlap(at, &face.box_) >= SAME) {
            continue;
        }
        sqlx::query(
            "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
               model_key, box, landmarks, score, quality, embedding, assignment) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'pending')",
        )
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(asset)
        .bind(revision)
        .bind(model.key.to_string())
        .bind(&face.box_[..])
        .bind(face.landmarks.concat())
        .bind(face.score)
        .bind(face.quality)
        .bind(&face.embedding)
        .execute(tx.conn())
        .await?;
    }
    Ok(())
}

/// How much two boxes of x, y, width and height share, as a part of what both cover together.
fn overlap(a: &[f32], b: &[f32]) -> f32 {
    let (&[ax, ay, aw, ah], &[bx, by, bw, bh]) = (a, b) else {
        return 0.0;
    };
    let width = (ax + aw).min(bx + bw) - ax.max(bx);
    let height = (ay + ah).min(by + bh) - ay.max(by);
    let shared = width.max(0.0) * height.max(0.0);
    let both = aw * ah + bw * bh - shared;
    if both > 0.0 { shared / both } else { 0.0 }
}
