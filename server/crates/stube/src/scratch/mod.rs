//! The `scratch` capability provider (music design D16): one directory per module,
//! wiped at startup, with a byte quota and paths that are resolved component by
//! component without following symlinks.

mod config;

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::fmt;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};
use rustix::io::Errno;
use stube_sdk::BoxFuture;
use stube_sdk::scratch::{Scratch, ScratchError, ScratchFile, ScratchUsage, validate_rel_path};

pub(crate) use self::config::ScratchConfig;

/// The root of every module's scratch directory.
pub(crate) struct ScratchRoot {
    modules: BTreeMap<&'static str, Arc<ModuleScratch>>,
    _worker_root: Option<WorkerRoot>,
}

struct WorkerRoot {
    path: PathBuf,
    _lease: std::fs::File,
}

impl WorkerRoot {
    fn create(workers: &Path) -> io::Result<Self> {
        // Serialize publication with sweeping so a new root cannot be reclaimed
        // between mkdir and acquisition of its lifetime lock.
        let namespace = std::fs::File::from(open_dir(workers, &[])?);
        namespace.lock()?;
        for entry in std::fs::read_dir(workers)? {
            let entry = entry?;
            let name = entry.file_name();
            // UUID-only roots from older workers have no ownership signal.
            if name
                .to_str()
                .and_then(|s| s.strip_prefix("locked-"))
                .is_none_or(|id| uuid::Uuid::try_parse(id).is_err())
            {
                continue;
            }
            let path = entry.path();
            let lease = match open_dir(&path, &[]) {
                Ok(fd) => std::fs::File::from(fd),
                Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => continue,
                Err(error) => return Err(error.into()),
            };
            match lease.try_lock() {
                Ok(()) => match std::fs::remove_dir_all(&path) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    result => result?,
                },
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
        }
        let path = workers.join(format!("locked-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&path)?;
        let lease = std::fs::File::from(open_dir(&path, &[])?);
        lease.lock()?;
        Ok(Self {
            path,
            _lease: lease,
        })
    }
}

impl Drop for WorkerRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

impl ScratchRoot {
    /// Creates the root and a fresh directory for each of `modules`, deleting whatever
    /// an earlier run left in it.
    ///
    /// # Errors
    ///
    /// [`ScratchStartupError`] when the root is a symlink or a directory cannot be
    /// reset.
    pub(crate) async fn prepare(
        config: &ScratchConfig,
        data_dir: &Path,
        modules: impl IntoIterator<Item = &'static str>,
    ) -> Result<Self, ScratchStartupError> {
        let root = config.dir(data_dir);
        Self::prepare_under(config, root, modules, None).await
    }

    /// Builds private scratch directories for a worker without touching the server's
    /// module scratch directories.
    pub(crate) async fn prepare_worker(
        config: &ScratchConfig,
        data_dir: &Path,
        modules: impl IntoIterator<Item = &'static str>,
    ) -> Result<Self, ScratchStartupError> {
        let workers = config.dir(data_dir).join(".workers");
        prepare_root(&workers).await?;
        let dir = workers.clone();
        let root = tokio::task::spawn_blocking(move || WorkerRoot::create(&dir))
            .await
            .map_err(io::Error::other)
            .and_then(|result| result)
            .map_err(|source| ScratchStartupError::Io {
                path: workers,
                source,
            })?;
        Self::prepare_under(config, root.path.clone(), modules, Some(root)).await
    }

    async fn prepare_under(
        config: &ScratchConfig,
        root: PathBuf,
        modules: impl IntoIterator<Item = &'static str>,
        worker_root: Option<WorkerRoot>,
    ) -> Result<Self, ScratchStartupError> {
        prepare_root(&root).await?;
        let mut prepared = BTreeMap::new();
        for id in modules {
            let dir = root.join(id);
            reset_dir(&dir).await?;
            prepared.insert(
                id,
                Arc::new(ModuleScratch {
                    dir,
                    quota: config.quota(id),
                    used: Arc::new(AtomicU64::new(0)),
                }),
            );
        }
        Ok(Self {
            modules: prepared,
            _worker_root: worker_root,
        })
    }

    /// A root with no modules, for tests that declare no `scratch` capability.
    #[cfg(test)]
    pub(crate) fn empty() -> Self {
        Self {
            modules: BTreeMap::new(),
            _worker_root: None,
        }
    }

    /// The provider for `id`, for a module that declares `scratch`.
    pub(crate) fn for_module(&self, id: &str) -> Option<Arc<dyn Scratch>> {
        self.modules.get(id).map(|module| {
            let scratch: Arc<dyn Scratch> = Arc::<ModuleScratch>::clone(module);
            scratch
        })
    }
}

impl fmt::Debug for ScratchRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.modules.keys()).finish()
    }
}

/// A scratch directory could not be prepared at startup.
#[derive(Debug, thiserror::Error)]
pub enum ScratchStartupError {
    /// The root path is a symbolic link.
    #[error("scratch directory {} is a symlink", .0.display())]
    Symlink(PathBuf),
    /// The directory could not be created or reset.
    #[error("scratch directory {}: {source}", path.display())]
    Io {
        /// The directory.
        path: PathBuf,
        /// Why it failed.
        source: io::Error,
    },
}

async fn prepare_root(root: &Path) -> Result<(), ScratchStartupError> {
    match tokio::fs::symlink_metadata(root).await {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(ScratchStartupError::Symlink(root.to_owned()));
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(ScratchStartupError::Io {
                path: root.to_owned(),
                source: io::Error::from(io::ErrorKind::NotADirectory),
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            tokio::fs::create_dir_all(root)
                .await
                .map_err(|source| ScratchStartupError::Io {
                    path: root.to_owned(),
                    source,
                })?;
        }
        Err(source) => {
            return Err(ScratchStartupError::Io {
                path: root.to_owned(),
                source,
            });
        }
    }
    set_mode_0700(root).await
}

/// Deletes whatever `dir` holds and recreates it with mode 0700.
async fn reset_dir(dir: &Path) -> Result<(), ScratchStartupError> {
    let io_error = |source| ScratchStartupError::Io {
        path: dir.to_owned(),
        source,
    };
    match tokio::fs::symlink_metadata(dir).await {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            tokio::fs::remove_dir_all(dir).await.map_err(io_error)?;
        }
        Ok(_) => tokio::fs::remove_file(dir).await.map_err(io_error)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error(error)),
    }
    tokio::fs::create_dir(dir).await.map_err(io_error)?;
    set_mode_0700(dir).await
}

async fn set_mode_0700(dir: &Path) -> Result<(), ScratchStartupError> {
    let permissions = std::fs::Permissions::from_mode(0o700);
    tokio::fs::set_permissions(dir, permissions)
        .await
        .map_err(|source| ScratchStartupError::Io {
            path: dir.to_owned(),
            source,
        })
}

/// One module's scratch directory and quota.
struct ModuleScratch {
    dir: PathBuf,
    quota: u64,
    /// Bytes stored in `dir`, across all files opened through this provider.
    used: Arc<AtomicU64>,
}

impl Scratch for ModuleScratch {
    fn dir(&self) -> &Path {
        &self.dir
    }

    fn create<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>> {
        Box::pin(async move {
            validate_rel_path(rel)?;
            let dir = self.dir.clone();
            let rel = rel.to_owned();
            let accounting = Arc::clone(&self.used);
            let used = Arc::clone(&self.used);
            let quota = self.quota;
            let file = tokio::task::spawn_blocking(move || open_create(&dir, &rel, &accounting))
                .await
                .map_err(|error| ScratchError::Io(io::Error::other(error)))??;
            Ok(ScratchFile::new(
                tokio::fs::File::from_std(file),
                used,
                quota,
            ))
        })
    }

    fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>> {
        Box::pin(async move {
            validate_rel_path(rel)?;
            let dir = self.dir.clone();
            let rel = rel.to_owned();
            let removed = tokio::task::spawn_blocking(move || remove_path(&dir, &rel))
                .await
                .map_err(|error| ScratchError::Io(io::Error::other(error)))??;
            subtract(&self.used, removed);
            Ok(())
        })
    }

    fn usage(&self) -> ScratchUsage {
        ScratchUsage::new(self.used.load(Ordering::Acquire), self.quota)
    }
}

/// The path's parent segments and final component; `rel` is validated first.
fn split_rel(rel: &str) -> (Vec<&str>, &str) {
    let mut segments: Vec<&str> = rel.split('/').collect();
    let name = segments.pop().unwrap_or(rel);
    (segments, name)
}

/// Opens `root` and then each of `segments` with `O_NOFOLLOW`, creating missing
/// directories with mode 0700.
fn open_dir(root: &Path, segments: &[&str]) -> Result<OwnedFd, Errno> {
    let mut dir = rustix::fs::open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    for segment in segments {
        dir = match rustix::fs::openat(
            &dir,
            *segment,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(child) => child,
            Err(Errno::NOENT) => {
                rustix::fs::mkdirat(&dir, *segment, Mode::RUSR | Mode::WUSR | Mode::XUSR)?;
                rustix::fs::openat(
                    &dir,
                    *segment,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )?
            }
            Err(error) => return Err(error),
        };
    }
    Ok(dir)
}

/// Creates or truncates `rel`, subtracting the size of the file it replaces.
fn open_create(root: &Path, rel: &str, used: &AtomicU64) -> Result<std::fs::File, ScratchError> {
    let (parents, name) = split_rel(rel);
    let parent = open_dir(root, &parents).map_err(io::Error::from)?;
    match rustix::fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile => {
            subtract(used, u64::try_from(stat.st_size).unwrap_or(0));
        }
        Ok(_) | Err(Errno::NOENT) => {}
        Err(error) => return Err(ScratchError::Io(error.into())),
    }
    let file = rustix::fs::openat(
        &parent,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(io::Error::from)?;
    Ok(std::fs::File::from(file))
}

/// Removes `rel` and returns the bytes it held.
fn remove_path(root: &Path, rel: &str) -> Result<u64, ScratchError> {
    let (parents, name) = split_rel(rel);
    let parent = match open_dir(root, &parents) {
        Ok(parent) => parent,
        // A missing directory means the entry is gone already.
        Err(Errno::NOENT) => return Ok(0),
        Err(error) => return Err(ScratchError::Io(error.into())),
    };
    let name = CString::new(name).map_err(|_| ScratchError::InvalidPath)?;
    let removed = remove_entry(parent.as_fd(), &name).map_err(io::Error::from)?;
    Ok(removed)
}

/// Removes the entry `name` under `parent`, recursing into directories without
/// following symlinks; returns the bytes freed.
fn remove_entry(parent: BorrowedFd<'_>, name: &CStr) -> Result<u64, Errno> {
    let stat = match rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(Errno::NOENT) => return Ok(0),
        Err(error) => return Err(error),
    };
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Directory => {
            let dir = rustix::fs::openat(
                parent,
                name,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?;
            let mut freed = 0;
            for entry in Dir::read_from(&dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if name.to_bytes() == b"." || name.to_bytes() == b".." {
                    continue;
                }
                freed += remove_entry(dir.as_fd(), name)?;
            }
            rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR)?;
            Ok(freed)
        }
        FileType::RegularFile => {
            rustix::fs::unlinkat(parent, name, AtFlags::empty())?;
            Ok(u64::try_from(stat.st_size).unwrap_or(0))
        }
        _ => {
            rustix::fs::unlinkat(parent, name, AtFlags::empty())?;
            Ok(0)
        }
    }
}

fn subtract(used: &AtomicU64, bytes: u64) {
    let mut current = used.load(Ordering::Acquire);
    while current > 0 {
        let next = current.saturating_sub(bytes);
        match used.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt as _;

    use super::*;

    fn config(quota: u64) -> ScratchConfig {
        ScratchConfig {
            default_quota: config::Size(quota),
            ..ScratchConfig::default()
        }
    }

    async fn prepared(quota: u64) -> (tempfile::TempDir, ScratchRoot) {
        let data = tempfile::tempdir().unwrap();
        let root = ScratchRoot::prepare(&config(quota), data.path(), ["music"])
            .await
            .unwrap();
        (data, root)
    }

    #[tokio::test]
    async fn worker_scratch_isolated_from_server_scratch() {
        let data = tempfile::tempdir().unwrap();
        let config = config(64);
        let server_file = config.dir(data.path()).join("music/server-state");
        std::fs::create_dir_all(server_file.parent().unwrap()).unwrap();
        std::fs::write(&server_file, b"keep").unwrap();

        let worker = ScratchRoot::prepare_worker(&config, data.path(), ["music"])
            .await
            .unwrap();
        let worker_dir = worker.for_module("music").unwrap();
        assert!(server_file.exists());
        drop(worker);
        assert!(server_file.exists());
        drop(worker_dir);

        let worker_root = config.dir(data.path()).join(".workers");
        assert_eq!(std::fs::read_dir(worker_root).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn worker_reclaims_abandoned_root_and_preserves_active_worker() {
        let data = tempfile::tempdir().unwrap();
        let config = config(64);
        let workers = config.dir(data.path()).join(".workers");
        let active = ScratchRoot::prepare_worker(&config, data.path(), ["music"])
            .await
            .unwrap();
        let file = active.for_module("music").unwrap().dir().join("live");
        std::fs::write(&file, b"live").unwrap();
        let abandoned = workers.join(format!("locked-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&abandoned).unwrap();
        std::fs::write(abandoned.join("old"), b"abandoned").unwrap();
        let legacy = workers.join(uuid::Uuid::now_v7().to_string());
        std::fs::create_dir(&legacy).unwrap();

        let _other = ScratchRoot::prepare_worker(&config, data.path(), ["music"])
            .await
            .unwrap();
        assert!(!abandoned.exists());
        assert_eq!(std::fs::read(file).unwrap(), b"live");
        assert!(legacy.exists());
    }

    #[tokio::test]
    async fn worker_scratch_refuses_symlinked_worker_root() {
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let workers = config(64).dir(data.path()).join(".workers");
        std::fs::create_dir_all(workers.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(outside.path(), &workers).unwrap();

        let error = ScratchRoot::prepare_worker(&config(64), data.path(), ["music"])
            .await
            .unwrap_err();

        assert!(matches!(error, ScratchStartupError::Symlink(path) if path == workers));
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn traversal_is_invalid_path() {
        let (_data, root) = prepared(64).await;
        let scratch = root.for_module("music").unwrap();

        for rel in ["../escape", "/etc/passwd", "a/../../escape"] {
            let error = scratch.create(rel).await.unwrap_err();
            assert!(matches!(error, ScratchError::InvalidPath), "{rel}: {error}");
            assert!(matches!(
                scratch.remove(rel).await.unwrap_err(),
                ScratchError::InvalidPath
            ));
        }
    }

    #[tokio::test]
    async fn symlink_inside_dir_is_not_followed() {
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = ScratchRoot::prepare(&config(64), data.path(), ["music"])
            .await
            .unwrap();
        let scratch = root.for_module("music").unwrap();
        std::os::unix::fs::symlink(outside.path(), scratch.dir().join("escape")).unwrap();

        let error = scratch.create("escape/written").await.unwrap_err();

        assert!(matches!(error, ScratchError::Io(_)), "{error}");
        assert!(!outside.path().join("written").exists());
        assert_eq!(scratch.usage().used, 0);
    }

    #[tokio::test]
    async fn write_beyond_quota_fails_and_keeps_usage() {
        let (_data, root) = prepared(8).await;
        let scratch = root.for_module("music").unwrap();
        let mut file = scratch.create("a.bin").await.unwrap();

        file.write_all(b"12345").await.unwrap();
        let error = file.write_all(b"67890").await.unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert_eq!(scratch.usage().used, 5);
        assert_eq!(scratch.usage().quota, 8);
        file.flush().await.unwrap();
        assert_eq!(
            std::fs::read(scratch.dir().join("a.bin")).unwrap(),
            b"12345"
        );
    }

    #[tokio::test]
    async fn restart_empties_module_dir() {
        let data = tempfile::tempdir().unwrap();
        let config = config(64);
        let root = ScratchRoot::prepare(&config, data.path(), ["music"])
            .await
            .unwrap();
        let scratch = root.for_module("music").unwrap();
        let mut file = scratch.create("cache/one.bin").await.unwrap();
        file.write_all(b"kept until restart").await.unwrap();
        drop(file);

        let root = ScratchRoot::prepare(&config, data.path(), ["music"])
            .await
            .unwrap();
        let scratch = root.for_module("music").unwrap();

        assert_eq!(std::fs::read_dir(scratch.dir()).unwrap().count(), 0);
        assert_eq!(scratch.usage().used, 0);
    }

    #[tokio::test]
    async fn second_create_truncates_and_releases_usage() {
        let (_data, root) = prepared(64).await;
        let scratch = root.for_module("music").unwrap();
        let mut file = scratch.create("one.bin").await.unwrap();
        file.write_all(b"0123456789").await.unwrap();
        file.flush().await.unwrap();
        drop(file);
        assert_eq!(scratch.usage().used, 10);

        drop(scratch.create("one.bin").await.unwrap());

        assert_eq!(scratch.usage().used, 0);
        assert_eq!(
            std::fs::metadata(scratch.dir().join("one.bin"))
                .unwrap()
                .len(),
            0
        );
    }

    #[tokio::test]
    async fn remove_directory_releases_usage() {
        let (_data, root) = prepared(64).await;
        let scratch = root.for_module("music").unwrap();
        for (rel, bytes) in [("cache/a.bin", &b"aaa"[..]), ("cache/b.bin", &b"bb"[..])] {
            let mut file = scratch.create(rel).await.unwrap();
            file.write_all(bytes).await.unwrap();
            file.flush().await.unwrap();
        }
        assert_eq!(scratch.usage().used, 5);

        scratch.remove("cache").await.unwrap();

        assert_eq!(scratch.usage().used, 0);
        assert!(!scratch.dir().join("cache").exists());
        scratch.remove("cache").await.unwrap();
    }

    #[test]
    fn scratch_capability_has_provider() {
        struct Music;

        impl stube_sdk::Module for Music {
            fn manifest(&self) -> stube_sdk::Manifest {
                stube_sdk::Manifest::new("music", "0.1.0")
                    .contract("^1")
                    .capabilities(&[stube_sdk::Capability::Scratch])
            }
        }

        let (registry, _) =
            crate::server::registry_with_core(vec![Box::new(Music)], 1024, None).unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();

        assert!(order.ids().eq(["core", "music"]));
    }
}
