//! The render job, with a decoder that writes a fixed preview.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use stube_blobs::api::BlobsApiHandle;
use stube_blobs::layout::object_key;
use stube_blobs::store::StoreSettings;
use stube_blobs::{Backend, BlobsConfig};
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_jobs::KindRegistry;
use stube_jobs::queue::{Claimed, claim, promote_due};
use stube_sandbox::Failure;
use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::principal::Scopes;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::scratch::{ScratchError, ScratchFile, ScratchUsage};
use stube_sdk::{
    AccountId, HouseholdId, Jti, Principal, PrincipalKind, Thumbnail, ThumbnailSize, Thumbnails,
};
use stube_testkit::fakes::TempScratch;
use tokio::sync::Mutex;

use stube_sdk::{BlobError, ContentGrant};

use super::*;
use crate::decode::tests::says_where;
use crate::{DecoderSettings, ModuleThumbnails};

/// A 4 by 3 picture, as far as its header says.
const PICTURE: &str = "GIF89a\x04\x00\x03\x00 a picture";
/// A small HEIC photo with a place in its metadata.
const PHOTO: &[u8] = include_bytes!("../../testdata/gps.heic");
/// What the fake decoder writes: a 2 by 1 WebP that announces and carries EXIF.
const WRITTEN: &[u8] = b"RIFF\x32\0\0\0WEBPVP8X\x0a\0\0\0\x08\0\0\0\x01\0\0\0\0\0\
VP8 \x06\0\0\0small!EXIF\x06\0\0\0where!";
/// What is stored of it.
const PREVIEW: &[u8] = b"RIFF\x24\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x01\0\0\0\0\0\
VP8 \x06\0\0\0small!";

/// Another photo for every `number`.
fn photo(number: usize) -> Vec<u8> {
    [PHOTO, number.to_string().as_bytes()].concat()
}

/// `image` one pixel wider, as the fake decoder writes a large preview.
fn wider(image: &[u8]) -> Vec<u8> {
    let mut image = image.to_vec();
    // The low byte of the width less one, after three headers and the flags.
    image[24] += 1;
    image
}

#[derive(Default)]
struct Writes(
    AtomicUsize,
    AtomicBool,
    std::sync::Mutex<Vec<u8>>,
    /// The starts of the program for PDFs and the one for videos.
    AtomicUsize,
);

/// What the fake draws of a PDF: a blank page as large as one may be, and one pixel wider.
const DRAWN: &[u8] = include_bytes!("../../testdata/page.png");
const TOO_LARGE: &[u8] = include_bytes!("../../testdata/page-too-large.png");

impl Decode for Writes {
    fn preview<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        size: ThumbnailSize,
        _: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let timed_out = self.1.load(Ordering::SeqCst);
        Box::pin(async move {
            let source = tokio::fs::read(input).await.unwrap_or_default();
            assert!(
                look(&source).1.is_none(),
                "a PDF or a video reached the picture decoder"
            );
            if timed_out {
                return Err(Failure::Retry("decoder-timeout"));
            }
            let written = if source.ends_with(b"too wide") {
                let mut image = WRITTEN.to_vec();
                // One pixel more than was asked for: the header holds the width less one.
                image[24..26].copy_from_slice(&size.pixels().to_le_bytes());
                image
            } else if size == ThumbnailSize::Large && !source.ends_with(b"tiny") {
                wider(WRITTEN)
            } else {
                WRITTEN.to_vec()
            };
            tokio::fs::write(output_dir.join(OUTPUT), written)
                .await
                .map_err(|_| Failure::Retry("write"))
        })
    }

    fn first_page<'a>(
        &'a self,
        input: &'a Path,
        output_dir: &'a Path,
        _: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        self.3.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let source = tokio::fs::read(input).await.unwrap_or_default();
            if source.ends_with(b"broken") {
                return Err(Failure::Exited(1));
            }
            let page = output_dir.join(PAGE);
            if source.ends_with(b"a link") {
                return std::os::unix::fs::symlink(input, page)
                    .map_err(|_| Failure::Retry("write"));
            }
            let drawn = if source.ends_with(b"a huge page") {
                TOO_LARGE
            } else if source.ends_with(b"another format") {
                b"P6\n1 1\n255\nrgb"
            } else {
                DRAWN
            };
            tokio::fs::write(page, drawn)
                .await
                .map_err(|_| Failure::Retry("write"))
        })
    }

    fn frame<'a>(
        &'a self,
        input: &'a Path,
        _: &'static str,
        output_dir: &'a Path,
        _: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        self.3.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let source = tokio::fs::read(input).await.unwrap_or_default();
            if source.ends_with(b"only sound") {
                return Err(Failure::Exited(1));
            }
            *self.2.lock().unwrap() = source;
            tokio::fs::write(output_dir.join(PAGE), DRAWN)
                .await
                .map_err(|_| Failure::Retry("write"))
        })
    }
}

/// No module here shares blobs, so nothing is asked.
#[derive(Debug)]
struct NoAuthz;

impl Authz for NoAuthz {
    fn check<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        unreachable!()
    }

    fn check_batch_as<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: AccountId,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unreachable!()
    }

    fn check_batch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unreachable!()
    }

    fn access<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        unreachable!()
    }

    fn list_objects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        _: &'a str,
        _: Option<&'a str>,
        _: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        unreachable!()
    }

    fn list_subjects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ObjectRef,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        unreachable!()
    }

    fn write<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a [TupleWrite],
        _: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        unreachable!()
    }

    fn remove_object<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        unreachable!()
    }

    fn acl_epoch<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        unreachable!()
    }
}

struct Fixture {
    _db: TestDb,
    store: BlobStore,
    files: Arc<dyn Blobs>,
    home: HouseholdId,
    free: Arc<AtomicU64>,
    decoder: Arc<Writes>,
    renderer: Renderer,
    staging: tempfile::TempDir,
    /// This test's own lines, so that no other test keeps it waiting.
    lines: [Arc<Mutex<()>>; 2],
}

impl Fixture {
    async fn new() -> Self {
        let staging = tempfile::tempdir().unwrap();
        Self::over(Backend::in_memory(staging.path().to_owned()), staging).await
    }

    /// With the files in a directory, which can go away like a disk.
    async fn on_disk() -> Self {
        let data = tempfile::tempdir().unwrap();
        let backend = Backend::open(&BlobsConfig::default(), data.path())
            .await
            .unwrap();
        Self::over(backend, data).await
    }

    /// Takes the disk away. What it was mounted on stays, and is empty.
    fn unmount(&self) {
        let blobs = self.staging.path().join("blobs");
        std::fs::rename(&blobs, self.staging.path().join("disk")).unwrap();
        std::fs::create_dir(blobs).unwrap();
    }

    fn mount(&self) {
        let blobs = self.staging.path().join("blobs");
        std::fs::remove_dir_all(&blobs).unwrap();
        std::fs::rename(self.staging.path().join("disk"), blobs).unwrap();
    }

    async fn over(backend: Backend, staging: tempfile::TempDir) -> Self {
        let db = TestDb::new().await.unwrap();
        migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_blobs::migrations(),
                stube_jobs::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let free = Arc::new(AtomicU64::new(1 << 40));
        let store = BlobStore::new(
            db.db().clone(),
            backend.with_free_space(free.clone()),
            StoreSettings::from(&BlobsConfig::default()),
        );
        let home = Households::new(db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let decoder = Arc::new(Writes::default());
        let renderer = Renderer {
            store: store.clone(),
            blobs: Arc::new(store.for_module(CORE_ID, Arc::new(NoAuthz))),
            scratch: Arc::new(TempScratch::new()),
            decode: decoder.clone(),
            max_pixels: 100,
        };
        Self {
            files: Arc::new(store.for_module("files", Arc::new(NoAuthz))),
            _db: db,
            store,
            home,
            free,
            decoder,
            renderer,
            staging,
            lines: Default::default(),
        }
    }

    fn thumbnails(&self) -> ModuleThumbnails {
        let mut thumbnails = ModuleThumbnails::new(self.store.clone(), "files", Arc::new(NoAuthz));
        [thumbnails.guests, thumbnails.queueing] = self.lines.clone();
        thumbnails
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.home, "files.test")
    }

    /// A file referencing `bytes`.
    async fn file(&self, bytes: impl AsRef<[u8]>) -> (GlobalId, BlobHash) {
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let hash = self.write(&file, bytes).await;
        (file, hash)
    }

    /// Makes `file` reference `bytes`.
    async fn write(&self, file: &GlobalId, bytes: impl AsRef<[u8]>) -> BlobHash {
        let body = futures_util::stream::iter([Ok(bytes.as_ref().to_vec().into())]);
        let (meta, receipt) = self
            .files
            .put(&self.scope(), Box::pin(body), None, None)
            .await
            .unwrap();
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        self.files
            .reference_scoped(&mut tx, &self.scope(), &meta.hash, file, &receipt, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        meta.hash
    }

    async fn ask(&self, (file, hash): &(GlobalId, BlobHash)) -> Thumbnail {
        self.thumbnails()
            .request(&self.scope(), file, hash, "image/gif")
            .await
            .unwrap()
    }

    /// The answer to the member with `account`.
    async fn ask_as(&self, account: AccountId, (file, hash): &(GlobalId, BlobHash)) -> Thumbnail {
        let member = Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
            .with_household_id(self.home)
            .with_account_id(account);
        let scope = TxScope::from_principal(&member).unwrap();
        self.thumbnails()
            .request(&scope, file, hash, "image/gif")
            .await
            .unwrap()
    }

    /// The large picture for the member with `account`.
    async fn ask_large_as(
        &self,
        account: AccountId,
        (file, hash): &(GlobalId, BlobHash),
    ) -> Thumbnail {
        let member = Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
            .with_household_id(self.home)
            .with_account_id(account);
        let scope = TxScope::from_principal(&member).unwrap();
        self.thumbnails()
            .request_sized(&scope, file, hash, "image/heic", ThumbnailSize::Large)
            .await
            .unwrap()
    }

    /// The answer to a visitor of a share link, who asks for the large picture.
    async fn ask_as_guest(&self, file: &(GlobalId, BlobHash)) -> Thumbnail {
        self.answer_guest(file).await.unwrap()
    }

    async fn answer_guest(&self, file: &(GlobalId, BlobHash)) -> Result<Thumbnail, BlobError> {
        self.answer_guest_at(file, ThumbnailSize::Large).await
    }

    async fn answer_guest_at(
        &self,
        (file, hash): &(GlobalId, BlobHash),
        size: ThumbnailSize,
    ) -> Result<Thumbnail, BlobError> {
        let link = GlobalId::from_parts("core", "share-link", Uuid::now_v7()).unwrap();
        let guest = Principal::mint_link(link, self.home, Jti::new("test"), Scopes::default());
        let scope = TxScope::from_principal(&guest).unwrap();
        self.thumbnails()
            .request_sized(&scope, file, hash, "image/heic", size)
            .await
    }

    /// The kind and the preview of the job the worker takes next.
    async fn next_job(&self) -> (String, Uuid) {
        let job = self.claim_job().await;
        let preview = self.row_of(job.id.uuid()).await;
        (job.kind, preview)
    }

    async fn claim_job(&self) -> Claimed {
        let mut registry = KindRegistry::default();
        for kind in kinds(&ThumbnailsHandle::default()) {
            registry.register(CORE_ID, kind);
        }
        let mut tx = self.store.instance_tx().await.unwrap();
        promote_due(&mut tx).await.unwrap();
        let mut claimed = claim(&mut tx, QUEUE, &registry, 1).await.unwrap();
        tx.commit().await.unwrap();
        claimed.remove(0)
    }

    /// The row that names job `job`.
    async fn row_of(&self, job: Uuid) -> Uuid {
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        sqlx::query_scalar("SELECT id FROM core.thumbnails WHERE job_id = $1")
            .bind(job)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    /// The preview the next job makes, and the one it had until its turn.
    async fn next_turn(&self) -> (Uuid, Uuid) {
        let job = self.claim_job().await;
        let own = self.row_of(job.id.uuid()).await;
        let made = self
            .renderer
            .turn(&self.scope(), job.id.uuid(), &job.kind, 1)
            .await
            .unwrap();
        (made.unwrap(), own)
    }

    /// The preview rows of `pictures` new small pictures a guest asks for, in order.
    async fn queued_for_guest(&self, pictures: usize) -> Vec<(Uuid, (GlobalId, BlobHash))> {
        let mut queued = Vec::new();
        for picture in 0..pictures {
            let file = self.file(photo(picture)).await;
            let answer = self.answer_guest_at(&file, ThumbnailSize::Small).await;
            assert_eq!(answer.unwrap(), Thumbnail::Pending);
            let mut tx = self.store.begin(&self.scope()).await.unwrap();
            let id = sqlx::query_scalar("SELECT id FROM core.thumbnails WHERE owner_id = $1")
                .bind(file.0.uuid())
                .fetch_one(tx.conn())
                .await
                .unwrap();
            queued.push((id, file));
        }
        queued
    }

    /// Keeps rows `ids` on screen however long the test takes.
    async fn on_screen(&self, ids: &[(Uuid, (GlobalId, BlobHash))]) {
        for (id, _) in ids {
            self.asked_ago(*id, -60).await;
        }
    }

    /// Makes the last ask for row `id` `seconds` old.
    async fn asked_ago(&self, id: Uuid, seconds: i32) {
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        sqlx::query(
            "UPDATE core.thumbnails SET asked_at = now() - make_interval(secs => $2) \
             WHERE id = $1",
        )
        .bind(id)
        .bind(f64::from(seconds))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// `account` asks for `pictures` new pictures.
    async fn scroll(&self, account: AccountId, pictures: usize) {
        for picture in 0..pictures {
            let file = self.file(&format!("{PICTURE} {account} {picture}")).await;
            assert_eq!(self.ask_as(account, &file).await, Thumbnail::Pending);
        }
    }

    async fn set(&self, statement: &'static str) {
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn count(&self, query: &'static str) -> i64 {
        self.value(query).await
    }

    async fn value<T>(&self, query: &'static str) -> T
    where
        T: Send + Unpin + sqlx::Type<sqlx::Postgres>,
        for<'r> T: sqlx::Decode<'r, sqlx::Postgres>,
    {
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        sqlx::query_scalar(query)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn row(&self) -> Uuid {
        self.value("SELECT id FROM core.thumbnails").await
    }

    async fn render(&self) {
        let id = self.row().await;
        self.renderer
            .render(
                &self.scope(),
                id,
                false,
                Box::pin(std::future::pending()),
                false,
            )
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn one_file_and_content_is_decoded_once() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;

    f.ask(&file).await;
    f.ask(&file).await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'running'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    f.ask(&file).await;

    let jobs: i64 = f
        .value("SELECT count(*) FROM core.jobs WHERE queue = 'thumbnails'")
        .await;
    assert_eq!(jobs, 1);
}

#[tokio::test]
async fn a_job_that_is_gone_is_queued_again() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    sqlx::query("DELETE FROM core.jobs")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    f.ask(&file).await;

    let jobs: i64 = f.value("SELECT count(*) FROM core.jobs").await;
    assert_eq!(jobs, 1);
}

#[tokio::test]
async fn a_finished_job_makes_the_preview_ready_and_forgets_who_asked() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    sqlx::query("UPDATE core.thumbnails SET requested_by = id")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    f.render().await;

    let Thumbnail::Ready {
        width,
        height,
        data,
        ..
    } = f.ask(&file).await
    else {
        panic!("not ready");
    };
    assert_eq!((width, height, &data[..]), (2, 1, PREVIEW));
    let asker: Option<Uuid> = f.value("SELECT requested_by FROM core.thumbnails").await;
    assert_eq!(asker, None);
}

#[tokio::test]
async fn the_first_page_is_the_preview() {
    // A few bytes before the header are common, and PDF readers accept them.
    for bytes in ["%PDF-1.7 a letter", "\u{feff}\n%PDF-1.4 a scan"] {
        let f = Fixture::new().await;
        let file = f.file(bytes).await;
        f.ask(&file).await;

        f.render().await;

        assert!(
            matches!(f.ask(&file).await, Thumbnail::Ready { .. }),
            "{bytes}"
        );
        assert_eq!(f.decoder.0.load(Ordering::SeqCst), 1, "{bytes}");
    }
}

#[tokio::test]
async fn a_broken_pdf_keeps_its_icon() {
    // One that cannot be drawn, and three whose program left something else than the page.
    for bytes in [
        "%PDF-1.7 broken",
        "%PDF-1.7 a link",
        "%PDF-1.7 a huge page",
        "%PDF-1.7 another format",
    ] {
        let f = Fixture::new().await;
        let file = f.file(bytes).await;
        f.ask(&file).await;
        let id = f.row().await;

        let made = f
            .renderer
            .render(
                &f.scope(),
                id,
                false,
                Box::pin(std::future::pending()),
                true,
            )
            .await;

        assert_eq!(made, Err("decode-failed"), "{bytes}");
        assert_eq!(f.ask(&file).await, Thumbnail::Unavailable, "{bytes}");
        assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0, "{bytes}");
    }
}

#[tokio::test]
async fn a_video_shows_a_frame() {
    for bytes in ["\0\0\0\x14ftypisom a film", "\0\0\0\x08wide an old film"] {
        let f = Fixture::new().await;
        let file = f.file(bytes).await;
        f.ask(&file).await;

        f.render().await;

        assert!(
            matches!(f.ask(&file).await, Thumbnail::Ready { .. }),
            "{bytes}"
        );
        assert_eq!(*f.decoder.2.lock().unwrap(), bytes.as_bytes());
    }
}

#[test]
fn a_container_is_known_by_its_first_bytes() {
    for (head, container) in [
        (&b"\0\0\0\x14ftypisom"[..], Some("mov")),
        (b"\0\0\0\x14ftypqt  ", Some("mov")),
        (b"\0\0\0\x01mdat", Some("mov")),
        (b"\x1a\x45\xdf\xa3", Some("matroska")),
        (b"\0\0\0\x18ftypheic", None),
        (b"\0\0\0\x18ftypavif", None),
        (b"#EXTM3U\nfile:///etc/hostname", None),
        (b"ftyp", None),
        (b"", None),
    ] {
        assert_eq!(video_container(head), container, "{head:?}");
    }
}

#[tokio::test]
async fn a_file_without_a_picture_track_keeps_its_icon() {
    let f = Fixture::new().await;
    let file = f.file("\0\0\0\x14ftypisom only sound").await;
    f.ask(&file).await;
    let id = f.row().await;

    let made = f
        .renderer
        .render(
            &f.scope(),
            id,
            false,
            Box::pin(std::future::pending()),
            true,
        )
        .await;

    assert_eq!(made, Err("decode-failed"));
    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_long_video_is_not_read_to_its_end() {
    let f = Fixture::new().await;
    let (head, tail) = (
        usize::try_from(VIDEO_HEAD).unwrap(),
        usize::try_from(VIDEO_TAIL).unwrap(),
    );
    let recording = format!(
        "\0\0\0\x14ftypisom{}{}{}",
        "b".repeat(head - 12),
        "m".repeat(5000),
        "e".repeat(tail)
    );
    let file = f.file(&recording).await;
    f.ask(&file).await;

    f.render().await;

    assert!(matches!(f.ask(&file).await, Thumbnail::Ready { .. }));
    let read = f.decoder.2.lock().unwrap().clone();
    // The same length, so that every place the film names is where it was.
    assert_eq!(read.len(), recording.len());
    assert!(
        read[..head] == recording.as_bytes()[..head],
        "the beginning"
    );
    assert!(read[head..head + 5000].iter().all(|byte| *byte == 0));
    assert!(
        read[head + 5000..] == recording.as_bytes()[head + 5000..],
        "the end"
    );
}

#[tokio::test]
async fn nothing_is_decoded_without_a_size_under_the_limit() {
    for bytes in ["GIF89a\x40\x01\x00\x01 too large", "no header at all"] {
        let f = Fixture::new().await;
        let file = f.file(bytes).await;
        f.ask(&file).await;

        f.render().await;

        assert_eq!(f.ask(&file).await, Thumbnail::Unavailable, "{bytes}");
        assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0, "{bytes}");
    }
}

#[tokio::test]
async fn a_file_that_dropped_the_content_gets_no_preview() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let id = f.row().await;
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    f.files.release(&mut tx, &file.0, None).await.unwrap();
    tx.commit().await.unwrap();

    f.renderer
        .render(
            &f.scope(),
            id,
            false,
            Box::pin(std::future::pending()),
            false,
        )
        .await
        .unwrap();

    let rows: i64 = f.value("SELECT count(*) FROM core.thumbnails").await;
    assert_eq!(rows, 0);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}

const JOBS: &str = "SELECT count(*) FROM core.jobs WHERE queue = 'thumbnails'";
const ROWS: &str = "SELECT count(*) FROM core.thumbnails";

#[tokio::test]
async fn a_job_nobody_waits_for_is_dropped() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    f.set("UPDATE core.thumbnails SET asked_at = now() - interval '16 seconds'")
        .await;

    f.render().await;

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn asking_for_10000_pictures_queues_at_most_200() {
    let f = Fixture::new().await;
    f.scroll(AccountId::new(), 205).await;

    assert_eq!(f.count(JOBS).await, 200);
    assert_eq!(f.count(ROWS).await, 200);
}

#[tokio::test]
async fn one_accounts_pending_previews_do_not_cap_another() {
    let f = Fixture::new().await;
    f.scroll(AccountId::new(), 200).await;

    f.scroll(AccountId::new(), 1).await;

    assert_eq!(f.count(JOBS).await, 201);
}

/// `count` files, each with other content.
async fn pictures(f: &Fixture, count: usize) -> Vec<(GlobalId, BlobHash)> {
    let mut files = Vec::new();
    for number in 0..count {
        files.push(f.file(&format!("{PICTURE} {number}")).await);
    }
    files
}

#[tokio::test]
async fn a_burst_queues_no_more_than_an_account_may_have() {
    let f = Fixture::new().await;
    let account = AccountId::from_uuid(Uuid::now_v7()).unwrap();
    let files = pictures(&f, 210).await;

    let asked = files.iter().map(|file| f.ask_as(account, file));
    futures_util::future::join_all(asked).await;

    assert!(f.count(JOBS).await <= 200);
    // Some may have been told to ask again before their turn came.
    for file in &files {
        f.ask_as(account, file).await;
    }
    assert_eq!(f.count(JOBS).await, 200);
}

#[tokio::test]
async fn a_burst_of_guests_queues_no_more_than_guests_may_have() {
    let f = Fixture::new().await;
    let files = pictures(&f, 40).await;

    let asked = files
        .iter()
        .map(|file| f.answer_guest_at(file, ThumbnailSize::Small));
    futures_util::future::join_all(asked).await;

    assert!(f.count(JOBS).await <= 30);
    for file in &files {
        f.answer_guest_at(file, ThumbnailSize::Small).await.unwrap();
    }
    assert_eq!(f.count(JOBS).await, 30);
}

#[tokio::test]
async fn while_another_request_queues_one_is_told_to_ask_again() {
    let f = Fixture::new().await;
    let (made, new) = (
        f.file(PICTURE).await,
        f.file(&format!("{PICTURE} new")).await,
    );
    f.ask(&made).await;
    f.render().await;
    let mut thumbnails = ModuleThumbnails::new(f.store.clone(), "files", Arc::new(NoAuthz));
    thumbnails.queueing = Arc::default();
    let _another = Arc::clone(&thumbnails.queueing).lock_owned().await;
    let ask = async |(file, hash): &(GlobalId, BlobHash)| {
        let scope = f.scope();
        let answer = thumbnails.request(&scope, file, hash, "image/gif");
        tokio::time::timeout(Duration::from_secs(30), answer)
            .await
            .unwrap()
            .unwrap()
    };

    assert!(matches!(ask(&made).await, Thumbnail::Ready { .. }));
    assert_eq!(ask(&new).await, Thumbnail::Pending);
    assert_eq!(f.count("SELECT count(*) FROM core.thumbnails").await, 1);
}

#[tokio::test]
async fn waiting_guests_do_not_hold_up_a_member() {
    let f = Fixture::new().await;
    for picture in 0..51 {
        let file = f.file(photo(picture)).await;
        // The one over the limit hears the same as the others.
        assert_eq!(f.ask_as_guest(&file).await, Thumbnail::Pending);
    }
    assert_eq!(f.count(JOBS).await, 50);
    assert_eq!(f.next_job().await.0, RENDER_GUEST_JOB);

    f.scroll(AccountId::new(), 1).await;

    assert_eq!(f.count(JOBS).await, 51);
    assert_eq!(f.next_job().await.0, RENDER_JOB);
    assert_eq!(f.next_job().await.0, RENDER_GUEST_JOB);
}

#[tokio::test]
async fn small_pictures_for_guests_leave_room_for_opened_photos() {
    let f = Fixture::new().await;
    for picture in 0..31 {
        let file = f.file(photo(picture)).await;
        let answer = f.answer_guest_at(&file, ThumbnailSize::Small).await;
        assert_eq!(answer.unwrap(), Thumbnail::Pending);
    }
    assert_eq!(f.count(JOBS).await, 30);

    for picture in 100..121 {
        let file = f.file(photo(picture)).await;
        assert_eq!(f.ask_as_guest(&file).await, Thumbnail::Pending);
    }
    assert_eq!(f.count(JOBS).await, 50);

    // The line of the members is not shorter for it.
    f.scroll(AccountId::new(), 200).await;
    assert_eq!(f.count(JOBS).await, 250);
    assert_eq!(f.next_job().await.0, RENDER_JOB);
}

#[tokio::test]
async fn a_member_takes_over_a_picture_that_waits_for_a_guest() {
    let f = Fixture::new().await;
    let mut files = Vec::new();
    for picture in 0..4 {
        files.push(f.file(photo(picture)).await);
        f.ask_as_guest(&files[picture]).await;
    }
    let (_, running) = f.next_job().await;
    let member = AccountId::new();

    // The last in the line, twice, and the one that is being made.
    for file in [&files[3], &files[3], &files[0]] {
        assert_eq!(f.ask_large_as(member, file).await, Thumbnail::Pending);
    }

    assert_eq!(f.count(JOBS).await, 4);
    let (kind, next) = f.next_job().await;
    assert_eq!(kind, RENDER_JOB);
    let of_member: Uuid = f
        .value("SELECT id FROM core.thumbnails WHERE requested_by IS NOT NULL")
        .await;
    assert_eq!(next, of_member);
    assert_ne!(next, running);
    for _ in 0..2 {
        assert_eq!(f.next_job().await.0, RENDER_GUEST_JOB);
    }
}

/// [`PHOTO`] with other brands in its `ftyp`.
fn renamed(brands: &[u8]) -> Vec<u8> {
    let mut file = PHOTO.to_vec();
    file[8..8 + brands.len()].copy_from_slice(brands);
    file
}

/// Files that are stored as HEIC and are something else: a PDF, videos, files that name a
/// brand of a photo and one of a video, and one that is a photo and a PDF.
fn not_photos() -> Vec<Vec<u8>> {
    let mut pdf_too = PHOTO.to_vec();
    pdf_too.extend_from_slice(b"%PDF-1.7");
    vec![
        b"%PDF-1.7 a page".to_vec(),
        b"\0\0\0\x14ftypisom a film".to_vec(),
        b"\x1a\x45\xdf\xa3 another film".to_vec(),
        renamed(b"heic\0\0\0\0mif1isom"),
        renamed(b"isom\0\0\0\0mif1heic"),
        renamed(b"avif\0\0\0\0mif1miaf"),
        pdf_too,
        PICTURE.into(),
        // It names the brand of a photo and holds none.
        b"\0\0\0\x14ftypheic\0\0\0\0heic".to_vec(),
        Vec::new(),
    ]
}

#[tokio::test]
async fn a_guest_gets_no_picture_of_a_file_that_is_only_called_a_photo() {
    let f = Fixture::new().await;
    for bytes in not_photos() {
        let file = f.file(&bytes).await;
        let answer = f.answer_guest(&file).await;
        assert!(matches!(answer, Err(BlobError::NotFound)), "{bytes:?}");
    }

    assert_eq!(f.count("SELECT count(*) FROM core.thumbnails").await, 0);
    assert_eq!(f.count("SELECT count(*) FROM core.jobs").await, 0);
}

#[tokio::test]
async fn a_guest_gets_no_picture_that_a_member_had_made_of_such_a_file() {
    let mut f = Fixture::new().await;
    f.renderer.max_pixels = 1000;
    let member = AccountId::new();
    // Not the last two, of which nobody gets a picture.
    let made = not_photos().len() - 2;
    for bytes in &not_photos()[..made] {
        let file = f.file(bytes).await;
        f.ask_large_as(member, &file).await;
        f.render_waiting().await;
        let answer = f.ask_large_as(member, &file).await;
        assert!(matches!(answer, Thumbnail::Ready { .. }), "{bytes:?}");

        let answer = f.answer_guest(&file).await;

        assert!(matches!(answer, Err(BlobError::NotFound)), "{bytes:?}");
        let answer = f.ask_large_as(member, &file).await;
        assert!(matches!(answer, Thumbnail::Ready { .. }), "{bytes:?}");
    }
}

#[tokio::test]
async fn a_job_for_a_guest_starts_no_program_for_such_a_file() {
    let mut f = Fixture::new().await;
    f.renderer.max_pixels = 1000;
    let member = AccountId::new();
    for bytes in not_photos() {
        let file = f.file(&bytes).await;
        f.ask_large_as(member, &file).await;
        let id = f.row().await;

        let never = Box::pin(std::future::pending());
        let ended = f.renderer.render(&f.scope(), id, true, never, true).await;

        assert_eq!(ended, Ok(()), "{bytes:?}");
        // Nothing is remembered: the next look of a member starts over.
        assert_eq!(f.count("SELECT count(*) FROM core.thumbnails").await, 0);
    }
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
    assert_eq!(f.decoder.3.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_guest_gets_the_picture_of_a_photo() {
    let mut f = Fixture::new().await;
    f.renderer.max_pixels = 1000;
    let file = f.file(PHOTO).await;
    assert_eq!(f.ask_as_guest(&file).await, Thumbnail::Pending);
    let id = f.row().await;

    let never = Box::pin(std::future::pending());
    let made = f.renderer.render(&f.scope(), id, true, never, false).await;

    assert_eq!(made, Ok(()));
    assert_eq!(picture(f.ask_as_guest(&file).await).1, wider(PREVIEW));
}

/// A photo of a phone with so much before the picture that its size comes after the part the
/// service looks at.
fn long_header() -> Vec<u8> {
    let photo = include_bytes!("../../testdata/gps.jpg");
    let mut file = photo[..2].to_vec();
    for _ in 0..2 {
        file.extend([0xff, 0xe5, 0xff, 0xff]);
        file.resize(file.len() + 0xfffd, 0);
    }
    file.extend(&photo[2..]);
    file
}

/// What a guest sees small in a list: the kinds of pictures a browser or a phone makes.
fn small_pictures() -> Vec<Vec<u8>> {
    vec![
        include_bytes!("../../testdata/gps.jpg").to_vec(),
        include_bytes!("../../testdata/sharp.png").to_vec(),
        include_bytes!("../../testdata/gps.avif").to_vec(),
        PREVIEW.to_vec(),
        PICTURE.into(),
        PHOTO.to_vec(),
        long_header(),
    ]
}

#[tokio::test]
async fn a_guest_gets_the_small_picture_of_any_photo() {
    let mut f = Fixture::new().await;
    f.renderer.max_pixels = 100_000_000;
    for (at, bytes) in small_pictures().iter().enumerate() {
        let file = f.file(bytes).await;
        let pending = f.answer_guest_at(&file, ThumbnailSize::Small).await;
        assert_eq!(pending.unwrap(), Thumbnail::Pending, "{at}");

        f.render_waiting_for(true).await;

        let made = f.answer_guest_at(&file, ThumbnailSize::Small).await;
        // What is stored of it says nothing about the place.
        assert_eq!(&picture(made.unwrap()).1[..], PREVIEW, "{at}");
    }
}

#[tokio::test]
async fn a_guest_gets_no_small_picture_of_anything_else() {
    let mut f = Fixture::new().await;
    f.renderer.max_pixels = 1000;
    let member = AccountId::new();
    let mut page_too = b"GIF89a\x04\x00\x03\x00".to_vec();
    page_too.extend_from_slice(b"%PDF-1.7");
    let others = [
        b"%PDF-1.7 a page".to_vec(),
        b"\0\0\0\x14ftypisom a film".to_vec(),
        b"\x1a\x45\xdf\xa3 another film".to_vec(),
        renamed(b"heic\0\0\0\0mif1isom"),
        renamed(b"isom\0\0\0\0mif1heic"),
        page_too,
        b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
        b"BM a bitmap".to_vec(),
        Vec::new(),
    ];
    for bytes in others {
        let file = f.file(&bytes).await;
        // Also once a member has looked at it.
        for looked in [false, true] {
            if looked {
                f.ask_large_as(member, &file).await;
                f.render_waiting().await;
            }
            let answer = f.answer_guest_at(&file, ThumbnailSize::Small).await;
            assert!(matches!(answer, Err(BlobError::NotFound)), "{bytes:?}");
        }
    }
    assert_eq!(
        f.count("SELECT count(*) FROM core.thumbnails WHERE size = 512")
            .await,
        0
    );
}

/// A picture over the limit of pixels is refused to a guest as it is to a member, without a
/// decoder.
#[tokio::test]
async fn a_guest_gets_no_small_picture_over_the_limit() {
    let mut f = Fixture::new().await;
    f.renderer.max_pixels = 10;
    let file = f.file(PICTURE).await;
    let asked = f.answer_guest_at(&file, ThumbnailSize::Small).await;
    assert_eq!(asked.unwrap(), Thumbnail::Pending);

    f.render_waiting_for(true).await;

    let answer = f.answer_guest_at(&file, ThumbnailSize::Small).await;
    assert_eq!(answer.unwrap(), Thumbnail::Unavailable);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}

#[test]
fn photos_of_other_programs_are_for_guests() {
    for photo in [
        PHOTO,
        include_bytes!("../../testdata/tiles.heic"),
        include_bytes!("../../../stube-image-size/testdata/no-exif-size.heic"),
    ] {
        assert!(is_for_guests(photo, ThumbnailSize::Large));
        // The answer to the visitor's request, from less of the file, is the same.
        let long = [photo, &vec![0; GUEST_HEADER]].concat();
        assert!(is_for_guests(&long, ThumbnailSize::Large));
    }
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, vips and the sandbox launcher; run with --ignored"]
async fn real_guest_pictures_say_nothing_about_the_place() {
    let mut f = Fixture::new().await;
    f.renderer.decode = Arc::new(Vips(DecoderSettings::default()));
    f.renderer.max_pixels = 1000;
    let file = f.file(PHOTO).await;
    assert_eq!(f.ask_as_guest(&file).await, Thumbnail::Pending);

    f.render().await;

    let (width, data) = picture(f.ask_as_guest(&file).await);
    assert_eq!(width, 40);
    assert!(says_where(PHOTO) && !says_where(&data));
    for chunk in [&b"EXIF"[..], b"XMP "] {
        assert!(!data.windows(4).any(|window| window == chunk), "{chunk:?}");
    }
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, vips and the sandbox launcher; run with --ignored"]
async fn real_small_guest_pictures_say_nothing_about_the_place() {
    let mut f = Fixture::new().await;
    f.renderer.decode = Arc::new(Vips(DecoderSettings::default()));
    f.renderer.max_pixels = 100_000_000;
    for original in [
        &include_bytes!("../../testdata/gps.jpg")[..],
        include_bytes!("../../testdata/gps.avif"),
        PHOTO,
    ] {
        let file = f.file(original).await;
        let asked = f.answer_guest_at(&file, ThumbnailSize::Small).await;
        assert_eq!(asked.unwrap(), Thumbnail::Pending);

        f.render_waiting_for(true).await;

        let made = f.answer_guest_at(&file, ThumbnailSize::Small).await;
        let (_, data) = picture(made.unwrap());
        assert!(says_where(original) && !says_where(&data));
        for chunk in [&b"EXIF"[..], b"XMP "] {
            assert!(!data.windows(4).any(|window| window == chunk), "{chunk:?}");
        }
    }
}

#[tokio::test]
async fn a_picture_over_the_limit_is_remembered_until_the_recipe_changes() {
    let mut f = Fixture::new().await;
    let file = f.file("GIF89a\x40\x01\x00\x01 too large").await;
    f.ask(&file).await;
    f.render().await;

    f.renderer.forget_outdated().await.unwrap();
    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);

    f.renderer.max_pixels = 1_000_000;
    f.renderer.forget_outdated().await.unwrap();
    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
}

#[tokio::test]
async fn a_timeout_is_tried_again_after_a_day() {
    let f = Fixture::new().await;
    f.decoder.1.store(true, Ordering::SeqCst);
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let id = f.row().await;
    let scope = f.scope();
    let attempt = |last| {
        f.renderer
            .render(&scope, id, false, Box::pin(std::future::pending()), last)
    };

    assert!(attempt(false).await.is_err());
    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    assert!(attempt(true).await.is_err());
    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    let hours: i64 = f
        .value("SELECT round(extract(epoch FROM retry_at - now()) / 3600)::bigint FROM core.thumbnails")
        .await;
    assert_eq!(hours, 24);

    // The runner gives the job up after its last attempt.
    f.set("UPDATE core.jobs SET state = 'dead'").await;
    f.set("UPDATE core.thumbnails SET retry_at = now()").await;
    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    assert_eq!(f.count(JOBS).await, 2);
}

#[tokio::test]
async fn storage_that_was_away_is_not_remembered_as_a_failed_preview() {
    let f = Fixture::on_disk().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let id = f.row().await;
    let scope = f.scope();

    f.unmount();
    for last in [false, false, true] {
        let made = f
            .renderer
            .render(&scope, id, false, Box::pin(std::future::pending()), last)
            .await;
        assert_eq!(made, Err("source-unavailable"));
    }
    // The runner gives the job up after its last attempt.
    f.set("UPDATE core.jobs SET state = 'dead'").await;
    f.mount();

    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    f.render().await;
    assert!(matches!(f.ask(&file).await, Thumbnail::Ready { .. }));
}

#[tokio::test]
async fn a_job_for_a_guest_leaves_nothing_behind_while_storage_is_away() {
    let mut f = Fixture::on_disk().await;
    f.renderer.max_pixels = 1000;
    let member = AccountId::new();
    // One picture a guest may have, and one that only a member may have asked for.
    for (bytes, allowed) in [(PHOTO.to_vec(), true), (not_photos().remove(0), false)] {
        let file = f.file(&bytes).await;
        f.ask_large_as(member, &file).await;
        let id = f.row().await;
        let attempt = async |last| {
            let never = Box::pin(std::future::pending());
            f.renderer.render(&f.scope(), id, true, never, last).await
        };

        f.unmount();
        assert_eq!(attempt(false).await, Err("source-unavailable"));
        f.mount();
        if !allowed {
            // The next try reads the file, refuses it and starts no program.
            assert_eq!(attempt(false).await, Ok(()));
            assert_eq!(f.count(ROWS).await, 0);
            continue;
        }
        f.unmount();
        assert_eq!(attempt(true).await, Err("source-unavailable"));
        f.mount();
        assert_eq!(f.count(ROWS).await, 0);
    }
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
    assert_eq!(f.decoder.3.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_lost_file_that_a_guest_asked_for_is_remembered() {
    let f = Fixture::on_disk().await;
    let file = f.file(PHOTO).await;
    assert_eq!(f.ask_as_guest(&file).await, Thumbnail::Pending);
    let id = f.row().await;
    let content = object_key(f.home, &file.1);
    std::fs::remove_file(f.staging.path().join("blobs").join(content.as_ref())).unwrap();

    let never = Box::pin(std::future::pending());
    let ended = f.renderer.render(&f.scope(), id, true, never, false).await;

    assert_eq!(ended, Ok(()));
    assert_eq!(
        f.ask_large_as(AccountId::new(), &file).await,
        Thumbnail::Unavailable
    );
}

#[tokio::test]
async fn a_lost_file_has_no_preview_and_is_not_tried_again_when_looked_at() {
    let f = Fixture::on_disk().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    // The storage is there, and carries its marker, but this file's content is gone.
    let content = object_key(f.home, &file.1);
    std::fs::remove_file(f.staging.path().join("blobs").join(content.as_ref())).unwrap();

    f.render().await;
    f.set("UPDATE core.jobs SET state = 'succeeded'").await;

    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.count(JOBS).await, 1);
    let remembered: bool = f
        .value("SELECT retry_at > now() + interval '23 hours' FROM core.thumbnails")
        .await;
    assert!(remembered);
}

#[tokio::test]
async fn a_finished_preview_is_kept_while_storage_is_away() {
    let f = Fixture::on_disk().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    f.render().await;

    f.unmount();
    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    f.mount();

    assert!(matches!(f.ask(&file).await, Thumbnail::Ready { .. }));
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_ready_preview_that_is_gone_is_made_again() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    f.render().await;
    // The row points at bytes nothing holds, as after losing the reference.
    f.set("UPDATE core.thumbnails SET thumb_hash = source_hash")
        .await;
    f.set("DELETE FROM core.jobs").await;

    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    f.render().await;

    assert!(matches!(f.ask(&file).await, Thumbnail::Ready { .. }));
}

#[tokio::test]
async fn a_full_disk_starts_nothing() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.free.store(0, Ordering::SeqCst);

    let refused = ModuleThumbnails::new(f.store.clone(), "files", Arc::new(NoAuthz))
        .request(&f.scope(), &file.0, &file.1, "image/gif")
        .await;
    assert!(matches!(
        refused,
        Err(BlobError::InsufficientStorage { .. })
    ));
    assert_eq!(f.count(ROWS).await, 0);

    // Queued while there was room, run when there is none.
    f.free.store(1 << 40, Ordering::SeqCst);
    f.ask(&file).await;
    f.free.store(0, Ordering::SeqCst);
    f.render().await;

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_deleted_account_is_forgotten_by_its_pending_previews() {
    let f = Fixture::new().await;
    let account = AccountId::new();
    f.scroll(account, 1).await;
    assert_eq!(
        f.count("SELECT count(requested_by) FROM core.thumbnails")
            .await,
        1
    );

    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    crate::accounts::forget(&mut tx, account.uuid())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        f.count("SELECT count(requested_by) FROM core.thumbnails")
            .await,
        0
    );
}

#[tokio::test]
async fn a_leftover_directory_does_not_cost_an_attempt() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    // What a server killed in the middle of decoding leaves behind.
    let left = f
        .renderer
        .scratch
        .dir()
        .join(f.row().await.simple().to_string());
    std::fs::create_dir_all(left.join("out")).unwrap();

    f.render().await;

    assert!(matches!(f.ask(&file).await, Thumbnail::Ready { .. }));
}

/// A scratch directory with room for 10 bytes.
struct Small(TempScratch);

impl Scratch for Small {
    fn dir(&self) -> &Path {
        self.0.dir()
    }

    fn create<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>> {
        self.0.create(rel)
    }

    fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>> {
        self.0.remove(rel)
    }

    fn usage(&self) -> ScratchUsage {
        ScratchUsage::new(0, 10)
    }
}

/// A scratch directory nothing can be written to.
struct Broken(TempScratch);

impl Scratch for Broken {
    fn dir(&self) -> &Path {
        self.0.dir()
    }

    fn create<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>> {
        Box::pin(async { Err(std::io::Error::other("read-only").into()) })
    }

    fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>> {
        self.0.remove(rel)
    }

    fn usage(&self) -> ScratchUsage {
        self.0.usage()
    }
}

#[tokio::test]
async fn a_fault_of_the_scratch_space_is_remembered_for_a_day() {
    let mut f = Fixture::new().await;
    f.renderer.scratch = Arc::new(Broken(TempScratch::new()));
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    let id = f.row().await;

    let made = f
        .renderer
        .render(
            &f.scope(),
            id,
            false,
            Box::pin(std::future::pending()),
            true,
        )
        .await;

    assert_eq!(made, Err("scratch"));
    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
}

#[tokio::test]
async fn a_source_over_the_scratch_quota_is_remembered_as_too_large() {
    let mut f = Fixture::new().await;
    f.renderer.scratch = Arc::new(Small(TempScratch::new()));
    let file = f.file(PICTURE).await;
    f.ask(&file).await;

    f.render().await;

    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
    let remembered: i64 = f
        .count(
            "SELECT count(*) FROM core.thumbnails WHERE failure = 'too-large' AND retry_at IS NULL",
        )
        .await;
    assert_eq!(remembered, 1);
}

#[tokio::test]
async fn a_job_that_died_is_not_queued_again_for_a_day() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask(&file).await;
    // As after a picture that took the server down on every attempt.
    f.set("UPDATE core.jobs SET state = 'dead'").await;

    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.count(JOBS).await, 1);

    f.set("UPDATE core.thumbnails SET retry_at = now()").await;
    assert_eq!(f.ask(&file).await, Thumbnail::Pending);
    assert_eq!(f.count(JOBS).await, 2);
}

/// How many references the core holds, one for each preview.
const PREVIEWS: &str = "SELECT count(*) FROM core.blob_refs WHERE owner_module = 'core'";
/// How many previews' images nothing holds any more.
const DROPPED: &str = "SELECT count(*) FROM core.blobs \
    WHERE media_type = 'image/webp' AND unreferenced_since IS NOT NULL";

impl Fixture {
    /// A file with a ready preview.
    async fn previewed(&self, bytes: &str) -> (GlobalId, BlobHash) {
        let file = self.file(bytes).await;
        self.ask(&file).await;
        let row: Uuid = sqlx::query_scalar("SELECT id FROM core.thumbnails WHERE owner_id = $1")
            .bind(file.0.uuid())
            .fetch_one(self.store.begin(&self.scope()).await.unwrap().conn())
            .await
            .unwrap();
        self.renderer
            .render(
                &self.scope(),
                row,
                false,
                Box::pin(std::future::pending()),
                false,
            )
            .await
            .unwrap();
        file
    }

    async fn release(&self, file: &GlobalId, hash: Option<&BlobHash>) {
        let mut tx = self.store.begin(&self.scope()).await.unwrap();
        self.files.release(&mut tx, file, hash).await.unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn deleting_an_identical_file_keeps_the_others_preview() {
    let f = Fixture::new().await;
    let gone = f.previewed(PICTURE).await;
    let kept = f.previewed(PICTURE).await;

    f.release(&gone.0, None).await;

    assert_eq!(f.count(ROWS).await, 1);
    assert_eq!(f.count(PREVIEWS).await, 1);
    // Both previews were the same bytes, which the other file still holds.
    assert_eq!(f.count(DROPPED).await, 0);
    assert!(matches!(f.ask(&kept).await, Thumbnail::Ready { .. }));

    f.release(&kept.0, None).await;

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.count(PREVIEWS).await, 0);
    assert_eq!(f.count(DROPPED).await, 1);
}

#[tokio::test]
async fn new_content_removes_the_old_preview() {
    let f = Fixture::new().await;
    let (file, old) = f.previewed(PICTURE).await;
    // As Files does when a file gets new content.
    f.write(&file, "GIF89a\x04\x00\x03\x00 another").await;

    f.release(&file, Some(&old)).await;

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.count(PREVIEWS).await, 0);
    assert_eq!(f.count(DROPPED).await, 1);
}

#[tokio::test]
async fn purging_files_removes_every_preview() {
    let f = Fixture::new().await;
    f.previewed(PICTURE).await;
    f.previewed("GIF89a\x04\x00\x03\x00 another").await;
    let handle = BlobsApiHandle::default();
    handle.set(f.store.clone());

    let later = time::OffsetDateTime::now_utc() + time::Duration::minutes(1);
    handle
        .release_module_batch(&f.scope(), "files", later)
        .await
        .unwrap();

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.count(PREVIEWS).await, 0);
    assert_eq!(f.count(DROPPED).await, 1);
}

#[tokio::test]
async fn a_household_purge_leaves_no_previews() {
    let f = Fixture::new().await;
    f.previewed(PICTURE).await;
    f.ask(&f.file("GIF89a\x04\x00\x03\x00 waiting").await).await;

    // Nothing purges a household yet; whatever does removes its references.
    let mut tx = f.store.instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.blob_refs WHERE household_id = $1 AND owner_module = 'files'")
        .bind(f.home)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.count(PREVIEWS).await, 0);
    assert_eq!(f.count(DROPPED).await, 1);
}

#[tokio::test]
async fn a_render_that_finishes_after_the_removal_leaves_nothing() {
    let f = Fixture::new().await;
    let (file, hash) = f.file(PICTURE).await;
    f.ask(&(file.clone(), hash)).await;
    let id = f.row().await;

    f.release(&file, None).await;
    f.renderer
        .keep(&f.scope(), id, &file, &hash, (PREVIEW.to_vec(), 2, 1))
        .await
        .unwrap();

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.count(PREVIEWS).await, 0);
}

#[tokio::test]
async fn two_removals_at_once_still_drop_the_image_they_shared() {
    let f = Fixture::new().await;
    // Different pictures, so no lock on the source serialises the two, and one preview.
    let one = f.previewed(PICTURE).await;
    let other = f.previewed("GIF89a\x04\x00\x03\x00 another").await;

    let mut first = f.store.begin(&f.scope()).await.unwrap();
    f.files.release(&mut first, &one.0, None).await.unwrap();
    let second = async { f.release(&other.0, None).await };
    let commit = async {
        // Long enough for the second removal to reach the shared image.
        tokio::time::sleep(Duration::from_millis(500)).await;
        first.commit().await.unwrap();
    };
    tokio::join!(second, commit);

    assert_eq!(f.count(PREVIEWS).await, 0);
    assert_eq!(f.count(DROPPED).await, 1);
}

impl Fixture {
    /// The grant the host gives module `files` for reading `file`.
    fn grant(&self, (file, hash): &(GlobalId, BlobHash)) -> ContentGrant {
        ContentGrant::mint(self.home, "files", file.clone(), *hash)
    }

    async fn offer(&self, grant: &ContentGrant, image: &[u8]) -> Result<(), BlobError> {
        self.thumbnails()
            .offer(&self.scope(), grant, image.to_vec().into())
            .await
    }
}

#[tokio::test]
async fn an_offered_preview_is_ready_without_decoding_and_without_metadata() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;

    f.offer(&f.grant(&file), WRITTEN).await.unwrap();

    let Thumbnail::Ready {
        width,
        height,
        data,
        ..
    } = f.ask(&file).await
    else {
        panic!("not ready");
    };
    assert_eq!((width, height, &data[..]), (2, 1, PREVIEW));
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
    assert_eq!(f.count(JOBS).await, 0);
}

#[tokio::test]
async fn an_offer_never_replaces_a_preview() {
    let f = Fixture::new().await;
    let ready = f.previewed(PICTURE).await;
    let waiting = f.file("GIF89a\x04\x00\x03\x00 another").await;
    f.ask(&waiting).await;
    let other = [&PREVIEW[..PREVIEW.len() - 6], b"other!"].concat();

    f.offer(&f.grant(&ready), &other).await.unwrap();
    f.offer(&f.grant(&waiting), &other).await.unwrap();

    let Thumbnail::Ready { data, .. } = f.ask(&ready).await else {
        panic!("not ready");
    };
    assert_eq!(&data[..], PREVIEW);
    assert_eq!(f.ask(&waiting).await, Thumbnail::Pending);
    assert_eq!(f.count(PREVIEWS).await, 1);
}

#[tokio::test]
async fn an_offer_reaches_only_its_own_file() {
    let f = Fixture::new().await;
    let offered = f.file(PICTURE).await;
    let same = f.file(PICTURE).await;

    f.offer(&f.grant(&offered), PREVIEW).await.unwrap();

    assert_eq!(f.ask(&same).await, Thumbnail::Pending);
}

#[tokio::test]
async fn an_offer_needs_a_grant_of_this_module_and_household_for_content_still_there() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    let another_module = ContentGrant::mint(f.home, "photos", file.0.clone(), file.1);
    let another_home = ContentGrant::mint(HouseholdId::new(), "files", file.0.clone(), file.1);

    assert_eq!(
        f.offer(&another_module, PREVIEW).await,
        Err(BlobError::ForeignOwner)
    );
    assert_eq!(
        f.offer(&another_home, PREVIEW).await,
        Err(BlobError::NotFound)
    );
    let member = Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_household_id(f.home)
        .with_account_id(AccountId::new());
    let asked = ModuleThumbnails::new(f.store.clone(), "files", Arc::new(NoAuthz))
        .offer(
            &TxScope::from_principal(&member).unwrap(),
            &f.grant(&file),
            PREVIEW.to_vec().into(),
        )
        .await;
    assert_eq!(asked, Err(BlobError::NotFound));
    // Content that left meanwhile is skipped, not an error.
    f.release(&file.0, None).await;
    f.offer(&f.grant(&file), PREVIEW).await.unwrap();
    assert_eq!(f.count(ROWS).await, 0);
}

#[tokio::test]
async fn only_a_small_webp_is_kept() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    let grant = f.grant(&file);
    // The canvas width, one less than stated: 513.
    let mut wide = PREVIEW.to_vec();
    wide[24..26].copy_from_slice(&512_u16.to_le_bytes());

    for image in [PICTURE.as_bytes(), &wide, &vec![0; (1 << 20) + 1]] {
        f.offer(&grant, image).await.unwrap();
    }

    assert_eq!(f.count(ROWS).await, 0);
}

#[tokio::test]
async fn an_offer_on_a_full_disk_is_skipped() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.free.store(0, Ordering::SeqCst);

    f.offer(&f.grant(&file), PREVIEW).await.unwrap();

    assert_eq!(f.count(ROWS).await, 0);
}

#[tokio::test]
async fn an_offer_leaves_a_failed_row_as_it_is() {
    let f = Fixture::new().await;
    let file = f.file("GIF89a\x40\x01\x00\x01 too large").await;
    f.ask(&file).await;
    f.render().await;

    f.offer(&f.grant(&file), PREVIEW).await.unwrap();

    assert_eq!(f.ask(&file).await, Thumbnail::Unavailable);
    assert_eq!(f.count(PREVIEWS).await, 0);
}

impl Fixture {
    async fn ask_large(&self, (file, hash): &(GlobalId, BlobHash)) -> Thumbnail {
        self.thumbnails()
            .request_sized(&self.scope(), file, hash, "image/gif", ThumbnailSize::Large)
            .await
            .unwrap()
    }

    /// Makes the one preview that waits.
    async fn render_waiting(&self) {
        self.render_waiting_for(false).await;
    }

    async fn render_waiting_for(&self, guest: bool) {
        let id = self
            .value("SELECT id FROM core.thumbnails WHERE state = 'pending'")
            .await;
        self.renderer
            .render(
                &self.scope(),
                id,
                guest,
                Box::pin(std::future::pending()),
                false,
            )
            .await
            .unwrap();
    }
}

fn picture(thumbnail: Thumbnail) -> (u32, bytes::Bytes) {
    let Thumbnail::Ready { width, data, .. } = thumbnail else {
        panic!("not ready: {thumbnail:?}");
    };
    (width, data)
}

#[tokio::test]
async fn a_large_preview_is_separate_from_the_small_one() {
    let f = Fixture::new().await;
    let file = f.previewed(PICTURE).await;

    // The small one says nothing about the large one, and each is made once.
    assert_eq!(f.ask_large(&file).await, Thumbnail::Pending);
    assert_eq!(f.ask_large(&file).await, Thumbnail::Pending);
    assert_eq!(f.count("SELECT count(*) FROM core.jobs").await, 2);
    f.render_waiting().await;

    assert_eq!(picture(f.ask_large(&file).await).0, 3);
    assert_eq!(picture(f.ask(&file).await).0, 2);
    assert_eq!(f.count(ROWS).await, 2);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_large_preview_has_no_metadata() {
    let f = Fixture::new().await;
    let file = f.file(PICTURE).await;
    f.ask_large(&file).await;

    f.render_waiting().await;

    let (width, data) = picture(f.ask_large(&file).await);
    assert_eq!((width, &data[..]), (3, &wider(PREVIEW)[..]));
}

#[tokio::test]
async fn new_content_removes_both_sizes() {
    // A picture smaller than either size has the same bytes in both.
    for (source, images) in [(PICTURE, 2), ("GIF89a\x04\x00\x03\x00 tiny", 1)] {
        let f = Fixture::new().await;
        let file = f.previewed(source).await;
        f.ask_large(&file).await;
        f.render_waiting().await;
        assert_eq!((f.count(ROWS).await, f.count(PREVIEWS).await), (2, 2));
        f.write(&file.0, "GIF89a\x04\x00\x03\x00 another").await;

        f.release(&file.0, Some(&file.1)).await;

        assert_eq!((f.count(ROWS).await, f.count(PREVIEWS).await), (0, 0));
        assert_eq!(f.count(DROPPED).await, images, "{source}");
    }
}

#[tokio::test]
async fn a_preview_larger_than_asked_is_not_kept() {
    for size in [ThumbnailSize::Small, ThumbnailSize::Large] {
        let f = Fixture::new().await;
        let file = f.file("GIF89a\x04\x00\x03\x00 too wide").await;
        match size {
            ThumbnailSize::Small => f.ask(&file).await,
            _ => f.ask_large(&file).await,
        };
        let id = f.row().await;

        let made = f
            .renderer
            .render(
                &f.scope(),
                id,
                false,
                Box::pin(std::future::pending()),
                false,
            )
            .await;

        assert_eq!(made, Err("decode-failed"), "{size:?}");
        assert_eq!(f.count(PREVIEWS).await, 0);
    }
}

#[tokio::test]
async fn a_size_of_a_later_version_is_not_made() {
    let f = Fixture::new().await;
    f.ask(&f.file(PICTURE).await).await;
    f.set("UPDATE core.thumbnails SET size = 4096").await;

    f.render().await;

    assert_eq!(f.count(ROWS).await, 0);
    assert_eq!(f.decoder.0.load(Ordering::SeqCst), 0);
}

/// Rows that share their job with another.
const SHARED: &str = "SELECT count(job_id) - count(DISTINCT job_id) FROM core.thumbnails";

#[tokio::test]
async fn a_picture_on_screen_is_made_before_those_scrolled_past() {
    let f = Fixture::new().await;
    let queued = f.queued_for_guest(4).await;
    f.on_screen(&queued).await;
    f.asked_ago(queued[0].0, 6).await;
    f.asked_ago(queued[1].0, 6).await;

    // Those on screen in their own order, then the others.
    for (expected, _) in [&queued[2], &queued[3]] {
        assert_eq!(f.next_turn().await.0, *expected);
    }
    assert_eq!(f.count(SHARED).await, 0);
    let mut left = vec![f.next_turn().await.0, f.next_turn().await.0];
    left.sort();
    assert_eq!(left, [queued[0].0, queued[1].0]);
    assert_eq!(f.count(ROWS).await, 4);
}

#[tokio::test]
async fn a_picture_asked_again_after_seconds_is_still_made() {
    let f = Fixture::new().await;
    let queued = f.queued_for_guest(3).await;
    let (slow, file) = &queued[0];
    f.on_screen(&queued).await;

    f.asked_ago(*slow, 8).await;
    assert_eq!(f.next_turn().await.0, queued[1].0);
    // Still on screen, and late to ask.
    f.answer_guest_at(file, ThumbnailSize::Small).await.unwrap();

    let mut next = vec![f.next_turn().await.0, f.next_turn().await.0];
    next.sort();
    assert_eq!(next, [*slow, queued[2].0]);
}

#[tokio::test]
async fn a_guests_turn_never_goes_to_a_member_or_the_other_way() {
    let f = Fixture::new().await;
    let queued = f.queued_for_guest(1).await;
    f.asked_ago(queued[0].0, 6).await;
    f.scroll(AccountId::new(), 1).await;
    let (made, own) = f.next_turn().await;
    assert_eq!(made, own);

    let (made, own) = f.next_turn().await;

    assert_eq!((made, own), (queued[0].0, queued[0].0));
}

#[tokio::test]
async fn a_fresh_picture_takes_the_place_of_the_one_unasked_longest() {
    let f = Fixture::new().await;
    let queued = f.queued_for_guest(30).await;
    f.on_screen(&queued).await;
    f.asked_ago(queued[3].0, 7).await;
    f.asked_ago(queued[5].0, 12).await;

    let file = f.file(photo(100)).await;
    f.answer_guest_at(&file, ThumbnailSize::Small)
        .await
        .unwrap();

    assert_eq!(f.count(JOBS).await, 30);
    assert_eq!(f.count(ROWS).await, 30);
    assert_eq!(f.count(SHARED).await, 0);
    let mut tx = f.store.begin(&f.scope()).await.unwrap();
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM core.thumbnails WHERE id = $1")
        .bind(queued[5].0)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(gone, 0);
}

#[tokio::test]
async fn a_member_does_not_stand_in_the_guests_line() {
    let f = Fixture::new().await;
    let (new, other) = (f.file(photo(1)).await, f.file(photo(2)).await);
    let thumbnails = f.thumbnails();
    // A burst of guests is waiting for its turns.
    let _guests = Arc::clone(&thumbnails.guests).lock_owned().await;
    let member = Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_household_id(f.home)
        .with_account_id(AccountId::new());
    let member = TxScope::from_principal(&member).unwrap();
    let link = GlobalId::from_parts("core", "share-link", Uuid::now_v7()).unwrap();
    let guest = Principal::mint_link(link, f.home, Jti::new("test"), Scopes::default());
    let guest = TxScope::from_principal(&guest).unwrap();

    for (scope, (file, hash)) in [(&member, &new), (&guest, &other)] {
        let answer = thumbnails.request(scope, file, hash, "image/gif");
        let answer = tokio::time::timeout(Duration::from_secs(30), answer).await;
        assert_eq!(answer.unwrap().unwrap(), Thumbnail::Pending);
    }

    assert_eq!(f.count(JOBS).await, 1);
    assert_eq!(f.next_job().await.0, RENDER_JOB);
}

#[tokio::test]
async fn members_and_guests_asking_at_once_stay_within_their_caps() {
    let f = Fixture::new().await;
    let account = AccountId::new();
    let own = pictures(&f, 210).await;
    let mut shared = Vec::new();
    for picture in 0..40 {
        shared.push(f.file(photo(picture)).await);
    }

    let members = own.iter().map(|file| f.ask_as(account, file));
    let guests = shared
        .iter()
        .map(|file| f.answer_guest_at(file, ThumbnailSize::Small));
    futures_util::future::join(
        futures_util::future::join_all(members),
        futures_util::future::join_all(guests),
    )
    .await;
    // Some may have been told to ask again before their turn came.
    for file in &own {
        f.ask_as(account, file).await;
    }
    for file in &shared {
        f.answer_guest_at(file, ThumbnailSize::Small).await.unwrap();
    }

    assert_eq!(f.count(JOBS).await, 230);
}

#[tokio::test]
async fn a_later_try_keeps_its_own_row() {
    let f = Fixture::new().await;
    let queued = f.queued_for_guest(2).await;
    f.on_screen(&queued).await;
    f.asked_ago(queued[0].0, 6).await;
    let job = f.claim_job().await;

    // A row that took the turn would inherit the failed tries.
    let made = f
        .renderer
        .turn(&f.scope(), job.id.uuid(), &job.kind, 3)
        .await
        .unwrap();

    assert_eq!(made, Some(queued[0].0));
}
