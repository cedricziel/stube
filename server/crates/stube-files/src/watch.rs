//! External mount watching (files design D14, task 27.1): with `watch = true`, a
//! filesystem watcher per attachment turns directory events into targeted
//! `files.mount-scan` jobs, debounced by two seconds per directory. A platform that cannot
//! watch the mount degrades to the periodic scan and raises a metric.
//!
//! A module cannot enumerate other households' attachments, so a watcher is armed in the
//! household that owns the attachment: by `attach`, by every periodic tick and by the
//! `module.enabled` delivery of that household. One configured mount attached by two
//! households therefore has two watchers, one per household's rows.

use std::collections::{BTreeMap, BTreeSet};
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

use crate::config::FilesConfig;

/// The quiet period a directory must have before its scan is enqueued (D14).
pub const DEBOUNCE: Duration = Duration::from_secs(2);

/// How often the loop looks for directories whose debounce elapsed.
const TICK: Duration = Duration::from_millis(200);

/// The errno Linux reports when a process has used all its inotify watches.
const ENOSPC: i32 = 28;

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
    /// Attachments that gave up watching, by global ID, so a re-arm skips them.
    degraded: BTreeSet<String>,
    /// Directories an event touched, by attachment, waiting for the next periodic drain.
    pending: BTreeMap<(HouseholdId, Uuid), BTreeSet<String>>,
    metric: Option<Degraded>,
}

static ARMED: OnceLock<Mutex<Armed>> = OnceLock::new();

fn armed() -> &'static Mutex<Armed> {
    ARMED.get_or_init(|| Mutex::new(Armed::default()))
}

/// Arms a watcher for every attachment of the transaction's household whose configured
/// mount has `watch = true`. Called by the attach transaction, by the periodic tick and by
/// the `module.enabled` delivery; arming twice is a no-op.
///
/// # Errors
///
/// `internal` when the configuration or the attachments cannot be read.
pub async fn arm(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), Problem> {
    let config: FilesConfig = ctx.config().map_err(|error| Problem::internal(&error))?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, config_id FROM m_files.mounts \
         WHERE household_id = core.current_household() AND state <> 'detaching'",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let household = tx.household();
    for (mount, config_id) in rows {
        let Some(spec) = config.external_mounts.get(&config_id) else {
            continue;
        };
        if spec.watch {
            arm_one(ctx, household, mount, &config_id, &spec.path);
        }
    }
    Ok(())
}

/// Arms the watcher of the household `scope` names, outside a transaction of its own.
/// Used by the `module.enabled` subscriber, which gets a delivery transaction instead.
///
/// # Errors
///
/// `internal` when the transaction cannot be opened or the attachments cannot be read.
pub async fn arm_household(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    arm(ctx, &mut tx).await
}

/// Starts the watcher of `mount` unless it is armed or known to be degraded.
fn arm_one(ctx: &ModuleCtx, household: HouseholdId, mount: Uuid, config_id: &str, root: &Path) {
    let key = (household, mount);
    let global = mount_global(mount);
    {
        let guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        if guard.watchers.contains_key(&key) || guard.degraded.contains(&global) {
            return;
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
        let _ = tx.send(result);
    });
    let mut watcher = match watcher {
        Ok(watcher) => watcher,
        Err(error) => return degrade(ctx, &global, config_id, &error.to_string()),
    };
    if let Err(error) = watcher.watch(root, RecursiveMode::Recursive) {
        return degrade(ctx, &global, config_id, &error.to_string());
    }
    let loop_ = Debounce {
        ctx: ctx.clone(),
        household,
        mount,
        root: root.to_owned(),
    };
    let _ = std::thread::Builder::new()
        .name(format!("files-watch-{config_id}"))
        .spawn(move || loop_.run(&rx));
    armed()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .watchers
        .insert(key, Running(watcher));
}

/// Records that `mount` cannot be watched and sets its gauge.
fn degrade(ctx: &ModuleCtx, mount: &str, config_id: &str, reason: &str) {
    tracing::warn!(
        mount = config_id,
        %reason,
        "watching the mount failed; relying on the periodic scan"
    );
    let family = {
        let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.degraded.insert(mount.to_owned()) {
            return;
        }
        let family = guard.metric.get_or_insert_with(|| {
            let family = Degraded::default();
            ctx.metrics().register(
                "mount_watch_degraded",
                "Whether a mount's watcher gave up and fell back to the periodic scan",
                family.clone(),
            );
            family
        });
        family.clone()
    };
    family
        .get_or_create(&vec![("mount".to_owned(), mount.to_owned())])
        .set(1);
}

/// The global ID of an attachment.
#[must_use]
pub fn mount_global(mount: Uuid) -> String {
    format!("stube:files:mount:{mount}")
}

/// The `module.enabled`/`module.disabled` subscriber: arms this household's watchers, or
/// stops them when the household turns Files off (D14).
#[derive(Debug)]
pub struct Rearm;

impl EventHandler for Rearm {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = crate::jobs::module_context() else {
                return Err(ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED));
            };
            let Some(household_tx) = tx.household_tx() else {
                return Ok(());
            };
            let household = household_tx.household();
            if ev.type_ == "dev.stube.core.module.disabled" {
                disarm(household);
                return Ok(());
            }
            arm(ctx, household_tx).await.map_err(|error| {
                tracing::warn!(problem = %error.type_uri(), "arming the mount watchers failed");
                ErrorCode::new("watch-arm-failed").unwrap_or(ErrorCode::PANICKED)
            })
        })
    }
}

/// Stops every watcher of `household`; dropping a watcher ends its thread.
pub fn disarm(household: HouseholdId) {
    armed()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .watchers
        .retain(|(owner, _), _| *owner != household);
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

/// The two-second debounce of one attachment's events, and the jobs it enqueues.
struct Debounce {
    ctx: ModuleCtx,
    household: HouseholdId,
    mount: Uuid,
    root: PathBuf,
}

impl Debounce {
    /// Owns the attachment's thread: it coalesces events per directory and records each
    /// one once the directory has been quiet for [`DEBOUNCE`]; the household's periodic
    /// job drains them into targeted scans, because a module cannot mint a work scope.
    fn run(self, rx: &Receiver<notify::Result<Event>>) {
        let mut pending: BTreeMap<String, Instant> = BTreeMap::new();
        loop {
            match rx.recv_timeout(TICK) {
                Ok(Ok(event)) => self.observe(&event, &mut pending),
                Ok(Err(error)) => {
                    if is_enospc(&error) {
                        degrade(
                            &self.ctx,
                            &mount_global(self.mount),
                            &self.mount.to_string(),
                            "watch limit reached",
                        );
                        return;
                    }
                    tracing::debug!(%error, "a mount watch event failed");
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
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

    /// Records the directory `event` touched, restarting its debounce.
    fn observe(&self, event: &Event, pending: &mut BTreeMap<String, Instant>) {
        for path in &event.paths {
            if let Some(dir) = relative_dir(&self.root, path) {
                pending.insert(dir, Instant::now());
            }
        }
    }

    /// Records `dir` for the household's next drain.
    fn record(&self, dir: &str) {
        armed()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pending
            .entry((self.household, self.mount))
            .or_default()
            .insert(dir.to_owned());
    }
}

/// The directories `household`'s watchers recorded since the last drain, without taking
/// them.
#[must_use]
pub fn recorded(household: HouseholdId) -> Vec<(Uuid, String)> {
    let guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    guard
        .pending
        .iter()
        .filter(|((owner, _), _)| *owner == household)
        .flat_map(|((_, mount), dirs)| dirs.iter().map(move |dir| (*mount, dir.clone())))
        .collect()
}

/// Takes the directories `household`'s watchers recorded since the last drain, ready to
/// be enqueued as targeted scans.
#[must_use]
pub fn drain(household: HouseholdId) -> Vec<(Uuid, String)> {
    let mut guard = armed().lock().unwrap_or_else(PoisonError::into_inner);
    let keys: Vec<(HouseholdId, Uuid)> = guard
        .pending
        .keys()
        .filter(|(owner, _)| *owner == household)
        .copied()
        .collect();
    let mut drained = Vec::new();
    for key in keys {
        if let Some(dirs) = guard.pending.remove(&key) {
            drained.extend(dirs.into_iter().map(|dir| (key.1, dir)));
        }
    }
    drained
}

/// The mount-relative directory of `path`: `""` for the root itself, `None` outside it.
fn relative_dir(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let dir = if path.is_dir() {
        rel
    } else {
        rel.parent().unwrap_or_else(|| Path::new(""))
    };
    Some(dir.to_string_lossy().replace('\\', "/"))
}

/// Whether `error` is the platform refusing more watches.
fn is_enospc(error: &notify::Error) -> bool {
    match &error.kind {
        notify::ErrorKind::Io(error) => error.raw_os_error() == Some(ENOSPC),
        notify::ErrorKind::MaxFilesWatch => true,
        _ => false,
    }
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
    fn enospc_is_recognised() {
        let full = notify::Error::io(std::io::Error::from_raw_os_error(ENOSPC));
        assert!(is_enospc(&full));
        assert!(is_enospc(&notify::Error::new(
            notify::ErrorKind::MaxFilesWatch
        )));
        let denied = notify::Error::io(std::io::Error::from_raw_os_error(13));
        assert!(!is_enospc(&denied));
    }
}
