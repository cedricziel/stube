//! A read-only plan for Live Photo pairs (design D3, "Lifecycle").
//!
//! [`plan_guarded`] says which `motion_of` values a later layer should write or clear for the
//! assets it was given; it writes nothing.
//!
//! A candidate is a live row of the household that is `ready`, untrashed and in a known
//! space. A video must also have a stored `file_etag`: the motion read refuses a clip
//! without one, so a clip that cannot play is never paired and never hides another. A
//! delayed Files update that sets a row back to `pending` drops it from the plan, which
//! then clears its pair.
//!
//! Connected-group overflow: the group reachable from the seeds is weighed up to a cap.
//! A bigger group plans no new pair, because a partial group could pair a clip that a
//! member outside the weighed part fits better. Stale pairs still clear, since clearing
//! never needs the rest of the group, and no step loads more than the cap plus one row.

use std::collections::{BTreeSet, HashMap, HashSet};

use stube_sdk::HouseholdTx;
use stube_sdk::authz::{Authz, AuthzError, ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pairing::{self, Candidate, Kind};

/// The most candidates one plan weighs; a bigger group plans no new pairs.
const MAX_PLAN_CANDIDATES: usize = 128;

/// Why planning or reconciling failed.
#[derive(Debug)]
pub(crate) enum PairError {
    Database(sqlx::Error),
    Authz(AuthzError),
}

impl From<sqlx::Error> for PairError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<AuthzError> for PairError {
    fn from(error: AuthzError) -> Self {
        Self::Authz(error)
    }
}

/// What to write: set `motion_of` to NULL on every video in `clear`, then store every pair
/// in `set`. In that order no write meets the unique index, whatever the order within each.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// `(photo, video)` pairs to store that are not stored yet, sorted.
    pub set: Vec<(Uuid, Uuid)>,
    /// Every video whose stored `motion_of` is non-null and changes, sorted: stale pairs,
    /// clips of a still that are no longer candidates, and videos `set` moves to another
    /// still.
    pub clear: Vec<Uuid>,
    /// The connected group was too big to weigh, so no new pair is planned.
    pub overflow: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    file_id: Uuid,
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
    link_id: Option<Uuid>,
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
            link_id: self.link_id,
        }
    }
}

macro_rules! rows {
    ($filter:literal) => {
        concat!(
            "SELECT a.id, a.file_id, a.kind, a.state, a.trashed_at, a.space_id, a.folder_path, a.file_name, \
             a.taken_at, a.duration_ms, a.content_identifier, a.file_etag, a.motion_of, a.link_id \
             FROM m_photos.assets a WHERE a.household_id = $1 AND ",
            $filter
        )
    };
}

/// The space, folder and file etag a planned clip had when the plan read it. The apply step
/// writes a pair only while the clip still has all three and the still is in that space
/// and folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Guard {
    pub space: Uuid,
    pub folder: String,
    pub etag: String,
}

/// The [`Guard`] of each video in `set`, by video id.
pub(crate) type Guards = HashMap<Uuid, Guard>;

/// The plan for `seeds` and everything connected to them, with the [`Guards`] of the
/// videos in `set`. The caller must hold `sidecar::lock_pairing` for the transaction.
///
/// Revocation does not depend on the size of the group: every stored pair that touches a
/// seed is cleared when a side is no longer a candidate or [`pairing::eligible`] is false,
/// even when the group overflows.
pub(crate) async fn plan_guarded(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    seeds: &[Uuid],
) -> Result<(Plan, Guards), PairError> {
    plan_capped_guarded(tx, authz, seeds, MAX_PLAN_CANDIDATES).await
}

async fn plan_capped_guarded(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    seeds: &[Uuid],
    cap: usize,
) -> Result<(Plan, Guards), PairError> {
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
    let mut editors = Editors::new(authz);

    let mut clear = BTreeSet::new();
    for video in touching.iter().filter(|row| row.kind == "video") {
        let Some(photo) = video.motion_of else {
            continue;
        };
        let still = by_id.get(&photo).filter(|photo| {
            photo.is_candidate()
                && video.is_candidate()
                && pairing::eligible(&photo.candidate(), &video.candidate())
        });
        let valid = match still {
            Some(still) => editors
                .same(tx, still.file_id, video.file_id)
                .await
                .map_err(PairError::Authz)?,
            None => false,
        };
        if !valid {
            clear.insert(video.id);
        }
    }

    let stale = stale_partners(&touching, seeds);
    let mut closure: HashMap<Uuid, Row> = touching
        .into_iter()
        .filter(|row| Row::is_candidate(row) && !stale.contains(&row.id))
        .map(|row| (row.id, row))
        .collect();
    let mut overflow = closure.len() > cap;
    while !overflow {
        let limit = cap - closure.len() + 1;
        let added = expand(tx, &closure, limit).await?;
        if added.is_empty() {
            break;
        }
        overflow = added.len() >= limit;
        closure.extend(added.into_iter().map(|row| (row.id, row)));
    }

    // Clips that never enter the closure yet still hold a closure still: non-candidates, and
    // clips in another space or folder than their still or from another upload link. The
    // latter can never be eligible, so clearing them is safe even on overflow, and it frees
    // the still for a new pair. A candidate clip of the still's own space, folder and link
    // outside the closure cannot exist
    // without overflow, and with overflow no pair is set, so it conflicts with nothing and
    // must keep its pair.
    let ids: Vec<Uuid> = closure.keys().copied().collect();
    let outside: Vec<Uuid> = sqlx::query_scalar(
        "SELECT v.id FROM m_photos.assets v \
         JOIN m_photos.assets p ON p.household_id = v.household_id AND p.id = v.motion_of \
         WHERE v.household_id = $1 AND v.motion_of = ANY($2) AND NOT v.id = ANY($2) \
           AND (v.state <> 'ready' OR v.trashed_at IS NOT NULL OR v.space_id IS NULL \
                OR v.file_etag IS NULL OR v.kind <> 'video' \
                OR v.space_id IS DISTINCT FROM p.space_id OR v.folder_path <> p.folder_path \
                OR v.link_id IS DISTINCT FROM p.link_id)",
    )
    .bind(household)
    .bind(&ids)
    .fetch_all(tx.conn())
    .await?;
    clear.extend(outside);
    if overflow {
        let plan = Plan {
            set: Vec::new(),
            clear: clear.into_iter().collect(),
            overflow,
        };
        return Ok((plan, Guards::new()));
    }

    let candidates: Vec<Candidate> = closure.values().map(Row::candidate).collect();
    let matched = match_authorized(tx, &mut editors, &closure, &candidates).await?;
    let set: Vec<(Uuid, Uuid)> = matched
        .iter()
        .copied()
        .filter(|&(photo, video)| closure[&video].motion_of != Some(photo))
        .collect();
    clear.extend(
        closure
            .values()
            .filter(|row| row.kind == "video")
            .filter(|row| {
                row.motion_of
                    .is_some_and(|photo| !matched.contains(&(photo, row.id)))
            })
            .map(|row| row.id),
    );
    let guards = guards_for(&set, &closure);
    let plan = Plan {
        set,
        clear: clear.into_iter().collect(),
        overflow: false,
    };
    Ok((plan, guards))
}

/// The rows that are only the stale partner of a seed, in another space or folder or from
/// another upload link: they stay out of the closure, so they cannot pull in their group, and
/// the clear step releases the pair. A seed itself always stays.
fn stale_partners(touching: &[Row], seeds: &[Uuid]) -> HashSet<Uuid> {
    let by_id: HashMap<Uuid, &Row> = touching.iter().map(|row| (row.id, row)).collect();
    let mut stale = HashSet::new();
    for video in touching {
        let Some(photo) = video.motion_of.and_then(|photo| by_id.get(&photo)) else {
            continue;
        };
        if video.space_id == photo.space_id
            && video.folder_path == photo.folder_path
            && video.link_id == photo.link_id
        {
            continue;
        }
        stale.extend(
            [video.id, photo.id]
                .into_iter()
                .filter(|id| !seeds.contains(id)),
        );
    }
    stale
}

fn guards_for(set: &[(Uuid, Uuid)], closure: &HashMap<Uuid, Row>) -> Guards {
    set.iter()
        .filter_map(|&(_, video)| {
            let row = &closure[&video];
            Some((
                video,
                Guard {
                    space: row.space_id?,
                    folder: row.folder_path.clone(),
                    etag: row.file_etag.clone()?,
                },
            ))
        })
        .collect()
}

/// Matches `candidates`, refuses the new pairs whose files have different editors and matches
/// again without them, until no pair is refused. A refused better match therefore
/// never releases the still or the clip it would have displaced.
async fn match_authorized(
    tx: &mut HouseholdTx,
    editors: &mut Editors<'_>,
    closure: &HashMap<Uuid, Row>,
    candidates: &[Candidate],
) -> Result<BTreeSet<(Uuid, Uuid)>, PairError> {
    let mut excluded = HashSet::new();
    loop {
        let matched: BTreeSet<(Uuid, Uuid)> =
            pairing::match_motion_excluding(candidates, &excluded)
                .into_iter()
                .collect();
        let mut refused = false;
        for &(photo, video) in &matched {
            if closure[&video].motion_of != Some(photo)
                && !editors
                    .same(tx, closure[&photo].file_id, closure[&video].file_id)
                    .await?
            {
                excluded.insert((photo, video));
                refused = true;
            }
        }
        if !refused {
            return Ok(matched);
        }
    }
}

/// The accounts and links that can edit Files files, read once per file per plan.
struct Editors<'a> {
    authz: &'a dyn Authz,
    cache: HashMap<Uuid, BTreeSet<SubjectRef>>,
}

impl<'a> Editors<'a> {
    fn new(authz: &'a dyn Authz) -> Self {
        Self {
            authz,
            cache: HashMap::new(),
        }
    }

    async fn of(
        &mut self,
        tx: &mut HouseholdTx,
        file: Uuid,
    ) -> Result<&BTreeSet<SubjectRef>, AuthzError> {
        if let std::collections::hash_map::Entry::Vacant(entry) = self.cache.entry(file) {
            let subjects = self
                .authz
                .list_subjects(tx, &ObjectRef::new("files/file", file), "edit")
                .await?;
            entry.insert(subjects.into_iter().collect());
        }
        Ok(&self.cache[&file])
    }

    /// Whether the same subjects can edit both files, folder grants included.
    async fn same(
        &mut self,
        tx: &mut HouseholdTx,
        photo: Uuid,
        video: Uuid,
    ) -> Result<bool, AuthzError> {
        let photo = self.of(tx, photo).await?.clone();
        Ok(photo == *self.of(tx, video).await?)
    }
}

/// The candidates one step away from `closure`: those sharing a space, folder and identifier,
/// or a space, folder and lower-cased stem, with a member, or stored as the pair of a member in
/// the same space and folder, and always through the same upload link or none, so a crowd from
/// a link never counts for another photo. A stored pair across any of these is stale and never
/// widens the group. The nil UUID stands for no link: `IN` never finds a null. Members are
/// left out, and at most `limit` rows are read.
async fn expand(
    tx: &mut HouseholdTx,
    closure: &HashMap<Uuid, Row>,
    limit: usize,
) -> Result<Vec<Row>, sqlx::Error> {
    let mut identifiers: BTreeSet<(Uuid, Uuid, &str, &str)> = BTreeSet::new();
    let mut stems: BTreeSet<(Uuid, Uuid, &str, String)> = BTreeSet::new();
    for row in closure.values() {
        let Some(space) = row.space_id else {
            continue;
        };
        let link = row.link_id.unwrap_or(Uuid::nil());
        if let Some(identifier) = row.content_identifier.as_deref() {
            identifiers.insert((space, link, row.folder_path.as_str(), identifier));
        }
        let lower = row.file_name.to_lowercase();
        let stem = lower
            .rsplit_once('.')
            .map_or(lower.as_str(), |(stem, _)| stem);
        stems.insert((space, link, row.folder_path.as_str(), stem.to_owned()));
    }
    let ids: Vec<Uuid> = closure.keys().copied().collect();
    let (mut id_spaces, mut id_links, mut id_folders, mut id_values) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (space, link, folder, identifier) in identifiers {
        id_spaces.push(space);
        id_links.push(link);
        id_folders.push(folder);
        id_values.push(identifier);
    }
    let (mut stem_spaces, mut stem_links, mut stem_folders, mut stem_values) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (space, link, folder, stem) in stems {
        stem_spaces.push(space);
        stem_links.push(link);
        stem_folders.push(folder);
        stem_values.push(stem);
    }
    sqlx::query_as(rows!(
        "NOT a.id = ANY($2) AND a.state = 'ready' AND a.trashed_at IS NULL \
         AND a.space_id IS NOT NULL \
         AND (a.kind = 'photo' OR (a.kind = 'video' AND a.file_etag IS NOT NULL)) \
         AND (EXISTS (SELECT 1 FROM m_photos.assets s \
                      WHERE s.household_id = $1 AND s.id = ANY($2) AND s.id = a.motion_of \
                        AND s.space_id = a.space_id AND s.folder_path = a.folder_path \
                        AND s.link_id IS NOT DISTINCT FROM a.link_id) \
              OR EXISTS (SELECT 1 FROM m_photos.assets s \
                         WHERE s.household_id = $1 AND s.id = ANY($2) AND s.motion_of = a.id \
                           AND s.space_id = a.space_id AND s.folder_path = a.folder_path \
                        AND s.link_id IS NOT DISTINCT FROM a.link_id) \
              OR (a.space_id, COALESCE(a.link_id, $10), a.folder_path, a.content_identifier) IN \
                 (SELECT * FROM unnest($3::uuid[], $11::uuid[], $4::text[], $5::text[])) \
              OR (a.space_id, COALESCE(a.link_id, $10), a.folder_path, \
                  lower(regexp_replace(a.file_name, '\\.[^.]*$', ''))) \
                 IN (SELECT * FROM unnest($6::uuid[], $12::uuid[], $7::text[], $8::text[]))) \
         LIMIT $9"
    ))
    .bind(tx.household())
    .bind(&ids)
    .bind(&id_spaces)
    .bind(&id_folders)
    .bind(&id_values)
    .bind(&stem_spaces)
    .bind(&stem_folders)
    .bind(&stem_values)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .bind(Uuid::nil())
    .bind(&id_links)
    .bind(&stem_links)
    .fetch_all(tx.conn())
    .await
}

#[cfg(test)]
pub(crate) mod tests {
    use stube_sdk::Principal;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};

    use super::*;
    use crate::test_support::{begin, engine, household, member, migrated};

    pub(crate) struct Spec {
        pub(crate) kind: &'static str,
        pub(crate) name: &'static str,
        pub(crate) folder: &'static str,
        pub(crate) state: &'static str,
        pub(crate) trashed: bool,
        pub(crate) space: Option<Uuid>,
        pub(crate) identifier: Option<&'static str>,
        pub(crate) etag: bool,
        pub(crate) duration_ms: Option<i32>,
        pub(crate) taken_offset_s: i32,
    }

    pub(crate) fn photo(name: &'static str, space: Uuid) -> Spec {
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

    pub(crate) fn clip(name: &'static str, space: Uuid) -> Spec {
        Spec {
            kind: "video",
            etag: true,
            duration_ms: Some(2000),
            ..photo(name, space)
        }
    }

    pub(crate) async fn insert(tx: &mut HouseholdTx, spec: &Spec) -> Uuid {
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

    pub(crate) async fn pair(tx: &mut HouseholdTx, photo: Uuid, video: Uuid) {
        sqlx::query("UPDATE m_photos.assets SET motion_of = $1 WHERE id = $2")
            .bind(photo)
            .bind(video)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    async fn plan_for(tx: &mut HouseholdTx, seeds: &[Uuid]) -> Plan {
        plan_with(tx, &engine(), seeds).await
    }

    async fn plan_with(tx: &mut HouseholdTx, authz: &dyn Authz, seeds: &[Uuid]) -> Plan {
        let (plan, guards) = plan_guarded(tx, authz, seeds).await.unwrap();
        crate::pairing_apply::apply(tx, &plan, &guards)
            .await
            .unwrap();
        plan
    }

    pub(crate) async fn motion_of(tx: &mut HouseholdTx, video: Uuid) -> Option<Uuid> {
        sqlx::query_scalar("SELECT motion_of FROM m_photos.assets WHERE id = $1")
            .bind(video)
            .fetch_one(tx.conn())
            .await
            .unwrap()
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
    async fn plan_pairs_only_halves_that_came_the_same_way() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (link, other) = (Some(Uuid::now_v7()), Some(Uuid::now_v7()));
        for (of_still, of_clip, paired) in [
            (None, None, true),
            (link, link, true),
            (None, link, false),
            (link, None, false),
            (link, other, false),
        ] {
            let mut tx = begin(db, home).await;
            let space = Uuid::now_v7();
            let same = Some("SAME");
            let still = Spec {
                identifier: same,
                ..photo("IMG_1.HEIC", space)
            };
            let still = insert(&mut tx, &still).await;
            let video = Spec {
                identifier: same,
                ..clip("IMG_1.MOV", space)
            };
            let video = insert(&mut tx, &video).await;
            for (asset, link) in [(still, of_still), (video, of_clip)] {
                sqlx::query("UPDATE m_photos.assets SET link_id = $2 WHERE id = $1")
                    .bind(asset)
                    .bind(link)
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }

            plan_for(&mut tx, &[still]).await;
            let stored = motion_of(&mut tx, video).await;
            assert_eq!(stored, paired.then_some(still), "{of_still:?} {of_clip:?}");

            // A pair stored before the mark changed ends too.
            pair(&mut tx, still, video).await;
            plan_for(&mut tx, &[video]).await;
            let stored = motion_of(&mut tx, video).await;
            assert_eq!(stored, paired.then_some(still), "{of_still:?} {of_clip:?}");
        }
    }

    /// `count` rows of `spec`, all through one upload link.
    async fn from_guests(tx: &mut HouseholdTx, spec: &Spec, count: usize) {
        let mut ids = Vec::new();
        for _ in 0..count {
            ids.push(insert(tx, spec).await);
        }
        sqlx::query("UPDATE m_photos.assets SET link_id = $2 WHERE id = ANY($1)")
            .bind(&ids)
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_crowd_from_a_link_changes_no_pair_it_did_not_bring() {
        type Make = fn(&'static str, Uuid) -> Spec;

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let named = |spec| Spec {
            identifier: Some("SAME"),
            ..spec
        };
        let crowds: [(Make, &str, usize); 3] = [
            (photo, "IMG_1.AVIF", 17),
            (clip, "IMG_1.MP4", 17),
            (clip, "IMG_1.MP4", MAX_PLAN_CANDIDATES + 2),
        ];
        for (make, name, count) in crowds {
            for stored in [true, false] {
                let mut tx = begin(db, home).await;
                let space = Uuid::now_v7();
                let still = insert(&mut tx, &named(photo("IMG_1.HEIC", space))).await;
                let video = insert(&mut tx, &named(clip("IMG_1.MOV", space))).await;
                if stored {
                    pair(&mut tx, still, video).await;
                }
                from_guests(&mut tx, &named(make(name, space)), count).await;

                let plan = plan_for(&mut tx, &[still, video]).await;

                assert!(!plan.overflow, "{name} {count}");
                let kept = motion_of(&mut tx, video).await;
                assert_eq!(kept, Some(still), "{name} {count} stored: {stored}");
            }
        }
    }

    #[tokio::test]
    async fn plan_frees_a_still_from_a_clip_that_came_another_way() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        from_guests(&mut tx, &clip("OLD.MOV", space), 1).await;
        let theirs: Uuid = sqlx::query_scalar(
            "SELECT id FROM m_photos.assets WHERE space_id = $1 AND kind = 'video'",
        )
        .bind(space)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        pair(&mut tx, still, theirs).await;
        let mine = insert(&mut tx, &clip("IMG_1.MOV", space)).await;

        let plan = plan_for(&mut tx, &[mine]).await;

        assert_eq!(plan.clear, [theirs]);
        assert_eq!(motion_of(&mut tx, mine).await, Some(still));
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
        // Same identifier and folder as the seed: reached by identifier.
        let clip_a = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..clip("X.MOV", space)
            },
        )
        .await;
        // Reached only through the stem of a member found by identifier.
        let still_b = insert(
            &mut tx,
            &Spec {
                ..photo("X.HEIC", space)
            },
        )
        .await;
        let clip_b = insert(
            &mut tx,
            &Spec {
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
    async fn plan_does_not_pair_a_copied_identifier_from_another_folder() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let attacker = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "A",
                ..photo("COPY.HEIC", space)
            },
        )
        .await;
        insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "B",
                ..clip("VICTIM.MOV", space)
            },
        )
        .await;

        assert_eq!(plan_for(&mut tx, &[attacker]).await, Plan::default());
    }

    #[tokio::test]
    async fn plan_does_not_let_a_copied_identifier_steal_an_existing_pair() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(
            &mut tx,
            &Spec {
                folder: "B",
                ..photo("IMG_1.HEIC", space)
            },
        )
        .await;
        let victim = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "B",
                ..clip("IMG_1.MOV", space)
            },
        )
        .await;
        pair(&mut tx, still, victim).await;
        let attacker = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "A",
                ..photo("COPY.HEIC", space)
            },
        )
        .await;

        assert_eq!(plan_for(&mut tx, &[attacker]).await, Plan::default());
        assert_eq!(motion_of(&mut tx, victim).await, Some(still));
    }

    #[tokio::test]
    async fn plan_clears_an_existing_cross_folder_identifier_pair() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "A",
                ..photo("COPY.HEIC", space)
            },
        )
        .await;
        let video = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "B",
                ..clip("VICTIM.MOV", space)
            },
        )
        .await;
        pair(&mut tx, still, video).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(
            plan,
            Plan {
                set: vec![],
                clear: vec![video],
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

        let (plan, guards) = plan_capped_guarded(&mut tx, &engine(), &[seed], 3)
            .await
            .unwrap();
        crate::pairing_apply::apply(&mut tx, &plan, &guards)
            .await
            .unwrap();
        assert_eq!(motion_of(&mut tx, pending).await, None);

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
    async fn plan_overflow_keeps_a_valid_pair_it_did_not_load() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let with_id = |name| Spec {
            identifier: Some("ID-1"),
            ..photo(name, space)
        };
        let seed = insert(&mut tx, &with_id("S.HEIC")).await;
        let still = insert(&mut tx, &with_id("T.HEIC")).await;
        insert(&mut tx, &with_id("U1.HEIC")).await;
        insert(&mut tx, &with_id("U2.HEIC")).await;
        let valid = insert(&mut tx, &clip("T.MOV", space)).await;
        pair(&mut tx, still, valid).await;

        // The first ring fills the limit, so the clip of `still` is never loaded.
        let (plan, guards) = plan_capped_guarded(&mut tx, &engine(), &[seed], 3)
            .await
            .unwrap();
        crate::pairing_apply::apply(&mut tx, &plan, &guards)
            .await
            .unwrap();

        assert_eq!(
            plan,
            Plan {
                set: vec![],
                clear: vec![],
                overflow: true
            }
        );
        assert_eq!(motion_of(&mut tx, valid).await, Some(still));
    }

    #[tokio::test]
    async fn plan_clears_a_non_seed_stills_stale_clip_before_pairing_it_again() {
        let space = Uuid::now_v7();
        let cases: Vec<(&str, Spec)> = vec![
            (
                "pending",
                Spec {
                    state: "pending",
                    ..clip("OLD.MOV", space)
                },
            ),
            (
                "trashed",
                Spec {
                    trashed: true,
                    ..clip("OLD.MOV", space)
                },
            ),
            (
                "etagless",
                Spec {
                    etag: false,
                    ..clip("OLD.MOV", space)
                },
            ),
        ];
        for (label, old_spec) in cases {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
            let old = insert(&mut tx, &old_spec).await;
            pair(&mut tx, still, old).await;
            let new = insert(&mut tx, &clip("IMG_1.MOV", space)).await;

            let plan = plan_for(&mut tx, &[new]).await;

            assert_eq!(
                plan,
                Plan {
                    set: vec![(still, new)],
                    clear: vec![old],
                    overflow: false
                },
                "{label}"
            );
            assert_eq!(motion_of(&mut tx, old).await, None, "{label}");
            assert_eq!(motion_of(&mut tx, new).await, Some(still), "{label}");
        }
    }

    #[tokio::test]
    async fn plan_swaps_clips_without_breaking_uniqueness() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let with = |identifier| Spec {
            identifier: Some(identifier),
            ..photo("P.HEIC", space)
        };
        let p = insert(&mut tx, &with("X")).await;
        let q = insert(
            &mut tx,
            &Spec {
                name: "Q.HEIC",
                ..with("Y")
            },
        )
        .await;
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

        let plan = plan_for(&mut tx, &[p]).await;

        let mut clear = vec![v1, v2];
        clear.sort();
        let mut set = vec![(p, v2), (q, v1)];
        set.sort();
        assert_eq!(
            plan,
            Plan {
                set,
                clear,
                overflow: false
            }
        );
        assert_eq!(motion_of(&mut tx, v1).await, Some(q));
        assert_eq!(motion_of(&mut tx, v2).await, Some(p));
    }

    #[tokio::test]
    async fn plan_moves_a_clip_to_another_still_in_either_uuid_order() {
        let space = Uuid::now_v7();
        for p_first in [true, false] {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "A").await;
            let mut tx = begin(db, home).await;
            let (p, q) = if p_first {
                let p = insert(&mut tx, &photo("P.HEIC", space)).await;
                (p, insert(&mut tx, &photo("Q.HEIC", space)).await)
            } else {
                let q = insert(&mut tx, &photo("Q.HEIC", space)).await;
                (insert(&mut tx, &photo("P.HEIC", space)).await, q)
            };
            let moving = insert(
                &mut tx,
                &Spec {
                    identifier: Some("Y"),
                    ..clip("V1.MOV", space)
                },
            )
            .await;
            let staying = insert(&mut tx, &clip("V2.MOV", space)).await;
            sqlx::query("UPDATE m_photos.assets SET content_identifier = 'Y' WHERE id = $1")
                .bind(q)
                .execute(tx.conn())
                .await
                .unwrap();
            pair(&mut tx, p, moving).await;
            pair(&mut tx, q, staying).await;

            let plan = plan_for(&mut tx, &[q]).await;

            let mut clear = vec![moving, staying];
            clear.sort();
            assert_eq!(
                plan,
                Plan {
                    set: vec![(q, moving)],
                    clear,
                    overflow: false
                },
                "p_first={p_first}"
            );
            assert_eq!(motion_of(&mut tx, moving).await, Some(q));
            assert_eq!(motion_of(&mut tx, staying).await, None);
        }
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
    async fn file_of(tx: &mut HouseholdTx, asset: Uuid) -> Uuid {
        sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    fn account_of(principal: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid())
    }

    /// Makes `editor` an editor of the Files file behind `asset`, as `owner` would.
    async fn grant_file_editor(
        tx: &mut HouseholdTx,
        owner: &Principal,
        asset: Uuid,
        editor: &Principal,
    ) {
        let file = file_of(tx, asset).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", file),
            "editor",
            account_of(editor),
        ))];
        engine().write(tx, owner, &add, &[]).await.unwrap();
    }

    #[tokio::test]
    async fn plan_refuses_a_pair_when_a_file_only_editor_of_the_still_could_not_edit_the_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..photo("STILL.HEIC", space)
            },
        )
        .await;
        let video = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..clip("OTHER.MOV", space)
            },
        )
        .await;
        grant_file_editor(&mut tx, &owner, still, &editor).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(plan, Plan::default());
        assert_eq!(motion_of(&mut tx, video).await, None);
    }

    #[tokio::test]
    async fn plan_refuses_a_stem_pair_made_by_renaming_a_still_its_editor_alone_controls() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("UNRELATED.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        grant_file_editor(&mut tx, &owner, still, &editor).await;
        sqlx::query("UPDATE m_photos.assets SET file_name = 'IMG_1.HEIC' WHERE id = $1")
            .bind(still)
            .execute(tx.conn())
            .await
            .unwrap();

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(plan, Plan::default());
        assert_eq!(motion_of(&mut tx, video).await, None);
    }

    #[tokio::test]
    async fn plan_does_not_let_a_file_only_editor_steal_an_existing_pair() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let first = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..clip("IMG_1.MOV", space)
            },
        )
        .await;
        let thief = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..photo("THIEF.HEIC", space)
            },
        )
        .await;
        pair(&mut tx, first, video).await;
        grant_file_editor(&mut tx, &owner, thief, &editor).await;

        let plan = plan_for(&mut tx, &[thief]).await;

        assert_eq!(plan, Plan::default());
        assert_eq!(motion_of(&mut tx, video).await, Some(first));
    }

    #[tokio::test]
    async fn plan_clears_a_stored_pair_whose_editor_sets_diverged_when_reseeded() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        pair(&mut tx, still, video).await;
        grant_file_editor(&mut tx, &owner, still, &editor).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(
            plan,
            Plan {
                set: vec![],
                clear: vec![video],
                overflow: false
            }
        );
        assert_eq!(motion_of(&mut tx, video).await, None);
    }

    #[tokio::test]
    async fn plan_refuses_when_the_clip_has_an_extra_file_only_editor() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        grant_file_editor(&mut tx, &owner, video, &editor).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(plan, Plan::default());
        assert_eq!(motion_of(&mut tx, video).await, None);
    }

    #[tokio::test]
    async fn plan_pairs_files_that_have_the_same_editors() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        grant_file_editor(&mut tx, &owner, still, &editor).await;
        grant_file_editor(&mut tx, &owner, video, &editor).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(plan.set, vec![(still, video)]);
    }

    /// The Files schema as `stube_files::authz::types` declares it, reduced to what the
    /// editor lookup walks: a file inherits `edit` from its parent folder.
    fn engine_with_folders() -> stube_authz::engine::Engine {
        use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};
        let folder = AuthzTypeDef::new("folder")
            .relation("parent", [S::type_("files/folder")])
            .structural_relation("parent")
            .relation("editor", S::SHAREES)
            .permission("edit", ["editor", "parent->edit"])
            .permission("view", ["edit"])
            .visibility("view");
        let file = AuthzTypeDef::new("file")
            .relation("parent", [S::type_("files/folder")])
            .structural_relation("parent")
            .relation("editor", S::SHAREES)
            .permission("edit", ["editor", "parent->edit"])
            .permission("view", ["edit"])
            .visibility("view");
        let core = stube_authz::builtins::builtins();
        let schema = stube_authz::schema::compile(
            core.iter()
                .map(|def| (stube_sdk::CORE_ID, def))
                .chain([("files", &folder), ("files", &file)]),
        )
        .unwrap();
        stube_authz::engine::Engine::new(std::sync::Arc::new(schema))
    }

    #[tokio::test]
    async fn plan_pairs_files_that_inherit_identical_folder_grants() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let engine = engine_with_folders();
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        let folder = Uuid::now_v7();
        let mut add = vec![TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/folder", folder),
            "editor",
            account_of(&editor),
        ))];
        for asset in [still, video] {
            add.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_of(&mut tx, asset).await),
                "parent",
                SubjectRef::new("files/folder", folder),
            )));
        }
        engine.write(&mut tx, &owner, &add, &[]).await.unwrap();

        let plan = plan_with(&mut tx, &engine, &[still]).await;

        assert_eq!(plan.set, vec![(still, video)]);
    }

    #[tokio::test]
    async fn plan_refuses_when_only_one_file_has_a_folder_editor() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let engine = engine_with_folders();
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        let folder = Uuid::now_v7();
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", folder),
                "editor",
                account_of(&editor),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_of(&mut tx, still).await),
                "parent",
                SubjectRef::new("files/folder", folder),
            )),
        ];
        engine.write(&mut tx, &owner, &add, &[]).await.unwrap();

        let plan = plan_with(&mut tx, &engine, &[still]).await;

        assert_eq!(plan, Plan::default());
    }
    #[tokio::test]
    async fn plan_does_not_let_a_file_only_editor_of_another_clip_release_a_valid_pair() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "owner").await;
        let editor = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..photo("IMG_1.HEIC", space)
            },
        )
        .await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        let rival = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-1"),
                ..clip("OTHER.MOV", space)
            },
        )
        .await;
        pair(&mut tx, still, video).await;
        grant_file_editor(&mut tx, &owner, rival, &editor).await;

        for seeds in [[rival], [still]] {
            let plan = plan_for(&mut tx, &seeds).await;

            assert_eq!(plan, Plan::default(), "{seeds:?}");
            assert_eq!(motion_of(&mut tx, video).await, Some(still));
            assert_eq!(motion_of(&mut tx, rival).await, None);
        }
    }

    #[tokio::test]
    async fn plan_does_not_widen_the_group_across_spaces_through_a_stale_pair() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let (space, elsewhere) = (Uuid::now_v7(), Uuid::now_v7());
        let with_x = |name| Spec {
            identifier: Some("X"),
            ..photo(name, space)
        };
        let seed = insert(&mut tx, &with_x("P2.HEIC")).await;
        let own_clip = insert(&mut tx, &clip("P2.MOV", space)).await;
        let stale_still = insert(&mut tx, &with_x("P.HEIC")).await;
        let stale_clip = insert(
            &mut tx,
            &Spec {
                identifier: Some("B-ID"),
                ..clip("V.MOV", elsewhere)
            },
        )
        .await;
        pair(&mut tx, stale_still, stale_clip).await;
        for _ in 0..6 {
            insert(
                &mut tx,
                &Spec {
                    identifier: Some("B-ID"),
                    ..photo("L.HEIC", elsewhere)
                },
            )
            .await;
        }

        let (plan, guards) = plan_capped_guarded(&mut tx, &engine(), &[seed], 6)
            .await
            .unwrap();
        crate::pairing_apply::apply(&mut tx, &plan, &guards)
            .await
            .unwrap();

        assert_eq!(
            plan,
            Plan {
                set: vec![(seed, own_clip)],
                clear: vec![stale_clip],
                overflow: false
            }
        );
    }

    #[tokio::test]
    async fn plan_clears_a_cross_space_stored_clip_before_pairing_its_still_again() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let (space, elsewhere) = (Uuid::now_v7(), Uuid::now_v7());
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let stale = insert(&mut tx, &clip("OLD.MOV", elsewhere)).await;
        pair(&mut tx, still, stale).await;
        let new = insert(&mut tx, &clip("IMG_1.MOV", space)).await;

        let plan = plan_for(&mut tx, &[still]).await;

        assert_eq!(
            plan,
            Plan {
                set: vec![(still, new)],
                clear: vec![stale],
                overflow: false
            }
        );
        assert_eq!(motion_of(&mut tx, stale).await, None);
        assert_eq!(motion_of(&mut tx, new).await, Some(still));
    }

    #[tokio::test]
    async fn plan_clears_a_cross_folder_stored_clip_of_a_non_seed_still() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let stale = insert(
            &mut tx,
            &Spec {
                folder: "Elsewhere",
                ..clip("OLD.MOV", space)
            },
        )
        .await;
        pair(&mut tx, still, stale).await;
        let new = insert(&mut tx, &clip("IMG_1.MOV", space)).await;

        let plan = plan_for(&mut tx, &[new]).await;

        assert_eq!(
            plan,
            Plan {
                set: vec![(still, new)],
                clear: vec![stale],
                overflow: false
            }
        );
        assert_eq!(motion_of(&mut tx, stale).await, None);
        assert_eq!(motion_of(&mut tx, new).await, Some(still));
    }

    #[tokio::test]
    async fn plan_overflow_still_clears_a_cross_space_stored_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let (space, elsewhere) = (Uuid::now_v7(), Uuid::now_v7());
        let with_x = |name| Spec {
            identifier: Some("X"),
            ..photo(name, space)
        };
        let seed = insert(&mut tx, &with_x("S.HEIC")).await;
        let still = insert(&mut tx, &with_x("P.HEIC")).await;
        insert(&mut tx, &with_x("L1.HEIC")).await;
        insert(&mut tx, &with_x("L2.HEIC")).await;
        let stale = insert(&mut tx, &clip("V.MOV", elsewhere)).await;
        pair(&mut tx, still, stale).await;

        let (plan, guards) = plan_capped_guarded(&mut tx, &engine(), &[seed], 3)
            .await
            .unwrap();
        crate::pairing_apply::apply(&mut tx, &plan, &guards)
            .await
            .unwrap();

        assert_eq!(
            plan,
            Plan {
                set: vec![],
                clear: vec![stale],
                overflow: true
            }
        );
        assert_eq!(motion_of(&mut tx, stale).await, None);
    }

    #[tokio::test]
    async fn plan_keeps_a_valid_same_folder_pair_it_reached_through_its_partner() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let seed = insert(&mut tx, &photo("S.HEIC", space)).await;
        let still = insert(
            &mut tx,
            &Spec {
                identifier: Some("Y"),
                ..photo("S.HEIC", space)
            },
        )
        .await;
        let partner = insert(
            &mut tx,
            &Spec {
                identifier: Some("Y"),
                ..clip("ZZ.MOV", space)
            },
        )
        .await;
        pair(&mut tx, still, partner).await;

        let plan = plan_for(&mut tx, &[seed]).await;

        assert_eq!(plan, Plan::default());
        assert_eq!(motion_of(&mut tx, partner).await, Some(still));
    }
}
