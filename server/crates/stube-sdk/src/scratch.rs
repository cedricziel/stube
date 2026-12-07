//! Per-module scratch space (music design D16): temporary files a module derives from
//! other data and may lose on restart. The core provides one directory per module and
//! enforces a byte quota; nothing in it is exported or backed up.
//!
//! A module reaches its directory through [`crate::ModuleCtx::scratch`], which needs the
//! `scratch` capability. Relative paths are validated syntactically and opened without
//! following symlinks, so a module cannot escape its directory.
//!
//! # WIT
//!
//! `wit/scratch.wit` maps [`Scratch`] to the host interface `scratch`.

use std::fmt;
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

use tokio::io::AsyncWrite;

use crate::BoxFuture;

/// The longest relative path [`Scratch::create`] and [`Scratch::remove`] accept.
pub const MAX_REL_PATH: usize = 255;

/// A module's scratch directory.
pub trait Scratch: Send + Sync {
    /// The absolute path of the module's directory, created at startup with mode 0700.
    fn dir(&self) -> &Path;

    /// Creates or truncates the file at `rel` and returns it for writing.
    ///
    /// # Errors
    ///
    /// [`ScratchError::InvalidPath`] when `rel` is not a relative path of
    /// `[A-Za-z0-9._-]+` segments, or when a component is a symlink;
    /// [`ScratchError::Io`] when the file cannot be created.
    fn create<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>>;

    /// Removes the file or directory at `rel`; a path that does not exist is not an
    /// error.
    ///
    /// # Errors
    ///
    /// [`ScratchError::InvalidPath`] when `rel` is invalid or a component is a symlink;
    /// [`ScratchError::Io`] when the entry cannot be removed.
    fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>>;

    /// The bytes currently stored and the module's quota.
    fn usage(&self) -> ScratchUsage;
}

/// A module's scratch usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScratchUsage {
    /// Bytes stored in the module's directory.
    pub used: u64,
    /// The module's quota, in bytes.
    pub quota: u64,
}

impl ScratchUsage {
    /// The usage of a directory holding `used` bytes under `quota`.
    #[must_use]
    pub const fn new(used: u64, quota: u64) -> Self {
        Self { used, quota }
    }
}

/// A scratch operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ScratchError {
    /// The relative path is absolute, escapes the directory or has a component a
    /// symlink would follow.
    #[error("the scratch path is invalid")]
    InvalidPath,
    /// The write would exceed the module's quota of `quota` bytes.
    #[error("the scratch quota of {quota} bytes was exceeded")]
    QuotaExceeded {
        /// The module's quota.
        quota: u64,
    },
    /// The file system refused the operation.
    #[error("scratch storage: {0}")]
    Io(#[from] io::Error),
}

/// Checks that `rel` names a path inside the module's directory: `[A-Za-z0-9._-]+`
/// segments joined by `/`, at most [`MAX_REL_PATH`] bytes, and no `.` or `..` segment.
///
/// # Errors
///
/// [`ScratchError::InvalidPath`] when it does not.
pub fn validate_rel_path(rel: &str) -> Result<(), ScratchError> {
    if rel.is_empty() || rel.len() > MAX_REL_PATH || rel.starts_with('/') {
        return Err(ScratchError::InvalidPath);
    }
    for segment in rel.split('/') {
        let valid = !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if !valid {
            return Err(ScratchError::InvalidPath);
        }
    }
    Ok(())
}

/// A writable file in a module's scratch directory; every write counts against the
/// module's quota.
pub struct ScratchFile {
    file: tokio::fs::File,
    used: Arc<AtomicU64>,
    quota: u64,
}

impl ScratchFile {
    /// Wraps `file`, accounting writes against `free`'s `quota`.
    ///
    /// The host calls this; modules only see the file through [`Scratch::create`].
    #[doc(hidden)]
    #[must_use]
    pub fn new(file: tokio::fs::File, used: Arc<AtomicU64>, quota: u64) -> Self {
        Self { file, used, quota }
    }

    /// Reserves `len` bytes, or fails when they would exceed the quota.
    fn reserve(&self, len: usize) -> Result<(), ScratchError> {
        let len = u64::try_from(len).unwrap_or(u64::MAX);
        let mut current = self.used.load(Ordering::Acquire);
        loop {
            let Some(next) = current.checked_add(len).filter(|next| *next <= self.quota) else {
                return Err(ScratchError::QuotaExceeded { quota: self.quota });
            };
            match self.used.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Ok(()),
                Err(actual) => current = actual,
            }
        }
    }

    /// Returns `len` reserved bytes the write did not use.
    fn release(&self, len: usize) {
        let len = u64::try_from(len).unwrap_or(u64::MAX);
        let mut current = self.used.load(Ordering::Acquire);
        while current > 0 {
            let next = current.saturating_sub(len);
            match self.used.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
    }
}

impl AsyncWrite for ScratchFile {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if let Err(error) = this.reserve(buf.len()) {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::StorageFull, error)));
        }
        match Pin::new(&mut this.file).poll_write(cx, buf) {
            Poll::Ready(Ok(written)) => {
                this.release(buf.len() - written);
                Poll::Ready(Ok(written))
            }
            Poll::Ready(Err(error)) => {
                this.release(buf.len());
                Poll::Ready(Err(error))
            }
            // Nothing was written; a later poll reserves again before writing.
            Poll::Pending => {
                this.release(buf.len());
                Poll::Pending
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().file).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().file).poll_shutdown(cx)
    }
}

impl fmt::Debug for ScratchFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScratchFile")
            .field("quota", &self.quota)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel_path_rejects_dot_dot_and_absolute() {
        for rel in [
            "",
            "/etc/passwd",
            "..",
            "../escape",
            "dir/../../escape",
            "a/./b",
            "a//b",
            "a/",
            "C:\\windows",
            "a/\\b",
            "..\\escape",
        ] {
            assert!(
                matches!(
                    validate_rel_path(rel).unwrap_err(),
                    ScratchError::InvalidPath
                ),
                "{rel}"
            );
        }
        for rel in ["a", "a/b", "cache/128/abc.mp3", "a..b/c_d-e.1"] {
            assert!(validate_rel_path(rel).is_ok(), "{rel}");
        }
        assert!(matches!(
            validate_rel_path(&"a".repeat(MAX_REL_PATH + 1)).unwrap_err(),
            ScratchError::InvalidPath
        ));
    }
}
