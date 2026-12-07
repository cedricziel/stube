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
use stube_sdk::blobs::{BlobError, ByteRange, RANGE_NOT_SATISFIABLE};
use stube_sdk::content::{ContentMeta, ContentRead, ContentSource};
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
            );
            Ok(ContentRead::new(
                meta,
                range,
                Box::pin(futures_util::stream::iter([Ok(body)])),
            ))
        })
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

/// `files` serves `files/file`; `photos` subscribes to its events; `notes` does not.
struct Test(&'static str);

impl Module for Test {
    fn manifest(&self) -> Manifest {
        // Undeclared capabilities only warn; the tests call the handles directly.
        Manifest::new(self.0, "0.1.0").contract("^1")
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        match self.0 {
            "files" => {
                c.add::<Box<dyn ContentSource>>(Box::new(FileSource));
                c.add(EventType::new("dev.stube.files.file.created"));
            }
            "photos" => {
                c.add(EventSubscriber::new(
                    "photos.files",
                    ["dev.stube.files.file.*"],
                    Arc::new(Ignore),
                ));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Grants `view` on the listed objects only.
struct ViewOnly(Vec<ObjectRef>);

impl Authz for ViewOnly {
    fn check<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(async move { Ok(permission == "view" && self.0.contains(object)) })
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

/// The three modules over `db`, with `view` on `viewable` only.
fn world(db: &Db, viewable: Vec<ObjectRef>) -> World {
    let mut registry = Registry::default();
    for id in ["files", "photos", "notes"] {
        registry.register(Box::new(Test(id))).unwrap();
    }
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let collected = contributions::collect(&order, &Validators::new()).unwrap();
    let modules = Arc::new(HouseholdModulesStore::new(
        db.clone(),
        ["files", "photos", "notes"].map(|id| ModuleAvailability {
            id: id.into(),
            default_enabled: true,
            instance_enabled: true,
        }),
    ));
    let service = ContentService::new(
        Arc::new(collected.contributions),
        modules.clone(),
        Arc::new(ViewOnly(viewable)),
        db.clone(),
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
        .household_modules(modules.clone())
        .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer.clone())))
        .build()
        .unwrap();
        service.register(&ctx);
    }
    World { service, modules }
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
