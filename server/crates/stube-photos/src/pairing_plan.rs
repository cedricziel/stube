//! A read-only plan for Live Photo pairs (design D3, "Lifecycle").
//!
//! [`plan`] says which `motion_of` values a later layer should write or clear for the
//! assets it was given; it writes nothing.
//!
//! A candidate is a live row of the household that is `ready`, untrashed and in a known
//! space. A video must also have a stored `file_etag`: the motion read refuses a clip
//! without one, so a clip that cannot play is never paired and never hides another. A
//! delayed Files update that sets a row back to `pending` drops it from the plan, which
//! then clears its pair.

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "lifecycle layer 2 applies the plan")
)]

use std::collections::{BTreeSet, HashMap};

use stube_sdk::HouseholdTx;
use stube_sdk::db::sqlx;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pairing::{self, Candidate, Kind};

/// The most candidates one plan weighs; a bigger group plans no new pairs.
const MAX_PLAN_CANDIDATES: usize = 128;

/// What to write: apply `clear` first, then `set`, so no still briefly has two clips.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// `(photo, video)` pairs to store, sorted.
    pub set: Vec<(Uuid, Uuid)>,
    /// Videos whose `motion_of` is to be cleared, sorted.
    pub clear: Vec<Uuid>,
    /// The connected group was too big to weigh, so no new pair is planned.
    pub overflow: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    state: String,
    trashed_at: Option<OffsetDateTime>,
    space_id: Option<Uuid>,
    folder_path: String,
    file_name: String,
    taken_at: OffsetDateTime,
    duration_ms: Option<i32>,
    content_identifier: Option<String>,
    file_etag: Option<String>,
    motion_of: Option<Uuid>,
}

impl Row {
    fn is_candidate(&self) -> bool {
        self.state == "ready"
            && self.trashed_at.is_none()
            && self.space_id.is_some()
            && match self.kind.as_str() {
                "photo" => true,
                "video" => self.file_etag.is_some(),
                _ => false,
            }
    }

    fn candidate(&self) -> Candidate {
        Candidate {
            id: self.id,
            kind: if self.kind == "video" {
                Kind::Video
            } else {
                Kind::Photo
            },
            space_id: self.space_id,
            folder: self.folder_path.clone(),
            file_name: self.file_name.clone(),
            taken_at: self.taken_at,
            duration_ms: self.duration_ms.and_then(|ms| u32::try_from(ms).ok()),
            content_identifier: self.content_identifier.clone(),
        }
    }
}

macro_rules! rows {
    ($filter:literal) => {
        concat!(
            "SELECT a.id, a.kind, a.state, a.trashed_at, a.space_id, a.folder_path, a.file_name, \
             a.taken_at, a.duration_ms, a.content_identifier, a.file_etag, a.motion_of \
             FROM m_photos.assets a WHERE a.household_id = $1 AND ",
            $filter
        )
    };
}

/// The plan for `seeds` and everything connected to them. The caller must hold
/// `sidecar::lock_pairing` for the transaction.
///
/// Revocation does not depend on the size of the group: every stored pair that touches a
/// seed is cleared when a side is no longer a candidate or [`pairing::eligible`] is false,
/// even when the group overflows.
pub(crate) async fn plan(tx: &mut HouseholdTx, seeds: &[Uuid]) -> Result<Plan, sqlx::Error> {
    plan_capped(tx, seeds, MAX_PLAN_CANDIDATES).await
}

async fn plan_capped(
    tx: &mut HouseholdTx,
    seeds: &[Uuid],
    cap: usize,
) -> Result<Plan, sqlx::Error> {
    let household = tx.household();
    let touching: Vec<Row> = sqlx::query_as(rows!(
        "(a.id = ANY($2) OR a.motion_of = ANY($2) OR a.id IN \
          (SELECT s.motion_of FROM m_photos.assets s \
           WHERE s.household_id = $1 AND s.id = ANY($2) AND s.motion_of IS NOT NULL))"
    ))
    .bind(household)
    .bind(seeds)
    .fetch_all(tx.conn())
    .await?;
    let by_id: HashMap<Uuid, &Row> = touching.iter().map(|row| (row.id, row)).collect();

    let mut clear = BTreeSet::new();
    for video in touching.iter().filter(|row| row.kind == "video") {
        let Some(photo) = video.motion_of else {
            continue;
        };
        let valid = by_id.get(&photo).is_some_and(|photo| {
            photo.is_candidate()
                && video.is_candidate()
                && pairing::eligible(&photo.candidate(), &video.candidate())
        });
        if !valid {
            clear.insert(video.id);
        }
    }

    let mut closure: HashMap<Uuid, Row> = HashMap::new();
    let mut frontier: Vec<Uuid> = touching
        .iter()
        .filter(|row| row.is_candidate())
        .map(|row| row.id)
        .collect();
    let mut known: HashMap<Uuid, Row> = touching.into_iter().map(|row| (row.id, row)).collect();
    let mut overflow = false;
    while !frontier.is_empty() {
        for id in frontier.drain(..) {
            if let Some(row) = known.remove(&id) {
                closure.insert(id, row);
            }
        }
        if closure.len() > cap {
            overflow = true;
            break;
        }
        let added = expand(tx, &closure).await?;
        frontier = added
            .iter()
            .filter(|row| !closure.contains_key(&row.id))
            .map(|row| row.id)
            .collect();
        known.extend(added.into_iter().map(|row| (row.id, row)));
    }
    if overflow {
        return Ok(Plan {
            set: Vec::new(),
            clear: clear.into_iter().collect(),
            overflow,
        });
    }

    let candidates: Vec<Candidate> = closure.values().map(Row::candidate).collect();
    let matched: BTreeSet<(Uuid, Uuid)> = pairing::match_motion(&candidates).into_iter().collect();
    let set: BTreeSet<(Uuid, Uuid)> = matched
        .iter()
        .copied()
        .filter(|&(photo, video)| closure[&video].motion_of != Some(photo))
        .collect();
    let overwritten: BTreeSet<Uuid> = matched.iter().map(|&(_, video)| video).collect();
    for video in closure.values().filter(|row| row.kind == "video") {
        let Some(photo) = video.motion_of else {
            continue;
        };
        if !matched.contains(&(photo, video.id)) && !overwritten.contains(&video.id) {
            clear.insert(video.id);
        }
    }
    clear.retain(|video| !set.iter().any(|&(_, set_video)| set_video == *video));
    Ok(Plan {
        set: set.into_iter().collect(),
        clear: clear.into_iter().collect(),
        overflow: false,
    })
}

/// The candidates one step away from `closure`: those sharing a space and identifier, or a
/// space, folder and lower-cased stem, with a member, or stored as a member's pair.
async fn expand(
    tx: &mut HouseholdTx,
    closure: &HashMap<Uuid, Row>,
) -> Result<Vec<Row>, sqlx::Error> {
    let mut identifiers: BTreeSet<(Uuid, &str)> = BTreeSet::new();
    let mut stems: BTreeSet<(Uuid, &str, String)> = BTreeSet::new();
    for row in closure.values() {
        let Some(space) = row.space_id else {
            continue;
        };
        if let Some(identifier) = row.content_identifier.as_deref() {
            identifiers.insert((space, identifier));
        }
        let lower = row.file_name.to_lowercase();
        let stem = lower
            .rsplit_once('.')
            .map_or(lower.as_str(), |(stem, _)| stem);
        stems.insert((space, row.folder_path.as_str(), stem.to_owned()));
    }
    let ids: Vec<Uuid> = closure.keys().copied().collect();
    let (id_spaces, id_values): (Vec<Uuid>, Vec<&str>) = identifiers.into_iter().unzip();
    let (stem_spaces, stem_folders, stem_values) = stems.into_iter().fold(
        (Vec::new(), Vec::new(), Vec::new()),
        |(mut spaces, mut folders, mut values), (space, folder, stem)| {
            spaces.push(space);
            folders.push(folder);
            values.push(stem);
            (spaces, folders, values)
        },
    );
    sqlx::query_as(rows!(
        "a.state = 'ready' AND a.trashed_at IS NULL AND a.space_id IS NOT NULL \
         AND (a.kind = 'photo' OR (a.kind = 'video' AND a.file_etag IS NOT NULL)) \
         AND (a.motion_of = ANY($2) \
              OR a.id IN (SELECT s.motion_of FROM m_photos.assets s \
                          WHERE s.household_id = $1 AND s.id = ANY($2) \
                            AND s.motion_of IS NOT NULL) \
              OR (a.space_id, a.content_identifier) IN \
                 (SELECT * FROM unnest($3::uuid[], $4::text[])) \
              OR (a.space_id, a.folder_path, lower(regexp_replace(a.file_name, '\\.[^.]*$', ''))) \
                 IN (SELECT * FROM unnest($5::uuid[], $6::text[], $7::text[])))"
    ))
    .bind(tx.household())
    .bind(&ids)
    .bind(&id_spaces)
    .bind(&id_values)
    .bind(&stem_spaces)
    .bind(&stem_folders)
    .bind(&stem_values)
    .fetch_all(tx.conn())
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{begin, household, migrated};

    struct Spec {
        kind: &'static str,
        name: &'static str,
        folder: &'static str,
        state: &'static str,
        trashed: bool,
        space: Option<Uuid>,
        identifier: Option<&'static str>,
        etag: bool,
        duration_ms: Option<i32>,
        taken_offset_s: i32,
    }

    fn photo(name: &'static str, space: Uuid) -> Spec {
        Spec {
            kind: "photo",
            name,
            folder: "Photos",
            state: "ready",
            trashed: false,
            space: Some(space),
            identifier: None,
            etag: false,
            duration_ms: None,
            taken_offset_s: 0,
        }
    }

    fn clip(name: &'static str, space: Uuid) -> Spec {
        Spec {
            kind: "video",
            etag: true,
            duration_ms: Some(2000),
            ..photo(name, space)
        }
    }

    async fn insert(tx: &mut HouseholdTx, spec: &Spec) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source, space_id, content_identifier, file_etag, duration_ms, trashed_at) \
             VALUES (core.current_household(), $1, $2, 1, 'managed', $3, 'x/y', 4, $4, $5, $6, \
             now(), now() + make_interval(secs => $7), 'mtime', $8, $9, \
             CASE WHEN $10 THEN 'etag' END, $11, CASE WHEN $12 THEN now() END)",
        )
        .bind(id)
        .bind(Uuid::now_v7())
        .bind(spec.kind)
        .bind(spec.name)
        .bind(spec.folder)
        .bind(spec.state)
        .bind(f64::from(spec.taken_offset_s))
        .bind(spec.space)
        .bind(spec.identifier)
        .bind(spec.etag)
        .bind(spec.duration_ms)
        .bind(spec.trashed)
        .execute(tx.conn())
        .await
        .unwrap();
        id
    }

    async fn pair(tx: &mut HouseholdTx, photo: Uuid, video: Uuid) {
        sqlx::query("UPDATE m_photos.assets SET motion_of = $1 WHERE id = $2")
            .bind(photo)
            .bind(video)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    async fn plan_for(tx: &mut HouseholdTx, seeds: &[Uuid]) -> Plan {
        plan(tx, seeds).await.unwrap()
    }

    #[tokio::test]
    async fn plan_pairs_a_ready_heic_and_mov() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(
            plan,
            Plan {
                set: vec![(still, video)],
                clear: vec![],
                overflow: false
            }
        );
    }

    #[tokio::test]
    async fn plan_ignores_pending_trashed_unscoped_and_etagless_candidates() {
        let space = Uuid::now_v7();
        let cases: Vec<(&str, Spec)> = vec![
            (
                "pending",
                Spec {
                    state: "pending",
                    ..clip("IMG_1.MOV", space)
                },
            ),
            (
                "trashed",
                Spec {
                    trashed: true,
                    ..clip("IMG_1.MOV", space)
                },
            ),
            (
                "unscoped",
                Spec {
                    space: None,
                    ..clip("IMG_1.MOV", space)
                },
            ),
            (
                "etagless",
                Spec {
                    etag: false,
                    ..clip("IMG_1.MOV", space)
                },
            ),
        ];
        for (label, video_spec) in cases {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
            insert(&mut tx, &video_spec).await;

            assert_eq!(
                plan_for(&mut tx, &[still]).await,
                Plan::default(),
                "{label}"
            );
        }
    }

    #[tokio::test]
    async fn plan_clears_a_stale_pair() {
        let space = Uuid::now_v7();
        let other = Uuid::now_v7();
        let cases: Vec<(&str, Spec, Spec)> = vec![
            (
                "clip pending",
                photo("IMG_1.HEIC", space),
                Spec {
                    state: "pending",
                    ..clip("IMG_1.MOV", space)
                },
            ),
            (
                "still in another space",
                Spec {
                    space: Some(other),
                    ..photo("IMG_1.HEIC", space)
                },
                clip("IMG_1.MOV", space),
            ),
            (
                "predicate false",
                photo("IMG_1.HEIC", space),
                Spec {
                    duration_ms: Some(60_000),
                    ..clip("OTHER.MOV", space)
                },
            ),
        ];
        for (label, still_spec, video_spec) in cases {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let still = insert(&mut tx, &still_spec).await;
            let video = insert(&mut tx, &video_spec).await;
            pair(&mut tx, still, video).await;

            let plan = plan_for(&mut tx, &[still]).await;

            assert_eq!(
                plan,
                Plan {
                    set: vec![],
                    clear: vec![video],
                    overflow: false
                },
                "{label}"
            );
        }
    }

    #[tokio::test]
    async fn plan_switches_to_the_better_clip_and_clears_the_old() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let ident = Some("ID-1");
        let still = insert(
            &mut tx,
            &Spec {
                identifier: ident,
                ..photo("IMG_1.HEIC", space)
            },
        )
        .await;
        let old = insert(
            &mut tx,
            &Spec {
                taken_offset_s: 1,
                ..clip("IMG_1.MOV", space)
            },
        )
        .await;
        let better = insert(
            &mut tx,
            &Spec {
                identifier: ident,
                ..clip("RENAMED.MOV", space)
            },
        )
        .await;
        pair(&mut tx, still, old).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(
            plan,
            Plan {
                set: vec![(still, better)],
                clear: vec![old],
                overflow: false
            }
        );
    }

    #[tokio::test]
    async fn plan_follows_the_connected_group_across_identifier_and_stem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let seed = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..photo("A.HEIC", space)
            },
        )
        .await;
        // Same identifier as the seed, different folder: reached by identifier.
        let clip_a = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                folder: "Elsewhere",
                ..clip("X.MOV", space)
            },
        )
        .await;
        // Reached only through the stem of a member found by identifier.
        let still_b = insert(
            &mut tx,
            &Spec {
                folder: "Elsewhere",
                ..photo("X.HEIC", space)
            },
        )
        .await;
        let clip_b = insert(
            &mut tx,
            &Spec {
                folder: "Elsewhere",
                ..clip("x.mov", space)
            },
        )
        .await;

        let plan = plan_for(&mut tx, &[seed]).await;

        let mut expected = vec![(seed, clip_a), (still_b, clip_b)];
        expected.sort();
        assert_eq!(
            plan,
            Plan {
                set: expected,
                clear: vec![],
                overflow: false
            }
        );
    }

    #[tokio::test]
    async fn plan_overflow_plans_no_new_pairs_but_still_clears() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let seed = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..photo("S.HEIC", space)
            },
        )
        .await;
        for _ in 0..6 {
            insert(
                &mut tx,
                &Spec {
                    identifier: Some("ID-1"),
                    ..photo("T.HEIC", space)
                },
            )
            .await;
        }
        let pending = insert(
            &mut tx,
            &Spec {
                state: "pending",
                ..clip("S.MOV", space)
            },
        )
        .await;
        pair(&mut tx, seed, pending).await;

        let plan = plan_capped(&mut tx, &[seed], 3).await.unwrap();

        assert_eq!(
            plan,
            Plan {
                set: vec![],
                clear: vec![pending],
                overflow: true
            }
        );
    }

    #[tokio::test]
    async fn plan_stays_in_its_household() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let other = household(db, "B").await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        tx.commit().await.unwrap();
        let mut tx = begin(db, other).await;
        insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        tx.commit().await.unwrap();

        let mut tx = begin(db, home).await;

        assert_eq!(plan_for(&mut tx, &[still]).await, Plan::default());
    }
}
