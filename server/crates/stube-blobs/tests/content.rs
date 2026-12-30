//! The object content service (files tasks 2.1–2.3): source lookup, module enablement,
//! household binding, actor authorization and error mapping.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use common::{household, migrated};
use futures_util::StreamExt;
use stube_blobs::ContentService;
use stube_db::Db;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::sealer::{KeyRing, PgSealer};
use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::blobs::{BlobError, BlobHash, ByteRange, RANGE_NOT_SATISFIABLE};
use stube_sdk::content::{ContentMeta, ContentRead, ContentReader, ContentSource, Presence};
use stube_sdk::contributions::{self, Validators};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::events::{EventHandler, EventSubscriber, EventType};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    AccountId, BoxFuture, Contributions, GlobalId, HouseholdId, Manifest, Module, ModuleCtx,
    ModuleError, ModulesConfig, Principal, Registry, SharedMetrics,
};
use uuid::Uuid;

/// Files' content, or the problem type the source fails with, by household and file
/// uuid, as RLS would scope it.
type Stored = BTreeMap<(HouseholdId, Uuid), Result<Bytes, &'static str>>;
static STORED: Mutex<Stored> = Mutex::new(BTreeMap::new());

struct FileSource;

impl ContentSource for FileSource {
    fn object_type(&self) -> &'static str {
        "files/file"
    }

    fn open<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        assert_eq!(ctx.module_id(), "files", "sources run in their own context");
        let stored = STORED
            .lock()
            .unwrap()
            .get(&(scope.household(), id.uuid()))
            .cloned();
        Box::pin(async move {
            let bytes = stored
                .ok_or_else(|| Problem::core(CoreProblem::NotFound))?
                .map_err(|type_uri| {
                    Problem::standard(type_uri, http::StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                })?;
            let size = bytes.len() as u64;
            let range = range
                .resolve(size)
                .ok_or_else(|| Problem::from(BlobError::RangeNotSatisfiable { size }))?;
            let body = bytes
                .slice(usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap());
            let meta = ContentMeta::new(
                size,
                None,
                "\"c1\"".into(),
                time::OffsetDateTime::UNIX_EPOCH,
            )
            .with_hash(BlobHash::from_bytes(*blake3::hash(&bytes).as_bytes()));
            Ok(ContentRead::new(
                meta,
                range,
                Box::pin(futures_util::stream::iter([Ok(body)])),
            ))
        })
    }

    fn presence<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<Presence>, Problem>> {
        assert_eq!(ctx.module_id(), "files", "sources run in their own context");
        let stored = STORED.lock().unwrap();
        let answers = ids
            .iter()
            .map(|id| match stored.get(&(scope.household(), id.uuid())) {
                Some(Ok(_)) => Ok(Presence::Present),
                Some(Err(_)) => Err(Problem::core(CoreProblem::Internal)),
                None => Ok(Presence::Gone),
            })
            .collect();
        Box::pin(async move { answers })
    }
}

/// Serves `files/scan`: the content is who the host says is reading.
struct ReaderSource;

impl ContentSource for ReaderSource {
    fn object_type(&self) -> &'static str {
        "files/scan"
    }

    fn open<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    fn open_for<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: ByteRange,
        reader: ContentReader,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        let body = Bytes::from(format!("{reader:?}"));
        let size = body.len() as u64;
        let meta = ContentMeta::new(size, None, "\"r\"".into(), time::OffsetDateTime::UNIX_EPOCH);
        let body = Box::pin(futures_util::stream::iter([Ok(body)]));
        Box::pin(async move { Ok(ContentRead::new(meta, 0..size, body)) })
    }
}

struct Ignore;

impl EventHandler for Ignore {
    fn handle<'a>(
        &'a self,
        _: &'a mut stube_sdk::events::DeliveryTx,
        _: &'a stube_sdk::events::EventEnvelope,
    ) -> BoxFuture<'a, Result<(), stube_sdk::ErrorCode>> {
        Box::pin(async { Ok(()) })
    }
}

/// `files` serves `files/file`; `photos` subscribes to its events and declares the
/// type; `notes` declares it without subscribing; `music` subscribes without declaring.
struct Test(&'static str, &'static [&'static str]);

impl Module for Test {
    fn manifest(&self) -> Manifest {
        // Undeclared capabilities only warn; the tests call the handles directly.
        Manifest::new(self.0, "0.1.0")
            .contract("^1")
            .content_reads(self.1)
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        match self.0 {
            "files" => {
                c.add::<Box<dyn ContentSource>>(Box::new(FileSource));
                c.add::<Box<dyn ContentSource>>(Box::new(ReaderSource));
                c.add(EventType::new("dev.stube.files.file.created"));
                c.add(EventType::new("dev.stube.files.scan.created"));
            }
            "photos" | "music" => {
                c.add(EventSubscriber::new(
                    format!("{}.files", self.0),
                    ["dev.stube.files.file.*", "dev.stube.files.scan.*"],
                    Arc::new(Ignore),
                ));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Grants `view` on the listed objects only, and reports the listed direct relations.
struct ViewOnly {
    viewable: Vec<ObjectRef>,
    related: Vec<(ObjectRef, ObjectRef)>,
}

impl ViewOnly {
    fn new(viewable: Vec<ObjectRef>) -> Self {
        Self {
            viewable,
            related: Vec::new(),
        }
    }

    fn with_relation(mut self, via: ObjectRef, object: ObjectRef) -> Self {
        self.related.push((via, object));
        self
    }
}

impl Authz for ViewOnly {
    fn check<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(async move { Ok(permission == "view" && self.viewable.contains(object)) })
    }

    fn has_direct_subject<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(async move {
            Ok(self
                .related
                .iter()
                .any(|(via, target)| via == object && target == subject))
        })
    }
    fn check_batch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(async { Ok(vec![false; objects.len()]) })
    }
    fn access<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        Box::pin(async { Ok(Access::NotFound) })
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
        Box::pin(async { Ok(ListedObjects::default()) })
    }
    fn list_subjects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ObjectRef,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn write<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a [TupleWrite],
        _: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async { Err(AuthzError::Forbidden) })
    }
    fn remove_object<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async { Err(AuthzError::Forbidden) })
    }
    fn acl_epoch<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        Box::pin(async { Ok(0) })
    }
    fn check_removed<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(async { Ok(vec![false; objects.len()]) })
    }
}

struct World {
    service: ContentService,
    modules: Arc<HouseholdModulesStore>,
}

/// The four modules over `db`, with `view` and relations as `view` says.
fn world(db: &Db, viewable: Vec<ObjectRef>) -> World {
    world_with(db, ViewOnly::new(viewable))
}

fn world_with(db: &Db, view: ViewOnly) -> World {
    let mut registry = Registry::default();
    let modules: [(&'static str, &'static [&'static str]); 4] = [
        ("files", &[]),
        ("photos", &["files/file", "files/scan"]),
        ("notes", &["files/file"]),
        ("music", &[]),
    ];
    for (id, reads) in modules {
        registry.register(Box::new(Test(id, reads))).unwrap();
    }
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let collected = contributions::collect(&order, &Validators::new()).unwrap();
    let household_modules = Arc::new(HouseholdModulesStore::new(
        db.clone(),
        modules.map(|(id, _)| ModuleAvailability {
            id: id.into(),
            default_enabled: true,
            instance_enabled: true,
        }),
    ));
    let service = ContentService::new(
        Arc::new(collected.contributions),
        &registry.manifests(),
        household_modules.clone(),
        Arc::new(view),
        db.clone(),
        &SharedMetrics::default(),
    );
    let sealer: Arc<PgSealer> = Arc::new(PgSealer::new(KeyRing::generate(1).unwrap().0));
    let metrics = Arc::new(SharedMetrics::default());
    for (manifest, _) in order.iter() {
        let ctx = ModuleCtxBuilder::new(
            manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(manifest.id, Arc::clone(&metrics)),
        )
        .sealer(sealer.clone())
        .household_modules(household_modules.clone())
        .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer.clone())))
        .build()
        .unwrap();
        service.register(&ctx);
    }
    World {
        service,
        modules: household_modules,
    }
}

/// A stored file of `household` holding `bytes`.
fn file(household: HouseholdId, bytes: &'static [u8]) -> GlobalId {
    let id = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
    STORED
        .lock()
        .unwrap()
        .insert((household, id.uuid()), Ok(Bytes::from_static(bytes)));
    id
}

/// A file of `household` whose source fails with `type_uri`.
fn failing_file(household: HouseholdId, type_uri: &'static str) -> GlobalId {
    let id = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
    STORED
        .lock()
        .unwrap()
        .insert((household, id.uuid()), Err(type_uri));
    id
}

fn member(household: HouseholdId) -> Principal {
    Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_account_id(AccountId::new())
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

async fn body(read: ContentRead) -> Vec<u8> {
    let chunks: Vec<_> = read.body.collect().await;
    chunks.into_iter().flat_map(|c| c.unwrap()).collect()
}

async fn read(
    world: &World,
    module: &'static str,
    scope: &TxScope,
    object: &GlobalId,
    range: ByteRange,
) -> Result<ContentRead, Problem> {
    world.service.bind(module).read(scope, object, range).await
}

async fn read_for(
    world: &World,
    module: &'static str,
    scope: &TxScope,
    object: &GlobalId,
    via: &GlobalId,
) -> Result<ContentRead, Problem> {
    world
        .service
        .bind(module)
        .read_for(scope, object, via, ByteRange::Full)
        .await
}

fn type_of(result: Result<ContentRead, Problem>) -> String {
    result.map(|_| ()).unwrap_err().type_uri().to_owned()
}

const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const INTERNAL: &str = "urn:stube:problem:internal";

#[tokio::test]
async fn content_read_unknown_type_is_not_found() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let scope = TxScope::for_job(h, "photos.scan");
    let note = GlobalId::from_parts("notes", "note", Uuid::now_v7()).unwrap();
    let unknown = GlobalId::from_parts("music", "track", Uuid::now_v7()).unwrap();

    for object in [note, unknown] {
        let result = read(&world, "photos", &scope, &object, ByteRange::Full).await;
        assert_eq!(type_of(result), NOT_FOUND, "{object}");
    }
}

#[tokio::test]
async fn content_read_of_disabled_module_is_not_found() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let f = file(h, b"bytes");
    let scope = TxScope::for_job(h, "photos.scan");
    assert!(
        read(&world, "photos", &scope, &f, ByteRange::Full)
            .await
            .is_ok()
    );

    let mut tx = common::tx(test_db.db(), h).await;
    world
        .modules
        .set(&mut tx, "files", false, None)
        .await
        .unwrap();
    world.modules.commit(tx).await.unwrap();

    let result = read(&world, "photos", &scope, &f, ByteRange::Full).await;
    assert_eq!(type_of(result), NOT_FOUND);
}

#[tokio::test]
async fn content_read_never_crosses_households() {
    let test_db = migrated().await;
    let (h1, h2) = (
        household(test_db.db(), "H1").await,
        household(test_db.db(), "H2").await,
    );
    let f = file(h2, b"theirs");
    let world = world(test_db.db(), vec![ObjectRef::from(&f)]);

    // The source opens in the reader's household, where F does not exist.
    let job = TxScope::for_job(h1, "photos.scan");
    let result = read(&world, "photos", &job, &f, ByteRange::Full).await;
    assert_eq!(type_of(result), NOT_FOUND);
    let principal = TxScope::from_principal(&member(h1)).unwrap();
    let result = read(&world, "photos", &principal, &f, ByteRange::Full).await;
    assert_eq!(type_of(result), NOT_FOUND);
}

#[tokio::test]
async fn principal_without_view_gets_not_found() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let (seen, hidden) = (file(h, b"seen"), file(h, b"hidden"));
    let world = world(test_db.db(), vec![ObjectRef::from(&seen)]);
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let ok = read(&world, "notes", &scope, &seen, ByteRange::Full)
        .await
        .unwrap();
    assert_eq!(body(ok).await, b"seen");
    let result = read(&world, "notes", &scope, &hidden, ByteRange::Full).await;
    assert_eq!(type_of(result), NOT_FOUND);
}

#[tokio::test]
async fn job_of_module_without_subscriber_gets_forbidden() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let f = file(h, b"bytes");

    for scope in [
        TxScope::for_job(h, "notes.index"),
        TxScope::for_event(h, "e1"),
    ] {
        let result = read(&world, "notes", &scope, &f, ByteRange::Full).await;
        assert_eq!(type_of(result), FORBIDDEN);
    }
}

#[tokio::test]
async fn job_of_subscribing_module_reads_bytes() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let f = file(h, b"0123456789");

    for scope in [
        TxScope::for_job(h, "photos.scan"),
        TxScope::for_event(h, "e1"),
    ] {
        let read = read(
            &world,
            "photos",
            &scope,
            &f,
            ByteRange::Bounded { first: 2, last: 4 },
        )
        .await
        .unwrap();
        assert_eq!((read.meta.size, read.range.clone()), (10, 2..5));
        let grant = read.grant.as_ref().expect("a grant of the content read");
        assert_eq!(
            (
                grant.household(),
                grant.module(),
                grant.object(),
                grant.hash()
            ),
            (
                h,
                "photos",
                &f,
                &BlobHash::from_bytes(*blake3::hash(b"0123456789").as_bytes())
            )
        );
        assert_eq!(body(read).await, b"234");
    }
}

#[tokio::test]
async fn range_beyond_size_maps_to_range_not_satisfiable() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let f = file(h, b"0123456789");
    let scope = TxScope::for_job(h, "photos.scan");

    let result = read(&world, "photos", &scope, &f, ByteRange::StartingAt(10)).await;

    assert_eq!(type_of(result), RANGE_NOT_SATISFIABLE);
}

#[tokio::test]
async fn source_internal_error_maps_to_internal() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let scope = TxScope::for_job(h, "photos.scan");

    for (type_uri, expected) in [
        ("urn:stube:problem:files:secret-detail", INTERNAL),
        ("urn:stube:problem:conflict", INTERNAL),
        (
            "urn:stube:problem:files:mount-unavailable",
            "urn:stube:problem:files:mount-unavailable",
        ),
    ] {
        let f = failing_file(h, type_uri);
        let result = read(&world, "photos", &scope, &f, ByteRange::Full).await;
        assert_eq!(type_of(result), expected, "{type_uri}");
    }
}

#[tokio::test]
async fn read_of_undeclared_type_is_forbidden() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let f = file(h, b"bytes");
    // Even a principal that can view the file may not read an undeclared type.
    let world = world(test_db.db(), vec![ObjectRef::from(&f)]);
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let result = read(&world, "music", &scope, &f, ByteRange::Full).await;

    assert_eq!(type_of(result), FORBIDDEN);
}

#[tokio::test]
async fn subscriber_without_declaration_is_forbidden() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let f = file(h, b"bytes");
    let scope = TxScope::for_job(h, "music.scan");

    let result = read(&world, "music", &scope, &f, ByteRange::Full).await;

    assert_eq!(type_of(result), FORBIDDEN);
}

#[tokio::test]
async fn own_type_needs_no_declaration() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let f = file(h, b"own bytes");
    let world = world(test_db.db(), vec![ObjectRef::from(&f)]);
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let read = read(&world, "files", &scope, &f, ByteRange::Full)
        .await
        .unwrap();

    assert_eq!(body(read).await, b"own bytes");
}

fn asset() -> GlobalId {
    GlobalId::from_parts("photos", "asset", Uuid::now_v7()).unwrap()
}

#[tokio::test]
async fn album_viewer_reads_source_through_asset() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let (f, a) = (file(h, b"the original"), asset());
    let world = world_with(
        test_db.db(),
        ViewOnly::new(vec![ObjectRef::from(&a)])
            .with_relation(ObjectRef::from(&a), ObjectRef::from(&f)),
    );
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let read = read_for(&world, "photos", &scope, &f, &a).await.unwrap();

    assert_eq!(body(read).await, b"the original");
}

#[tokio::test]
async fn a_source_learns_who_reads() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let scan = GlobalId::from_parts("files", "scan", Uuid::now_v7()).unwrap();
    let a = asset();
    let world = world_with(
        test_db.db(),
        ViewOnly::new(vec![ObjectRef::from(&scan), ObjectRef::from(&a)])
            .with_relation(ObjectRef::from(&a), ObjectRef::from(&scan)),
    );
    let caller = |kind| {
        let caller = Principal::mint(kind, Jti::new("test"), Scopes::default());
        TxScope::from_principal(&caller.with_household_id(h)).unwrap()
    };

    for (scope, reader) in [
        (caller(PrincipalKind::User), "Account"),
        (caller(PrincipalKind::Agent), "Account"),
        (caller(PrincipalKind::Service), "Account"),
        (caller(PrincipalKind::Link), "Link"),
        (TxScope::for_job(h, "photos.scan"), "Background"),
        (TxScope::for_event(h, "e1"), "Background"),
    ] {
        let direct = read(&world, "photos", &scope, &scan, ByteRange::Full).await;
        assert_eq!(body(direct.unwrap()).await, reader.as_bytes());
        if reader != "Background" {
            let related = read_for(&world, "photos", &scope, &scan, &a).await;
            assert_eq!(body(related.unwrap()).await, reader.as_bytes());
        }
    }
}

#[tokio::test]
async fn read_for_without_relation_is_not_found() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let (f, a) = (file(h, b"bytes"), asset());
    let world = world_with(test_db.db(), ViewOnly::new(vec![ObjectRef::from(&a)]));
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let result = read_for(&world, "photos", &scope, &f, &a).await;

    assert_eq!(type_of(result), NOT_FOUND);
}

#[tokio::test]
async fn read_for_without_view_on_via_is_not_found() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let (f, a) = (file(h, b"bytes"), asset());
    let world = world_with(
        test_db.db(),
        ViewOnly::new(Vec::new()).with_relation(ObjectRef::from(&a), ObjectRef::from(&f)),
    );
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let result = read_for(&world, "photos", &scope, &f, &a).await;

    assert_eq!(type_of(result), NOT_FOUND);
}

#[tokio::test]
async fn read_for_from_job_scope_is_forbidden() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let (f, a) = (file(h, b"bytes"), asset());
    let world = world_with(
        test_db.db(),
        ViewOnly::new(vec![ObjectRef::from(&a)])
            .with_relation(ObjectRef::from(&a), ObjectRef::from(&f)),
    );
    let scope = TxScope::for_job(h, "photos.scan");

    let result = read_for(&world, "photos", &scope, &f, &a).await;

    assert_eq!(type_of(result), FORBIDDEN);
}

#[tokio::test]
async fn read_for_via_of_other_module_is_forbidden() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let f = file(h, b"bytes");
    let via = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
    let world = world_with(
        test_db.db(),
        ViewOnly::new(vec![ObjectRef::from(&via)])
            .with_relation(ObjectRef::from(&via), ObjectRef::from(&f)),
    );
    let scope = TxScope::from_principal(&member(h)).unwrap();

    let result = read_for(&world, "photos", &scope, &f, &via).await;

    assert_eq!(type_of(result), FORBIDDEN);
}

async fn presence(
    world: &World,
    module: &'static str,
    scope: &TxScope,
    objects: &[GlobalId],
) -> Result<Vec<Presence>, String> {
    let answer = world.service.bind(module).presence(scope, objects).await;
    answer.map_err(|problem| problem.type_uri().to_owned())
}

#[tokio::test]
async fn presence_answers_the_job_of_a_subscribing_module_only() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let missing = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
    let files = [missing, file(h, b"bytes")];
    let job = TxScope::for_job(h, "photos.catch-up");

    let answer = presence(&world, "photos", &job, &files).await;
    assert_eq!(answer, Ok(vec![Presence::Gone, Presence::Present]));
    assert_eq!(presence(&world, "photos", &job, &[]).await, Ok(vec![]));

    let person = TxScope::from_principal(&member(h)).unwrap();
    for (module, scope) in [("photos", &person), ("notes", &job), ("music", &job)] {
        let answer = presence(&world, module, scope, &files).await;
        assert_eq!(answer, Err(FORBIDDEN.to_owned()), "{module}");
    }
}

#[tokio::test]
async fn presence_is_unknown_while_the_owner_is_off_or_the_type_has_no_source() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let missing = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
    let folder = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
    let job = TxScope::for_job(h, "photos.catch-up");

    let mut tx = common::tx(test_db.db(), h).await;
    world
        .modules
        .set(&mut tx, "files", false, None)
        .await
        .unwrap();
    world.modules.commit(tx).await.unwrap();

    for object in [missing, folder] {
        let answer = presence(&world, "photos", &job, &[object]).await;
        assert_eq!(answer, Ok(vec![Presence::Unknown]));
    }
}

#[tokio::test]
async fn presence_passes_an_error_of_the_source_on() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "H").await;
    let world = world(test_db.db(), Vec::new());
    let files = [file(h, b"bytes"), failing_file(h, INTERNAL)];
    let folder = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
    let job = TxScope::for_job(h, "photos.catch-up");

    let answer = presence(&world, "photos", &job, &files).await;
    assert_eq!(answer, Err(INTERNAL.to_owned()));
    let mixed = [files[0].clone(), folder];
    let answer = presence(&world, "photos", &job, &mixed).await;
    assert_eq!(answer, Err(INTERNAL.to_owned()), "one type at a time");
}
