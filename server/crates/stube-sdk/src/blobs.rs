//! The blob storage contract: content-addressed, household-scoped bytes that modules
//! reference from their own objects (blob-storage design D1).
//!
//! A module declares the `blobs` capability and gets its handle from
//! [`ModuleCtx::blobs`](crate::ModuleCtx::blobs). The host binds each module's handle
//! to the module's id:
//! owners must be the module's own objects, and a [`PutReceipt`] counts only on the
//! handle that minted it.
//!
//! # WIT
//!
//! `wit/blobs.wit` maps the [`Blobs`] service to the host interface `blobs` of
//! `stube:core@1.0.0`; a guest call from a job or event scope maps to
//! [`Blobs::reference_scoped`], because the actor is implicit in the host call context.

use std::fmt;
use std::pin::Pin;

use bytes::Bytes;
use futures_core::Stream;
use http::{HeaderValue, StatusCode, header};
use time::OffsetDateTime;

use crate::BoxFuture;
use crate::ids::{GlobalId, HouseholdId};
use crate::principal::Principal;
use crate::problem::{CoreProblem, Problem};
use crate::scope::{HouseholdTx, TxScope};

/// The BLAKE3 hash of a blob's content; its text form is 64 lowercase hex characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlobHash([u8; 32]);

/// A string that is not 64 lowercase hex characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a blob hash is 64 lowercase hex characters")]
pub struct InvalidBlobHash;

impl BlobHash {
    /// The hash with these raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::str::FromStr for BlobHash {
    type Err = InvalidBlobHash;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        fn nibble(c: u8) -> Result<u8, InvalidBlobHash> {
            match c {
                b'0'..=b'9' => Ok(c - b'0'),
                b'a'..=b'f' => Ok(c - b'a' + 10),
                _ => Err(InvalidBlobHash),
            }
        }
        let (pairs, []) = s.as_bytes().as_chunks::<2>() else {
            return Err(InvalidBlobHash);
        };
        if pairs.len() != 32 {
            return Err(InvalidBlobHash);
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(pairs) {
            *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut hex = [0; 64];
        for (pair, byte) in hex.as_chunks_mut::<2>().0.iter_mut().zip(self.0) {
            pair[0] = DIGITS[usize::from(byte >> 4)];
            pair[1] = DIGITS[usize::from(byte & 0xf)];
        }
        // Only ASCII hex digits were written.
        f.pad(std::str::from_utf8(&hex).map_err(|_| fmt::Error)?)
    }
}

impl fmt::Debug for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BlobHash({self})")
    }
}

/// The bytes of a blob a read asks for, as in an HTTP `Range` header (RFC 9110).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ByteRange {
    /// The whole blob.
    Full,
    /// From this offset to the end (`bytes=500-`).
    StartingAt(u64),
    /// From `first` to `last`, both inclusive (`bytes=0-499`); `last` may lie beyond the end.
    Bounded {
        /// The first byte.
        first: u64,
        /// The last byte, inclusive.
        last: u64,
    },
    /// The last this many bytes (`bytes=-500`).
    Suffix(u64),
}

impl ByteRange {
    /// The half-open byte range this selects in a blob of `size` bytes, or `None` when it
    /// is unsatisfiable (RFC 9110 §14.1.1). [`ByteRange::Full`] is always satisfiable.
    #[must_use]
    pub fn resolve(self, size: u64) -> Option<std::ops::Range<u64>> {
        let (first, end) = match self {
            Self::Full => return Some(0..size),
            Self::StartingAt(first) => (first, size),
            Self::Bounded { first, last } if first <= last => {
                (first, last.saturating_add(1).min(size))
            }
            Self::Bounded { .. } | Self::Suffix(0) => return None,
            Self::Suffix(length) => (size.saturating_sub(length), size),
        };
        (first < size).then_some(first..end)
    }
}

/// A blob's bytes as they arrive or leave, in chunks.
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static>>;

/// Bytes that are already in memory, as one chunk.
struct Whole(Option<Bytes>);

impl Stream for Whole {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        std::task::Poll::Ready(self.0.take().map(Ok))
    }
}

/// What the store knows about a blob.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BlobMeta {
    /// The BLAKE3 hash of the content.
    pub hash: BlobHash,
    /// The size in bytes.
    pub size: u64,
    /// The SHA-256 of the content, for `Repr-Digest` and S3 checksums.
    pub sha256: [u8; 32],
    /// The media type the first writer gave, if any.
    pub media_type: Option<String>,
    /// When the blob was first stored.
    pub created_at: OffsetDateTime,
}

impl BlobMeta {
    /// Metadata for a blob; the store builds these.
    #[must_use]
    pub const fn new(
        hash: BlobHash,
        size: u64,
        sha256: [u8; 32],
        media_type: Option<String>,
        created_at: OffsetDateTime,
    ) -> Self {
        Self {
            hash,
            size,
            sha256,
            media_type,
            created_at,
        }
    }
}

/// The bytes of a read: `range` within the blob, streamed as `body`.
#[non_exhaustive]
pub struct BlobRead {
    /// The whole blob's metadata.
    pub meta: BlobMeta,
    /// The bytes `body` yields, as offsets into the blob.
    pub range: std::ops::Range<u64>,
    /// The bytes. A full read ends with an error instead of its last chunk when the
    /// content does not match the hash.
    pub body: ByteStream,
}

impl BlobRead {
    /// A read result; the store builds these.
    #[must_use]
    pub fn new(meta: BlobMeta, range: std::ops::Range<u64>, body: ByteStream) -> Self {
        Self { meta, range, body }
    }
}

impl fmt::Debug for BlobRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlobRead")
            .field("meta", &self.meta)
            .field("range", &self.range)
            .finish_non_exhaustive()
    }
}

/// Proof that a [`Blobs`] handle just stored `hash` for `household`; it has no public
/// constructor, so a module can only get one from `put` on its own handle.
#[derive(Debug, PartialEq, Eq)]
pub struct PutReceipt {
    hash: BlobHash,
    household: HouseholdId,
    module: &'static str,
}

impl PutReceipt {
    /// A receipt for `module`'s handle storing `hash` in `household`; only the host
    /// mints these.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn mint(hash: BlobHash, household: HouseholdId, module: &'static str) -> Self {
        Self {
            hash,
            household,
            module,
        }
    }

    /// The stored blob.
    #[must_use]
    pub const fn hash(&self) -> &BlobHash {
        &self.hash
    }

    /// The household it was stored in.
    #[must_use]
    pub const fn household(&self) -> HouseholdId {
        self.household
    }

    /// The module whose handle stored it.
    #[must_use]
    pub const fn module(&self) -> &'static str {
        self.module
    }
}

/// Why the caller may attach a blob: a claim from an upload or check, a viewable object
/// that references it, or a receipt from `put` on this handle.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Grant<'a> {
    /// The principal's account holds an unexpired claim on the blob (from an upload or
    /// a check).
    Claim,
    /// The principal can `view` this object, which references the blob.
    Via(&'a GlobalId),
    /// Returned by `put` on this handle.
    Receipt(&'a PutReceipt),
}

/// What a household's storage holds for a caller and can still take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct StorageSpace {
    /// The bytes the caller's account holds.
    pub used: u64,
    /// The bytes that can still be written: what the disk has free after the reserve,
    /// or what is left of a quota where that is less. A caller who does not manage the
    /// household is told the disk in whole GiB and only their own account's quota.
    pub available: u64,
}

impl StorageSpace {
    /// `used` bytes held and `available` bytes left.
    #[must_use]
    pub const fn new(used: u64, available: u64) -> Self {
        Self { used, available }
    }
}

/// The quota a write would exceed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum QuotaScope {
    /// The household's quota.
    Household,
    /// The acting account's quota in the household.
    Account,
    /// The instance's free staging or backend space.
    Instance,
}

impl QuotaScope {
    /// The value of the problem member `scope`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Household => "household",
            Self::Account => "account",
            Self::Instance => "instance",
        }
    }
}

/// Why a blob operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BlobError {
    /// No such blob, or the caller may not know it exists.
    #[error("no such blob")]
    NotFound,
    /// The owner object belongs to another module than the calling handle's.
    #[error("the owner belongs to another module")]
    ForeignOwner,
    /// The range selects no byte of a blob of `size` bytes.
    #[error("the range is not satisfiable for {size} bytes")]
    RangeNotSatisfiable {
        /// The blob's size.
        size: u64,
    },
    /// The write would exceed a quota.
    #[error("insufficient storage ({})", scope.as_str())]
    InsufficientStorage {
        /// Which quota.
        scope: QuotaScope,
    },
    /// The content is larger than `max` bytes.
    #[error("the content is larger than {max} bytes")]
    TooLarge {
        /// The largest size accepted.
        max: u64,
    },
    /// The content does not match the expected hash.
    #[error("the content does not match the expected digest")]
    DigestMismatch,
    /// The stored content does not match its hash.
    #[error("the stored blob is corrupted")]
    Corrupted,
    /// The storage cannot be read or written now, as when its disk is not mounted. Try again
    /// later: no content is known to be lost. The message is for the log only.
    #[error("storage is not available: {0}")]
    Unavailable(String),
    /// The blob store failed otherwise; the message is for the log only.
    #[error("blob backend: {0}")]
    Backend(String),
}

/// The most contents [`Blobs::put_all`] takes at once.
pub const BATCH_COUNT: usize = 50;
/// The most bytes [`Blobs::put_all`] takes at once, for all contents together.
pub const BATCH_BYTES: u64 = 16 * 1024 * 1024;

/// Checks `contents` against [`BATCH_COUNT`] and [`BATCH_BYTES`].
///
/// # Errors
///
/// As [`Blobs::put_all`] answers.
pub fn check_batch(contents: &[Bytes]) -> Result<(), BlobError> {
    if contents.len() > BATCH_COUNT {
        return Err(BlobError::Backend(format!(
            "a batch has {} contents, more than {BATCH_COUNT}",
            contents.len()
        )));
    }
    let bytes: u64 = contents.iter().map(|bytes| bytes.len() as u64).sum();
    if bytes > BATCH_BYTES {
        return Err(BlobError::TooLarge { max: BATCH_BYTES });
    }
    Ok(())
}

/// The problem type of [`BlobError::RangeNotSatisfiable`].
pub const RANGE_NOT_SATISFIABLE: &str = "urn:stube:problem:blobs:range-not-satisfiable";
/// The problem type of [`BlobError::DigestMismatch`].
pub const DIGEST_MISMATCH: &str = "urn:stube:problem:blobs:digest-mismatch";
/// The problem type of [`BlobError::Unavailable`], a 503 with `Retry-After`.
pub const STORAGE_UNAVAILABLE: &str = "urn:stube:problem:blobs:storage-unavailable";
/// How many seconds a client waits before it asks [`BlobError::Unavailable`] storage again.
const RETRY_AFTER_SECONDS: &str = "60";
/// The problem type of [`BlobError::Corrupted`].
pub const BLOB_CORRUPTED: &str = "urn:stube:problem:blobs:blob-corrupted";

impl From<BlobError> for Problem {
    fn from(error: BlobError) -> Self {
        match error {
            BlobError::NotFound => Self::core(CoreProblem::NotFound),
            BlobError::RangeNotSatisfiable { size } => Self::module(
                "blobs",
                "range-not-satisfiable",
                StatusCode::RANGE_NOT_SATISFIABLE,
                "Range not satisfiable",
            )
            .with_header(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{size}"))
                    .unwrap_or_else(|_| HeaderValue::from_static("bytes */0")),
            ),
            BlobError::InsufficientStorage { scope } => {
                Self::core(CoreProblem::InsufficientStorage).with_extension("scope", scope.as_str())
            }
            BlobError::TooLarge { .. } => Self::core(CoreProblem::PayloadTooLarge),
            BlobError::DigestMismatch => Self::module(
                "blobs",
                "digest-mismatch",
                StatusCode::BAD_REQUEST,
                "Digest mismatch",
            ),
            BlobError::Corrupted => Self::module(
                "blobs",
                "blob-corrupted",
                StatusCode::INTERNAL_SERVER_ERROR,
                "Blob corrupted",
            ),
            BlobError::Unavailable(_) => {
                tracing::warn!(%error, "a request needs storage that is not available");
                Self::module(
                    "blobs",
                    "storage-unavailable",
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Storage is not available",
                )
                .with_detail("Storage is not available right now. Try again later.")
                .with_header(
                    header::RETRY_AFTER,
                    HeaderValue::from_static(RETRY_AFTER_SECONDS),
                )
            }
            // A module passing another module's owner is a bug in that module.
            BlobError::ForeignOwner | BlobError::Backend(_) => Self::internal(&error),
        }
    }
}

/// The blob store, bound to the calling module; from [`crate::ModuleCtx::blobs`].
pub trait Blobs: Send + Sync {
    /// How long an upload has to finish: `blobs.upload_expiry`. A module that reads an
    /// upload off a connection itself ends it then.
    fn upload_expiry(&self) -> std::time::Duration {
        std::time::Duration::from_secs(24 * 60 * 60)
    }

    /// The storage used and left in `scope`'s household for its principal; `None` where the
    /// store cannot tell. A job is told what the household holds and what work in the
    /// background may still take, which leaves room to uploads.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    fn space<'a>(
        &'a self,
        scope: &'a TxScope,
    ) -> BoxFuture<'a, Result<Option<StorageSpace>, BlobError>> {
        let _ = scope;
        Box::pin(async { Ok(None) })
    }

    /// Stores `body` in `scope`'s household through the same staged, hashed commit as
    /// uploads (for jobs, derivatives and exports). The receipt lets this handle
    /// [`reference`](Self::reference) the blob without another grant.
    ///
    /// # Errors
    ///
    /// [`BlobError::DigestMismatch`] when `expect` is set and differs, and nothing is
    /// stored; [`BlobError::InsufficientStorage`] or [`BlobError::TooLarge`] past a limit.
    fn put<'a>(
        &'a self,
        scope: &'a TxScope,
        body: ByteStream,
        expect: Option<BlobHash>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>>;

    /// Stores all of `contents`, at most [`BATCH_COUNT`] and [`BATCH_BYTES`] together, and
    /// answers for each in their order what [`put`](Self::put) answers. One large change
    /// then does not hold up every other write in the household for each of its contents.
    ///
    /// This default stores them one after another, and an error leaves the earlier ones
    /// stored and claimed. The server's store takes all or none: after an error it has
    /// claimed nothing.
    ///
    /// # Errors
    ///
    /// [`BlobError::TooLarge`] past [`BATCH_BYTES`], [`BlobError::Backend`] past
    /// [`BATCH_COUNT`], and the errors of [`put`](Self::put).
    fn put_all<'a>(
        &'a self,
        scope: &'a TxScope,
        contents: Vec<Bytes>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Vec<(BlobMeta, PutReceipt)>, BlobError>> {
        Box::pin(async move {
            check_batch(&contents)?;
            let mut stored = Vec::with_capacity(contents.len());
            for bytes in contents {
                stored.push(
                    self.put(scope, Box::pin(Whole(Some(bytes))), None, media_type)
                        .await?,
                );
            }
            Ok(stored)
        })
    }

    /// Reads `range` of `hash` through `owner`, an object of the calling module that
    /// references it. The module checks the caller's `view` on `owner` first.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when `owner` does not reference `hash`;
    /// [`BlobError::ForeignOwner`] when `owner` belongs to another module.
    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<BlobRead, BlobError>>;

    /// Locks every content of `hashes` until the transaction ends, so that two transactions
    /// which attach and release the same contents wait for each other instead of ending in a
    /// deadlock. Needed before a transaction that attaches or releases more than one content,
    /// such as a save, which attaches the new content and releases the old one.
    ///
    /// Call it once, with everything the transaction will [`reference`](Self::reference),
    /// [`keep`](Self::keep), [`retain`](Self::retain) or [`release`](Self::release): after the
    /// module's own rows and any change of permissions, and before the first of those calls,
    /// which also lock what an account uses. A second call with further contents brings the
    /// deadlock back.
    ///
    /// It answers nothing about the contents. One that the household does not have is left
    /// out, and a grant is still checked when the content is attached. The default does
    /// nothing, for a store without locks.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    fn lock<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        hashes: &'a [BlobHash],
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        let _ = (tx, hashes);
        Box::pin(async { Ok(()) })
    }

    /// Makes `owner` reference `hash` in the caller's transaction, charging `p`'s account,
    /// with `hint` as the human path in the recovery manifest (cut to 1024 characters).
    /// Repeating it updates only the hint; the account that made the reference keeps
    /// paying for it.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when `grant` does not allow it, exactly as for an unknown
    /// hash; [`BlobError::ForeignOwner`] when `owner` belongs to another module;
    /// [`BlobError::InsufficientStorage`] when the new charge does not fit `p`'s account
    /// quota.
    fn reference<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        grant: Grant<'a>,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>>;

    /// [`Blobs::reference`] for a job or event scope of the transaction's household
    /// (files design D24): only a [`PutReceipt`] from this handle's module and the
    /// household is accepted, and the reference records no account, so the household
    /// pays for it. Another module's or household's receipt is `NotFound`, as is a
    /// request scope. The default refuses every call.
    fn reference_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        receipt: &'a PutReceipt,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        let _ = (tx, scope, hash, owner, receipt, hint);
        Box::pin(async { Err(BlobError::NotFound) })
    }

    /// [`Blobs::reference_scoped`] using an existing reference owned by this module as
    /// proof. The source and target must both belong to this handle's module.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when the scope is not a job or event scope for the
    /// transaction household, the source does not reference `hash`, or the blob is
    /// unavailable; [`BlobError::ForeignOwner`] when either owner belongs to another
    /// module.
    fn reference_from_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        let _ = (tx, scope, hash, source, owner, hint);
        Box::pin(async { Err(BlobError::NotFound) })
    }

    /// Retains a private copy under `owner` charged to `account`, returning
    /// authoritative metadata. Both objects must belong to this module.
    ///
    /// # Errors
    ///
    /// Fails closed unless the actor can view the referencing source and
    /// the account has both `own` and `view` on it. Normal quota checks apply.
    fn retain<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
        account: crate::AccountId,
    ) -> BoxFuture<'a, Result<BlobMeta, BlobError>> {
        let _ = (tx, p, hash, source, owner, account);
        Box::pin(async { Err(BlobError::NotFound) })
    }

    /// Attaches `hash`, held by `source`, to `owner` and charges the acting account,
    /// which gets no claim on the bytes by paying. For keeping what an object held
    /// before, when the actor's write displaces it. The charge stays with the account
    /// until the reference is released, also after it leaves the household; a principal
    /// without an account charges only the household. Both objects must belong to this
    /// module. Returns authoritative metadata.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when the actor cannot view `source`, `source` does not
    /// reference `hash`, or the blob is unavailable; [`BlobError::InsufficientStorage`]
    /// when the actor's quota has no room; [`BlobError::ForeignOwner`] when either
    /// object belongs to another module. The default refuses every call.
    fn keep<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
    ) -> BoxFuture<'a, Result<BlobMeta, BlobError>> {
        let _ = (tx, p, hash, source, owner);
        Box::pin(async { Err(BlobError::NotFound) })
    }

    /// Removes `owner`'s reference to `hash`, or all of its references with `None`, in
    /// the caller's transaction; returns how many were removed.
    ///
    /// # Errors
    ///
    /// [`BlobError::ForeignOwner`] when `owner` belongs to another module.
    fn release<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        owner: &'a GlobalId,
        hash: Option<&'a BlobHash>,
    ) -> BoxFuture<'a, Result<u64, BlobError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";
    const BLOBS_WIT: &str = include_str!("../wit/blobs.wit");

    #[test]
    fn wit_documents_contain_reference_scoped() {
        let package = format!("package stube:core@{};", crate::MODULE_CONTRACT_VERSION);
        assert!(
            BLOBS_WIT.lines().any(|line| line == package),
            "not `{package}`"
        );
        for item in [
            "interface blobs {",
            "reference: func(hash: blob-hash, owner: string, grant: grant, hint: option<string>)",
            "reference-scoped: func(hash: blob-hash, owner: string, receipt: borrow<put-receipt>,",
            "reference-from-scoped: func(hash: blob-hash, source: string, owner: string,",
            "retain: func(hash: blob-hash, source: string, owner: string, account: string)",
            "release: func(owner: string, hash: option<blob-hash>) -> result<u64, blob-error>;",
        ] {
            assert!(BLOBS_WIT.contains(item), "blobs.wit lacks `{item}`");
        }
    }

    #[test]
    fn blob_hash_round_trips_lowercase_hex() {
        let hash: BlobHash = HEX.parse().unwrap();

        assert_eq!(hash.as_bytes()[0], 0xaf);
        assert_eq!(hash.as_bytes()[31], 0x62);
        assert_eq!(hash.to_string(), HEX);
        assert_eq!(BlobHash::from_bytes(*hash.as_bytes()), hash);
    }

    #[test]
    fn blob_hash_rejects_uppercase_short_and_non_hex() {
        let upper = HEX.to_uppercase();
        let short = &HEX[..63];
        let long = format!("{HEX}0");
        let non_hex = format!("g{}", &HEX[1..]);
        let multibyte = format!("é{}", &HEX[2..]);
        for bad in [upper.as_str(), short, &long, &non_hex, &multibyte, ""] {
            assert_eq!(bad.parse::<BlobHash>(), Err(InvalidBlobHash), "{bad}");
        }
    }

    #[test]
    fn byte_range_resolves_suffix_open_and_bounded() {
        assert_eq!(ByteRange::Full.resolve(5000), Some(0..5000));
        assert_eq!(ByteRange::Full.resolve(0), Some(0..0));
        assert_eq!(ByteRange::StartingAt(4000).resolve(5000), Some(4000..5000));
        assert_eq!(ByteRange::Suffix(500).resolve(5000), Some(4500..5000));
        // A suffix longer than the blob selects all of it.
        assert_eq!(ByteRange::Suffix(9000).resolve(5000), Some(0..5000));
        let bounded = |first, last| ByteRange::Bounded { first, last };
        assert_eq!(bounded(1000, 1999).resolve(5000), Some(1000..2000));
        assert_eq!(bounded(4999, 4999).resolve(5000), Some(4999..5000));
        // A last byte beyond the end is clamped to it.
        assert_eq!(bounded(4000, 99_999).resolve(5000), Some(4000..5000));
        assert_eq!(bounded(0, u64::MAX).resolve(5000), Some(0..5000));
    }

    #[test]
    fn byte_range_beyond_size_is_unsatisfiable() {
        let bounded = |first, last| ByteRange::Bounded { first, last };
        for range in [
            ByteRange::StartingAt(5000),
            ByteRange::StartingAt(u64::MAX),
            bounded(5000, 6000),
            bounded(2000, 1999),
            ByteRange::Suffix(0),
        ] {
            assert_eq!(range.resolve(5000), None, "{range:?}");
        }
        // An empty blob has no byte to select.
        assert_eq!(ByteRange::StartingAt(0).resolve(0), None);
        assert_eq!(ByteRange::Suffix(10).resolve(0), None);
        assert_eq!(bounded(0, 0).resolve(0), None);
    }

    #[test]
    fn blob_error_maps_to_problem_type_and_status() {
        let cases = [
            (BlobError::NotFound, "urn:stube:problem:not-found", 404),
            (BlobError::ForeignOwner, "urn:stube:problem:internal", 500),
            (
                BlobError::RangeNotSatisfiable { size: 5000 },
                RANGE_NOT_SATISFIABLE,
                416,
            ),
            (
                BlobError::InsufficientStorage {
                    scope: QuotaScope::Household,
                },
                "urn:stube:problem:insufficient-storage",
                507,
            ),
            (
                BlobError::TooLarge { max: 10 },
                "urn:stube:problem:payload-too-large",
                413,
            ),
            (BlobError::DigestMismatch, DIGEST_MISMATCH, 400),
            (BlobError::Corrupted, BLOB_CORRUPTED, 500),
            (
                BlobError::Unavailable("no disk on fire".into()),
                STORAGE_UNAVAILABLE,
                503,
            ),
            (
                BlobError::Backend("disk on fire".into()),
                "urn:stube:problem:internal",
                500,
            ),
        ];
        for (error, type_uri, status) in cases {
            let problem = Problem::from(error.clone());
            assert_eq!(problem.type_uri(), type_uri, "{error:?}");
            assert_eq!(problem.status().as_u16(), status, "{error:?}");
            // No internal detail reaches the client.
            assert!(
                problem.detail().is_none_or(|d| !d.contains("fire")),
                "{error:?}"
            );
        }

        let response = axum::response::IntoResponse::into_response(Problem::from(
            BlobError::RangeNotSatisfiable { size: 5000 },
        ));
        assert_eq!(
            response.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes */5000"
        );
        let response = axum::response::IntoResponse::into_response(Problem::from(
            BlobError::Unavailable("no disk".into()),
        ));
        assert_eq!(response.headers().get(header::RETRY_AFTER).unwrap(), "60");
        for scope in [
            QuotaScope::Household,
            QuotaScope::Account,
            QuotaScope::Instance,
        ] {
            let problem = Problem::from(BlobError::InsufficientStorage { scope });
            assert_eq!(problem.extensions()["scope"], scope.as_str());
        }
    }
}
