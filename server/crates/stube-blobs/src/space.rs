//! How much room the disk has, and what a full one answers.

use std::error::Error;
use std::io::{self, ErrorKind};

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use stube_sdk::{BlobError, QuotaScope};

/// The most that is kept free for the database, logs and everything else on the disk.
const RESERVE: u64 = 1 << 30;

/// The bytes blobs may still take of a volume with `free` of `total` bytes.
fn usable(free: u64, total: u64) -> u64 {
    free.saturating_sub(RESERVE.min(total / 20))
}

/// What work in the background leaves to uploads, on top of the reserve: a tenth of `whole`, or
/// 10 GiB where that is less.
pub(crate) fn for_uploads(whole: u64) -> u64 {
    (whole / 10).min(10 << 30)
}

/// Where the free bytes come from.
#[derive(Debug, Clone)]
pub(crate) enum Space {
    /// A test's value.
    #[cfg_attr(
        not(any(test, feature = "testing")),
        expect(dead_code, reason = "tests only")
    )]
    Fixed(Arc<AtomicU64>),
    /// A test's disk of this size, holding what is in this directory.
    #[cfg(test)]
    Capacity(u64, PathBuf),
    /// The volumes blobs are written to, asked each time.
    Volumes(Vec<PathBuf>),
}

impl Space {
    /// The bytes blobs may still take: the least any volume allows.
    pub(crate) fn available(&self) -> u64 {
        match self {
            Self::Fixed(bytes) => bytes.load(Ordering::Relaxed),
            #[cfg(test)]
            Self::Capacity(bytes, dir) => bytes.saturating_sub(tests::size_of(dir)),
            Self::Volumes(paths) => least(paths, |_| 0),
        }
    }

    /// The bytes work in the background may still take, which leaves room to uploads.
    pub(crate) fn available_in_background(&self) -> u64 {
        let Self::Volumes(paths) = self else {
            return self.available().saturating_sub(for_uploads(u64::MAX));
        };
        least(paths, for_uploads)
    }
}

/// The least any of the volumes at `paths` has left after the reserve and what `keep` says of
/// its size.
fn least(paths: &[PathBuf], keep: impl Fn(u64) -> u64) -> u64 {
    paths
        .iter()
        .map(|path| available_on(path, &keep))
        .min()
        .unwrap_or(u64::MAX)
}

/// A failure to ask is reported as no space, which fails a reservation rather than the
/// request.
fn available_on(path: &std::path::Path, keep: impl Fn(u64) -> u64) -> u64 {
    nix::sys::statvfs::statvfs(path).map_or(0, |stat| {
        // `nix` reports the block counts as `u32` on Apple platforms and as `u64` elsewhere.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let (free, total) = (u64::from(stat.blocks_available()), u64::from(stat.blocks()));
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let (free, total) = (stat.blocks_available(), stat.blocks());
        let size = stat.fragment_size();
        let total = total.saturating_mul(size);
        usable(free.saturating_mul(size), total).saturating_sub(keep(total))
    })
}

/// The answer when the disk has no room.
pub(crate) const fn full() -> BlobError {
    BlobError::InsufficientStorage {
        scope: QuotaScope::Instance,
    }
}

/// The error for a failed write: a full disk, or a disk quota, is insufficient storage
/// however deep the cause sits.
pub(crate) fn failed(context: &str, error: &(dyn Error + 'static)) -> BlobError {
    let mut cause = Some(error);
    while let Some(current) = cause {
        if current.downcast_ref::<io::Error>().is_some_and(|error| {
            matches!(
                error.kind(),
                ErrorKind::StorageFull | ErrorKind::QuotaExceeded
            )
        }) {
            return full();
        }
        cause = current.source();
    }
    BlobError::Backend(format!("{context}: {error}"))
}

/// The error for a failed operation on the object store: a full disk as in [`failed`], or a
/// storage that is away.
pub(crate) fn store_failed(error: &object_store::Error) -> BlobError {
    match failed("blob store", error) {
        BlobError::Backend(message) => BlobError::Unavailable(message),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of the files under `dir`.
    pub(super) fn size_of(dir: &std::path::Path) -> u64 {
        std::fs::read_dir(dir).map_or(0, |entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| match entry.metadata() {
                    Ok(meta) if meta.is_dir() => size_of(&entry.path()),
                    Ok(meta) => meta.len(),
                    Err(_) => 0,
                })
                .sum()
        })
    }

    const GIB: u64 = 1 << 30;

    #[test]
    fn the_reserve_is_a_gigabyte_or_five_percent() {
        assert_eq!(usable(500 * GIB, 1000 * GIB), 499 * GIB);
        assert_eq!(usable(2 * GIB, 10 * GIB), 2 * GIB - GIB / 2);
        assert_eq!(usable(GIB / 4, 10 * GIB), 0);
    }

    #[test]
    fn the_background_leaves_ten_gigabytes_or_a_tenth_to_uploads() {
        assert_eq!(for_uploads(1000 * GIB), 10 * GIB);
        assert_eq!(for_uploads(50 * GIB), 5 * GIB);
    }

    #[test]
    fn a_full_disk_is_insufficient_storage() {
        let full = BlobError::InsufficientStorage {
            scope: QuotaScope::Instance,
        };
        for kind in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
            assert_eq!(failed("write", &io::Error::from(kind)), full);
        }
        // The local object store wraps the cause.
        let wrapped = object_store::Error::Generic {
            store: "LocalFileSystem",
            source: Box::new(io::Error::from(ErrorKind::StorageFull)),
        };
        assert_eq!(failed("publish", &wrapped), full);
        let other = failed("write", &io::Error::from(ErrorKind::PermissionDenied));
        assert!(matches!(other, BlobError::Backend(_)), "{other:?}");
    }
}
