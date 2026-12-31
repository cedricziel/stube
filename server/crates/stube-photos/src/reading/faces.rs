//! The faces that the photo worker found in a photo (photo-intelligence design D11).

use stube_ml_proto::catalog::CatalogEntry;
use stube_ml_proto::wire::Face;
use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{ModuleCtx, Problem};
use uuid::Uuid;

use super::people;

/// From this overlap on, two boxes hold the same face.
const SAME: f32 = 0.5;
/// What a place counts whose face cannot be compared: a removed one, or one of another model.
/// Less than a face that is recognised, so that it only decides when there is none.
const UNKNOWN: f32 = 0.2;
/// By how much a turn has to fit better than the others: more than sums of the same numbers in
/// another order differ.
const CLEAR: f32 = 0.01;

/// What is known about a place in a photo from before.
struct Known {
    id: Uuid,
    at: Vec<f32>,
    /// The face there, if it can be compared with new ones.
    vector: Vec<f32>,
}

/// Stores `faces` instead of those that were found in `asset` before. A face in the place of an
/// older one takes over its row, and with it the person and who it is not. A face that somebody
/// removed for good stays away. Returns the people who lost a face.
pub(super) async fn store(
    tx: &mut HouseholdTx,
    model: &CatalogEntry,
    asset: Uuid,
    revision: i64,
    faces: &[Face],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let model = model.key.to_string();
    let (mut known, old, same_picture) = known_in(tx, &model, asset, revision).await?;
    let turn = if same_picture {
        0
    } else {
        turn_of(&known, faces)
    };
    if turn > 0 {
        for place in &mut known {
            place.at = turned(&place.at, turn);
        }
    }
    let (old, removed) = known.split_at(old);
    if turn > 0 {
        for place in removed {
            sqlx::query(
                "UPDATE m_photos.ml_face_suppressions SET box = $4 \
                 WHERE household_id = $1 AND asset_id = $2 AND id = $3",
            )
            .bind(tx.household())
            .bind(asset)
            .bind(place.id)
            .bind(&place.at)
            .execute(tx.conn())
            .await?;
        }
    }

    let faces: Vec<&Face> = faces
        .iter()
        .filter(|face| !removed.iter().any(|r| overlap(&r.at, &face.box_) >= SAME))
        .collect();
    let mut ids: Vec<Option<Uuid>> = vec![None; faces.len()];
    for (place, face) in pairs(old, &faces) {
        ids[face] = Some(old[place].id);
    }
    let kept: Vec<Uuid> = ids.iter().flatten().copied().collect();
    let lost: Vec<Option<Uuid>> = sqlx::query_scalar(
        "DELETE FROM m_photos.ml_faces \
         WHERE household_id = $1 AND asset_id = $2 AND id <> ALL($3) RETURNING person_id",
    )
    .bind(tx.household())
    .bind(asset)
    .bind(kept)
    .fetch_all(tx.conn())
    .await?;
    for (face, id) in faces.into_iter().zip(ids) {
        let id = id.unwrap_or_else(Uuid::now_v7);
        write(tx, &model, asset, revision, id, face).await?;
    }
    Ok(lost.into_iter().flatten().collect())
}

/// Deletes the faces of `asset`, and people without a name who have no other.
pub(super) async fn forget(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asset: Uuid,
) -> Result<(), Problem> {
    // The rows in order first, as everything that changes several faces locks them.
    let people: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT person_id FROM m_photos.ml_faces \
         WHERE household_id = $1 AND asset_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    sqlx::query("DELETE FROM m_photos.ml_faces WHERE household_id = $1 AND asset_id = $2")
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let people: Vec<Uuid> = people.into_iter().flatten().collect();
    people::delete_emptied(ctx, tx, &people).await
}

/// The faces found in `asset` before, then the places of removed ones, how many of them are
/// faces, and whether those were found in this same picture.
async fn known_in(
    tx: &mut HouseholdTx,
    model: &str,
    asset: Uuid,
    revision: i64,
) -> Result<(Vec<Known>, usize, bool), sqlx::Error> {
    // Locked, so that nobody gives a face another person until this is stored.
    let faces: Vec<(Uuid, Vec<f32>, Vec<f32>, bool)> = sqlx::query_as(
        "SELECT id, box, CASE WHEN model_key = $3 THEN embedding ELSE '{}' END, \
           asset_revision = $4 FROM m_photos.ml_faces \
         WHERE household_id = $1 AND asset_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(asset)
    .bind(model)
    .bind(revision)
    .fetch_all(tx.conn())
    .await?;
    let removed: Vec<(Uuid, Vec<f32>)> = sqlx::query_as(
        "SELECT id, box FROM m_photos.ml_face_suppressions \
         WHERE household_id = $1 AND asset_id = $2 ORDER BY id",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_all(tx.conn())
    .await?;
    let count = faces.len();
    let same_picture = faces.iter().any(|(.., same)| *same);
    let faces = faces
        .into_iter()
        .map(|(id, at, vector, _)| (id, at, vector));
    let removed = removed.into_iter().map(|(id, at)| (id, at, Vec::new()));
    let known = faces.chain(removed);
    let known = known.map(|(id, at, vector)| Known { id, at, vector });
    Ok((known.collect(), count, same_picture))
}

/// Writes a face as `id`. One that is there already keeps its person. Either is compared with
/// the others again.
async fn write(
    tx: &mut HouseholdTx,
    model: &str,
    asset: Uuid,
    revision: i64,
    id: Uuid,
    face: &Face,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
           model_key, box, landmarks, score, quality, embedding, assignment) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'pending') \
         ON CONFLICT (household_id, id) DO UPDATE SET \
           asset_revision = excluded.asset_revision, model_key = excluded.model_key, \
           box = excluded.box, landmarks = excluded.landmarks, score = excluded.score, \
           quality = excluded.quality, embedding = excluded.embedding, settled = false, \
           seed_tried = false, updated_at = now()",
    )
    .bind(tx.household())
    .bind(id)
    .bind(asset)
    .bind(revision)
    .bind(model)
    .bind(&face.box_[..])
    .bind(face.landmarks.concat())
    .bind(face.score)
    .bind(face.quality)
    .bind(&face.embedding)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// By how many quarters the photo was turned clockwise since `known`: the turn that brings the
/// places onto the faces most like theirs. None when no turn is clearly best, as for a face in
/// the middle. The number of places alone would swap two people who stand side by side.
fn turn_of(known: &[Known], faces: &[Face]) -> usize {
    let faces: Vec<&Face> = faces.iter().collect();
    let fits: [f32; 4] = [0, 1, 2, 3].map(|turn| {
        let places: Vec<Known> = known
            .iter()
            .map(|place| Known {
                id: place.id,
                at: turned(&place.at, turn),
                vector: place.vector.clone(),
            })
            .collect();
        pairs(&places, &faces)
            .into_iter()
            .map(|(place, face)| likeness(&places[place].vector, &faces[face].embedding))
            .sum()
    });
    (1..fits.len())
        .find(|&turn| {
            (0..fits.len()).all(|other| other == turn || fits[turn] > fits[other] + CLEAR)
        })
        .unwrap_or(0)
}

/// From 0 for different faces to 1 for the same, and `UNKNOWN` without a vector to compare.
fn likeness(before: &[f32], now: &[f32]) -> f32 {
    if before.is_empty() {
        return UNKNOWN;
    }
    let cosine: f32 = before.iter().zip(now).map(|(a, b)| a * b).sum();
    cosine.max(0.0)
}

/// Where the box `at` is after `quarters` clockwise turns of the photo.
fn turned(at: &[f32], quarters: usize) -> Vec<f32> {
    (0..quarters).fold(at.to_vec(), |at, _| match at[..] {
        [x, y, w, h] => vec![1.0 - y - h, x, h, w],
        _ => at,
    })
}

/// Which place holds which face, those that overlap most first. Each is used once.
fn pairs(places: &[Known], faces: &[&Face]) -> Vec<(usize, usize)> {
    let mut near: Vec<(f32, usize, usize)> = Vec::new();
    for (place, known) in places.iter().enumerate() {
        for (face, found) in faces.iter().enumerate() {
            let shared = overlap(&known.at, &found.box_);
            if shared >= SAME {
                near.push((shared, place, face));
            }
        }
    }
    near.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (_, place, face) in near {
        if pairs.iter().all(|&(p, f)| p != place && f != face) {
            pairs.push((place, face));
        }
    }
    pairs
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
