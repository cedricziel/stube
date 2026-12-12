//! Writes a Live Photo pairing plan inside the caller's transaction (design D3, "Lifecycle").
//!
//! Only the gated `photos.pair` job calls [`reconcile`].

use stube_sdk::HouseholdTx;
use stube_sdk::authz::Authz;
use stube_sdk::db::sqlx;
use uuid::Uuid;

use crate::pairing_plan::{self, Guards, PairError, Plan};
use crate::sidecar;

/// What [`reconcile`] wrote; every vector is sorted.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// `(photo, video)` pairs stored.
    pub set: Vec<(Uuid, Uuid)>,
    /// Videos whose `motion_of` was cleared.
    pub cleared: Vec<Uuid>,
    /// Planned pairs not written because a row changed after planning.
    pub skipped: Vec<(Uuid, Uuid)>,
    /// The plan was for a group too big to weigh and set nothing.
    pub overflow: bool,
}

/// Takes the pairing lock, plans for `seeds` and applies the plan.
pub(crate) async fn reconcile(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    seeds: &[Uuid],
) -> Result<Outcome, PairError> {
    sidecar::lock_pairing(tx).await?;
    let (plan, guards) = pairing_plan::plan_guarded(tx, authz, seeds).await?;
    Ok(apply(tx, &plan, &guards).await?)
}

/// Clears every video in `plan.clear`, then stores each pair in `plan.set` that is still
/// valid. A Files update can change a row between planning and writing without taking the
/// pairing lock, so a pair is written only while the clip still has the space, folder and
/// etag the plan read and the still is still `ready`, untrashed and in that space and
/// folder; otherwise the
/// pair is skipped and the trigger for whatever changed the row repairs it. Clearing is
/// always safe and is never re-checked.
pub(crate) async fn apply(
    tx: &mut HouseholdTx,
    plan: &Plan,
    guards: &Guards,
) -> Result<Outcome, sqlx::Error> {
    let household = tx.household();
    let mut cleared: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE m_photos.assets SET motion_of = NULL, revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = ANY($2) AND motion_of IS NOT NULL RETURNING id",
    )
    .bind(household)
    .bind(&plan.clear)
    .fetch_all(tx.conn())
    .await?;
    cleared.sort();

    let mut set = Vec::new();
    let mut skipped = Vec::new();
    for &(photo, video) in &plan.set {
        let Some(guard) = guards.get(&video) else {
            skipped.push((photo, video));
            continue;
        };
        let still_ready = sqlx::query(
            "SELECT 1 FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2 AND kind = 'photo' AND state = 'ready' \
               AND trashed_at IS NULL AND space_id = $3 AND folder_path = $4 FOR SHARE",
        )
        .bind(household)
        .bind(photo)
        .bind(guard.space)
        .bind(&guard.folder)
        .fetch_optional(tx.conn())
        .await?
        .is_some();
        let written = still_ready
            && sqlx::query(
                "UPDATE m_photos.assets SET motion_of = $2, revision = revision + 1, \
                   updated_at = now() \
                 WHERE household_id = $1 AND id = $3 AND kind = 'video' AND motion_of IS NULL \
                   AND state = 'ready' AND trashed_at IS NULL AND space_id = $4 \
                   AND folder_path = $5 AND file_etag = $6",
            )
            .bind(household)
            .bind(photo)
            .bind(video)
            .bind(guard.space)
            .bind(&guard.folder)
            .bind(&guard.etag)
            .execute(tx.conn())
            .await?
            .rows_affected()
                == 1;
        if written {
            set.push((photo, video));
        } else {
            skipped.push((photo, video));
        }
    }
    Ok(Outcome {
        set,
        cleared,
        skipped,
        overflow: plan.overflow,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pairing_plan::tests::{Spec, clip, insert, motion_of, pair, photo};
    use crate::test_support::{begin, engine, household, migrated};

    async fn planned(tx: &mut HouseholdTx, seeds: &[Uuid]) -> (Plan, Guards) {
        pairing_plan::plan_guarded(tx, &engine(), seeds)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn reconcile_pairs_a_ready_heic_and_mov() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;

        let outcome = reconcile(&mut tx, &engine(), &[still]).await.unwrap();

        assert_eq!(
            outcome,
            Outcome {
                set: vec![(still, video)],
                ..Outcome::default()
            }
        );
        assert_eq!(motion_of(&mut tx, video).await, Some(still));
    }

    #[tokio::test]
    async fn reconcile_swaps_clips_in_one_transaction() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let spec = |name, identifier| Spec {
            identifier: Some(identifier),
            ..photo(name, space)
        };
        let p = insert(&mut tx, &spec("P.HEIC", "X")).await;
        let q = insert(&mut tx, &spec("Q.HEIC", "Y")).await;
        let v1 = insert(
            &mut tx,
            &Spec {
                identifier: Some("Y"),
                ..clip("V1.MOV", space)
            },
        )
        .await;
        let v2 = insert(
            &mut tx,
            &Spec {
                identifier: Some("X"),
                ..clip("V2.MOV", space)
            },
        )
        .await;
        pair(&mut tx, p, v1).await;
        pair(&mut tx, q, v2).await;

        let outcome = reconcile(&mut tx, &engine(), &[p]).await.unwrap();

        let mut cleared = vec![v1, v2];
        cleared.sort();
        assert_eq!(outcome.cleared, cleared);
        assert_eq!(outcome.skipped, vec![]);
        assert_eq!(motion_of(&mut tx, v1).await, Some(q));
        assert_eq!(motion_of(&mut tx, v2).await, Some(p));
    }

    #[tokio::test]
    async fn reconcile_is_idempotent() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        reconcile(&mut tx, &engine(), &[still]).await.unwrap();

        assert_eq!(
            reconcile(&mut tx, &engine(), &[still]).await.unwrap(),
            Outcome::default()
        );
    }

    #[tokio::test]
    async fn apply_skips_a_pair_whose_clip_changed_after_planning() {
        let space = Uuid::now_v7();
        let changes = [
            (
                "etag",
                "UPDATE m_photos.assets SET file_etag = 'other' WHERE id = $1",
            ),
            (
                "pending",
                "UPDATE m_photos.assets SET state = 'pending' WHERE id = $1",
            ),
            (
                "trashed",
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            ),
            (
                "space",
                "UPDATE m_photos.assets SET space_id = gen_random_uuid() WHERE id = $1",
            ),
            (
                "already paired",
                "UPDATE m_photos.assets SET motion_of = (SELECT id FROM m_photos.assets WHERE kind = 'photo' LIMIT 1) WHERE id = $1",
            ),
        ];
        for (label, change) in changes {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
            let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
            let (plan, guards) = planned(&mut tx, &[still]).await;
            sqlx::query(change)
                .bind(video)
                .execute(tx.conn())
                .await
                .unwrap();
            let before = motion_of(&mut tx, video).await;

            let outcome = apply(&mut tx, &plan, &guards).await.unwrap();

            assert_eq!(outcome.skipped, vec![(still, video)], "{label}");
            assert!(outcome.set.is_empty(), "{label}");
            assert_eq!(motion_of(&mut tx, video).await, before, "{label}");
        }
    }

    #[tokio::test]
    async fn apply_skips_a_pair_whose_still_left_ready_or_moved_space() {
        let space = Uuid::now_v7();
        let changes = [
            (
                "pending",
                "UPDATE m_photos.assets SET state = 'pending' WHERE id = $1",
            ),
            (
                "trashed",
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            ),
            (
                "space",
                "UPDATE m_photos.assets SET space_id = gen_random_uuid() WHERE id = $1",
            ),
        ];
        for (label, change) in changes {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
            let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
            let (plan, guards) = planned(&mut tx, &[still]).await;
            sqlx::query(change)
                .bind(still)
                .execute(tx.conn())
                .await
                .unwrap();

            let outcome = apply(&mut tx, &plan, &guards).await.unwrap();

            assert_eq!(outcome.skipped, vec![(still, video)], "{label}");
            assert_eq!(motion_of(&mut tx, video).await, None, "{label}");
        }
    }

    #[tokio::test]
    async fn apply_skips_a_pair_whose_folder_changed_after_planning() {
        let space = Uuid::now_v7();
        for moved in ["clip", "still"] {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
            let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
            let (plan, guards) = planned(&mut tx, &[still]).await;
            assert_eq!(plan.set, vec![(still, video)]);
            let target = if moved == "clip" { video } else { still };
            sqlx::query("UPDATE m_photos.assets SET folder_path = 'Moved' WHERE id = $1")
                .bind(target)
                .execute(tx.conn())
                .await
                .unwrap();

            let outcome = apply(&mut tx, &plan, &guards).await.unwrap();

            assert_eq!(outcome.skipped, vec![(still, video)], "{moved}");
            assert_eq!(motion_of(&mut tx, video).await, None, "{moved}");
        }
    }

    #[tokio::test]
    async fn apply_clears_even_when_the_clip_changed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("OTHER.MOV", space)).await;
        pair(&mut tx, still, video).await;
        let (plan, guards) = planned(&mut tx, &[still]).await;
        assert_eq!(plan.clear, vec![video]);
        sqlx::query(
            "UPDATE m_photos.assets SET file_etag = 'changed', state = 'pending' WHERE id = $1",
        )
        .bind(video)
        .execute(tx.conn())
        .await
        .unwrap();

        let outcome = apply(&mut tx, &plan, &guards).await.unwrap();

        assert_eq!(outcome.cleared, vec![video]);
        assert_eq!(motion_of(&mut tx, video).await, None);
    }

    #[tokio::test]
    async fn reconcile_holds_the_pairing_lock() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        reconcile(&mut tx, &engine(), &[]).await.unwrap();

        let free: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!("stube/photos/sidecar-pairing/{}", home.uuid()))
                .fetch_one(db.pool())
                .await
                .unwrap();

        assert!(!free);
    }
}
