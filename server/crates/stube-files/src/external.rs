//! The safe opener: the only way Files reads the content of a mounted folder (files design
//! D14, tasks 24.1 and 24.2).
//!
//! A path below a mount is resolved by the kernel from the mount's root and never leaves
//! it: no `..`, no symbolic link in any component and, with `one_filesystem`, no other
//! filesystem. What was opened must be the regular file the scan recorded, so a file or
//! folder swapped in afterwards is refused. Everything is opened for reading only.
//!
//! The root is opened for each read instead of being held: an open root keeps its disk
//! busy, and nobody could disconnect it while Stube runs.

use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io;
use std::ops::Range;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream::{self, StreamExt as _};
use http::header::RETRY_AFTER;
use http::{HeaderValue, StatusCode};
use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, openat, statat};
use rustix::io::Errno;
use stube_sdk::conditional::ETag;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::JobError;
use stube_sdk::scope::TxScope;
use stube_sdk::{BlobError, ByteRange, ByteStream, CoreProblem, ModuleCtx, Problem};
use time::OffsetDateTime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

use crate::config::MountConfig;
use crate::file_id::{self, FileId};
use crate::scan::ScanPayload;

/// How a file is opened: for reading, without waiting for a pipe's writer or taking a
/// terminal, and never through a symbolic link.
const READ: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOCTTY)
    .union(OFlags::CLOEXEC);

/// How a folder on the way is opened. `O_PATH` needs no permission to list it.
#[cfg(target_os = "linux")]
const FOLDER: OFlags = OFlags::PATH
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
#[cfg(not(target_os = "linux"))]
const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// How a folder is opened to list it.
const LIST: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// How long a disk may take to answer before the read gives up.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long the first step on a disk waits for its turn: whoever comes to a disk that hangs
/// learns it soon, and not after everyone who is stuck there.
const TURN: Duration = Duration::from_secs(2);

/// Threads one disk may hold. A call on a disk that hangs may never return, and it keeps
/// its thread and its turn until then, also when nobody waits for it any more. So a dead
/// disk never holds more threads than this, and none of another disk.
const TURNS_PER_DISK: usize = 8;

/// How many of them jobs that read for other modules may hold, so the others stay for people.
const TURNS_FOR_JOBS: usize = 1;

/// The turns one reader takes on a disk.
#[derive(Debug, Clone)]
struct Turns {
    all: Arc<Semaphore>,
    /// Set for a job, which needs one of these too.
    for_jobs: Option<Arc<Semaphore>>,
}

impl Turns {
    /// Those of a disk, by the server's name for the mounted folder.
    fn of(disk: &str, reader: Reader) -> Self {
        type Disks = HashMap<String, (Arc<Semaphore>, Arc<Semaphore>)>;
        static DISKS: LazyLock<Mutex<Disks>> = LazyLock::new(Mutex::default);
        let mut disks = DISKS.lock().unwrap_or_else(PoisonError::into_inner);
        let (all, for_jobs) = disks.entry(disk.to_owned()).or_insert_with(|| {
            let turns = |count| Arc::new(Semaphore::new(count));
            (turns(TURNS_PER_DISK), turns(TURNS_FOR_JOBS))
        });
        Self {
            all: Arc::clone(all),
            for_jobs: (reader == Reader::Background).then(|| Arc::clone(for_jobs)),
        }
    }

    /// The job's own turn first: a job that waits for it takes none from people.
    async fn take(self) -> Option<(Option<OwnedSemaphorePermit>, OwnedSemaphorePermit)> {
        let own = match self.for_jobs {
            Some(turns) => Some(turns.acquire_owned().await.ok()?),
            None => None,
        };
        Some((own, self.all.acquire_owned().await.ok()?))
    }
}

/// Who a mounted file is opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reader {
    /// A person, who waits for it or asked for a copy.
    Person,
    /// A job that reads for another module, which nobody waits for.
    Background,
}

/// Runs `work` off the async threads, for at most [`PATIENCE`], once one of `turns` came
/// within `wait`. `None` when the disk did not answer in time.
async fn on_thread<T: Send + 'static>(
    turns: Turns,
    wait: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let turn = tokio::time::timeout(wait, turns.take()).await.ok()??;
    let work = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        work()
    });
    tokio::time::timeout(PATIENCE, work).await.ok()?.ok()
}

/// The most bytes one read takes from the disk.
const PIECE: usize = 256 * 1024;

/// Which file or folder a path led to: its device and inode, as the rows record them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// The device.
    pub dev: i64,
    /// The inode.
    pub ino: i64,
}

impl Identity {
    /// The identity of what `metadata` describes.
    #[must_use]
    pub fn of(metadata: &Metadata) -> Self {
        Self::from_stored(file_id::of(metadata))
    }

    fn stored(self) -> FileId {
        (self.dev, self.ino)
    }

    pub(crate) fn from_stored((dev, ino): FileId) -> Self {
        Self { dev, ino }
    }
}

/// Why nothing was opened. None of them names a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// The mount's root is not there, or is not the folder that was attached.
    Root,
    /// Nothing readable is at the path without leaving the mount or following a link.
    NotFound,
    /// Something else is at the path than the scan recorded.
    Changed,
    /// The disk did not answer, or the server may not read the file.
    Unreadable,
}

impl From<Errno> for OpenError {
    fn from(error: Errno) -> Self {
        match error {
            // `EXDEV`: outside the mount, or another filesystem. `ELOOP`: a link.
            // `EAGAIN`: something moved while the kernel looked, again and again.
            // `ENXIO`: a socket, or a pipe or device without the other end.
            Errno::NOENT
            | Errno::NOTDIR
            | Errno::LOOP
            | Errno::XDEV
            | Errno::AGAIN
            | Errno::NXIO
            | Errno::NAMETOOLONG
            | Errno::INVAL => Self::NotFound,
            _ => Self::Unreadable,
        }
    }
}

/// How paths are resolved below the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolver {
    /// `openat2`: the kernel holds the limits for the whole path at once.
    #[cfg(target_os = "linux")]
    Kernel,
    /// One `openat` per component, for systems without `openat2`.
    Steps,
}

/// The opened root of one mount.
#[derive(Debug)]
pub struct ExternalFs {
    root: File,
    /// The root's device when the mount stays on it.
    only_dev: Option<i64>,
    resolver: Resolver,
}

impl ExternalFs {
    /// Opens the mount's root `path`, which must be the folder `expected` when one was
    /// recorded.
    ///
    /// # Errors
    ///
    /// [`OpenError::Root`] when it is missing, unreadable, reached through a link, or
    /// another folder.
    pub fn open(
        path: &Path,
        expected: Option<Identity>,
        one_filesystem: bool,
    ) -> Result<Self, OpenError> {
        #[cfg(target_os = "linux")]
        let resolver = Resolver::Kernel;
        #[cfg(not(target_os = "linux"))]
        let resolver = Resolver::Steps;
        Self::open_with(resolver, path, expected, one_filesystem)
    }

    fn open_with(
        resolver: Resolver,
        path: &Path,
        expected: Option<Identity>,
        one_filesystem: bool,
    ) -> Result<Self, OpenError> {
        let below = path
            .to_str()
            .and_then(|path| path.strip_prefix('/'))
            .ok_or(OpenError::Root)?;
        components(below).map_err(|_| OpenError::Root)?;
        let top = openat(CWD, "/", FOLDER, Mode::empty()).map_err(|_| OpenError::Root)?;
        #[cfg(target_os = "linux")]
        let resolver = if resolver == Resolver::Kernel && !kernel_resolves(&top) {
            Resolver::Steps
        } else {
            resolver
        };
        let whole = Self {
            root: File::from(top),
            only_dev: None,
            resolver,
        };
        let root = whole.resolve(below, FOLDER).map_err(|_| OpenError::Root)?;
        let found = identity(&root).map_err(|_| OpenError::Root)?;
        if !is_root(expected, found) {
            return Err(OpenError::Root);
        }
        Ok(Self {
            root: File::from(root),
            only_dev: one_filesystem.then_some(found.dev),
            resolver: whole.resolver,
        })
    }

    /// Opens the root of `spec`. That of an added folder is resolved from its top folder,
    /// without a link or another filesystem on the way.
    pub(crate) fn of_spec(
        spec: &MountConfig,
        expected: Option<Identity>,
    ) -> Result<Self, OpenError> {
        let Some(top) = &spec.inside else {
            return Self::open(&spec.path, expected, spec.one_filesystem);
        };
        let below = spec.path.strip_prefix(top).ok().and_then(Path::to_str);
        Self::open(top, None, true)?.narrowed(below.ok_or(OpenError::Root)?, expected)
    }

    /// The folder `rel` as a root of its own.
    fn narrowed(self, rel: &str, expected: Option<Identity>) -> Result<Self, OpenError> {
        components(rel).map_err(|_| OpenError::Root)?;
        let root = self.resolve(rel, FOLDER).map_err(|_| OpenError::Root)?;
        let found = identity(&root).map_err(|_| OpenError::Root)?;
        if !is_root(expected, found) {
            return Err(OpenError::Root);
        }
        Ok(Self {
            root: File::from(root),
            ..self
        })
    }

    /// Opens the root of a mount to use it: like [`Self::open`], and never a folder that
    /// overlaps the server's own. The opened root is what is asked about.
    pub(crate) fn of_mount(
        ctx: &ModuleCtx,
        spec: &MountConfig,
        expected: Identity,
    ) -> Result<Self, OpenError> {
        let mount = Self::of_spec(spec, Some(expected))?;
        if ctx.overlaps_server_folders(&mount.root) {
            return Err(OpenError::Root);
        }
        Ok(mount)
    }

    /// Whether the mount stays on its filesystem and `dev` is another one.
    pub(crate) fn leaves(&self, dev: i64) -> bool {
        self.only_dev.is_some_and(|only| only != dev)
    }

    /// Opens the folder `rel` to list it, the root for `""`. `None` when another
    /// filesystem, or a folder bound from elsewhere, is mounted on the way and the mount
    /// stays on its own.
    pub(crate) fn folder(&self, rel: &str) -> Result<Option<OwnedFd>, OpenError> {
        if rel.is_empty() {
            return Ok(Some(openat(&self.root, ".", LIST, Mode::empty())?));
        }
        components(rel)?;
        match self.resolver {
            #[cfg(target_os = "linux")]
            Resolver::Kernel => match self.beneath(rel, LIST) {
                Err(Errno::XDEV) => Ok(None),
                opened => Ok(Some(opened?)),
            },
            Resolver::Steps => self.by_steps(rel, LIST).map(Some),
        }
    }

    /// Opens the regular file `rel` for reading, which must be the file `expected`.
    ///
    /// # Errors
    ///
    /// [`OpenError::NotFound`], [`OpenError::Changed`] or [`OpenError::Unreadable`].
    pub fn file(&self, rel: &str, expected: Identity) -> Result<File, OpenError> {
        self.look(rel, expected)?;
        self.read(rel, expected)
    }

    /// Checks what is at `rel` without opening it: opening a device can already do
    /// something.
    fn look(&self, rel: &str, expected: Identity) -> Result<(), OpenError> {
        let parts = components(rel)?;
        let (name, above) = parts.split_last().ok_or(OpenError::NotFound)?;
        let parent = if above.is_empty() {
            None
        } else {
            Some(self.resolve(&above.join("/"), FOLDER)?)
        };
        let folder = parent.as_ref().map_or(self.root.as_fd(), AsFd::as_fd);
        let found = statat(folder, *name, AtFlags::SYMLINK_NOFOLLOW)?;
        if FileType::from_raw_mode(found.st_mode) != FileType::RegularFile {
            return Err(OpenError::NotFound);
        }
        if Identity::from_stored(file_id::of_stat(&found)) != expected {
            return Err(OpenError::Changed);
        }
        Ok(())
    }

    /// Opens `rel` and checks what was really opened: only that decides, as anything may
    /// have been swapped since [`Self::look`].
    fn read(&self, rel: &str, expected: Identity) -> Result<File, OpenError> {
        components(rel)?;
        let file = File::from(self.resolve(rel, READ)?);
        let metadata = file.metadata().map_err(|_| OpenError::Unreadable)?;
        if !metadata.is_file() {
            return Err(OpenError::NotFound);
        }
        if Identity::of(&metadata) != expected {
            return Err(OpenError::Changed);
        }
        Ok(file)
    }

    /// Opens `rel`, whose components were checked, below the root.
    fn resolve(&self, rel: &str, flags: OFlags) -> Result<OwnedFd, OpenError> {
        match self.resolver {
            #[cfg(target_os = "linux")]
            Resolver::Kernel => self.by_kernel(rel, flags),
            Resolver::Steps => self.by_steps(rel, flags),
        }
    }

    #[cfg(target_os = "linux")]
    fn by_kernel(&self, rel: &str, flags: OFlags) -> Result<OwnedFd, OpenError> {
        Ok(self.beneath(rel, flags)?)
    }

    #[cfg(target_os = "linux")]
    fn beneath(&self, rel: &str, flags: OFlags) -> Result<OwnedFd, Errno> {
        use rustix::fs::{ResolveFlags, openat2};

        let mut limits =
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS;
        if self.only_dev.is_some() {
            limits |= ResolveFlags::NO_XDEV;
        }
        // The kernel gives up with `EAGAIN` when something is renamed while it looks.
        let mut tries = 0;
        loop {
            match openat2(&self.root, rel, flags, Mode::empty(), limits) {
                Err(Errno::AGAIN | Errno::INTR) if tries < 16 => tries += 1,
                opened => return opened,
            }
        }
    }

    fn by_steps(&self, rel: &str, flags: OFlags) -> Result<OwnedFd, OpenError> {
        let mut at: Option<OwnedFd> = None;
        let mut parts = rel.split('/').peekable();
        while let Some(name) = parts.next() {
            let flags = if parts.peek().is_some() {
                FOLDER
            } else {
                flags
            };
            let next = openat(
                at.as_ref().map_or(self.root.as_fd(), AsFd::as_fd),
                name,
                flags,
                Mode::empty(),
            )?;
            if let Some(dev) = self.only_dev
                && identity(&next)?.dev != dev
            {
                return Err(OpenError::NotFound);
            }
            at = Some(next);
        }
        at.ok_or(OpenError::NotFound)
    }
}

/// Whether the kernel has `openat2` and lets this process use it: older kernels answer
/// `ENOSYS`, and a container's filter that does not know the call answers `EPERM`.
#[cfg(target_os = "linux")]
fn kernel_resolves(top: &OwnedFd) -> bool {
    use rustix::fs::{ResolveFlags, openat2};
    openat2(top, ".", FOLDER, Mode::empty(), ResolveFlags::BENEATH).is_ok()
}

/// Whether `found` is the root that was recorded, if one was. It may still have numbers an
/// earlier version cut; a file must match exactly.
fn is_root(expected: Option<Identity>, found: Identity) -> bool {
    expected.is_none_or(|expected| file_id::matches(expected.stored(), found.stored()))
}

fn identity(fd: &impl AsFd) -> Result<Identity, OpenError> {
    let stat = rustix::fs::fstat(fd)?;
    Ok(Identity::from_stored(file_id::of_stat(&stat)))
}

/// The components of the relative path `rel`; `NotFound` for one that no scan writes.
fn components(rel: &str) -> Result<Vec<&str>, OpenError> {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts
        .iter()
        .any(|part| matches!(*part, "" | "." | "..") || part.contains('\0'))
    {
        return Err(OpenError::NotFound);
    }
    Ok(parts)
}

/// An opened file of a mounted folder.
#[derive(Debug)]
pub struct Opened {
    /// The file, opened for reading.
    pub file: File,
    /// What the disk says of it now.
    pub metadata: Metadata,
    /// The content version the scan recorded.
    version: i64,
    /// Whether the content is no longer what the scan recorded.
    changed: bool,
    /// The turns of its disk.
    turns: Turns,
}

impl Opened {
    /// The size in bytes.
    pub(crate) fn size(&self) -> u64 {
        self.metadata.len()
    }

    /// When the content last changed.
    pub(crate) fn modified_at(&self) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(crate::scan::modified_ns(
            &self.metadata,
        )))
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }

    /// The validator of these bytes: the content version, as in a listing, or one of its
    /// own until a change on the disk is scanned.
    pub(crate) fn tag(&self) -> ETag {
        let version = self.version;
        self.changed
            .then(|| {
                let modified = crate::scan::modified_ns(&self.metadata);
                ETag::new(format!("{version}.{modified:x}.{:x}", self.size()))
            })
            .flatten()
            .unwrap_or_else(|| ETag::strong(u64::try_from(version).unwrap_or_default()))
    }

    /// The bytes in `range`, never more than the file had when it was opened. The first
    /// ones are read before this returns, so a disk that does not answer is a problem and
    /// not an answer that breaks off.
    ///
    /// # Errors
    ///
    /// `416 blobs:range-not-satisfiable` for a range outside the file;
    /// `503 files:mount-unavailable` when the disk does not give the first bytes.
    pub(crate) async fn read(self, range: ByteRange) -> Result<(Range<u64>, ByteStream), Problem> {
        let size = self.size();
        let range = range
            .resolve(size)
            .ok_or(BlobError::RangeNotSatisfiable { size })
            .map_err(Problem::from)?;
        let (file, turns, end) = (Arc::new(self.file), self.turns, range.end);
        let next = move |at: u64, wait: Duration| {
            let (file, turns) = (Arc::clone(&file), turns.clone());
            async move {
                if at >= end {
                    return Ok(None);
                }
                let bytes = on_thread(turns, wait, move || piece(&file, at, end - at))
                    .await
                    .unwrap_or_else(|| Err(io::ErrorKind::TimedOut.into()))?;
                let after = at + bytes.len() as u64;
                io::Result::Ok(Some((bytes, after)))
            }
        };
        let first = next(range.start, TURN).await.map_err(|_| unavailable())?;
        let rest = first.as_ref().map_or(end, |(_, after)| *after);
        let body = stream::iter(first.map(|(bytes, _)| Ok(bytes)))
            .chain(stream::try_unfold(rest, move |at| next(at, PATIENCE)));
        Ok((range, Box::pin(body)))
    }
}

/// Up to `left` bytes of `file` from `at`. A file that ends early fails, so a download
/// never looks complete when it is not.
fn piece(file: &File, at: u64, left: u64) -> io::Result<Bytes> {
    let mut bytes = vec![0; usize::try_from(left).map_or(PIECE, |left| left.min(PIECE))];
    let read = loop {
        match file.read_at(&mut bytes, at) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            read => break read?,
        }
    };
    if read == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    bytes.truncate(read);
    Ok(Bytes::from(bytes))
}

type Row = (
    String,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    i64,
    Uuid,
    String,
    String,
    Option<i64>,
    Option<i64>,
    i64,
    bool,
);

/// Opens the content of the mounted file `node`. A file that is gone or was replaced is
/// `not-found` and its folder is scanned again; a changed one is read as it is now, and
/// scanned again too.
///
/// The caller must have checked that the person may read `node`.
///
/// # Errors
///
/// `not-found`; `503 files:mount-unavailable` when the disk is away, does not answer, or
/// is no longer offered to the household; `internal` when the database fails.
pub async fn open(ctx: &ModuleCtx, scope: &TxScope, node: Uuid) -> Result<Opened, Problem> {
    open_for(ctx, scope, node, Reader::Person).await
}

/// [`open`] for `reader`. A job gets `503 files:mount-unavailable` as well while the admins
/// have switched off reading in the background, and waits longer for its turn.
pub(crate) async fn open_for(
    ctx: &ModuleCtx,
    scope: &TxScope,
    node: Uuid,
    reader: Reader,
) -> Result<Opened, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let row: Option<Row> = sqlx::query_as(
        "SELECT n.ext_path, n.ext_dev, n.ext_ino, n.ext_mtime_ns, n.size, \
                m.id, m.config_id, m.state, m.root_dev, m.root_ino, \
                n.content_version, m.background_reading \
           FROM m_files.nodes n JOIN m_files.mounts m \
             ON m.household_id = n.household_id AND m.id = n.mount_id \
          WHERE n.household_id = core.current_household() AND n.id = $1 \
            AND n.origin = 'external' AND n.kind = 'file'",
    )
    .bind(node)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.rollback().await?;
    let Some((
        rel,
        dev,
        ino,
        mtime,
        size,
        mount,
        config_id,
        state,
        root_dev,
        root_ino,
        version,
        background_reading,
    )) = row
    else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let (Some(dev), Some(ino)) = (dev, ino) else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let (Some(root_dev), Some(root_ino)) = (root_dev, root_ino) else {
        return Err(unavailable());
    };
    let switched_off = reader == Reader::Background && !background_reading;
    if switched_off || state == "unavailable" || state == "detaching" {
        return Err(unavailable());
    }
    let spec = crate::mounts::allowed_spec(ctx, scope.household(), &config_id)
        .await?
        .ok_or_else(unavailable)?;
    // A disk that hangs is refused here, by the one look that is stuck on it, and takes no
    // further thread.
    crate::root_look::read_root(ctx, &spec)
        .await
        .map_err(|_| unavailable())?;
    let root = Identity {
        dev: root_dev,
        ino: root_ino,
    };
    let expected = Identity { dev, ino };
    let turns = Turns::of(&config_id, reader);
    let wait = match reader {
        Reader::Person => TURN,
        Reader::Background => PATIENCE,
    };
    let (disk, path) = (ctx.clone(), rel.clone());
    let opened = on_thread(turns.clone(), wait, move || {
        let file = ExternalFs::of_mount(&disk, &spec, root)?.file(&path, expected)?;
        let metadata = file.metadata().map_err(|_| OpenError::Unreadable)?;
        Ok((file, metadata))
    })
    .await
    .unwrap_or(Err(OpenError::Unreadable));

    let differs = match &opened {
        Ok((_, metadata)) => {
            i64::try_from(metadata.len()) != Ok(size)
                || mtime != Some(crate::scan::modified_ns(metadata))
        }
        Err(error) => matches!(error, OpenError::NotFound | OpenError::Changed),
    };
    if differs {
        let folder = rel.rsplit_once('/').map_or("", |(folder, _)| folder);
        if let Err(problem) = scan_again(ctx, scope, mount, folder).await {
            // The next full scan finds it as well.
            tracing::warn!(%mount, problem = problem.type_uri(), "no scan of a changed folder queued");
        }
    }
    let (file, metadata) = opened.map_err(|error| match error {
        OpenError::NotFound | OpenError::Changed => Problem::core(CoreProblem::NotFound),
        OpenError::Root | OpenError::Unreadable => unavailable(),
    })?;
    Ok(Opened {
        file,
        metadata,
        version,
        changed: differs,
        turns,
    })
}

async fn scan_again(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    folder: &str,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    ctx.jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(&mut tx, ScanPayload::mount_dir(mount, folder).request())
        .await
        .map_err(JobError::into_problem)?;
    tx.commit().await
}

/// The answer while a mounted folder cannot be read.
pub(crate) fn unavailable() -> Problem {
    Problem::module(
        "files",
        "mount-unavailable",
        StatusCode::SERVICE_UNAVAILABLE,
        "This mount is unavailable",
    )
    .with_header(RETRY_AFTER, HeaderValue::from_static("300"))
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;

    /// A root `media` beside a folder `outside` that no read may reach.
    struct Disk {
        _dir: tempfile::TempDir,
        media: PathBuf,
        outside: PathBuf,
    }

    impl Disk {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let top = dir.path().canonicalize().unwrap();
            let (media, outside) = (top.join("media"), top.join("outside"));
            std::fs::create_dir_all(media.join("album")).unwrap();
            std::fs::create_dir(&outside).unwrap();
            std::fs::write(media.join("album/song.txt"), b"song").unwrap();
            std::fs::write(outside.join("song.txt"), b"secret").unwrap();
            Self {
                _dir: dir,
                media,
                outside,
            }
        }

        fn id(path: &Path) -> Identity {
            Identity::of(&std::fs::symlink_metadata(path).unwrap())
        }

        fn song(&self) -> Identity {
            Self::id(&self.media.join("album/song.txt"))
        }

        /// The mount as each resolver sees it.
        fn opened(&self) -> Vec<ExternalFs> {
            resolvers()
                .into_iter()
                .map(|resolver| ExternalFs::open_with(resolver, &self.media, None, true).unwrap())
                .collect()
        }
    }

    fn resolvers() -> Vec<Resolver> {
        vec![
            #[cfg(target_os = "linux")]
            Resolver::Kernel,
            Resolver::Steps,
        ]
    }

    #[test]
    fn a_recorded_file_is_read() {
        let disk = Disk::new();
        for fs in disk.opened() {
            let mut text = String::new();
            fs.file("album/song.txt", disk.song())
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            assert_eq!(text, "song", "{:?}", fs.resolver);
        }
    }

    #[test]
    fn files_with_large_numbers_stay_apart() {
        let id = |dev, ino| Identity::from_stored(file_id::stored(dev, ino));
        assert_ne!(id(u64::MAX, u64::MAX), id(u64::MAX, u64::MAX - 1));
        assert_ne!(id(u64::MAX, 1), id(u64::MAX - 1, 1));
    }

    #[test]
    fn dotdot_component_is_rejected_before_syscall() {
        let disk = Disk::new();
        let secret = Disk::id(&disk.outside.join("song.txt"));
        for fs in disk.opened() {
            for rel in [
                "../outside/song.txt",
                "album/../../outside/song.txt",
                "album/./song.txt",
                "album//song.txt",
                "/etc/hostname",
                "",
                "album/",
                "album/song.txt\0",
            ] {
                assert_eq!(components(rel), Err(OpenError::NotFound), "{rel:?}");
                assert_eq!(fs.read(rel, secret).unwrap_err(), OpenError::NotFound);
                assert_eq!(fs.file(rel, secret).unwrap_err(), OpenError::NotFound);
            }
        }
    }

    /// Even a path that got past the component check cannot leave the root.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_kernel_refuses_to_leave_the_mount() {
        let disk = Disk::new();
        let fs = ExternalFs::open(&disk.media, None, true).unwrap();
        assert_eq!(fs.resolver, Resolver::Kernel);
        for rel in ["../outside/song.txt", "/etc/hostname"] {
            assert_eq!(
                fs.by_kernel(rel, READ).unwrap_err(),
                OpenError::NotFound,
                "{rel}"
            );
        }
    }

    #[test]
    fn symlink_component_is_not_followed() {
        let disk = Disk::new();
        let secret = Disk::id(&disk.outside.join("song.txt"));
        symlink(&disk.outside, disk.media.join("away")).unwrap();
        symlink("album", disk.media.join("near")).unwrap();
        symlink(disk.outside.join("song.txt"), disk.media.join("link.txt")).unwrap();
        for fs in disk.opened() {
            for (rel, id) in [
                ("away/song.txt", secret),
                ("near/song.txt", disk.song()),
                ("link.txt", secret),
            ] {
                assert_eq!(fs.read(rel, id).unwrap_err(), OpenError::NotFound, "{rel}");
                assert_eq!(fs.file(rel, id).unwrap_err(), OpenError::NotFound, "{rel}");
            }
        }
    }

    #[test]
    fn symlink_swapped_in_after_scan_is_not_found() {
        for (index, _) in resolvers().iter().enumerate() {
            let disk = Disk::new();
            let song = disk.song();
            let fs = &disk.opened()[index];
            fs.look("album/song.txt", song).unwrap();

            // Between the look and the open the folder becomes a link out of the mount.
            std::fs::rename(disk.media.join("album"), disk.media.join("old")).unwrap();
            symlink(&disk.outside, disk.media.join("album")).unwrap();

            assert_eq!(
                fs.read("album/song.txt", song).unwrap_err(),
                OpenError::NotFound,
                "{:?}",
                fs.resolver
            );
        }
    }

    #[test]
    fn a_folder_or_file_swapped_after_the_look_is_refused() {
        for (index, _) in resolvers().iter().enumerate() {
            let disk = Disk::new();
            let song = disk.song();
            let fs = &disk.opened()[index];
            fs.look("album/song.txt", song).unwrap();

            // A real folder from elsewhere takes the place of the scanned one.
            std::fs::rename(disk.media.join("album"), disk.media.join("old")).unwrap();
            std::fs::rename(&disk.outside, disk.media.join("album")).unwrap();

            assert_eq!(
                fs.read("album/song.txt", song).unwrap_err(),
                OpenError::Changed,
                "{:?}",
                fs.resolver
            );
        }
    }

    #[test]
    fn a_replaced_file_is_refused() {
        let disk = Disk::new();
        let song = disk.song();
        std::fs::write(disk.media.join("new.txt"), b"other").unwrap();
        std::fs::rename(
            disk.media.join("new.txt"),
            disk.media.join("album/song.txt"),
        )
        .unwrap();
        for fs in disk.opened() {
            assert_eq!(
                fs.file("album/song.txt", song).unwrap_err(),
                OpenError::Changed
            );
        }
    }

    #[test]
    fn special_files_and_folders_are_not_opened() {
        let disk = Disk::new();
        let pipe = disk.media.join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        let socket = disk.media.join("socket");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        for fs in disk.opened() {
            for name in ["pipe", "socket", "album"] {
                let id = Disk::id(&disk.media.join(name));
                // Neither waits for the pipe's other end, even when the look was passed.
                assert_eq!(
                    fs.file(name, id).unwrap_err(),
                    OpenError::NotFound,
                    "{name}"
                );
                assert_eq!(
                    fs.read(name, id).unwrap_err(),
                    OpenError::NotFound,
                    "{name}"
                );
            }
        }
    }

    /// `/dev/null` stands for a device: a test cannot make one.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_device_is_not_opened() {
        for resolver in resolvers() {
            let fs = ExternalFs::open_with(resolver, Path::new("/dev"), None, true).unwrap();
            let null = Disk::id(Path::new("/dev/null"));
            assert_eq!(fs.file("null", null).unwrap_err(), OpenError::NotFound);
        }
    }

    /// `/proc` stands for another filesystem below the root: a test cannot mount one.
    #[cfg(target_os = "linux")]
    #[test]
    fn bind_mount_crossing_is_refused_with_one_filesystem() {
        let version = Disk::id(Path::new("/proc/version"));
        for resolver in resolvers() {
            let top = openat(CWD, "/", FOLDER, Mode::empty()).unwrap();
            let dev = identity(&top).unwrap().dev;
            let mut fs = ExternalFs {
                root: File::from(top),
                only_dev: Some(dev),
                resolver,
            };
            assert_eq!(
                fs.file("proc/version", version).unwrap_err(),
                OpenError::NotFound
            );
            fs.only_dev = None;
            fs.file("proc/version", version).unwrap();
        }
    }

    #[test]
    fn a_root_that_is_away_or_another_folder_is_refused() {
        let disk = Disk::new();
        let root = Disk::id(&disk.media);
        symlink(&disk.media, disk.outside.join("link")).unwrap();
        for resolver in resolvers() {
            let open = |path: &Path, expected| {
                ExternalFs::open_with(resolver, path, expected, true).map(|_| ())
            };
            assert_eq!(open(&disk.media, Some(root)), Ok(()));
            assert_eq!(open(&disk.outside, Some(root)), Err(OpenError::Root));
            assert_eq!(open(&disk.media.join("gone"), None), Err(OpenError::Root));
            assert_eq!(open(&disk.outside.join("link"), None), Err(OpenError::Root));
            assert_eq!(
                open(&disk.outside.join("link/album"), None),
                Err(OpenError::Root)
            );
            assert_eq!(open(Path::new("media"), None), Err(OpenError::Root));
        }
    }

    #[test]
    fn opener_never_opens_for_writing() {
        for flags in [READ, FOLDER] {
            for write in [
                OFlags::WRONLY,
                OFlags::RDWR,
                OFlags::CREATE,
                OFlags::TRUNC,
                OFlags::APPEND,
            ] {
                assert!(!flags.contains(write), "{flags:?} has {write:?}");
            }
        }
        let disk = Disk::new();
        for fs in disk.opened() {
            let mut file = fs.file("album/song.txt", disk.song()).unwrap();
            let mode = rustix::fs::fcntl_getfl(&file).unwrap() & OFlags::ACCMODE;
            assert_eq!(mode, OFlags::RDONLY);
            io::Write::write_all(&mut file, b"x").unwrap_err();
        }
        let song = std::fs::read(disk.media.join("album/song.txt")).unwrap();
        assert_eq!(song, b"song");
    }

    /// A song opened from a disk with `turns`.
    fn song_on(disk: &Disk, turns: &Turns) -> Opened {
        let root = disk.opened().remove(0);
        let file = root.file("album/song.txt", disk.song()).unwrap();
        Opened {
            metadata: file.metadata().unwrap(),
            file,
            version: 1,
            changed: false,
            turns: turns.clone(),
        }
    }

    /// Eight calls that never return, of which nobody waits for one any more.
    #[tokio::test]
    async fn a_dead_disk_holds_eight_threads_and_refuses_the_ninth_reader_soon() {
        let disk = Disk::new();
        let person = |disk| Turns::of(disk, Reader::Person);
        let (dead, healthy) = (person("dead"), person("healthy"));
        let (release, hang) = std::sync::mpsc::channel::<()>();
        let hang = Arc::new(Mutex::new(hang));
        for _ in 0..TURNS_PER_DISK {
            let hang = Arc::clone(&hang);
            let stuck = on_thread(person("dead"), TURN, move || {
                hang.lock().map(|hang| hang.recv().is_ok()).is_ok()
            });
            let gave_up = tokio::time::timeout(Duration::from_millis(20), stuck).await;
            assert!(gave_up.is_err(), "the call hangs");
        }
        assert_eq!(dead.all.available_permits(), 0, "each keeps its turn");

        let asked = std::time::Instant::now();
        let ninth = song_on(&disk, &dead).read(ByteRange::Full).await;
        let problem = ninth.err().unwrap();
        assert_eq!(problem.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(asked.elapsed() < TURN * 2, "{:?}", asked.elapsed());

        let asked = std::time::Instant::now();
        let (range, body) = song_on(&disk, &healthy)
            .read(ByteRange::Full)
            .await
            .unwrap();
        let read: Vec<_> = body.map(Result::unwrap).collect().await;
        assert_eq!((range, read.concat()), (0..4, b"song".to_vec()));
        assert!(asked.elapsed() < TURN, "another disk waits for nothing");

        drop(release);
        let back = dead
            .all
            .acquire_many(u32::try_from(TURNS_PER_DISK).unwrap());
        drop(tokio::time::timeout(PATIENCE, back).await.unwrap().unwrap());
        let read = song_on(&disk, &dead).read(ByteRange::Full).await;
        assert!(read.is_ok(), "the disk answers again");
    }

    /// A job whose call never returns, and a second job that waits for its turn.
    #[tokio::test]
    async fn a_person_reads_while_a_job_holds_its_turn() {
        let disk = Disk::new();
        let job = || Turns::of("busy", Reader::Background);
        let person = Turns::of("busy", Reader::Person);
        let (release, hang) = std::sync::mpsc::channel::<()>();
        let stuck = on_thread(job(), TURN, move || hang.recv().is_ok());
        let gave_up = tokio::time::timeout(Duration::from_millis(20), stuck).await;
        assert!(gave_up.is_err(), "the call hangs");

        let short = Duration::from_millis(20);
        assert_eq!(on_thread(job(), short, || ()).await, None);
        assert_eq!(person.all.available_permits(), TURNS_PER_DISK - 1);
        let read = song_on(&disk, &person).read(ByteRange::Full).await;
        assert!(read.is_ok(), "seven turns stay for people");

        drop(release);
        assert_eq!(on_thread(job(), PATIENCE, || ()).await, Some(()));
    }
}
