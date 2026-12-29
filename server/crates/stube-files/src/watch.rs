//! External mount watching (files design D14, task 27.1): with `watch = true`, a
//! filesystem watcher per attachment turns directory events into targeted
//! `files.mount-scan` jobs, debounced by two seconds per directory. A platform that cannot
//! watch the mount degrades to the periodic scan and raises a metric.
//!
//! A module cannot enumerate other households' attachments, so a watcher is armed in the
//! household that owns the attachment: by `attach`, by every periodic tick and by the
//! `module.enabled` delivery of that household. A module also cannot mint the household
//! scope a job queue needs, so the watcher only records directories; the household's
//! periodic tick turns them into scans.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher as _};
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, HouseholdId, ModuleCtx, Problem};
use uuid::Uuid;

use crate::jobs::Slot;
use crate::offered::Offered;
use crate::root_look::read_root;

/// The quiet period a directory must have before its scan is recorded (D14).
pub const DEBOUNCE: Duration = Duration::from_secs(2);

/// How often the loop looks for directories whose debounce elapsed.
const TICK: Duration = Duration::from_millis(200);

/// The errno Linux reports when a process has used all its inotify watches.
const ENOSPC: i32 = 28;

/// The most directories one attachment keeps for the next drain.
const MAX_DIRS: usize = 32;

/// The most scans one household's tick enqueues.
pub const MAX_SCANS: usize = 16;

/// The gauge family `stube_files_mount_watch_degraded{mount}`.
type Degraded = Family<Vec<(String, String)>, Gauge<i64>>;

/// The watcher of one attachment: dropping it stops the platform watcher, which closes
/// the channel and ends the debounce thread.
#[derive(Debug)]
struct Running(#[expect(dead_code, reason = "dropping it is the stop signal")] RecommendedWatcher);

/// The armed watchers, by household and attachment, and the metric they set.
#[derive(Debug, Default)]
struct Armed {
    watchers: BTreeMap<(HouseholdId, Uuid), Running>,
    /// Attachments that gave up watching, by global ID.
    degraded: std::collections::BTreeSet<String>,
    /// Directories an event touched, by attachment and directory, waiting for the next
    /// drain; the value is the revision the directory was recorded at.
    pending: BTreeMap<(HouseholdId, Uuid), BTreeMap<String, u64>>,
    /// The revision an attachment's oldest pending record arrived at, kept while any
    /// record waits so a busy attachment cannot be starved by later records.
    oldest: BTreeMap<(HouseholdId, Uuid), u64>,
    /// The next revision a record gets.
    revision: u64,
    /// The sequence of platform failures, by attachment; an attempt compares the value it
    /// saw at its start with the value at insertion.
    failures: BTreeMap<String, u64>,
    /// How many times a household disarmed its watchers; an attempt that started before
    /// one refuses to install its watcher.
    disarms: BTreeMap<HouseholdId, u64>,
    /// The same for a single attachment.
    stops: BTreeMap<(HouseholdId, Uuid), u64>,
    metric: Option<Degraded>,
}

static ARMED: OnceLock<Mutex<Armed>> = OnceLock::new();

fn armed() -> &'static Mutex<Armed> {
    ARMED.get_or_init(|| Mutex::new(Armed::default()))
}

/// Arms a watcher for every attachment of the transaction's household whose configured
/// mount has `watch = true`. Called by the attach transaction, by the periodic tick and by
/// the `module.enabled` delivery; arming twice is a no-op. An attachment whose folder the
/// household may no longer use loses its watcher: a server admin withdraws, removes or
/// withholds a folder while the server runs. Nothing is armed once the household disarmed
/// its watchers after `seen_disarms` ([`disarms`]).
///
/// # Errors
///
/// `internal` when the configuration or the attachments cannot be read.
pub(crate) async fn arm(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    offered: &Offered,
    seen_disarms: u64,
) -> Result<(), Problem> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, config_id FROM m_files.mounts \
         WHERE household_id = core.current_household() AND state <> 'detaching'",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let household = tx.household();
    // Registered before any watcher runs, so a failure inside a watcher thread can set it.
    let _ = register_metric(ctx);
    for (mount, config_id) in rows {
        let Some(spec) = offered.allowed(household, &config_id) else {
            disarm_attachment(household, mount);
            continue;
        };
        // A watcher follows a link that took the place of an added folder; a look does not.
        if spec.watch && (spec.inside.is_none() || read_root(ctx, spec).await.is_ok()) {
            arm_one(
                ctx,
                (household, mount),
                &config_id,
                &spec.path,
                seen_disarms,
            );
        }
    }
    Ok(())
}

/// Arms the watchers of `scope`'s household outside a transaction of its own, for tests
/// and for callers without a transaction.
///
/// # Errors
///
/// `internal` when the transaction cannot be opened or the attachments cannot be read.
pub async fn arm_household(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    arm_since(ctx, scope, disarms(scope.household())).await
}

async fn arm_since(ctx: &ModuleCtx, scope: &TxScope, seen_disarms: u64) -> Result<(), Problem> {
    let offered = Offered::read(ctx).await?;
    let mut tx = ctx.begin(scope).await?;
    arm(ctx, &mut tx, &offered, seen_disarms).await
}

/// How many times `household` disarmed its watchers. Taken before the attachments are read,
/// so that a module turned off meanwhile stays unwatched.
pub(crate) fn disarms(household: HouseholdId) -> u64 {
    let guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    guard.disarms.get(&household).copied().unwrap_or(0)
}

/// Starts the watcher of `mount` unless it is armed, recovering one that degraded.
fn arm_one(
    ctx: &ModuleCtx,
    key: (HouseholdId, Uuid),
    config_id: &str,
    root: &Path,
    seen_disarms: u64,
) {
    let (household, mount) = key;
    let global = mount_global(mount);
    let seen = {
        let guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        if guard.watchers.contains_key(&key) {
            return;
        }
        Seen {
            disarms: seen_disarms,
            ..Seen::now(&guard, key)
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    // The thread reports that its loop started; a degradation seen before this point means
    // the startup failed and must not be cleared by the insertion below.
    let (started_tx, started_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let handler = move |result: notify::Result<Event>| {
        let _ = tx.send(result);
    };
    // A followed symlink would let an event name a path outside the confined root.
    let config = notify::Config::default().with_follow_symlinks(false);
    let mut watcher = match RecommendedWatcher::new(handler, config) {
        Ok(watcher) => watcher,
        Err(error) => return degrade(Some(ctx), mount, config_id, &error),
    };
    if let Err(error) = watcher.watch(root, RecursiveMode::Recursive) {
        return degrade(Some(ctx), mount, config_id, &error);
    }
    let loop_ = Debounce {
        household,
        mount,
        root: root.to_owned(),
    };
    let spawned = std::thread::Builder::new()
        .name(format!("files-watch-{config_id}"))
        .spawn(move || {
            let _ = started_tx.send(());
            loop_.run(&rx);
        });
    if spawned.is_err() {
        tracing::warn!(mount = config_id, "could not start the watcher thread");
        degrade(
            Some(ctx),
            mount,
            config_id,
            &notify::Error::generic("the watcher thread did not start"),
        );
        return;
    }
    if started_rx.recv_timeout(Duration::from_secs(1)).is_err() {
        degrade(
            Some(ctx),
            mount,
            config_id,
            &notify::Error::generic("the watcher thread did not start"),
        );
        return;
    }
    // A root that came back, or a limit that lifted, recovers the mount. The check, the
    // insertion and the gauge share the lock with `degrade`, so the two cannot reorder.
    let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    // A platform failure or a stop during startup bumped its sequence.
    if Seen::now(&guard, key) != seen {
        return;
    }
    guard.watchers.insert(key, Running(watcher));
    guard.degraded.remove(&global);
    if let Some(family) = &guard.metric {
        family
            .get_or_create(&vec![("mount".to_owned(), global)])
            .set(0);
    }
}

/// Records that `mount` cannot be watched and sets its gauge. An absent root is not a
/// degradation: the recovery check arms the watcher when it returns (D14).
fn degrade(ctx: Option<&ModuleCtx>, mount: Uuid, config_id: &str, error: &notify::Error) {
    if !is_degradation(error) {
        tracing::debug!(
            mount = config_id,
            %error,
            "the mount root is not there yet; waiting for the recovery check"
        );
        return;
    }
    let global = mount_global(mount);
    // Registered before the state changes, so the gauge can be set under the same lock.
    if let Some(ctx) = ctx {
        let _ = register_metric(ctx);
    }
    // The watches and fds must go, or the limit that refused this one never frees.
    let (stopped, fresh) = {
        let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        let keys: Vec<(HouseholdId, Uuid)> = guard
            .watchers
            .keys()
            .filter(|(_, owner)| *owner == mount)
            .copied()
            .collect();
        let stopped: Vec<Running> = keys
            .into_iter()
            .filter_map(|key| guard.watchers.remove(&key))
            .collect();
        guard.pending.retain(|(_, owner), _| *owner != mount);
        guard.oldest.retain(|(_, owner), _| *owner != mount);
        // Every platform failure advances the sequence under this same lock, so an
        // attempt that started before it can detect that its startup failed.
        let failure = guard.failures.values().copied().max().unwrap_or(0) + 1;
        guard.failures.insert(global.clone(), failure);
        let fresh = guard.degraded.insert(global.clone());
        if fresh && let Some(family) = &guard.metric {
            family
                .get_or_create(&vec![("mount".to_owned(), global.clone())])
                .set(1);
        }
        (stopped, fresh)
    };
    drop(stopped);
    if fresh {
        tracing::warn!(
            mount = config_id,
            %error,
            "watching the mount failed; relying on the periodic scan"
        );
    }
}

/// What can end the start of a watcher, as counted under the lock. An attempt records its
/// watcher only while nothing changed: a failure in between means its startup failed too,
/// and a stop in between is meant for it.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    failures: u64,
    disarms: u64,
    stops: u64,
}

impl Seen {
    fn now(guard: &Armed, (household, mount): (HouseholdId, Uuid)) -> Self {
        let failures = guard.failures.get(&mount_global(mount));
        Self {
            failures: failures.copied().unwrap_or(0),
            disarms: guard.disarms.get(&household).copied().unwrap_or(0),
            stops: guard.stops.get(&(household, mount)).copied().unwrap_or(0),
        }
    }
}

/// Registers the gauge family once and keeps it.
fn register_metric(ctx: &ModuleCtx) -> Degraded {
    let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(family) = &guard.metric {
        return family.clone();
    }
    let family = Degraded::default();
    ctx.metrics().register(
        "mount_watch_degraded",
        "Whether a mount's watcher gave up and fell back to the periodic scan",
        family.clone(),
    );
    guard.metric = Some(family.clone());
    family
}

/// Whether `error` means the platform could not watch, rather than the root not being
/// there yet.
fn is_degradation(error: &notify::Error) -> bool {
    match &error.kind {
        notify::ErrorKind::PathNotFound => false,
        notify::ErrorKind::Io(error) => error.kind() != std::io::ErrorKind::NotFound,
        _ => true,
    }
}

/// Whether `error` is the platform refusing more watches.
fn is_enospc(error: &notify::Error) -> bool {
    match &error.kind {
        notify::ErrorKind::Io(error) => error.raw_os_error() == Some(ENOSPC),
        notify::ErrorKind::MaxFilesWatch => true,
        _ => false,
    }
}

/// The global ID of an attachment.
#[must_use]
pub fn mount_global(mount: Uuid) -> String {
    format!("stube:files:mount:{mount}")
}

/// The `module.enabled`/`module.disabled` subscriber: arms this household's watchers, or
/// stops them when the household turns Files off (D14).
#[derive(Debug)]
pub(crate) struct Rearm(pub(crate) Slot);

impl EventHandler for Rearm {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = self.0.get().cloned() else {
                return Err(ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED));
            };
            let Some(household_tx) = tx.household_tx() else {
                return Ok(());
            };
            // The producer names the affected module; another module's lifecycle change
            // says nothing about Files' watchers.
            if ev.data.get("module").and_then(|module| module.as_str()) != Some(crate::MODULE_ID) {
                return Ok(());
            }
            let household = household_tx.household();
            if ev.type_ == "dev.stube.core.module.disabled" {
                disarm(household);
                return Ok(());
            }
            // Beside the delivery, which holds a connection: arming takes others, and
            // deliveries that wait for them can use up the pool. The periodic tick arms what
            // fails here.
            let scope = TxScope::for_event(household, ev.id.to_string());
            let seen_disarms = disarms(household);
            tokio::spawn(async move {
                if let Err(error) = arm_since(&ctx, &scope, seen_disarms).await {
                    tracing::warn!(problem = %error.type_uri(), "arming the mount watchers failed");
                }
            });
            Ok(())
        })
    }
}

/// Stops every watcher of `household`; dropping a watcher ends its thread. The platform
/// stop happens outside the lock.
pub fn disarm(household: HouseholdId) {
    let stopped = {
        let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        *guard.disarms.entry(household).or_default() += 1;
        let keys: Vec<(HouseholdId, Uuid)> = guard
            .watchers
            .keys()
            .filter(|(owner, _)| *owner == household)
            .copied()
            .collect();
        guard.pending.retain(|(owner, _), _| *owner != household);
        guard.oldest.retain(|(owner, _), _| *owner != household);
        keys.into_iter()
            .filter_map(|key| guard.watchers.remove(&key))
            .collect::<Vec<_>>()
    };
    drop(stopped);
}

/// Stops `mount`'s watcher for `household`, also one that is just starting; the thread ends
/// when the watcher drops.
pub fn disarm_attachment(household: HouseholdId, mount: Uuid) {
    let stopped = {
        let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        *guard.stops.entry((household, mount)).or_default() += 1;
        guard.pending.remove(&(household, mount));
        guard.oldest.remove(&(household, mount));
        guard.watchers.remove(&(household, mount))
    };
    drop(stopped);
}

/// Whether `mount`'s watcher is armed for `household`.
#[must_use]
pub fn is_armed(household: HouseholdId, mount: Uuid) -> bool {
    armed()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .watchers
        .contains_key(&(household, mount))
}

/// Whether `mount`'s watcher degraded to the periodic scan.
#[must_use]
pub fn is_degraded(mount: Uuid) -> bool {
    armed()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .degraded
        .contains(&mount_global(mount))
}

/// The gauge value of `mount`'s degraded metric, `0` when it was never set.
#[must_use]
pub fn degraded_value(mount: Uuid) -> i64 {
    let guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    guard.metric.as_ref().map_or(0, |family| {
        family
            .get_or_create(&vec![("mount".to_owned(), mount_global(mount))])
            .get()
    })
}

/// Simulates the platform refusing more watches, for the degradation test.
#[doc(hidden)]
pub fn degrade_for_test(ctx: &ModuleCtx, mount: Uuid) {
    degrade(
        Some(ctx),
        mount,
        &mount.to_string(),
        &notify::Error::new(notify::ErrorKind::MaxFilesWatch),
    );
}

/// The two-second debounce of one attachment's events; it records directories, and the
/// household's periodic tick enqueues them.
struct Debounce {
    household: HouseholdId,
    mount: Uuid,
    root: PathBuf,
}

impl Debounce {
    fn run(self, rx: &Receiver<notify::Result<Event>>) {
        let mut pending: BTreeMap<String, Instant> = BTreeMap::new();
        let mut last_check = Instant::now();
        loop {
            match rx.recv_timeout(TICK) {
                Ok(Ok(event)) => self.observe(&event, &mut pending),
                Ok(Err(error)) => {
                    if is_enospc(&error) {
                        degrade(None, self.mount, &self.mount.to_string(), &error);
                        return;
                    }
                    tracing::debug!(%error, "a mount watch event failed");
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            // A burst of events must not walk the whole map for each of them.
            if now.duration_since(last_check) < TICK {
                continue;
            }
            last_check = now;
            let due: Vec<String> = pending
                .iter()
                .filter(|(_, at)| now.duration_since(**at) >= DEBOUNCE)
                .map(|(dir, _)| dir.clone())
                .collect();
            for dir in due {
                pending.remove(&dir);
                self.record(&dir);
            }
        }
    }

    /// Records the directory `event` touched, restarting its debounce. Access events
    /// (opens, closes, reads) are not changes: the scanner's own reads would otherwise
    /// schedule scans forever.
    fn observe(&self, event: &Event, pending: &mut BTreeMap<String, Instant>) {
        // The platform dropped events: only a full scan can tell what was missed.
        if event.need_rescan() {
            pending.clear();
            pending.insert(String::new(), Instant::now());
            return;
        }
        // Access events are not changes, except a close after writing: a shared `mmap`
        // writer produces no modify event, and its close is the only signal.
        let closed_after_write = matches!(
            event.kind,
            notify::EventKind::Access(notify::event::AccessKind::Close(
                notify::event::AccessMode::Write
            ))
        );
        if matches!(event.kind, notify::EventKind::Access(_)) && !closed_after_write {
            return;
        }
        let dirs: Vec<String> = event
            .paths
            .iter()
            .filter_map(|path| relative_dir(&self.root, path))
            .collect();
        let distinct: std::collections::BTreeSet<&String> = dirs.iter().collect();
        let now = Instant::now();
        if distinct.len() > 1 {
            // A rename touches two directories; one scan of their common ancestor sees
            // both ends and keeps the row's identity and its `moved` event.
            record_local(pending, &common_ancestor(&dirs), now);
            return;
        }
        for dir in dirs {
            record_local(pending, &dir, now);
        }
    }

    /// Records `dir` for the household's next drain. A full set falls back to the mount
    /// root rather than dropping a branch, so no change is lost.
    fn record(&self, dir: &str) {
        let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        guard.revision += 1;
        let revision = guard.revision;
        let key = (self.household, self.mount);
        let empty = guard.pending.get(&key).is_none_or(BTreeMap::is_empty);
        if empty {
            guard.oldest.insert(key, revision);
        }
        let dirs = guard.pending.entry(key).or_default();
        if dir.is_empty() {
            dirs.clear();
            dirs.insert(String::new(), revision);
            return;
        }
        // A pending ancestor covers this directory: refresh its revision instead of
        // adding a descendant, so the set can never grow past its ancestor.
        if let Some(above) = dirs.keys().find(|above| is_below(dir, above)).cloned()
            && let Some(above) = dirs.get_mut(&above)
        {
            *above = revision;
            return;
        }
        if dirs.len() >= MAX_DIRS
            && !dirs.contains_key(dir)
            && !dirs.keys().any(|above| is_below(dir, above))
        {
            dirs.clear();
            dirs.insert(String::new(), revision);
            return;
        }
        dirs.insert(dir.to_owned(), revision);
    }
}

/// How many directories one attachment stores for the next drain, per household.
#[doc(hidden)]
#[must_use]
pub fn stored_count(household: HouseholdId) -> usize {
    armed()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .pending
        .iter()
        .filter(|((owner, _), _)| *owner == household)
        .map(|(_, dirs)| dirs.len())
        .sum()
}

/// The scans `household`'s watchers recorded since the last drain, without taking them.
/// An attachment with more than one pending directory is scanned once at their common
/// ancestor, so a move is seen at both ends even when the platform reports it as two
/// separate events; the list is capped per tick.
#[must_use]
pub fn pending(household: HouseholdId) -> Vec<(Uuid, String, u64)> {
    let guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    let mut by_mount: BTreeMap<Uuid, Vec<(String, u64)>> = BTreeMap::new();
    for ((owner, mount), dirs) in &guard.pending {
        if *owner != household {
            continue;
        }
        by_mount
            .entry(*mount)
            .or_default()
            .extend(dirs.iter().map(|(dir, revision)| (dir.clone(), *revision)));
    }
    let mut scans: Vec<(u64, Uuid, String, u64)> = Vec::new();
    for (mount, entries) in by_mount {
        if entries.is_empty() {
            continue;
        }
        let oldest = guard
            .oldest
            .get(&(household, mount))
            .copied()
            .unwrap_or_else(|| {
                entries
                    .iter()
                    .map(|(_, revision)| *revision)
                    .min()
                    .unwrap_or(0)
            });
        let revision = entries
            .iter()
            .map(|(_, revision)| *revision)
            .max()
            .unwrap_or(0);
        let dir = if entries.len() == 1 {
            entries[0].0.clone()
        } else {
            let dirs: Vec<String> = entries.into_iter().map(|(dir, _)| dir).collect();
            common_ancestor(&dirs)
        };
        scans.push((oldest, mount, dir, revision));
    }
    // Oldest records first: an attachment over the budget waits for the next tick instead
    // of being starved by busier ones.
    scans.sort_by(|(oldest_a, mount_a, a, _), (oldest_b, mount_b, b, _)| {
        (*oldest_a, *mount_a, depth(a), a).cmp(&(*oldest_b, *mount_b, depth(b), b))
    });
    scans.truncate(MAX_SCANS);
    scans
        .into_iter()
        .map(|(_, mount, dir, revision)| (mount, dir, revision))
        .collect()
}

/// Forgets the scans [`pending`] returned, after their jobs committed: an exact record
/// only when its revision is still current, and every directory covered by a coalesced
/// ancestor scan. A scan that failed to enqueue stays for the next tick, where
/// deduplication folds it into the pending job.
pub fn forget(household: HouseholdId, scans: &[(Uuid, String, u64)]) {
    let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    for (mount, dir, revision) in scans {
        let Some(dirs) = guard.pending.get_mut(&(household, *mount)) else {
            continue;
        };
        // Remove what this scan covers, but keep records a newer event added after the
        // snapshot: the queued scan may already have walked past them.
        dirs.retain(|stored, stored_revision| {
            !(is_below(stored, dir) && *stored_revision <= *revision)
        });
        if dirs.is_empty() {
            guard.pending.remove(&(household, *mount));
            guard.oldest.remove(&(household, *mount));
        } else {
            // Served: the records a newer event added keep their own (newer) priority, so
            // this attachment moves behind the ones that have waited longer.
            let remaining = dirs.values().copied().min().unwrap_or(0);
            guard.oldest.insert((household, *mount), remaining);
        }
    }
}

/// Records `dir` in the debounce map, falling back to the mount root when the map is
/// full so a burst is bounded before it reaches the shared state.
fn record_local(pending: &mut BTreeMap<String, Instant>, dir: &str, now: Instant) {
    if dir.is_empty() {
        pending.clear();
        pending.insert(String::new(), now);
        return;
    }
    // A covering ancestor (including the root marker) absorbs the change: refresh its
    // timestamp instead of adding a descendant, so the map stays bounded.
    if let Some(above) = pending.keys().find(|above| is_below(dir, above)).cloned()
        && let Some(at) = pending.get_mut(&above)
    {
        *at = now;
        return;
    }
    if pending.len() >= MAX_DIRS {
        pending.clear();
        pending.insert(String::new(), now);
        return;
    }
    pending.insert(dir.to_owned(), now);
}

/// The deepest directory that contains every directory in `dirs`.
fn common_ancestor(dirs: &[String]) -> String {
    if dirs.len() <= 1 {
        return dirs.first().cloned().unwrap_or_default();
    }
    let first = dirs.first().map_or("", String::as_str);
    let mut common: Vec<&str> = first.split('/').filter(|part| !part.is_empty()).collect();
    for dir in &dirs[1..] {
        let other: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
        let keep = common
            .iter()
            .zip(other.iter())
            .take_while(|(above, below)| above == below)
            .count();
        common.truncate(keep);
    }
    common.join("/")
}

/// How many path segments `dir` has.
fn depth(dir: &str) -> usize {
    dir.split('/').filter(|segment| !segment.is_empty()).count()
}

/// Whether `dir` is `above` or below it; the mount root (`""`) is above every directory.
fn is_below(dir: &str, above: &str) -> bool {
    above.is_empty()
        || dir == above
        || (dir.starts_with(above) && dir.as_bytes().get(above.len()) == Some(&b'/'))
}

/// The mount-relative directory of `path`: `""` for the root itself, `None` outside it or
/// for a name the scan could not index.
fn relative_dir(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let dir = if path.is_dir() {
        rel
    } else {
        rel.parent().unwrap_or_else(|| Path::new(""))
    };
    let dir = dir.to_str()?;
    // A backslash is an ordinary name byte on POSIX; only Windows stores no `/`.
    Some(if cfg!(windows) {
        dir.replace('\\', "/")
    } else {
        dir.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_dir_maps_paths_to_their_directory() {
        assert_eq!(
            relative_dir(Path::new("/m"), Path::new("/m")).as_deref(),
            Some("")
        );
        assert_eq!(
            relative_dir(Path::new("/m"), Path::new("/m/a/b.txt")).as_deref(),
            Some("a")
        );
        assert_eq!(
            relative_dir(Path::new("/m"), Path::new("/other/x")).as_deref(),
            None
        );
    }

    #[test]
    fn a_write_below_a_directory_is_covered_by_it() {
        assert!(is_below("a/b", "a"));
        assert!(is_below("a", "a"));
        assert!(!is_below("ab", "a"));
        assert_eq!(depth("a/b/c"), 3);
    }

    #[test]
    fn forget_keeps_a_record_added_after_the_snapshot() {
        let household = HouseholdId::new();
        let mount = Uuid::now_v7();
        let debounce = Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        debounce.record("album");
        debounce.record("album/new");
        let snapshot = pending(household);
        // A change arrives after `pending` took its snapshot.
        debounce.record("album/later");
        forget(household, &snapshot);
        let remaining = pending(household);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].1, "album");
        assert!(
            remaining[0].2 > snapshot[0].2,
            "the newer revision survives: {remaining:?} vs {snapshot:?}"
        );
        disarm(household);
    }

    #[test]
    fn two_directories_of_one_attachment_scan_their_common_ancestor() {
        let household = HouseholdId::new();
        let mount = Uuid::now_v7();
        let debounce = Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        debounce.record("one");
        debounce.record("two");
        let scans = pending(household);
        assert_eq!(scans.len(), 1);
        assert_eq!(scans[0].1, "", "one scan covers both ends of a move");
        disarm(household);
    }

    #[test]
    fn a_failure_or_a_stop_during_the_start_blocks_the_watcher() {
        let key = (HouseholdId::new(), Uuid::now_v7());
        let mut guard = Armed::default();

        let seen = Seen::now(&guard, key);
        guard.failures.insert(mount_global(key.1), 1);
        assert_ne!(Seen::now(&guard, key), seen, "a failed startup");

        let seen = Seen::now(&guard, key);
        *guard.disarms.entry(key.0).or_default() += 1;
        assert_ne!(
            Seen::now(&guard, key),
            seen,
            "the household stopped them all"
        );

        let seen = Seen::now(&guard, key);
        *guard.stops.entry(key).or_default() += 1;
        assert_ne!(Seen::now(&guard, key), seen, "this attachment was stopped");

        // Another attachment's stop is none of its business.
        let seen = Seen::now(&guard, key);
        *guard.stops.entry((key.0, Uuid::now_v7())).or_default() += 1;
        assert_eq!(Seen::now(&guard, key), seen);
    }

    #[test]
    fn stopping_an_attachment_reaches_a_watcher_that_is_starting() {
        let key = (HouseholdId::new(), Uuid::now_v7());
        let now = || Seen::now(&armed().lock().unwrap(), key);
        let seen = now();
        disarm_attachment(key.0, key.1);
        assert_ne!(now(), seen);
    }

    #[test]
    fn access_events_are_not_changes() {
        let debounce = Debounce {
            household: HouseholdId::new(),
            mount: Uuid::now_v7(),
            root: PathBuf::from("/m"),
        };
        let mut pending = BTreeMap::new();
        let read = Event::new(notify::EventKind::Access(notify::event::AccessKind::Read))
            .add_path(PathBuf::from("/m/a.txt"));
        debounce.observe(&read, &mut pending);
        assert!(pending.is_empty(), "a read is not a change");

        let created = Event::new(notify::EventKind::Create(notify::event::CreateKind::File))
            .add_path(PathBuf::from("/m/a/b.txt"));
        debounce.observe(&created, &mut pending);
        assert_eq!(pending.keys().next().map(String::as_str), Some("a"));
        disarm(debounce.household);
    }

    #[test]
    fn the_oldest_pending_attachment_goes_first() {
        let household = HouseholdId::new();
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        let debounce = |mount| Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        debounce(first).record("a");
        debounce(second).record("a");
        // The first attachment records again; its oldest pending revision still orders it
        // ahead of the one that recorded later, so repeated records cannot starve it.
        debounce(first).record("b");
        let scans = pending(household);
        assert_eq!(scans.len(), 2);
        assert_eq!(scans[0].0, first, "the older record is served first");
        disarm(household);
    }

    #[test]
    fn sustained_churn_does_not_starve_a_quiet_attachment() {
        let household = HouseholdId::new();
        let mounts: Vec<Uuid> = (0..=MAX_SCANS).map(|_| Uuid::now_v7()).collect();
        let debounce = |mount| Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        for mount in &mounts {
            debounce(*mount).record("a");
        }

        // Round one serves the sixteen oldest; the seventeenth waits.
        let first = pending(household);
        assert_eq!(first.len(), MAX_SCANS);
        assert!(
            !first
                .iter()
                .any(|(mount, _, _)| *mount == mounts[MAX_SCANS]),
            "the seventeenth is over the budget"
        );
        // A served attachment records again during the tick. Its new record survives, but
        // its priority must advance to it, not stay ahead of the one that has waited.
        let served = first[0].0;
        debounce(served).record("during-the-tick");
        forget(household, &first);
        let second = pending(household);
        assert_eq!(
            second.first().map(|(mount, _, _)| *mount),
            Some(mounts[MAX_SCANS]),
            "the attachment that waited is served next: {second:?}"
        );

        // The rest of the served attachments record again; the waiting one still comes
        // first on the following tick, so the same sixteen cannot starve it.
        for mount in first.iter().skip(1).map(|(mount, _, _)| *mount) {
            debounce(mount).record("b");
        }
        let third = pending(household);
        assert_eq!(
            third.first().map(|(mount, _, _)| *mount),
            Some(mounts[MAX_SCANS]),
            "sustained churn does not starve it: {third:?}"
        );
        disarm(household);
    }

    #[test]
    fn the_local_map_stays_bounded_after_the_root_fallback() {
        let mut pending = BTreeMap::new();
        let now = Instant::now();
        for index in 0..(MAX_DIRS + 5) {
            record_local(&mut pending, &format!("dir{index}"), now);
        }
        assert_eq!(pending.len(), 1);
        assert_eq!(pending.keys().next().map(String::as_str), Some(""));
        for index in 0..(MAX_DIRS + 5) {
            record_local(&mut pending, &format!("dir{index}/deep"), now);
        }
        assert_eq!(pending.len(), 1, "the root marker absorbs descendants");
    }

    #[test]
    fn a_write_close_and_a_rescan_are_recorded() {
        let debounce = Debounce {
            household: HouseholdId::new(),
            mount: Uuid::now_v7(),
            root: PathBuf::from("/m"),
        };
        let mut pending = BTreeMap::new();
        let closed = Event::new(notify::EventKind::Access(notify::event::AccessKind::Close(
            notify::event::AccessMode::Write,
        )))
        .add_path(PathBuf::from("/m/a/b.txt"));
        debounce.observe(&closed, &mut pending);
        assert_eq!(pending.keys().next().map(String::as_str), Some("a"));

        pending.clear();
        let mut rescan = Event::new(notify::EventKind::Any);
        rescan = rescan.set_flag(notify::event::Flag::Rescan);
        debounce.observe(&rescan, &mut pending);
        assert_eq!(pending.keys().next().map(String::as_str), Some(""));
        disarm(debounce.household);
    }

    #[test]
    fn the_root_covers_every_directory() {
        assert!(is_below("a/b", ""));
        assert!(is_below("", ""));
        assert!(is_below("photos", ""));
        assert!(!is_below("ab", "a"));
    }

    #[test]
    fn a_full_set_falls_back_to_the_root_and_forget_keeps_newer_records() {
        let household = HouseholdId::new();
        let mount = Uuid::now_v7();
        let debounce = Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        for index in 0..MAX_DIRS {
            debounce.record(&format!("dir{index}"));
        }
        // One more unrelated directory would be dropped; the root covers them all.
        debounce.record("overflow");
        let scans = pending(household);
        assert_eq!(scans.len(), 1);
        assert_eq!(scans[0].0, mount);
        assert_eq!(scans[0].1, "");

        // A record newer than what `pending` observed is not forgotten.
        let stale = (mount, String::new(), scans[0].2.saturating_sub(1));
        forget(household, &[stale]);
        assert_eq!(pending(household).len(), 1);
        forget(household, &scans);
        let remaining = pending(household);
        assert_eq!(remaining, Vec::new());
        disarm(household);
    }

    #[test]
    fn a_rename_scans_the_common_ancestor() {
        let debounce = Debounce {
            household: HouseholdId::new(),
            mount: Uuid::now_v7(),
            root: PathBuf::from("/m"),
        };
        let mut pending = BTreeMap::new();
        let rename = Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Name(
            notify::event::RenameMode::Both,
        )))
        .add_path(PathBuf::from("/m/one/a.txt"))
        .add_path(PathBuf::from("/m/two/a.txt"));
        debounce.observe(&rename, &mut pending);
        assert_eq!(pending.keys().next().map(String::as_str), Some(""));

        let same = Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Name(
            notify::event::RenameMode::Both,
        )))
        .add_path(PathBuf::from("/m/one/a.txt"))
        .add_path(PathBuf::from("/m/one/b.txt"));
        pending.clear();
        debounce.observe(&same, &mut pending);
        assert_eq!(pending.keys().next().map(String::as_str), Some("one"));
        assert_eq!(common_ancestor(&["a/x".to_owned(), "a/y".to_owned()]), "a");
        disarm(debounce.household);
    }

    #[test]
    fn a_root_marker_keeps_its_bound_and_latest_revision() {
        let household = HouseholdId::new();
        let mount = Uuid::now_v7();
        let debounce = Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        debounce.record("dir0");
        debounce.record("");
        for index in 0..MAX_DIRS {
            debounce.record(&format!("dir{index}"));
        }
        let scans = pending(household);
        assert_eq!(scans.len(), 1);
        assert_eq!(scans[0].1, "");
        assert_eq!(pending(household)[0].2, scans[0].2, "still the newest");
        disarm(household);
    }

    #[test]
    fn a_covering_ancestor_keeps_the_bound_and_latest_revision() {
        let household = HouseholdId::new();
        let mount = Uuid::now_v7();
        let debounce = Debounce {
            household,
            mount,
            root: PathBuf::from("/m"),
        };
        debounce.record("album");
        for index in 0..(MAX_DIRS + 8) {
            debounce.record(&format!("album/{index}"));
        }
        assert_eq!(stored_count(household), 1, "only the ancestor is stored");
        let scans = pending(household);
        assert_eq!(scans[0].1, "album");
        forget(household, &[(mount, "album".to_owned(), scans[0].2 - 1)]);
        assert_eq!(stored_count(household), 1, "a newer record survives");
        forget(household, &scans);
        assert_eq!(stored_count(household), 0);
        disarm(household);
    }

    #[test]
    fn enospc_is_recognised_and_a_missing_root_is_not_a_degradation() {
        let full = notify::Error::io(std::io::Error::from_raw_os_error(ENOSPC));
        assert!(is_enospc(&full));
        assert!(is_degradation(&full));
        let max = notify::Error::new(notify::ErrorKind::MaxFilesWatch);
        assert!(is_enospc(&max));
        let missing = notify::Error::path_not_found();
        assert!(!is_degradation(&missing));
        let gone = notify::Error::io(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert!(!is_degradation(&gone));
        let denied = notify::Error::io(std::io::Error::from_raw_os_error(13));
        assert!(is_degradation(&denied));
    }
}
