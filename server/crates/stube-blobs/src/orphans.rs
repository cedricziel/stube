//! The `core.blobs.gc-orphans` job (design decision 6): frees objects that have no row
//! and staging files that have no upload, both older than `blobs.gc_grace`.
//!
//! Unless `blobs.gc_delete` is set it only counts, logs and exposes what it would free.
//! Even then the first whole pass after a start only counts, and nothing is removed
//! while more than `MOST_ORPHANS` objects have no row: crashes leave few, a restored or
//! copied database many.
//! It looks only under the store's `v1` and the staging directory, and never follows a
//! link. A file it cannot place in a household this database knows is kept: that also
//! covers a database that is empty or belongs to another store.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use futures_util::stream::BoxStream;
use futures_util::{FutureExt as _, StreamExt as _};
use object_store::path::Path as ObjectPath;
use object_store::{ObjectMeta, ObjectStore as _, ObjectStoreExt as _};
use prometheus_client::metrics::gauge::Gauge;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::{BlobError, BlobHash, BoxFuture, Contributions, HouseholdId, SharedMetrics};
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::expiry::QUEUE;
use crate::layout::{VERSION, object_key};
use crate::store::{BlobStore, lock_key};
use crate::usage::backend;

/// The job kind, and the name of its schedule.
pub const ORPHANS_JOB: &str = "core.blobs.gc-orphans";

/// The most files one run removes; the rest follow in the next one.
const PER_RUN: i64 = 500;

/// The most objects without a row, of any age, that are still taken for crash leftovers.
/// The young ones count too, or the uploads a restored database has lost would age past
/// the grace a few at a time.
const MOST_ORPHANS: i64 = 100;

/// How many listed objects are looked up at once.
const BATCH: usize = 500;

/// How long one run works before it leaves the rest, well inside the job's lease.
const BUDGET: Duration = Duration::from_secs(120);

/// How long after a finished pass over the store the next one starts.
const BETWEEN_PASSES: Duration = Duration::from_secs(23 * 3600);

/// What [`BlobStore::collect_orphans`] found and did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Orphans {
    /// Objects and staging files past the grace that nothing accounts for.
    pub found: i64,
    /// Their bytes.
    pub found_bytes: i64,
    /// How many of them this run removed.
    pub removed: i64,
    /// Files it cannot place, which it keeps.
    pub unrecognized: i64,
}

/// Where the pass over the store is, and what the last whole one found.
#[derive(Debug, Default)]
pub(crate) struct State {
    pass: Mutex<Pass>,
    found: Gauge<i64, AtomicI64>,
    found_bytes: Gauge<i64, AtomicI64>,
    unrecognized: Gauge<i64, AtomicI64>,
    unaccounted: Gauge<i64, AtomicI64>,
    blocked: Gauge<i64, AtomicI64>,
}

#[derive(Debug, Default)]
struct Pass {
    /// The objects without a row the last whole pass saw; `None` until one has finished.
    last_unaccounted: Option<i64>,
    /// The objects without a row, young ones included.
    unaccounted: i64,
    /// The last object key handled; `None` between passes.
    after: Option<String>,
    found: i64,
    found_bytes: i64,
    unrecognized: i64,
    finished: Option<Instant>,
}

impl State {
    fn pass(&self) -> MutexGuard<'_, Pass> {
        self.pass.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets the current pass, not what the last whole one found.
    fn start_pass(&self) {
        let mut pass = self.pass();
        *pass = Pass {
            last_unaccounted: pass.last_unaccounted,
            ..Pass::default()
        };
    }

    /// Adds objects without a row to the current pass.
    fn count_unaccounted(&self, objects: i64) {
        let mut pass = self.pass();
        pass.unaccounted += objects;
        if pass.unaccounted > MOST_ORPHANS {
            self.blocked.set(1);
        }
    }

    /// Whether the current pass may remove: a whole pass has counted, and neither it nor
    /// this one found too many.
    fn may_remove(&self) -> bool {
        let pass = self.pass();
        pass.last_unaccounted.is_some_and(|n| n <= MOST_ORPHANS) && pass.unaccounted <= MOST_ORPHANS
    }

    pub(crate) fn register(&self, metrics: &SharedMetrics) {
        for (name, help, gauge) in [
            (
                "stube_blobs_gc_orphan_files",
                "Orphaned objects and staging files at the last whole pass",
                &self.found,
            ),
            (
                "stube_blobs_gc_orphan_bytes",
                "Bytes of orphaned objects and staging files at the last whole pass",
                &self.found_bytes,
            ),
            (
                "stube_blobs_gc_unrecognized_files",
                "Files in the store or staging it cannot place and keeps",
                &self.unrecognized,
            ),
            (
                "stube_blobs_gc_unaccounted_objects",
                "Stored objects without a row at the last whole pass, young ones included",
                &self.unaccounted,
            ),
            (
                "stube_blobs_gc_orphan_removal_blocked",
                "1 while too many objects have no row for any to be removed",
                &self.blocked,
            ),
        ] {
            metrics.register(stube_sdk::CORE_ID, name, help, gauge.clone());
        }
    }
}

/// Adds the job and its schedule.
pub(crate) fn contribute(handle: &BlobsApiHandle, contributions: &mut Contributions) {
    contributions.add(
        JobKind::new(ORPHANS_JOB, Arc::new(CollectOrphans(handle.clone())))
            .queue(QUEUE)
            .lease(Duration::from_secs(300)),
    );
    contributions.add(RecurringJob::new(ORPHANS_JOB, ORPHANS_JOB, "47 * * * *"));
}

struct CollectOrphans(BlobsApiHandle);

impl JobHandler for CollectOrphans {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let code = match handle.get() {
                Ok(store) => {
                    let due = {
                        let pass = store.orphan_state().pass();
                        pass.after.is_some()
                            || pass
                                .finished
                                .is_none_or(|at| at.elapsed() >= BETWEEN_PASSES)
                    };
                    if !due {
                        return JobOutcome::Done;
                    }
                    let stop = || ctx.cancelled().now_or_never().is_some();
                    match store.collect_orphans(&stop).await {
                        Ok(_) => return JobOutcome::Done,
                        Err(error) => {
                            tracing::warn!(%error, "collecting orphaned files failed");
                            "blob-storage"
                        }
                    }
                }
                Err(_) => "not-ready",
            };
            JobOutcome::Retry {
                after: None,
                code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
            }
        })
    }
}

/// One listed file; `file` is `None` for a link or anything else that is not a file.
struct Entry {
    key: String,
    file: Option<(u64, SystemTime)>,
}

/// The files below `base`, in the order of their path components, without following
/// links.
struct Walk {
    base: PathBuf,
    /// Paths still to visit, the next one last.
    stack: Vec<String>,
    after: Option<String>,
}

impl Walk {
    fn new(base: &Path, start: &str, after: Option<String>) -> Self {
        Self {
            base: base.to_owned(),
            stack: vec![start.to_owned()],
            after,
        }
    }

    /// Whether everything at `key`, and below it for a directory, was already handled.
    fn done(&self, key: &str, directory: bool) -> bool {
        self.after.as_deref().is_some_and(|after| {
            let order = key.split('/').cmp(after.split('/'));
            let holds_it = directory
                && after
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('/'));
            order.is_le() && !holds_it
        })
    }

    async fn next(&mut self) -> Option<Entry> {
        while let Some(key) = self.stack.pop() {
            let path = self.base.join(&key);
            // Not `metadata`, which follows a link.
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
                continue;
            };
            if self.done(&key, meta.is_dir()) {
                continue;
            }
            if !meta.is_dir() {
                let file = meta
                    .is_file()
                    .then(|| meta.modified().ok().map(|at| (meta.len(), at)))
                    .flatten();
                return Some(Entry { key, file });
            }
            match names(&path).await {
                Ok(mut names) => {
                    names.sort_unstable_by(|a, b| b.cmp(a));
                    self.stack.extend(names.into_iter().map(|name| {
                        if key.is_empty() {
                            name
                        } else {
                            format!("{key}/{name}")
                        }
                    }));
                }
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "could not list a directory");
                }
            }
        }
        None
    }
}

async fn names(directory: &Path) -> std::io::Result<Vec<String>> {
    let mut entries = tokio::fs::read_dir(directory).await?;
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(names)
}

/// The size and age of the file at `key` below `base`, if no part of the way is a link.
async fn file_without_links(base: &Path, key: &str) -> Option<(u64, SystemTime)> {
    let mut path = base.to_owned();
    let mut parts = key.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let meta = tokio::fs::symlink_metadata(&path).await.ok()?;
        if parts.peek().is_none() {
            return meta
                .is_file()
                .then(|| meta.modified().ok().map(|at| (meta.len(), at)))
                .flatten();
        }
        if !meta.is_dir() {
            return None;
        }
    }
    None
}

/// The store's objects, after a key already handled.
enum Listing {
    /// The local backend is walked here: its own listing follows links.
    Local(Walk),
    Remote(BoxStream<'static, object_store::Result<ObjectMeta>>),
}

impl Listing {
    async fn next(&mut self) -> Result<Option<Entry>, BlobError> {
        match self {
            Self::Local(walk) => Ok(walk.next().await),
            Self::Remote(stream) => {
                let meta = stream.next().await.transpose();
                let meta = meta.map_err(|e| BlobError::Backend(e.to_string()))?;
                Ok(meta.map(|meta| Entry {
                    key: meta.location.to_string(),
                    file: Some((meta.size, meta.last_modified.into())),
                }))
            }
        }
    }
}

/// What a key in the store is.
enum Object {
    Blob(HouseholdId, BlobHash),
    /// The layout's own description files.
    Description,
    Unknown,
}

fn row(household: HouseholdId, hash: &BlobHash) -> (Uuid, Vec<u8>) {
    (household.uuid(), hash.as_bytes().to_vec())
}

impl Object {
    /// Whether this is a blob's object that has no row among `known`.
    fn unaccounted(&self, known: &HashSet<(Uuid, Vec<u8>)>) -> bool {
        matches!(self, Self::Blob(household, hash) if !known.contains(&row(*household, hash)))
    }
}

fn object(key: &str, households: &HashMap<String, HouseholdId>) -> Object {
    let parts: Vec<&str> = key.split('/').collect();
    match parts.as_slice() {
        [VERSION, "README.txt"] | [VERSION, _, "household.json" | "manifest.jsonl"] => {
            Object::Description
        }
        [VERSION, household, first, second, name] => {
            let hash = name
                .parse::<BlobHash>()
                .ok()
                .filter(|hash| hash.to_string() == *name);
            match (households.get(*household), hash) {
                (Some(household), Some(hash))
                    if name.get(0..2) == Some(first) && name.get(2..4) == Some(second) =>
                {
                    Object::Blob(*household, hash)
                }
                _ => Object::Unknown,
            }
        }
        _ => Object::Unknown,
    }
}

fn upload(key: &str, households: &HashMap<String, HouseholdId>) -> Option<(HouseholdId, Uuid)> {
    let (household, name) = key.split_once('/')?;
    let name = name.strip_suffix(".part")?;
    let id = Uuid::try_parse(name)
        .ok()
        .filter(|id| id.to_string() == name)?;
    Some((*households.get(household)?, id))
}

/// Open relative to the household directory without following links. A busy
/// file belongs to a module put or another collector. Keep the lock until unlink.
fn sweep_staging(
    base: &Path,
    household: HouseholdId,
    id: Uuid,
    grace: Duration,
    delete: bool,
) -> std::io::Result<Option<u64>> {
    use std::os::unix::fs::MetadataExt as _;

    use nix::fcntl::{OFlag, open, openat};
    use nix::sys::stat::Mode;
    use nix::unistd::{UnlinkatFlags, unlinkat};

    let flags = OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
    let dir = open(
        &base.join(household.uuid().to_string()),
        flags | OFlag::O_DIRECTORY,
        Mode::empty(),
    )?;
    let name = format!("{id}.part");
    let file = std::fs::File::from(openat(
        &dir,
        name.as_str(),
        flags | OFlag::O_NONBLOCK | OFlag::O_RDWR,
        Mode::empty(),
    )?);
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }
    let meta = file.metadata()?;
    // Another sweep may have unlinked this inode before we got its lock.
    if meta.nlink() == 0 || !meta.is_file() || !older(meta.modified()?, grace) {
        return Ok(None);
    }
    if delete {
        unlinkat(&dir, name.as_str(), UnlinkatFlags::NoRemoveDir)?;
    }
    Ok(Some(meta.len()))
}

/// Whether `modified` is at least `grace` ago.
pub(crate) fn older(modified: SystemTime, grace: Duration) -> bool {
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age >= grace)
}

/// One run's progress.
struct Run<'a> {
    store: &'a BlobStore,
    stop: &'a (dyn Fn() -> bool + Sync),
    started: Instant,
    done: Orphans,
    failed: Option<BlobError>,
}

impl Run<'_> {
    fn over(&self) -> bool {
        (self.stop)() || self.started.elapsed() > BUDGET || self.done.removed >= PER_RUN
    }

    fn found(&mut self, size: u64) {
        let size = i64::try_from(size).unwrap_or(i64::MAX);
        self.done.found += 1;
        self.done.found_bytes += size;
        let mut pass = self.store.orphan_state().pass();
        pass.found += 1;
        pass.found_bytes += size;
    }

    fn unrecognized(&mut self, key: &str) {
        tracing::debug!(key, "keeping a file the store cannot place");
        self.done.unrecognized += 1;
        self.store.orphan_state().pass().unrecognized += 1;
    }

    fn removed(&mut self, removed: Result<bool, BlobError>) {
        match removed {
            Ok(removed) => self.done.removed += i64::from(removed),
            Err(error) => {
                tracing::warn!(%error, "could not remove an orphaned file");
                self.failed = Some(error);
            }
        }
    }
}

impl BlobStore {
    /// Counts the objects without a row and the staging files without an upload that are
    /// older than `blobs.gc_grace` and, with `blobs.gc_delete`, removes up to
    /// `PER_RUN` of them until `stop` says so. A run that stops early leaves the next
    /// one to go on from there.
    ///
    /// # Errors
    ///
    /// The last error met. The file it concerns is kept.
    pub async fn collect_orphans(
        &self,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Orphans, BlobError> {
        // Another server's files would all look like orphans.
        self.check_storage().await?;
        let mut tx = self.instance_tx().await?;
        let households: Vec<HouseholdId> = sqlx::query_scalar("SELECT id FROM core.households")
            .fetch_all(tx.conn())
            .await
            .map_err(backend)?;
        drop(tx);
        let households: HashMap<String, HouseholdId> = households
            .into_iter()
            .map(|household| (household.uuid().to_string(), household))
            .collect();
        let mut run = Run {
            store: self,
            stop,
            started: Instant::now(),
            done: Orphans::default(),
            failed: None,
        };
        let after = self.orphan_state().pass().after.clone();
        // Staging holds few files, so each pass looks at all of them when it starts.
        if after.is_none() {
            self.orphan_state().start_pass();
            self.staging_orphans(&mut run, &households).await?;
        }
        if self.object_orphans(&mut run, &households, after).await? {
            self.finish_pass();
        }
        run.failed.map_or(Ok(run.done), Err)
    }

    async fn staging_orphans(
        &self,
        run: &mut Run<'_>,
        households: &HashMap<String, HouseholdId>,
    ) -> Result<(), BlobError> {
        let grace = self.settings().gc_grace;
        let base = self.backend().staging_dir();
        let mut walk = Walk::new(base, "", None);
        while let Some(entry) = walk.next().await {
            if run.over() {
                break;
            }
            let Some(((household, id), (_, modified))) =
                upload(&entry.key, households).zip(entry.file)
            else {
                run.unrecognized(&entry.key);
                continue;
            };
            if !older(modified, grace) || self.upload_is_live(household, id).await? {
                continue;
            }
            let delete = self.may_delete();
            let root = base.to_owned();
            let result = tokio::task::spawn_blocking(move || {
                sweep_staging(&root, household, id, grace, delete)
            })
            .await
            .map_err(|e| BlobError::Backend(e.to_string()))?;
            match result {
                Ok(Some(size)) => {
                    run.found(size);
                    run.removed(Ok(delete));
                }
                Ok(None) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => run.removed(Err(BlobError::Backend(format!("staging file: {e}")))),
            }
        }
        Ok(())
    }

    /// Whether the objects were listed to the end.
    async fn object_orphans(
        &self,
        run: &mut Run<'_>,
        households: &HashMap<String, HouseholdId>,
        after: Option<String>,
    ) -> Result<bool, BlobError> {
        let grace = self.settings().gc_grace;
        let mut listing = self.listing(after);
        loop {
            let mut batch = Vec::with_capacity(BATCH);
            while batch.len() < BATCH
                && let Some(entry) = listing.next().await?
            {
                let object = object(&entry.key, households);
                batch.push((entry, object));
            }
            if batch.is_empty() {
                return Ok(true);
            }
            let known = self.with_rows(&batch).await?;
            // Counted before any of the batch goes.
            let unaccounted = batch
                .iter()
                .filter(|(entry, object)| entry.file.is_some() && object.unaccounted(&known))
                .count();
            let mut counted = i64::try_from(unaccounted).unwrap_or(i64::MAX);
            self.orphan_state().count_unaccounted(counted);
            for (entry, object) in batch {
                if run.over() {
                    // The next run counts the rest of the batch again.
                    self.orphan_state().pass().unaccounted -= counted;
                    return Ok(false);
                }
                counted -= i64::from(entry.file.is_some() && object.unaccounted(&known));
                match (object, entry.file) {
                    (Object::Description, Some(_)) => {}
                    (Object::Blob(household, hash), Some((size, modified))) => {
                        if !known.contains(&row(household, &hash)) && older(modified, grace) {
                            run.found(size);
                            if self.may_delete() {
                                run.removed(self.remove_orphan(household, &hash, grace).await);
                            }
                        }
                    }
                    _ => run.unrecognized(&entry.key),
                }
                self.orphan_state().pass().after = Some(entry.key);
            }
        }
    }

    fn may_delete(&self) -> bool {
        self.settings().gc_delete && self.orphan_state().may_remove()
    }

    fn listing(&self, after: Option<String>) -> Listing {
        if let Some(root) = self.backend().local_root() {
            return Listing::Local(Walk::new(root, VERSION, after));
        }
        let (store, prefix) = (self.backend().store(), ObjectPath::from(VERSION));
        Listing::Remote(match after {
            Some(after) => store.list_with_offset(Some(&prefix), &ObjectPath::from(after)),
            None => store.list(Some(&prefix)),
        })
    }

    fn finish_pass(&self) {
        let state = self.orphan_state();
        let mut pass = state.pass();
        pass.after = None;
        pass.finished = Some(Instant::now());
        pass.last_unaccounted = Some(pass.unaccounted);
        state.unaccounted.set(pass.unaccounted);
        state
            .blocked
            .set(i64::from(pass.unaccounted > MOST_ORPHANS));
        if pass.unaccounted > MOST_ORPHANS {
            tracing::warn!(
                objects = pass.unaccounted,
                limit = MOST_ORPHANS,
                "removing no orphaned files: too many stored objects have no database \
                 entry, which a restored or copied database causes"
            );
        }
        state.found.set(pass.found);
        state.found_bytes.set(pass.found_bytes);
        state.unrecognized.set(pass.unrecognized);
        if pass.found > 0 || pass.unrecognized > 0 {
            tracing::info!(
                orphans = pass.found,
                orphan_bytes = pass.found_bytes,
                unrecognized = pass.unrecognized,
                delete = self.settings().gc_delete,
                "looked for orphaned files"
            );
        }
    }

    /// Which of the batch's blobs have a row.
    async fn with_rows(
        &self,
        batch: &[(Entry, Object)],
    ) -> Result<HashSet<(Uuid, Vec<u8>)>, BlobError> {
        let (households, hashes): (Vec<Uuid>, Vec<Vec<u8>>) = batch
            .iter()
            .filter_map(|(_, object)| match object {
                Object::Blob(household, hash) => Some((household.uuid(), hash.as_bytes().to_vec())),
                Object::Description | Object::Unknown => None,
            })
            .unzip();
        let mut tx = self.instance_tx().await?;
        let rows: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
            "SELECT household_id, hash FROM core.blobs \
             WHERE (household_id, hash) IN (SELECT * FROM unnest($1::uuid[], $2::bytea[]))",
        )
        .bind(households)
        .bind(hashes)
        .fetch_all(tx.conn())
        .await
        .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn upload_is_live(&self, household: HouseholdId, id: Uuid) -> Result<bool, BlobError> {
        let mut tx = self.instance_tx().await?;
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.uploads \
              WHERE household_id = $1 AND id = $2 AND state IN ('open', 'committing'))",
        )
        .bind(household.uuid())
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(backend)
    }

    /// Deletes the object of `hash` if, under its lock, it still has no row, no upload is
    /// committing it and it is older than `grace`. A commit inserts its row under that
    /// lock before it writes the object, so this never takes one that is being written.
    async fn remove_orphan(
        &self,
        household: HouseholdId,
        hash: &BlobHash,
        grace: Duration,
    ) -> Result<bool, BlobError> {
        let mut guard = self.instance_tx().await?;
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
            .bind(lock_key(household, hash))
            .fetch_one(guard.conn())
            .await
            .map_err(backend)?;
        if !locked {
            return Ok(false);
        }
        let wanted: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.blobs WHERE household_id = $1 AND hash = $2) \
                 OR EXISTS (SELECT 1 FROM core.uploads \
                             WHERE household_id = $1 AND result_hash = $2 \
                               AND state = 'committing')",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .fetch_one(guard.conn())
        .await
        .map_err(backend)?;
        if wanted {
            return Ok(false);
        }
        let key = object_key(household, hash);
        let modified = match self.backend().local_root() {
            Some(root) => file_without_links(root, key.as_ref())
                .await
                .map(|(_, modified)| modified),
            None => match self.backend().store().head(&key).await {
                Ok(meta) => Some(meta.last_modified.into()),
                Err(object_store::Error::NotFound { .. }) => None,
                Err(error) => return Err(BlobError::Backend(error.to_string())),
            },
        };
        if !modified.is_some_and(|modified| older(modified, grace)) {
            return Ok(false);
        }
        self.backend()
            .store()
            .delete(&key)
            .await
            .map_err(|e| BlobError::Backend(e.to_string()))?;
        drop(guard);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, SystemTime};

    use axum::body::Body;
    use object_store::path::Path as ObjectPath;
    use uuid::Uuid;

    use super::*;
    use crate::backend::Backend;
    use crate::config::BlobsConfig;
    use crate::layout::object_key;
    use crate::store::{StoreSettings, lock_key};
    use crate::testing::Fixture;

    const DAY: Duration = Duration::from_secs(86_400);

    fn hash_of(content: &str) -> BlobHash {
        BlobHash::from_bytes(*blake3::hash(content.as_bytes()).as_bytes())
    }

    /// A store over a local backend under `data`, with the fixture's database.
    async fn local(fx: &Fixture, data: &Path, gc_delete: bool) -> BlobStore {
        let config = BlobsConfig {
            gc_delete,
            ..BlobsConfig::default()
        };
        let backend = Backend::open(&config, data).await.unwrap();
        BlobStore::new(fx.db.db().clone(), backend, StoreSettings::from(&config))
    }

    fn file(path: &Path, age: Duration) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"bytes!").unwrap();
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - age)
            .unwrap();
        path.to_path_buf()
    }

    fn object(data: &Path, household: HouseholdId, content: &str) -> PathBuf {
        data.join("blobs")
            .join(object_key(household, &hash_of(content)).as_ref())
    }

    fn staged(data: &Path, household: HouseholdId, id: Uuid) -> PathBuf {
        crate::staging::staging_path(&data.join("staging"), household, id)
    }

    async fn run(store: &BlobStore) -> Orphans {
        store.collect_orphans(&|| false).await.unwrap()
    }

    /// The second pass over the store, which is the first that may remove.
    async fn count_then_run(store: &BlobStore) -> Orphans {
        assert_eq!(run(store).await.removed, 0, "the first pass only counts");
        run(store).await
    }

    /// `count` objects without a row, `age` old.
    fn leftovers(data: &Path, household: HouseholdId, count: usize, age: Duration) -> Vec<PathBuf> {
        (0..count)
            .map(|i| {
                let content = format!("{age:?} {i}");
                file(&object(data, household, &content), age)
            })
            .collect()
    }

    async fn uploaded(fx: &Fixture) {
        let id = fx.open(fx.household, 6, b"").await;
        let status = fx.finish_upload(id, Body::from("photo!")).await;
        assert_eq!(status, http::StatusCode::CREATED);
    }

    #[tokio::test]
    async fn scrub_deletes_orphan_object_older_than_grace() {
        let fx = Fixture::new().await;
        uploaded(&fx).await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        let orphan = file(&object(data.path(), fx.household, "left"), 8 * DAY);
        let young = file(&object(data.path(), fx.household, "young"), 6 * DAY);
        let known = file(&object(data.path(), fx.household, "photo!"), 8 * DAY);

        let orphans = count_then_run(&store).await;

        assert_eq!(
            orphans,
            Orphans {
                found: 1,
                found_bytes: 6,
                removed: 1,
                unrecognized: 0
            }
        );
        assert!(!orphan.exists());
        assert!(young.exists() && known.exists());
    }

    /// A backup restored from before many uploads: most are still younger than the grace,
    /// and would otherwise age into orphans a few at a time.
    #[tokio::test]
    async fn a_restored_database_removes_nothing() {
        let fx = Fixture::new().await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        let mut newer = leftovers(data.path(), fx.household, 30, 8 * DAY);
        newer.extend(leftovers(data.path(), fx.household, 71, DAY));

        for _ in 0..3 {
            assert_eq!(run(&store).await.removed, 0);
        }
        let restarted = local(&fx, data.path(), true).await;
        for _ in 0..3 {
            assert_eq!(run(&restarted).await.removed, 0);
        }

        assert!(newer.iter().all(|path| path.exists()));
    }

    #[tokio::test]
    async fn a_restart_counts_a_whole_pass_again() {
        let fx = Fixture::new().await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        let left = leftovers(data.path(), fx.household, 3, 8 * DAY);
        run(&store).await;

        let restarted = local(&fx, data.path(), true).await;
        assert_eq!(run(&restarted).await.removed, 0);
        assert!(left.iter().all(|path| path.exists()));

        assert_eq!(run(&restarted).await.removed, 3);
    }

    #[tokio::test]
    async fn a_removing_pass_that_finds_too_many_removes_none() {
        let fx = Fixture::new().await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        leftovers(data.path(), fx.household, 1, 8 * DAY);
        run(&store).await;
        let many = leftovers(data.path(), fx.household, 101, 9 * DAY);

        assert_eq!(run(&store).await.removed, 0);

        assert!(many.iter().all(|path| path.exists()));
    }

    #[tokio::test]
    async fn unless_deletion_is_on_orphans_are_only_reported() {
        let fx = Fixture::new().await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), false).await;
        let orphan = file(&object(data.path(), fx.household, "left"), 8 * DAY);
        let part = file(&staged(data.path(), fx.household, Uuid::now_v7()), 8 * DAY);

        let orphans = run(&store).await;

        assert_eq!((orphans.found, orphans.found_bytes), (2, 12));
        assert_eq!(orphans.removed, 0);
        assert!(orphan.exists() && part.exists());
    }

    #[tokio::test]
    async fn what_it_cannot_place_is_reported_and_kept() {
        let fx = Fixture::new().await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        let v1 = data.path().join("blobs/v1");
        let household = v1.join(fx.household.uuid().to_string());
        let hex = hash_of("left").to_string();
        let kept = [
            // A household this database does not know.
            object(data.path(), HouseholdId::new(), "left"),
            household.join("ab/cd/not-a-hash"),
            household.join(format!("zz/zz/{hex}")),
            object(data.path(), fx.household, "temp").with_extension("#1"),
            household.join("notes.txt"),
            v1.join("notes.txt"),
            data.path().join("blobs/elsewhere"),
            data.path().join("staging/notes.txt"),
            staged(data.path(), HouseholdId::new(), Uuid::now_v7()),
        ]
        .map(|path| file(&path, 8 * DAY));
        let described = [
            household.join("household.json"),
            household.join("manifest.jsonl"),
        ]
        .map(|path| file(&path, 8 * DAY));

        let orphans = count_then_run(&store).await;

        assert_eq!((orphans.found, orphans.removed), (0, 0));
        // All but the file outside `v1`, which the listing never reaches.
        assert_eq!(orphans.unrecognized, 8);
        assert!(kept.iter().chain(&described).all(|path| path.exists()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn it_never_follows_a_link_out_of_the_store() {
        use std::os::unix::fs::symlink;

        let fx = Fixture::new().await;
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        let hex = hash_of("left").to_string();
        let theirs = file(
            &outside
                .path()
                .join(format!("{}/{}/{hex}", &hex[..2], &hex[2..4])),
            8 * DAY,
        );
        let part = file(
            &outside.path().join(format!("{}.part", Uuid::now_v7())),
            8 * DAY,
        );
        let household = fx.household.uuid().to_string();
        symlink(
            outside.path(),
            data.path().join("blobs/v1").join(&household),
        )
        .unwrap();
        symlink(outside.path(), data.path().join("staging").join(&household)).unwrap();

        let orphans = count_then_run(&store).await;

        assert_eq!((orphans.found, orphans.removed), (0, 0));
        assert!(theirs.exists() && part.exists());
    }

    #[tokio::test]
    async fn a_leftover_staging_file_goes_and_a_live_uploads_stays() {
        let fx = Fixture::new().await;
        let open = fx.open(fx.household, 6, b"").await;
        let data = tempfile::tempdir().unwrap();
        let store = local(&fx, data.path(), true).await;
        let live = file(&staged(data.path(), fx.household, open), 8 * DAY);
        let left = file(&staged(data.path(), fx.household, Uuid::now_v7()), 8 * DAY);
        let young = file(&staged(data.path(), fx.household, Uuid::now_v7()), 6 * DAY);

        let orphans = count_then_run(&store).await;

        assert_eq!((orphans.found, orphans.removed), (1, 1));
        assert!(!left.exists());
        assert!(live.exists() && young.exists());
    }

    /// The fixture's in-memory store with deletion on and no grace, as the objects of a
    /// memory backend cannot be backdated.
    fn graceless(fx: &Fixture) -> BlobStore {
        let config = BlobsConfig {
            gc_delete: true,
            gc_grace: Duration::ZERO,
            ..BlobsConfig::default()
        };
        BlobStore::new(
            fx.db.db().clone(),
            fx.store.backend().clone(),
            StoreSettings::from(&config),
        )
    }

    async fn put(fx: &Fixture, key: &ObjectPath) {
        fx.store
            .backend()
            .store()
            .put(key, "bytes!".into())
            .await
            .unwrap();
    }

    async fn there(fx: &Fixture, key: &ObjectPath) -> bool {
        fx.store.backend().store().head(key).await.is_ok()
    }

    #[tokio::test]
    async fn upload_between_orphan_listing_and_delete_keeps_object() {
        let fx = Fixture::new().await;
        let store = graceless(&fx);
        let hash = hash_of("photo!");
        let key = object_key(fx.household, &hash);
        put(&fx, &key).await;
        let remove = || store.remove_orphan(fx.household, &hash, Duration::ZERO);

        // A commit of this content holds the lock.
        let mut tx = fx.tx(fx.household).await;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key(fx.household, &hash))
            .execute(tx.conn())
            .await
            .unwrap();
        assert!(!remove().await.unwrap());
        tx.commit().await.unwrap();

        // It was listed as an orphan, and the upload finished before its deletion.
        uploaded(&fx).await;
        assert!(!remove().await.unwrap());
        assert!(there(&fx, &key).await);
    }

    #[tokio::test]
    async fn it_picks_up_where_the_last_run_stopped() {
        let fx = Fixture::new().await;
        let store = graceless(&fx);
        let keys = ["a", "b", "c"].map(|content| object_key(fx.household, &hash_of(content)));
        for key in &keys {
            put(&fx, key).await;
        }
        run(&store).await;
        let asked = AtomicUsize::new(0);

        // One object, then stop.
        let first = store
            .collect_orphans(&|| asked.fetch_add(1, Ordering::SeqCst) >= 1)
            .await
            .unwrap();
        assert_eq!(first.removed, 1);

        let second = run(&store).await;

        assert_eq!(second.removed, 2);
        for key in &keys {
            assert!(!there(&fx, key).await);
        }
    }
}
