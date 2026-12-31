//! New people from faces that belong to nobody yet: the second step of `photos.faces-cluster`
//! (photo-intelligence design D13).
//!
//! This is DBSCAN: a face with at least `min_faces` within `cluster_distance`, itself included,
//! is the core of a person, and cores near each other are the same person. Only the faces that
//! were not tried yet, and what is near them, can have become a new person.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use stube_ml_proto::catalog::FaceThresholds;
use stube_sdk::ModuleCtx;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobCtx, JobOutcome};
use stube_sdk::scope::{HouseholdTx, TxScope};
use time::OffsetDateTime;
use uuid::Uuid;

use super::batch::is_wanted;
use super::cluster::{FACES, PAGE, give, is_on, likeness, lock};
use super::work::Work;
use super::{database, people};
use crate::derive::cancellation_requested;
use crate::extract::{permanent, retry};

/// After this many faces, or this many pairs of near ones, no more are looked at from here.
pub(super) const MOST: usize = 2000;
const PAIRS: usize = 5_000_000;
/// How many faces are looked at in one pass over the faces of the household.
const ASKED: usize = 500;

/// A face without a person.
#[derive(Debug, sqlx::FromRow)]
struct Face {
    id: Uuid,
    asset_id: Uuid,
    quality: f32,
    embedding: Vec<f32>,
    updated_at: OffsetDateTime,
}

/// Looks for new people around the next faces that were not tried yet. Returns whether to go
/// on: not when there are none, and not when others hold all that is left. No more than about
/// `most` faces are looked at.
pub(super) async fn seed(
    ctx: &ModuleCtx,
    job: &JobCtx,
    model: &str,
    limits: FaceThresholds,
    most: usize,
) -> Result<bool, JobOutcome> {
    let scope = &job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
    let untried: Vec<Face> = sqlx::query_as(
        "SELECT id, asset_id, quality, embedding, updated_at FROM m_photos.ml_faces \
         WHERE household_id = $1 AND model_key = $2 AND person_id IS NULL AND NOT seed_tried \
         ORDER BY id LIMIT $3",
    )
    .bind(tx.household())
    .bind(model)
    .bind(FACES)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| database())?;
    drop(tx);
    if untried.is_empty() {
        return Ok(false);
    }
    let tried: Vec<_> = untried
        .iter()
        .map(|face| (face.id, face.asset_id, face.updated_at))
        .collect();
    let clear: Vec<Face> = untried
        .into_iter()
        .filter(|face| face.quality >= limits.min_quality)
        .collect();
    let Some(mut around) = Around::explore(ctx, job, scope, model, limits, clear, most).await?
    else {
        return Ok(false);
    };
    let mut groups = around.groups(min_faces(limits));
    // Two of them can be one person, joined by a face that was not looked at. So only the first
    // is made, with all its faces, and the others are looked for again.
    let is_cut = around.is_cut && !groups.is_empty();
    if is_cut {
        let start = groups.swap_remove(0).swap_remove(0);
        let Some(grown) = around.grow(ctx, job, scope, model, limits, start).await? else {
            return Ok(false);
        };
        (around, groups) = (grown.0, vec![grown.1]);
    }
    let groups: Vec<Vec<&Face>> = groups
        .iter()
        .map(|group| {
            group
                .iter()
                .filter_map(|place| around.face(*place))
                .collect()
        })
        .collect();
    if !is_wanted(ctx, scope, Work::Faces).await? {
        return Ok(false);
    }
    let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
    let created = store(&mut tx, &tried, &groups, is_cut)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "new people could not be stored");
            database()
        })?;
    let Some(created) = created else {
        return Ok(false);
    };
    for person in created {
        people::publish(
            ctx,
            &mut tx,
            people::CREATED,
            person,
            &people::state(1, false),
        )
        .await
        .map_err(|_| retry("event-publish"))?;
    }
    tx.commit().await.map_err(|_| database())?;
    Ok(true)
}

fn min_faces(limits: FaceThresholds) -> usize {
    usize::try_from(limits.min_faces).unwrap_or(usize::MAX)
}

/// The faces that were looked at and those near them, each named by its place in `faces`.
#[derive(Debug, Default)]
struct Around {
    faces: Vec<Face>,
    places: HashMap<Uuid, u32>,
    /// For each face that was looked at, all that are near it, itself included.
    near: BTreeMap<u32, Vec<u32>>,
    /// Whether more was to be looked at.
    is_cut: bool,
}

impl Around {
    /// Looks at `first`, at everything near them, because a new face can make an older one a
    /// core, and from there on at what is near a core. `None` when the job is cancelled.
    async fn explore(
        ctx: &ModuleCtx,
        job: &JobCtx,
        scope: &TxScope,
        model: &str,
        limits: FaceThresholds,
        first: Vec<Face>,
        most: usize,
    ) -> Result<Option<Self>, JobOutcome> {
        let mut around = Self::default();
        let mut next: VecDeque<u32> = first.into_iter().map(|face| around.place(face)).collect();
        let is_first: BTreeSet<u32> = next.iter().copied().collect();
        let mut queued = is_first.clone();
        while !next.is_empty() {
            if cancellation_requested(job) {
                return Ok(None);
            }
            let pairs: usize = around.near.values().map(Vec::len).sum();
            if around.near.len() >= most || pairs >= PAIRS {
                around.is_cut = true;
                break;
            }
            let asked: Vec<u32> = next.drain(..next.len().min(ASKED)).collect();
            around = around.look(ctx, scope, model, limits, &asked).await?;
            for face in asked {
                let near = around.near.get(&face).map_or(&[][..], Vec::as_slice);
                if near.len() >= min_faces(limits) || is_first.contains(&face) {
                    next.extend(near.iter().filter(|near| queued.insert(**near)));
                }
            }
        }
        Ok(Some(around))
    }

    /// Finds all faces of the person that the core `start` belongs to, however many there are.
    /// It does not keep which are near which. `None` when the job is cancelled.
    async fn grow(
        mut self,
        ctx: &ModuleCtx,
        job: &JobCtx,
        scope: &TxScope,
        model: &str,
        limits: FaceThresholds,
        start: u32,
    ) -> Result<Option<(Self, Vec<u32>)>, JobOutcome> {
        let mut next = VecDeque::from([start]);
        let mut group = BTreeSet::from([start]);
        while !next.is_empty() {
            if cancellation_requested(job) {
                return Ok(None);
            }
            self.near.clear();
            let asked: Vec<u32> = next.drain(..next.len().min(ASKED)).collect();
            self = self.look(ctx, scope, model, limits, &asked).await?;
            let cores = self
                .near
                .values()
                .filter(|near| near.len() >= min_faces(limits));
            next.extend(cores.flatten().filter(|near| group.insert(**near)));
        }
        Ok(Some((self, group.into_iter().collect())))
    }

    fn face(&self, place: u32) -> Option<&Face> {
        self.faces.get(usize::try_from(place).ok()?)
    }

    fn place(&mut self, face: Face) -> u32 {
        let new = u32::try_from(self.faces.len()).unwrap_or(u32::MAX);
        let place = *self.places.entry(face.id).or_insert(new);
        if place == new {
            self.faces.push(face);
        }
        place
    }

    /// Finds what is near each of `asked`, in one pass over the household's faces that have no
    /// person.
    async fn look(
        mut self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        model: &str,
        limits: FaceThresholds,
        asked: &[u32],
    ) -> Result<Self, JobOutcome> {
        for place in asked {
            self.near.insert(*place, Vec::new());
        }
        let asked: Arc<[u32]> = asked.into();
        let mut after = Uuid::nil();
        loop {
            let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
            let page: Vec<Face> = sqlx::query_as(
                "SELECT id, asset_id, quality, embedding, updated_at FROM m_photos.ml_faces \
                 WHERE household_id = $1 AND model_key = $2 AND assignment = 'pending' \
                   AND quality >= $3 AND id > $4 ORDER BY id LIMIT $5",
            )
            .bind(tx.household())
            .bind(model)
            .bind(limits.min_quality)
            .bind(after)
            .bind(PAGE)
            .fetch_all(tx.conn())
            .await
            .map_err(|_| database())?;
            drop(tx);
            let Some(last) = page.last() else {
                return Ok(self);
            };
            after = last.id;
            let asked = Arc::clone(&asked);
            let limit = 1.0 - limits.cluster_distance;
            self = tokio::task::spawn_blocking(move || {
                self.add(&asked, page, limit);
                self
            })
            .await
            .map_err(|_| retry("cancelled"))?;
        }
    }

    fn add(&mut self, asked: &[u32], page: Vec<Face>, limit: f32) {
        for face in page {
            let is_near = |place: &&u32| {
                let other = self.face(**place);
                other.is_some_and(|other| likeness(&other.embedding, &face.embedding) >= limit)
            };
            let near: Vec<u32> = asked.iter().filter(is_near).copied().collect();
            if near.is_empty() {
                continue;
            }
            let face = self.place(face);
            for place in near {
                self.near.entry(place).or_default().push(face);
            }
        }
    }

    /// The faces of each new person, a core first. A face near the cores of two goes to the one whose first
    /// core comes first, so that the same faces always make the same people.
    fn groups(&self, min_faces: usize) -> Vec<Vec<u32>> {
        let core = |place: &u32| self.near.get(place).filter(|near| near.len() >= min_faces);
        let mut cores: Vec<u32> = self.near.keys().copied().collect();
        cores.retain(|place| core(place).is_some());
        cores.sort_by_key(|place| self.face(*place).map(|face| face.id));
        let mut taken = BTreeSet::new();
        let mut groups = Vec::new();
        for start in cores {
            if !taken.insert(start) {
                continue;
            }
            let mut group = Vec::new();
            let mut open = vec![start];
            while let Some(place) = open.pop() {
                group.push(place);
                let near = core(&place).into_iter().flatten();
                open.extend(near.filter(|near| taken.insert(**near)));
            }
            if group.len() >= min_faces {
                groups.push(group);
            } else {
                // Others took the faces between them and this one. Its own are free for the next.
                for place in &group {
                    taken.remove(place);
                }
            }
        }
        groups
    }
}

/// Makes a person of each of `groups` and notes which faces were `tried`: none when not all
/// was looked at. A group with a face that was changed, or is
/// held by others, is left for the next run. Returns the people, or `None` when nothing could
/// be stored.
async fn store(
    tx: &mut HouseholdTx,
    tried: &[(Uuid, Uuid, OffsetDateTime)],
    groups: &[Vec<&Face>],
    is_cut: bool,
) -> Result<Option<Vec<Uuid>>, sqlx::Error> {
    if !is_on(tx).await? {
        return Ok(None);
    }
    let members = groups.iter().flatten().map(|face| (face.id, face.asset_id));
    let faces = tried.iter().map(|(id, asset, _)| (*id, *asset));
    let faces: Vec<(Uuid, Uuid)> = faces.chain(members).collect();
    let held = lock(tx, &faces).await?;
    let (whole, broken): (Vec<_>, Vec<_>) = groups.iter().partition(|group| {
        let is_same = |face: &&Face| held.get(&face.id) == Some(&face.updated_at);
        group.iter().all(is_same)
    });
    let left: BTreeSet<Uuid> = broken.into_iter().flatten().map(|face| face.id).collect();
    let tried: Vec<Uuid> = tried
        .iter()
        .filter(|(id, _, updated_at)| {
            !is_cut && !left.contains(id) && held.get(id) == Some(updated_at)
        })
        .map(|(id, ..)| *id)
        .collect();
    if tried.is_empty() && whole.is_empty() {
        return Ok(None);
    }
    sqlx::query(
        "UPDATE m_photos.ml_faces SET seed_tried = true WHERE household_id = $1 AND id = ANY($2)",
    )
    .bind(tx.household())
    .bind(tried)
    .execute(tx.conn())
    .await?;
    let people: Vec<Uuid> = whole.iter().map(|_| Uuid::now_v7()).collect();
    sqlx::query("INSERT INTO m_photos.ml_persons (household_id, id) SELECT $1, unnest($2::uuid[])")
        .bind(tx.household())
        .bind(&people)
        .execute(tx.conn())
        .await?;
    let (faces, owners): (Vec<Uuid>, Vec<Uuid>) = whole
        .iter()
        .zip(&people)
        .flat_map(|(group, person)| group.iter().map(|face| (face.id, *person)))
        .unzip();
    give(tx, &faces, &owners).await?;
    Ok(Some(people))
}
