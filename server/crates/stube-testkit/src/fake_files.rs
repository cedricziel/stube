//! A fake Files module: the `files/file` events, snapshot source, authorization type and
//! in-memory content source that modules consuming Files' bytes need in their tests.
//!
//! It is not a second Files: it has no folders, spaces or mount scans, and its files live
//! in memory. What it does reproduce is the contract Photos depends on (photos design D1,
//! D3): the event data shape, the `files/file` permissions, a `SnapshotSource` for
//! `dev.stube.files.file` and a [`ContentSource`] with an "offline" switch for the
//! external-mount failure.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use bytes::Bytes;
use futures_util::StreamExt as _;
use http::StatusCode;
use serde::Serialize;
use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};
use stube_sdk::content::{ContentMeta, ContentRead, ContentSource};
use stube_sdk::events::NewEvent;
use stube_sdk::snapshot::{SnapshotPage, SnapshotRecord, SnapshotSource};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    BoxFuture, ByteRange, Contributions, CoreProblem, GlobalId, HouseholdId, Manifest, Module,
    ModuleCtx, ModuleError, Problem, TxScope,
};
use uuid::Uuid;

/// The module id, also the `<module>` segment of a file's global id.
pub const MODULE_ID: &str = "files";

/// The object type of a file.
pub const FILE_TYPE: &str = "files/file";

/// The event type prefix of a file's events.
pub const FILE_PREFIX: &str = "dev.stube.files.file";

/// The media type of a file that Files stores no content for (an offline mount).
pub const MOUNT_UNAVAILABLE: &str = "files:mount-unavailable";

/// Where a file's bytes live (files design D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Origin {
    /// A file Files stores.
    #[default]
    Managed,
    /// A file on a read-only external mount.
    External,
}

/// One file of the fake: its metadata and, for in-memory content, its bytes.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FakeFile {
    /// The file's global id, `stube:files:file:<uuid>`.
    pub id: GlobalId,
    /// The household that owns it.
    pub household: HouseholdId,
    /// The file name, the last segment of `path`.
    pub name: String,
    /// The path from the space's root.
    pub path: String,
    /// The media type Files reports.
    pub media_type: String,
    /// The content's size in bytes.
    pub size: u64,
    /// The content's version; every replacement bumps it (files design D3).
    pub content_version: i64,
    /// When the content last changed.
    pub modified_at: OffsetDateTime,
    /// Whether the bytes are managed or on an external mount.
    pub origin: Origin,
    /// The content's BLAKE3, for managed files.
    pub blake3: Option<String>,
    /// The mount id, for external files.
    pub mount: Option<String>,
    /// The bytes, as the content source serves them.
    pub bytes: Vec<u8>,
}

/// The event data Files publishes for a file (photos design D3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileData {
    /// The file's global id.
    pub id: GlobalId,
    /// The space holding it; the fake has one.
    pub space: Uuid,
    /// Its parent folder; the fake has none.
    pub parent: Uuid,
    /// The file name.
    pub name: String,
    /// The path from the space's root.
    pub path: String,
    /// The media type.
    pub media_type: String,
    /// The size in bytes.
    pub size: u64,
    /// When the content last changed.
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    pub modified_at: OffsetDateTime,
    /// Managed or external.
    pub origin: Origin,
    /// The content's BLAKE3, for managed files.
    pub blake3: Option<String>,
    /// The mount id, for external files.
    pub mount: Option<String>,
    /// The content's version.
    pub content_version: i64,
    /// Whether the file is a Live Photo movie.
    pub live: bool,
    /// What changed, for `file.updated`.
    pub changed: Vec<String>,
}

/// The fake Files module and the files it holds.
#[derive(Debug, Clone, Default)]
pub struct FakeFiles {
    inner: Arc<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    files: Mutex<BTreeMap<Uuid, FakeFile>>,
    offline: AtomicBool,
}

impl FakeFiles {
    /// An empty fake with its content available.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a managed file named by the last segment of `path`.
    ///
    /// # Panics
    ///
    /// Never: the fake's ids are valid by construction.
    #[must_use]
    pub fn add(
        &self,
        household: HouseholdId,
        path: &str,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> FakeFile {
        let id = GlobalId::from_parts(MODULE_ID, "file", Uuid::now_v7())
            .unwrap_or_else(|error| unreachable!("the fake mints valid ids: {error}"));
        let file = FakeFile {
            id,
            household,
            name: path.rsplit('/').next().unwrap_or_default().to_owned(),
            path: path.to_owned(),
            media_type: media_type.to_owned(),
            size: bytes.len() as u64,
            content_version: 1,
            modified_at: OffsetDateTime::now_utc(),
            origin: Origin::Managed,
            blake3: None,
            mount: None,
            bytes,
        };
        self.insert(file.clone());
        file
    }

    /// Replaces the content of `id`, bumping its `content_version`.
    #[must_use]
    pub fn replace(&self, id: &GlobalId, bytes: Vec<u8>) -> Option<FakeFile> {
        let mut files = self
            .inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let file = files.get_mut(&id.uuid())?;
        file.bytes = bytes;
        file.size = file.bytes.len() as u64;
        file.content_version += 1;
        Some(file.clone())
    }

    /// Makes every content read fail the way an offline external mount does.
    pub fn set_offline(&self, offline: bool) {
        self.inner.offline.store(offline, Ordering::SeqCst);
    }

    /// The file with `id`, if the fake holds it.
    #[must_use]
    pub fn get(&self, id: &GlobalId) -> Option<FakeFile> {
        self.inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id.uuid())
            .cloned()
    }

    /// The `dev.stube.files.file.created` event Files publishes for `file`.
    #[must_use]
    pub fn created_event(&self, file: &FakeFile) -> NewEvent {
        NewEvent::new(
            format!("{FILE_PREFIX}.created"),
            file.id.clone(),
            serde_json::to_string(&data(file)).unwrap_or_else(|_| "{}".to_owned()),
        )
        .subject_version(file.content_version)
    }

    fn insert(&self, file: FakeFile) {
        self.inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(file.id.uuid(), file);
    }

    fn files(&self) -> Vec<FakeFile> {
        self.inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }
}

/// `range` as slice indices; a content read's range lies within the bytes.
fn slice(range: &std::ops::Range<u64>) -> std::ops::Range<usize> {
    usize::try_from(range.start).unwrap_or(0)..usize::try_from(range.end).unwrap_or(0)
}

/// The data Files publishes about `file`.
fn data(file: &FakeFile) -> FileData {
    FileData {
        id: file.id.clone(),
        space: Uuid::nil(),
        parent: Uuid::nil(),
        name: file.name.clone(),
        path: file.path.clone(),
        media_type: file.media_type.clone(),
        size: file.size,
        modified_at: file.modified_at,
        origin: file.origin,
        blake3: file.blake3.clone(),
        mount: file.mount.clone(),
        content_version: file.content_version,
        live: false,
        changed: Vec::new(),
    }
}

/// The `files/file` authorization type, reduced to what Photos arrows into: `view`,
/// `edit` and `share`.
#[must_use]
pub fn authz_type() -> AuthzTypeDef {
    AuthzTypeDef::new("file")
        .relation("editor", S::SHAREES)
        .relation("viewer", S::SHAREES_AND_LINK)
        .permission("edit", ["editor"])
        .permission("view", ["viewer", "edit"])
        .permission("share", ["household:manage"])
        .visibility("view")
        .share_role("viewer", "view")
        .share_role("editor", "edit")
}

impl Module for FakeFiles {
    fn manifest(&self) -> Manifest {
        Manifest::new(MODULE_ID, "0.0.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(authz_type());
        contributions.add::<Box<dyn ContentSource>>(Box::new(FilesContent(self.clone())));
        contributions.add::<Box<dyn SnapshotSource>>(Box::new(FilesSnapshot(self.clone())));
        Ok(())
    }
}

/// The fake's content source for `files/file`.
#[derive(Debug, Clone)]
struct FilesContent(FakeFiles);

impl ContentSource for FilesContent {
    fn object_type(&self) -> &'static str {
        FILE_TYPE
    }

    fn open<'a>(
        &'a self,
        _: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async move {
            if self.0.inner.offline.load(Ordering::SeqCst) {
                return Err(Problem::module(
                    MODULE_ID,
                    "mount-unavailable",
                    StatusCode::SERVICE_UNAVAILABLE,
                    "The mount is offline",
                ));
            }
            let file = self
                .0
                .get(id)
                .filter(|file| file.household == scope.household())
                .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
            let resolve = range.resolve(file.size).ok_or_else(|| {
                Problem::module(
                    MODULE_ID,
                    "range-not-satisfiable",
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    "The range starts beyond the content",
                )
            })?;
            let bytes = Bytes::copy_from_slice(&file.bytes[slice(&resolve)]);
            Ok(ContentRead::new(
                ContentMeta::new(
                    file.size,
                    Some(file.media_type.clone()),
                    format!("v{}", file.content_version),
                    file.modified_at,
                ),
                resolve,
                futures_util::stream::once(async move { Ok(bytes) }).boxed(),
            ))
        })
    }
}

/// The fake's snapshot source for `dev.stube.files.file`.
#[derive(Debug, Clone)]
struct FilesSnapshot(FakeFiles);

impl SnapshotSource for FilesSnapshot {
    fn event_type_prefix(&self) -> &'static str {
        FILE_PREFIX
    }

    fn page<'a>(
        &'a self,
        _: &'a ModuleCtx,
        tx: &'a mut stube_sdk::HouseholdTx,
        after: Option<&'a str>,
        limit: u32,
    ) -> BoxFuture<'a, Result<SnapshotPage, Problem>> {
        Box::pin(async move {
            let mut files: Vec<FakeFile> = self
                .0
                .files()
                .into_iter()
                .filter(|file| file.household == tx.household())
                .collect();
            files.sort_by_key(|file| file.id.to_string());
            let start = after.map_or(0, |cursor| {
                files
                    .iter()
                    .position(|file| file.id.to_string().as_str() > cursor)
                    .unwrap_or(files.len())
            });
            let total = files.len();
            let page: Vec<SnapshotRecord> = files
                .into_iter()
                .skip(start)
                .take(limit as usize)
                .map(|file| {
                    let time = file.modified_at;
                    SnapshotRecord::new(
                        file.id.clone(),
                        serde_json::to_value(data(&file)).unwrap_or_default(),
                        time,
                    )
                })
                .collect();
            let next = (start + page.len() < total).then(|| {
                page.last()
                    .map(|record| record.subject.to_string())
                    .unwrap_or_default()
            });
            Ok(SnapshotPage::new(page, next))
        })
    }
}

#[cfg(test)]
mod tests {
    use futures_util::TryStreamExt as _;

    use super::*;

    #[test]
    fn emits_created_with_version() {
        let files = FakeFiles::new();
        let household = HouseholdId::new();
        let file = files.add(
            household,
            "Photos/Pixel 8/PXL_20260704_101500.jpg",
            "image/jpeg",
            b"original".to_vec(),
        );
        let file = files.replace(&file.id, b"replaced".to_vec()).unwrap();

        let event = files.created_event(&file);
        let data: serde_json::Value = serde_json::from_str(&event.data).unwrap();

        assert_eq!(event.type_, "dev.stube.files.file.created");
        assert_eq!(event.subject, file.id);
        assert_eq!(data["id"], file.id.to_string());
        assert_eq!(data["path"], "Photos/Pixel 8/PXL_20260704_101500.jpg");
        assert_eq!(data["name"], "PXL_20260704_101500.jpg");
        assert_eq!(data["media_type"], "image/jpeg");
        assert_eq!(data["size"], 8);
        assert_eq!(data["content_version"], 2);
    }

    #[tokio::test]
    async fn content_read_slices_and_offline_fails() {
        let files = FakeFiles::new();
        let household = HouseholdId::new();
        let file = files.add(household, "a.txt", "text/plain", b"0123456789".to_vec());
        let source = FilesContent(files.clone());
        let ctx = crate::fakes::context(&files.manifest()).unwrap();
        let scope = TxScope::for_job(household, "photos.extract");

        let read = source
            .open(
                &ctx,
                &scope,
                &file.id,
                ByteRange::Bounded { first: 2, last: 5 },
            )
            .await
            .unwrap();
        assert_eq!(read.range, 2..6);
        assert_eq!(read.meta.etag, "v1");
        let bytes: Vec<Bytes> = read.body.try_collect().await.unwrap();
        assert_eq!(&bytes.concat()[..], b"2345");

        files.set_offline(true);
        let error = source
            .open(&ctx, &scope, &file.id, ByteRange::Full)
            .await
            .unwrap_err();
        assert_eq!(error.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            error.type_uri(),
            "urn:stube:problem:files:mount-unavailable"
        );
    }
}
