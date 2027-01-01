//! `photos.faces-cluster`: gives faces that have no person yet to the person whose faces they
//! are like, and then makes new people of the others (`seed`; photo-intelligence design D13).
//! It needs the face model's limits, not the worker.
//!
//! A face is not `settled` when it is new or got its person since it was last looked at. One
//! without a person is compared with the faces that have one. One with a person makes the faces
//! near it that have none be compared again. So a stranger costs nothing after the first time.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use stube_ml_proto::catalog::{CatalogEntry, FaceThresholds};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobHandler, JobOutcome};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, Contributions, ModuleCtx};
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use super::batch::is_wanted;
use super::work::Work;
use super::{CLUSTER, QUEUE, Reading, database, enqueue, people, people_search, seed};
use crate::derive::cancellation_requested;
use crate::extract::{permanent, retry};

/// How many faces are looked at in one pass over the faces of the household.
pub(super) const FACES: i64 = 500;
/// How many faces one transaction lets be compared again.
const WOKEN: usize = 500;
/// How many of the household's faces are in memory at a time.
pub(super) const PAGE: i64 = 1000;
/// How many of the nearest faces decide.
const NEIGHBOURS: usize = 10;
/// A person with fewer faces than this gets a face that is like only one of them.
const FEW: usize = 3;
/// How long one job runs before it lets others go first. `photos.ml-kick` starts the next.
const BUDGET: Duration = Duration::from_secs(60);

pub(super) struct Handler(pub(super) Reading);

impl JobHandler for Handler {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let reading = self.0.clone();
        Box::pin(async move {
            match group(&reading, &job).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Declares the job and the events about people.
pub(super) fn contribute(contributions: &mut Contributions, reading: &Reading) {
    contributions.add(
        stube_sdk::jobs::JobKind::new(CLUSTER, Arc::new(Handler(reading.clone())))
            .queue(QUEUE)
            .priority(-1)
            .lease(Duration::from_secs(300))
            .max_attempts(10),
    );
    people::contribute(contributions);
    people_search::contribute(contributions, &reading.store);
}

/// Queues the job when a face of the model waits for it. One that already waits is enough.
pub(super) async fn start_if_due(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    model: &CatalogEntry,
) -> Result<(), JobOutcome> {
    let due: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM m_photos.ml_faces \
             WHERE household_id = $1 AND model_key = $2 AND NOT settled) \
           OR EXISTS (SELECT FROM m_photos.ml_faces \
             WHERE household_id = $1 AND model_key = $2 AND person_id IS NULL AND NOT seed_tried)",
    )
    .bind(tx.household())
    .bind(model.key.to_string())
    .fetch_one(tx.conn())
    .await
    .map_err(|_| database())?;
    if !due {
        return Ok(());
    }
    enqueue(
        ctx,
        tx,
        EnqueueRequest::new(CLUSTER, "{}").dedup_key("cluster"),
    )
    .await
}

/// Goes on until no face waits, the time is over, or the household does not want it any more.
async fn group(reading: &Reading, job: &JobCtx) -> Result<(), JobOutcome> {
    let Some(worker) = reading.worker(Work::Faces)? else {
        return Ok(());
    };
    let model = worker.model();
    let limits = model.thresholds.ok_or_else(|| permanent("no-thresholds"))?;
    let ctx = reading.ctx()?;
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let started = Instant::now();
    while started.elapsed() < BUDGET && !cancellation_requested(job) {
        if !is_wanted(ctx, &scope, Work::Faces).await? {
            return Ok(());
        }
        let model = model.key.to_string();
        let waiting = next(ctx, &scope, &model).await?;
        if waiting.is_empty() {
            // New people only from the faces that belong to nobody known.
            if !seed::seed(ctx, job, &model, limits, seed::MOST).await? {
                return Ok(());
            }
            continue;
        }
        let waiting = Arc::new(waiting);
        let found = compare(ctx, &scope, &model, limits, &waiting, PAGE).await?;
        // Without progress the rest is held by others. The next job looks at it again.
        if !write(ctx, &scope, &waiting, &found).await? {
            return Ok(());
        }
    }
    Ok(())
}

/// A face that is not settled.
#[derive(Debug, sqlx::FromRow)]
pub(super) struct Waiting {
    pub(super) id: Uuid,
    asset_id: Uuid,
    person_id: Option<Uuid>,
    embedding: Vec<f32>,
    /// People somebody said it is not.
    rejected: Vec<Uuid>,
    updated_at: OffsetDateTime,
}

/// The next faces to look at.
pub(super) async fn next(
    ctx: &ModuleCtx,
    scope: &TxScope,
    model: &str,
) -> Result<Vec<Waiting>, JobOutcome> {
    let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
    sqlx::query_as(
        "SELECT id, asset_id, person_id, embedding, updated_at, ARRAY( \
             SELECT r.person_id FROM m_photos.ml_face_rejections r \
             WHERE r.household_id = f.household_id AND r.face_id = f.id) AS rejected \
         FROM m_photos.ml_faces f \
         WHERE household_id = $1 AND model_key = $2 AND NOT settled ORDER BY id LIMIT $3",
    )
    .bind(tx.household())
    .bind(model)
    .bind(FACES)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| database())
}

/// A face with a person, and how like it is to the one that was compared: from -1 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Near {
    likeness: f32,
    person: Uuid,
}

/// What a pass over the faces of the household found.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Found {
    /// For each waiting face without a person, the faces most like it, the nearest first. Those
    /// of people it is not are left out.
    pub(super) near: Vec<Vec<Near>>,
    /// How many faces each person has.
    sizes: HashMap<Uuid, usize>,
    /// Settled faces without a person near a waiting one that has one, with their photos.
    pub(super) woken: BTreeMap<Uuid, Uuid>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    asset_id: Uuid,
    person_id: Option<Uuid>,
    embedding: Vec<f32>,
}

/// Compares `waiting` with the household's faces of the same model, `page` at a time.
pub(super) async fn compare(
    ctx: &ModuleCtx,
    scope: &TxScope,
    model: &str,
    limits: FaceThresholds,
    waiting: &Arc<Vec<Waiting>>,
    page: i64,
) -> Result<Found, JobOutcome> {
    let mut found = Found {
        near: vec![Vec::new(); waiting.len()],
        ..Found::default()
    };
    let wakes = waiting.iter().any(|face| face.person_id.is_some());
    let limit = 1.0 - limits.assign_distance;
    let mut after = Uuid::nil();
    loop {
        let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, asset_id, person_id, embedding FROM m_photos.ml_faces \
             WHERE household_id = $1 AND model_key = $2 AND id > $3 \
               AND (person_id IS NOT NULL OR ($4 AND settled)) ORDER BY id LIMIT $5",
        )
        .bind(tx.household())
        .bind(model)
        .bind(after)
        .bind(wakes)
        .bind(page)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| database())?;
        drop(tx);
        let Some(last) = rows.last() else {
            return Ok(found);
        };
        after = last.id;
        // Up to a tenth of a second of computing, away from the threads that answer requests.
        let waiting = Arc::clone(waiting);
        found = tokio::task::spawn_blocking(move || {
            found.add(&waiting, &rows, limit);
            found
        })
        .await
        .map_err(|_| retry("cancelled"))?;
    }
}

impl Found {
    fn add(&mut self, waiting: &[Waiting], rows: &[Row], limit: f32) {
        for row in rows {
            let Some(person) = row.person_id else {
                let is_near = |face: &Waiting| {
                    face.person_id.is_some() && likeness(&face.embedding, &row.embedding) >= limit
                };
                if waiting.iter().any(is_near) {
                    self.woken.insert(row.id, row.asset_id);
                }
                continue;
            };
            *self.sizes.entry(person).or_default() += 1;
            for (face, near) in waiting.iter().zip(&mut self.near) {
                if face.person_id.is_some() || face.rejected.contains(&person) {
                    continue;
                }
                let likeness = likeness(&face.embedding, &row.embedding);
                if likeness < limit {
                    continue;
                }
                // Equal ones stay in the order of their IDs, in which they come.
                let place = near.partition_point(|other| other.likeness >= likeness);
                if place < NEIGHBOURS {
                    near.truncate(NEIGHBOURS - 1);
                    near.insert(place, Near { likeness, person });
                }
            }
        }
    }

    /// The person that the face at `index` belongs to: the one with most of the faces near it,
    /// and of several the one with the nearest. `sizes` says how many faces each has by now.
    fn person(&self, index: usize, sizes: &HashMap<Uuid, usize>) -> Option<Uuid> {
        let near = self.near.get(index)?;
        let mut counts: Vec<(Uuid, usize)> = Vec::new();
        for Near { person, .. } in near {
            match counts.iter_mut().find(|(other, _)| other == person) {
                Some((_, count)) => *count += 1,
                None => counts.push((*person, 1)),
            }
        }
        let most = counts.iter().map(|(_, count)| *count).max()?;
        let (person, count) = *counts.iter().find(|(_, count)| *count == most)?;
        let has_few = sizes.get(&person).is_some_and(|size| *size < FEW);
        (count > 1 || has_few).then_some(person)
    }
}

/// The cosine of two vectors of length 1. In lanes, which the compiler computes together.
pub(super) fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (a, a_rest) = a.as_chunks::<8>();
    let (b, b_rest) = b.as_chunks::<8>();
    let mut sums = [0.0_f32; 8];
    for (a, b) in a.iter().zip(b) {
        for lane in 0..8 {
            sums[lane] += a[lane] * b[lane];
        }
    }
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum();
    sums.iter().sum::<f32>() + rest
}

/// Stores what follows from `found`, except for faces that somebody changed meanwhile. Returns
/// whether to go on with the next faces: not when some of these are held by others, and not
/// once the household has switched faces off.
pub(super) async fn write(
    ctx: &ModuleCtx,
    scope: &TxScope,
    waiting: &[Waiting],
    found: &Found,
) -> Result<bool, JobOutcome> {
    if !is_wanted(ctx, scope, Work::Faces).await? {
        return Ok(false);
    }
    // Without all of them, the faces that wake them are looked at once more.
    let all_woken = wake(ctx, scope, &found.woken).await?;
    let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
    let changed = store(&mut tx, waiting, found, all_woken)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "the groups of faces could not be stored");
            database()
        })?;
    let Some(changed) = changed else {
        return Ok(false);
    };
    for (person, revision, hidden) in changed {
        let data = people::state(revision, hidden);
        people::publish(ctx, &mut tx, people::UPDATED, person, &data)
            .await
            .map_err(|_| retry("event-publish"))?;
    }
    tx.commit().await.map_err(|_| database())?;
    Ok(all_woken)
}

/// Lets `faces`, each with its photo, be compared again. In several transactions, because many
/// strangers can be near one face. Returns whether none was held by others.
async fn wake(
    ctx: &ModuleCtx,
    scope: &TxScope,
    faces: &BTreeMap<Uuid, Uuid>,
) -> Result<bool, JobOutcome> {
    let faces: Vec<(Uuid, Uuid)> = faces.iter().map(|(id, asset)| (*id, *asset)).collect();
    let mut all = true;
    for some in faces.chunks(WOKEN) {
        let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
        let held = lock(&mut tx, some).await.map_err(|_| database())?;
        all &= held.len() == some.len();
        sqlx::query(
            "UPDATE m_photos.ml_faces SET settled = false \
             WHERE household_id = $1 AND id = ANY($2) AND person_id IS NULL",
        )
        .bind(tx.household())
        .bind(Vec::from_iter(held.into_keys()))
        .execute(tx.conn())
        .await
        .map_err(|_| database())?;
        tx.commit().await.map_err(|_| database())?;
    }
    Ok(all)
}

/// Returns the people who got faces, with their revision and whether they are hidden, or `None`
/// when nothing could be stored.
async fn store(
    tx: &mut HouseholdTx,
    waiting: &[Waiting],
    found: &Found,
    all_woken: bool,
) -> Result<Option<Vec<(Uuid, i64, bool)>>, sqlx::Error> {
    if !is_on(tx).await? {
        return Ok(None);
    }
    let faces: Vec<(Uuid, Uuid)> = waiting
        .iter()
        .map(|face| (face.id, face.asset_id))
        .collect();
    let held = lock(tx, &faces).await?;
    let is_same = |face: &&Waiting| held.get(&face.id) == Some(&face.updated_at);
    let assigned = assign(tx, waiting, found, is_same).await?;
    let people: BTreeSet<Uuid> = assigned.kept.iter().map(|(_, person)| *person).collect();

    let settled: Vec<Uuid> = waiting
        .iter()
        .filter(is_same)
        .filter(|face| face.person_id.is_none() || all_woken)
        .map(|face| face.id)
        .filter(|id| !assigned.left.contains(id))
        .collect();
    if settled.is_empty() {
        return Ok(None);
    }
    sqlx::query(
        "UPDATE m_photos.ml_faces SET settled = true WHERE household_id = $1 AND id = ANY($2)",
    )
    .bind(tx.household())
    .bind(settled)
    .execute(tx.conn())
    .await?;
    // These have a person now, so the faces near them are next.
    let (faces, persons): (Vec<Uuid>, Vec<Uuid>) = assigned.kept.into_iter().unzip();
    give(tx, &faces, &persons).await?;
    sqlx::query_as(
        "SELECT id, revision, hidden FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) ORDER BY id",
    )
    .bind(tx.household())
    .bind(Vec::from_iter(people))
    .fetch_all(tx.conn())
    .await
    .map(Some)
}

/// Whether the household still wants its faces grouped. The lock lets a switch-off wait.
pub(super) async fn is_on(tx: &mut HouseholdTx) -> Result<bool, sqlx::Error> {
    let on: Option<bool> = sqlx::query_scalar(
        "SELECT is_on FROM m_photos.ml_face_household_state WHERE household_id = $1 FOR SHARE",
    )
    .bind(tx.household())
    .fetch_optional(tx.conn())
    .await?;
    Ok(on == Some(true))
}

/// Gives each of `faces` the person at the same place in `people`.
pub(super) async fn give(
    tx: &mut HouseholdTx,
    faces: &[Uuid],
    people: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE m_photos.ml_faces f \
         SET person_id = a.person, assignment = 'auto', settled = false, updated_at = now() \
         FROM unnest($2::uuid[], $3::uuid[]) AS a (face, person) \
         WHERE f.household_id = $1 AND f.id = a.face",
    )
    .bind(tx.household())
    .bind(faces)
    .bind(people)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Locks the photos of `faces`, which come second in each pair, and then the faces, in the order that
/// everything else keeps to (D11). Returns the faces and when each last changed. The faces of a
/// photo that is being deleted are left out.
pub(super) async fn lock(
    tx: &mut HouseholdTx,
    faces: &[(Uuid, Uuid)],
) -> Result<HashMap<Uuid, OffsetDateTime>, sqlx::Error> {
    let (faces, photos): (Vec<Uuid>, Vec<Uuid>) = faces.iter().copied().unzip();
    let photos: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_photos.assets \
         WHERE household_id = $1 AND id = ANY($2) ORDER BY id FOR SHARE SKIP LOCKED",
    )
    .bind(tx.household())
    .bind(photos)
    .fetch_all(tx.conn())
    .await?;
    let held: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
        "SELECT id, updated_at FROM m_photos.ml_faces \
         WHERE household_id = $1 AND id = ANY($2) AND asset_id = ANY($3) \
         ORDER BY asset_id, id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(faces)
    .bind(photos)
    .fetch_all(tx.conn())
    .await?;
    Ok(held.into_iter().collect())
}

struct Assigned {
    /// Each face that gets a person, with that person.
    kept: Vec<(Uuid, Uuid)>,
    /// Faces whose person was deleted meanwhile. They are compared again.
    left: BTreeSet<Uuid>,
}

/// Which faces get which person.
async fn assign(
    tx: &mut HouseholdTx,
    waiting: &[Waiting],
    found: &Found,
    is_same: impl Fn(&&Waiting) -> bool,
) -> Result<Assigned, sqlx::Error> {
    let mut sizes = found.sizes.clone();
    let mut chosen = Vec::new();
    for (index, face) in waiting.iter().enumerate().filter(|(_, face)| is_same(face)) {
        if let Some(person) = found.person(index, &sizes) {
            *sizes.entry(person).or_default() += 1;
            chosen.push((face.id, person));
        }
    }
    let persons: Vec<Uuid> = chosen.iter().map(|(_, person)| *person).collect();
    // Locked, so that nobody deletes them before the faces are theirs.
    let there: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) ORDER BY id FOR KEY SHARE",
    )
    .bind(tx.household())
    .bind(persons)
    .fetch_all(tx.conn())
    .await?
    .into_iter()
    .collect();
    let (kept, left): (Vec<_>, Vec<_>) = chosen
        .into_iter()
        .partition(|(_, person)| there.contains(person));
    Ok(Assigned {
        kept,
        left: left.into_iter().map(|(face, _)| face).collect(),
    })
}
