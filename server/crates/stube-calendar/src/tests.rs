mod access;

use super::{Calendar, Store};
use std::sync::Arc;
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    AccountId, BoxFuture, Capability, HouseholdId, HouseholdTx, Module, ModuleCtx, Principal,
    PrincipalKind, SharedMetrics,
    authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite},
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    jobs::{EnqueueRequest, JobError, JobId, Jobs, ScheduleId, ScheduleRequest},
    principal::{Jti, Role, Scopes},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSearch};

/// No test here sends an address through the guarded client.
struct NoOutbound;

impl stube_sdk::HttpOutbound for NoOutbound {
    fn check(&self, _: &str) -> Result<(), stube_sdk::EgressError> {
        Ok(())
    }

    fn send(
        &self,
        _: stube_sdk::OutboundRequest,
    ) -> BoxFuture<'_, Result<stube_sdk::OutboundResponse, stube_sdk::EgressError>> {
        Box::pin(async { Err(stube_sdk::EgressError::UpstreamFailed) })
    }
}

/// As when Contacts is off.
struct NoDates;

impl stube_sdk::Dates for NoDates {
    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a str,
        _: std::ops::Range<stube_sdk::time::Date>,
        _: usize,
    ) -> BoxFuture<'a, Result<Option<stube_sdk::DatedObjects>, stube_sdk::Problem>> {
        Box::pin(async { Ok(None) })
    }
}

/// Takes every job and runs none.
struct NoJobs;

impl Jobs for NoJobs {
    fn enqueue<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        Box::pin(async { Ok(JobId::new()) })
    }

    fn cancel<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }

    fn upsert_schedule<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async { Ok(ScheduleId::new()) })
    }

    fn delete_schedule<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

pub(crate) async fn setup() -> (TestDb, ModuleCtx) {
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module("calendar", Calendar::default().migrations()),
        ],
    )
    .await
    .unwrap();
    let ctx = context(&db);
    (db, ctx)
}

fn context(db: &TestDb) -> ModuleCtx {
    let schema = stube_authz::schema::compile(
        stube_authz::builtins::builtins()
            .iter()
            .map(|def| ("core", def))
            .chain([
                ("calendar", &crate::COLLECTIONS.authz_type()),
                ("calendar", &crate::ADDED.authz_type()),
            ]),
    )
    .unwrap();
    ModuleCtxBuilder::new(
        &Calendar::default().manifest(),
        ().into(),
        ModuleMetrics::new("calendar", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.db().clone(), "calendar").unwrap(),
    ))
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
            "calendar",
        )),
    )
    .service::<dyn stube_sdk::HttpOutbound>(
        Capability::HttpOutbound(stube_sdk::Hosts::Any),
        Arc::new(NoOutbound),
    )
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<dyn Jobs>(Capability::Jobs, Arc::new(NoJobs))
    .service::<()>(Capability::Events, Arc::new(()))
    .service::<dyn stube_sdk::Dates>(Capability::Dates, Arc::new(NoDates))
    .search(Arc::new(NoSearch))
    .sealer(Arc::new(stube_db::sealer::PgSealer::new(
        stube_db::sealer::KeyRing::generate(1).unwrap().0,
    )))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .unwrap()
}

fn user(household: HouseholdId, role: Role) -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("phone"),
        Scopes::from_iter(["calendar:read", "calendar:write"]),
    )
    .with_account_id(AccountId::new())
    .with_household_id(household)
    .with_membership_role(role)
}

use uuid::Uuid;
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const MOVED: &str = include_str!("../../../../docs/calendar/pickup-moved.ics");

#[tokio::test]
async fn calendar_is_private_to_current_members() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let id = Uuid::now_v7();
    for name in ["A", "B"] {
        let h = homes.create(name).await.unwrap().id;
        let member = joined(&db, h, Role::Member).await;
        assert_eq!(
            Store::open(&ctx, &user(h, Role::Guest), false)
                .await
                .unwrap_err()
                .status(),
            403
        );
        let mut store = Store::open(&ctx, &member, true).await.unwrap();
        assert!(store.get(id).await.unwrap().is_none());
        store
            .put(store.shared.unwrap(), id, None, PICKUP)
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM events")
            .fetch_one(store.tx.conn())
            .await
            .unwrap();
        assert_eq!(count, 1);
        store.commit().await.unwrap();
        let other = user(h, Role::Member);
        let mut reader = Store::open(&ctx, &other, false).await.unwrap();
        assert_eq!(reader.get(id).await.unwrap().unwrap().1, PICKUP);
        assert_eq!(
            reader
                .put(reader.shared.unwrap(), id, None, MOVED)
                .await
                .unwrap_err()
                .status(),
            403
        );
        assert!(
            Store::open(&ctx, &user(h, Role::Guest), true)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn keeps_ordinary_events_byte_for_byte() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let member = joined(&db, home, Role::Member).await;
    let mut store = Store::open(&ctx, &member, true).await.unwrap();
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/calendar/samples"
    );
    let mut samples = 0;
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "ics") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let id = Uuid::now_v7();
        let tag = store
            .put(store.shared.unwrap(), id, None, &source)
            .await
            .unwrap();
        assert_eq!(
            store.get(id).await.unwrap().unwrap(),
            (tag, source),
            "{path:?}"
        );
        samples += 1;
    }
    assert!(samples >= 7);
}

#[tokio::test]
async fn stale_edit_keeps_newer_bytes() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let p = joined(&db, h, Role::Member).await;
    let id = Uuid::now_v7();
    let mut s = Store::open(&ctx, &p, true).await.unwrap();
    let first = s.put(s.shared.unwrap(), id, None, PICKUP).await.unwrap();
    assert_eq!(
        s.put(s.shared.unwrap(), id, None, PICKUP)
            .await
            .unwrap_err()
            .status(),
        412
    );
    assert_eq!(
        s.put(s.shared.unwrap(), Uuid::now_v7(), None, PICKUP)
            .await
            .unwrap_err()
            .status(),
        409
    );
    let second = s
        .put(s.shared.unwrap(), id, Some(first), MOVED)
        .await
        .unwrap();
    assert_eq!(
        s.put(s.shared.unwrap(), id, Some(first), PICKUP)
            .await
            .unwrap_err()
            .status(),
        412
    );
    assert_eq!(
        s.put(s.shared.unwrap(), id, Some(second), "invalid")
            .await
            .unwrap_err()
            .status(),
        400
    );
    assert_eq!(
        s.get(id).await.unwrap().unwrap(),
        (second, MOVED.to_owned())
    );
}

#[tokio::test]
async fn only_members_of_the_household_delete_an_event() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let other = homes.create("Other").await.unwrap().id;
    let module = Calendar::default();
    module.start(ctx.clone()).await.unwrap();
    let id = Uuid::now_v7();
    let mut store = Store::open(&ctx, &joined(&db, home, Role::Member).await, true)
        .await
        .unwrap();
    let tag = store
        .put(store.shared.unwrap(), id, None, PICKUP)
        .await
        .unwrap();
    store.commit().await.unwrap();
    let args = json!({"id":format!("stube:calendar:event:{id}"),"if_match":format!("\"{tag}\"")});
    for (who, status) in [
        (user(home, Role::Guest), 403),
        (joined(&db, other, Role::Member).await, 404),
    ] {
        let caller = call(who);
        let refused = module.call_tool(&caller, "delete_event", args.clone());
        assert_eq!(refused.await.unwrap_err().status(), status);
    }
    let mut store = Store::open(&ctx, &joined(&db, home, Role::Member).await, true)
        .await
        .unwrap();
    assert_eq!(store.get(id).await.unwrap().unwrap().0, tag);
    store.delete(id, tag).await.unwrap();
    assert!(store.get(id).await.unwrap().is_none());
}

#[tokio::test]
async fn token_scope_cannot_be_upgraded_by_membership() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    for (scope, write) in [("calendar:read", true), ("calendar:write", false)] {
        let p = Principal::mint(
            PrincipalKind::User,
            Jti::new("restricted"),
            Scopes::from_iter([scope]),
        )
        .with_account_id(AccountId::new())
        .with_household_id(h)
        .with_membership_role(Role::Owner);
        assert_eq!(
            Store::open(&ctx, &p, write).await.unwrap_err().status(),
            403
        );
    }
}

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    response::Response,
};
use http::Request;
use serde_json::{Value, json};
use stube_sdk::{
    TxScope,
    mcp::{ToolCallCtx, ToolReplay},
};
use tower::ServiceExt;

struct Call(Principal, TxScope, Option<ToolReplay>);
impl ToolCallCtx for Call {
    fn principal(&self) -> &Principal {
        &self.0
    }
    fn scope(&self) -> &TxScope {
        &self.1
    }
    fn replay(&self) -> Option<&ToolReplay> {
        self.2.as_ref()
    }
    fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}
fn call(p: Principal) -> Call {
    let scope = TxScope::from_principal(&p).unwrap();
    Call(p, scope, None)
}
async fn rest(ctx: &ModuleCtx, p: Principal, id: Uuid, input: Option<Value>) -> Response {
    request(ctx, p, &format!("/events/{id}"), input).await
}
async fn request(ctx: &ModuleCtx, p: Principal, path: &str, input: Option<Value>) -> Response {
    let mut router = Router::new();
    for r in super::api::routes() {
        router = router.route(r.path, r.handler);
    }
    router
        .layer(Extension(p))
        .with_state(ctx.clone())
        .oneshot(
            Request::builder()
                .uri(path)
                .method(if input.is_some() { "PUT" } else { "GET" })
                .header("content-type", "application/json")
                .body(Body::from(input.map_or_default(|v| v.to_string())))
                .unwrap(),
        )
        .await
        .unwrap()
}
async fn shared(ctx: &ModuleCtx, p: &Principal) -> String {
    let store = Store::open(ctx, p, false).await.unwrap();
    let id = store.shared.unwrap().global();
    store.commit().await.unwrap();
    id
}
async fn json_body(r: Response) -> Value {
    assert_eq!(r.status(), 200);
    serde_json::from_slice(&to_bytes(r.into_body(), 1 << 20).await.unwrap()).unwrap()
}
#[tokio::test]
async fn calendar_import_export_parity() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let p = joined(&db, h, Role::Member).await;
    let id = Uuid::now_v7();
    let args = json!({"id":format!("stube:calendar:event:{id}")});
    let module = Calendar::default();
    module.start(ctx.clone()).await.unwrap();
    let saved = json_body(
        rest(
            &ctx,
            p.clone(),
            id,
            Some(json!({"calendar":shared(&ctx,&p).await,"ical":PICKUP})),
        )
        .await,
    )
    .await;
    let mut edit = args.clone();
    edit["ical"] = json!(MOVED);
    edit["if_match"] = saved["etag"].clone();
    let changed = module
        .call_tool(&call(p.clone()), "put_event", edit)
        .await
        .unwrap();
    let exported = json_body(rest(&ctx, p.clone(), id, None).await).await;
    assert_eq!(exported["ical"], MOVED);
    assert_eq!(exported["etag"], changed["etag"]);
    assert_eq!(
        exported,
        module
            .call_tool(&call(p), "get_event", args.clone())
            .await
            .unwrap()
    );
    let guest = user(h, Role::Guest);
    assert_eq!(rest(&ctx, guest.clone(), id, None).await.status(), 403);
    assert_eq!(
        module
            .call_tool(&call(guest), "get_event", args)
            .await
            .unwrap_err()
            .status(),
        403
    );
}
#[tokio::test]
async fn calendar_retry_after_revocation() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let module = Calendar::default();
    let p = joined(&db, h, Role::Member).await;
    let calendar = shared(&ctx, &p).await;
    module.start(ctx).await.unwrap();
    let mut caller = call(p);
    let args = json!({"calendar":calendar,"id":format!("stube:calendar:event:{}",Uuid::now_v7()),"ical":PICKUP});
    let saved = module
        .call_tool(&caller, "put_event", args.clone())
        .await
        .unwrap();
    caller.2 = Some(ToolReplay::Stored(saved.clone()));
    assert_eq!(
        saved,
        module
            .call_tool(&caller, "put_event", args.clone())
            .await
            .unwrap()
    );
    // Meanwhile, so that the request still has the old role.
    membership(&db, &caller.0, GUEST).await;
    assert_eq!(
        module
            .call_tool(&caller, "put_event", args.clone())
            .await
            .unwrap_err()
            .status(),
        403
    );
    // A new request of a guest finds the shared calendar no more than an unknown one.
    caller.0 = caller.0.with_membership_role(Role::Guest);
    caller.2 = None;
    let refused = module.call_tool(&caller, "put_event", args).await;
    assert_eq!(refused.unwrap_err().status(), 404);
}

#[tokio::test]
async fn full_calendar_keeps_retries_and_edits_available() {
    let (db, ctx) = setup().await;
    let home = Households::new(db.db().clone())
        .create("Full")
        .await
        .unwrap()
        .id;
    let mut store = Store::open(&ctx, &joined(&db, home, Role::Member).await, true)
        .await
        .unwrap();
    let id = Uuid::now_v7();
    let tag = store
        .put(store.shared.unwrap(), id, None, PICKUP)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO events(household_id,id,href,uid,etag,payload)
        SELECT $1,gen_random_uuid(),n||'.ics',n::text,gen_random_uuid(),'fixture'
        FROM generate_series(1,19999) n",
    )
    .bind(home.uuid())
    .execute(store.tx.conn())
    .await
    .unwrap();
    let extra = PICKUP.replace("pickup@example", "extra@example");
    assert_eq!(
        store
            .put(store.shared.unwrap(), Uuid::now_v7(), None, &extra)
            .await
            .unwrap_err()
            .status(),
        507
    );
    assert_eq!(
        store
            .put(store.shared.unwrap(), id, None, PICKUP)
            .await
            .unwrap_err()
            .status(),
        412
    );
    // Nothing is stored either way, so a caller who may not read learns nothing from it.
    store.read = false;
    for (id, source) in [(id, PICKUP), (Uuid::now_v7(), PICKUP), (id, &extra)] {
        let refused = store
            .put(store.shared.unwrap(), id, None, source)
            .await
            .unwrap_err();
        assert_eq!(refused.status(), 507);
    }
    store
        .put(store.shared.unwrap(), id, Some(tag), MOVED)
        .await
        .unwrap();
}

#[tokio::test]
async fn calendar_list_parity() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    let other = homes.create("Other").await.unwrap().id;
    let p = joined(&db, h, Role::Member).await;
    let module = Calendar::default();
    module.start(ctx.clone()).await.unwrap();
    let ids = [Uuid::now_v7(), Uuid::now_v7()];
    for (household, id, source) in [
        (other, Uuid::now_v7(), PICKUP.to_owned()),
        (h, ids[1], PICKUP.replace("pickup@example", "other@example")),
        (h, ids[0], PICKUP.to_owned()),
    ] {
        let who = joined(&db, household, Role::Member).await;
        let calendar = shared(&ctx, &who).await;
        json_body(
            rest(
                &ctx,
                who,
                id,
                Some(json!({"calendar":calendar,"ical":source})),
            )
            .await,
        )
        .await;
    }
    let listed = json_body(request(&ctx, p.clone(), "/events", None).await).await;
    assert_eq!(
        listed,
        json!({"ids":ids.map(|id|format!("stube:calendar:event:{id}"))})
    );
    assert_eq!(
        listed,
        module
            .call_tool(&call(p), "list_events", json!({}))
            .await
            .unwrap()
    );
    let guest = user(h, Role::Guest);
    assert_eq!(
        request(&ctx, guest.clone(), "/events", None).await.status(),
        403
    );
    assert_eq!(
        module
            .call_tool(&call(guest), "list_events", json!({}))
            .await
            .unwrap_err()
            .status(),
        403
    );
}

#[derive(Default)]
struct Archive(std::collections::BTreeMap<String, Vec<u8>>);

impl stube_sdk::exports::ExportSink for Archive {
    fn file<'a>(
        &'a mut self,
        path: &'a str,
    ) -> BoxFuture<'a, Result<stube_sdk::exports::FileWriter<'a>, stube_sdk::Problem>> {
        let file = self.0.entry(path.to_owned()).or_default();
        Box::pin(async move { Ok(stube_sdk::exports::FileWriter::new(file)) })
    }
}

/// An account that belongs to the household in the database, which exports look up.
pub(crate) async fn joined(db: &TestDb, home: HouseholdId, role: Role) -> Principal {
    let person = user(home, role);
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id,kind,username,display_name,created_at)
         VALUES ($1,'person',$2,'Person',now())",
    )
    .bind(person.account_id().unwrap())
    .bind(format!("person-{}", Uuid::now_v7()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,$3,now())",
    )
    .bind(home)
    .bind(person.account_id().unwrap())
    .bind(if role == Role::Owner {
        "owner"
    } else {
        "member"
    })
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    person
}

async fn exported(
    ctx: &ModuleCtx,
    person: &Principal,
    target: stube_sdk::exports::ExportTarget,
) -> Vec<(String, String)> {
    use stube_sdk::exports::Exporter as _;
    let scope = TxScope::for_job(person.household_id().unwrap(), "core.export");
    let mut archive = Archive::default();
    Calendar::default()
        .export(ctx, &scope, target, &mut archive)
        .await
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    archive.0.into_iter().map(|(k, v)| (k, text(v))).collect()
}

/// A household where Anna has a private and a shared event, and Bert a private one.
async fn exporting() -> (TestDb, ModuleCtx, [Principal; 2], [Uuid; 3]) {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let away = homes.create("Away").await.unwrap().id;
    let people = [
        joined(&db, home, Role::Member).await,
        joined(&db, home, Role::Owner).await,
        joined(&db, away, Role::Member).await,
    ];
    let mut ids = Vec::new();
    for (person, private) in [(0, true), (0, false), (1, true), (2, true), (2, false)] {
        let mut store = Store::open(&ctx, &people[person], true).await.unwrap();
        let place = store
            .private
            .filter(|_| private)
            .unwrap_or(store.shared.unwrap());
        let id = Uuid::now_v7();
        store.put(place, id, None, PICKUP).await.unwrap();
        store.commit().await.unwrap();
        ids.push(id);
    }
    let [anna, bert, _] = people;
    (db, ctx, [anna, bert], [ids[0], ids[1], ids[2]])
}

#[tokio::test]
async fn household_export_leaves_private_out_with_a_fixed_note() {
    use stube_sdk::exports::ExportTarget::Household;
    let (db, ctx, [anna, bert], [_, shared, _]) = exporting().await;
    two_clubs(&ctx, &anna).await;
    let files = exported(&ctx, &bert, Household).await;
    let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [&format!("calendar/{shared}.ics"), "calendar/private.txt"]
    );
    assert_eq!(files[0].1, PICKUP);
    assert!(files[1].1.starts_with("Calendars that not everyone"));
    // The same words where nobody has another calendar.
    let empty = Households::new(db.db().clone())
        .create("Empty")
        .await
        .unwrap();
    let nobody = user(empty.id, Role::Owner);
    let note = exported(&ctx, &nobody, Household).await;
    assert_eq!(note, files[1..]);
}

#[tokio::test]
async fn account_export_holds_only_my_private_events() {
    use stube_sdk::exports::ExportTarget::Account;
    let (db, ctx, [anna, bert], [mine, _, theirs]) = exporting().await;
    for (person, id) in [(&anna, mine), (&bert, theirs)] {
        let files = exported(&ctx, person, Account(person.account_id().unwrap())).await;
        let name = format!("calendar/private/{id}.ics");
        assert_eq!(files, [(name, PICKUP.to_owned())]);
    }
    // An export that was asked for before its owner left.
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE account_id=$1")
        .bind(anna.account_id().unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let left = exported(&ctx, &anna, Account(anna.account_id().unwrap())).await;
    assert_eq!(left, []);
}

/// Runs the first `steps` migrations of Calendar.
async fn upgrade(db: &TestDb, steps: usize) {
    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        MigrationSource::module("calendar", &Calendar::default().migrations()[..steps]),
    ];
    migrate(db.db(), &sources).await.unwrap();
}

#[tokio::test]
async fn existing_events_stay_shared_with_their_etags() {
    let db = TestDb::new().await.unwrap();
    upgrade(&db, 3).await;
    let home = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap();
    let (id, tag) = (Uuid::now_v7(), Uuid::now_v7());
    let source = ModuleTxSource::new(db.db().clone(), "calendar").unwrap();
    let scope = TxScope::for_job(home.id, "calendar.test");
    let mut tx = stube_sdk::TxSource::begin(&source, &scope).await.unwrap();
    sqlx::query(
        "INSERT INTO events(household_id,id,href,uid,etag,payload)
         VALUES ($1,$2,'phone.ics','pickup@example',$3,$4)",
    )
    .bind(home.id)
    .bind(id)
    .bind(tag)
    .bind(PICKUP)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let steps = Calendar::default().migrations().len();
    upgrade(&db, steps).await;
    let ctx = context(&db);
    let member = joined(&db, home.id, Role::Member).await;
    let mut store = Store::open(&ctx, &member, false).await.unwrap();
    assert_eq!(
        store.get(id).await.unwrap().unwrap(),
        (tag, PICKUP.to_owned())
    );
    let row: (String, Option<Uuid>) = sqlx::query_as("SELECT href,calendar_id FROM events")
        .fetch_one(store.tx.conn())
        .await
        .unwrap();
    assert_eq!(row, ("phone.ics".to_owned(), None));
}

#[tokio::test]
async fn existing_events_are_found_before_they_are_indexed() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let away = homes.create("Away").await.unwrap().id;
    let member = joined(&db, home, Role::Member).await;
    let mut store = Store::open(&ctx, &member, true).await.unwrap();
    store
        .put(store.shared.unwrap(), Uuid::now_v7(), None, PICKUP)
        .await
        .unwrap();
    // As a server without the columns left it.
    sqlx::query("UPDATE events SET indexed=false,first_start=NULL,last_end=NULL")
        .execute(store.tx.conn())
        .await
        .unwrap();
    store.commit().await.unwrap();

    let read = async |who: HouseholdId, from: &str, to: &str| {
        let window = stube_ical::Window::days(from, to, "Europe/Berlin").unwrap();
        let mut store = Store::open(&ctx, &user(who, Role::Member), false)
            .await
            .unwrap();
        let budget = crate::occurrences::budget();
        let places = [store.shared.unwrap()];
        let scan = store.scan(&places, &window, budget, |event, _, _| {
            vec![event.payload.clone()]
        });
        scan.await.unwrap().found.len()
    };
    let march = ("2027-03-01", "2027-04-01");
    let winter = ("2027-11-01", "2027-12-01");
    assert_eq!(read(home, march.0, march.1).await, 1);
    // It has to be read to know that nothing happens in winter.
    assert_eq!(read(home, winter.0, winter.1).await, 1);
    assert_eq!(read(away, march.0, march.1).await, 0);

    crate::index::fill(&ctx, &TxScope::for_job(home, "calendar.index"))
        .await
        .unwrap();
    assert_eq!(read(home, march.0, march.1).await, 1);
    assert_eq!(read(home, winter.0, winter.1).await, 0);
}

#[tokio::test]
async fn an_answer_that_costs_too_much_says_where_it_stopped() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let member = joined(&db, home, Role::Member).await;
    let mut store = Store::open(&ctx, &member, true).await.unwrap();
    let ids = [Uuid::now_v7(), Uuid::now_v7()];
    for (n, id) in ids.iter().enumerate() {
        let source = PICKUP.replace("pickup@", &format!("pickup-{n}@"));
        store
            .put(store.shared.unwrap(), *id, None, &source)
            .await
            .unwrap();
    }
    let window = stube_ical::Window::days("2027-03-01", "2027-04-01", "UTC").unwrap();
    let budget = stube_ical::Budget::new(std::time::Duration::from_secs(60), PICKUP.len() + 100);
    let scan = store
        .scan(&[store.shared.unwrap()], &window, budget, |event, _, _| {
            vec![event.id]
        })
        .await
        .unwrap();
    assert_eq!(scan.found, [ids[0]]);
    assert_eq!(scan.stopped_after, Some(ids[0]));
}

#[tokio::test]
async fn private_calendar_is_deleted_after_30_days() {
    let (db, ctx, [anna, _], [mine, shared, _]) = exporting().await;
    let home = anna.household_id().unwrap();
    let account = anna.account_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.members");
    let membership = async |statement: &'static str| {
        let mut tx = db.db().instance_tx().await.unwrap();
        let query = sqlx::query(statement).bind(home).bind(account);
        query.execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    };
    let ago = async |days: i32| {
        let mut tx = ctx.begin(&scope).await.unwrap();
        let query =
            "UPDATE calendars SET left_at=now()-make_interval(days=>$1) WHERE left_at IS NOT NULL";
        let done = sqlx::query(query).bind(days).execute(tx.conn()).await;
        tx.commit().await.unwrap();
        done.unwrap().rows_affected()
    };
    let old = Store::open(&ctx, &anna, false)
        .await
        .unwrap()
        .private
        .unwrap();
    membership("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2").await;
    // No event arrived: the job sees for itself who left, and the days begin then.
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(ago(29).await, 1);
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(ago(31).await, 1);
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(ago(31).await, 0);

    membership("INSERT INTO core.memberships (household_id,account_id,role,created_at) VALUES ($1,$2,'member',now())").await;
    let mut store = Store::open(&ctx, &anna, false).await.unwrap();
    assert_ne!(store.private.unwrap().id(), old.id());
    assert!(store.get(mine).await.unwrap().is_none());
    assert!(store.get(shared).await.unwrap().is_some());
    let grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_tuples WHERE object_type='calendar/calendar' AND subject_id=$1",
    )
    .bind(account)
    .fetch_one(store.tx.conn())
    .await
    .unwrap();
    assert_eq!(grants, 1);
    let days = stube_ical::Window::days("2027-03-01", "2027-04-01", "UTC").unwrap();
    let own = [store.private.unwrap()];
    let scan = store
        .scan(&own, &days, crate::occurrences::budget(), |event, _, _| {
            vec![event.id]
        })
        .await
        .unwrap();
    assert_eq!(scan.found, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_member_who_is_back_keeps_a_calendar_that_was_about_to_go() {
    let (_db, ctx, [anna, _], [mine, ..]) = exporting().await;
    let scope = TxScope::for_job(anna.household_id().unwrap(), "calendar.members");
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("UPDATE calendars SET left_at=now()-interval '31 days'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    let mut store = Store::open(&ctx, &anna, false).await.unwrap();
    assert!(store.get(mine).await.unwrap().is_some());
}

/// Every row of a table that the job of a household can see, as text.
async fn all(ctx: &ModuleCtx, home: HouseholdId, query: &'static str) -> Vec<String> {
    let mut tx = ctx
        .begin(&TxScope::for_job(home, "calendar.test"))
        .await
        .unwrap();
    let rows = sqlx::query_scalar(query).fetch_all(tx.conn()).await;
    rows.unwrap()
}

/// What the version before added calendars left: its tables, its access and an event in each
/// of the two calendars.
#[tokio::test]
async fn existing_events_keep_calendar_and_etag() {
    const EVENTS: &str = "SELECT (household_id,id,href,uid,etag,payload,indexed,first_start,
        last_end,calendar_id)::text FROM events ORDER BY id";
    const CALENDARS: &str =
        "SELECT (household_id,id,account_id,left_at)::text FROM calendars ORDER BY id";
    let db = TestDb::new().await.unwrap();
    upgrade(&db, 5).await;
    let ctx = context(&db);
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let anna = joined(&db, home, Role::Member).await;
    let (account, scope) = (
        anna.account_id().unwrap(),
        TxScope::for_job(home, "calendar.test"),
    );
    let (shared, private) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("INSERT INTO calendars(household_id,id,account_id) VALUES ($1,$2,NULL),($1,$3,$4)")
        .bind(home)
        .bind(shared)
        .bind(private)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    let object = |id| ObjectRef::new("calendar/calendar", id);
    let person = SubjectRef::new("core/account", account.uuid());
    let members = SubjectRef::new("core/household", home.uuid()).with_relation("edit");
    let add =
        [(shared, "member", members), (private, "owner", person)].map(|(id, relation, subject)| {
            let key = TupleKey::new(object(id), relation, subject);
            TupleWrite::permanent(key)
        });
    let authz = ctx.authz().unwrap();
    authz
        .write_scoped(&mut tx, &scope, &add, &[])
        .await
        .unwrap();
    let mut events = Vec::new();
    for (calendar, name) in [(None, "phone.ics"), (Some(private), "mine.ics")] {
        let (id, tag) = (Uuid::now_v7(), Uuid::now_v7());
        sqlx::query(
            "INSERT INTO events(household_id,id,href,uid,etag,payload,calendar_id)
             VALUES ($1,$2,$3,'pickup@example',$4,$5,$6)",
        )
        .bind(home)
        .bind(id)
        .bind(name)
        .bind(tag)
        .bind(PICKUP)
        .bind(calendar)
        .execute(tx.conn())
        .await
        .unwrap();
        events.push((id, tag, calendar));
    }
    tx.commit().await.unwrap();
    let before = (
        all(&ctx, home, EVENTS).await,
        all(&ctx, home, CALENDARS).await,
    );

    upgrade(&db, Calendar::default().migrations().len()).await;
    let after = (
        all(&ctx, home, EVENTS).await,
        all(&ctx, home, CALENDARS).await,
    );
    assert_eq!(after, before);
    let mut store = Store::open(&ctx, &anna, false).await.unwrap();
    assert_eq!(store.shared.unwrap().id(), shared);
    assert_eq!(store.private.unwrap().id(), private);
    for (id, tag, calendar) in events {
        let found = store.stored(id).await.unwrap().unwrap();
        assert_eq!((found.etag, found.calendar_id), (tag, calendar));
    }
    store.commit().await.unwrap();
    // Nothing is made twice, also by the daily job.
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, CALENDARS).await, before.1);
}

/// Both subscription tables are behind household isolation.
#[tokio::test]
async fn other_household_reads_no_subscription() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let other = homes.create("Other").await.unwrap().id;
    let (calendar, request) = (Uuid::now_v7(), Uuid::now_v7());
    let scope = TxScope::for_job(home, "calendar.test");
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query(
        "INSERT INTO calendars(household_id,id,account_id,added,name,colour)
         VALUES ($1,$2,$3,true,'School','red')",
    )
    .bind(home)
    .bind(calendar)
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("INSERT INTO subscriptions(household_id,calendar_id,address) VALUES ($1,$2,$3)")
        .bind(home)
        .bind(calendar)
        .bind(vec![1_u8; 48])
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO subscription_requests(household_id,id,private_id,asked_at)
         VALUES ($1,$2,$3,now())",
    )
    .bind(home)
    .bind(request)
    .bind(calendar)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for table in ["subscriptions", "subscription_requests"] {
        let query = match table {
            "subscriptions" => "SELECT count(*)::text FROM subscriptions",
            _ => "SELECT count(*)::text FROM subscription_requests",
        };
        assert_eq!(all(&ctx, other, query).await, ["0"], "{table}");
        assert_eq!(all(&ctx, home, query).await, ["1"], "{table}");
    }
}

/// A sealed address opens only for the household and calendar that it was sealed for.
#[tokio::test]
async fn address_opens_only_for_its_calendar() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let other = homes.create("Other").await.unwrap().id;
    let calendar = Uuid::now_v7();
    let secret = "https://school.example/private/feed.ics?token=secret";
    let sealed = crate::subscriptions::seal_address(&ctx, home.uuid(), calendar, secret).unwrap();
    assert!(
        !sealed
            .windows(secret.len())
            .any(|part| part == secret.as_bytes())
    );
    assert_eq!(
        crate::subscriptions::open_address(&ctx, home.uuid(), calendar, &sealed).unwrap(),
        secret
    );
    for (household, id) in [
        (home.uuid(), Uuid::now_v7()),
        (other.uuid(), calendar),
        (other.uuid(), Uuid::now_v7()),
    ] {
        assert!(
            crate::subscriptions::open_address(&ctx, household, id, &sealed).is_err(),
            "{household} {id}"
        );
    }
    let mut changed = sealed.clone();
    changed[10] ^= 1;
    assert!(crate::subscriptions::open_address(&ctx, home.uuid(), calendar, &changed).is_err());
    // A value sealed for the address purpose does not open as a server name, and vice versa.
    assert!(crate::subscriptions::open_server(&ctx, home.uuid(), calendar, &sealed).is_err());
}

/// An added calendar of this person: its row and who owns it.
async fn club(ctx: &ModuleCtx, person: &Principal) -> Uuid {
    let (home, id) = (person.household_id().unwrap(), Uuid::now_v7());
    let scope = TxScope::for_job(home, "calendar.test");
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query(
        "INSERT INTO calendars(household_id,id,account_id,added,name,colour)
         VALUES ($1,$2,$3,true,'Club','red')",
    )
    .bind(home)
    .bind(id)
    .bind(person.account_id().unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    let owner = SubjectRef::new("core/account", person.account_id().unwrap().uuid());
    let owns = TupleKey::new(crate::ADDED.object(id), "owner", owner);
    let authz = ctx.authz().unwrap();
    authz
        .write_scoped(&mut tx, &scope, &[TupleWrite::permanent(owns)], &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// The SDK makes, finds, marks and deletes the default calendars through a view. It must do
/// that with the rows of the default ones only.
#[tokio::test]
async fn default_calendars_ignore_added_ones() {
    const MARKED: &str =
        "SELECT added::text FROM calendars WHERE left_at IS NOT NULL AND account_id IS NOT NULL";
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.members");
    let mut added = Vec::new();
    for person in [&anna, &bert, &anna] {
        added.push(club(&ctx, person).await);
    }
    // One without an owner, which must not be taken for the shared one.
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("UPDATE calendars SET account_id=NULL WHERE id=$1")
        .bind(added[1])
        .execute(tx.conn())
        .await
        .unwrap();
    let security: Vec<(String, bool)> = sqlx::query_as(
        "SELECT current_user::text,rolsuper OR rolbypassrls FROM pg_roles
         WHERE rolname=current_user",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert!(!security[0].1, "{security:?}");
    tx.commit().await.unwrap();
    for person in [&anna, &bert] {
        let store = Store::open(&ctx, person, false).await.unwrap();
        let own = [store.shared.unwrap().id(), store.private.unwrap().id()];
        assert!(own.iter().all(|id| !added.contains(id)));
    }
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    let all_rows = "SELECT id::text FROM calendars";
    assert_eq!(all(&ctx, home, all_rows).await.len(), 6);

    // Another household sees none of them through the view either.
    let homes = Households::new(db.db().clone());
    let other = homes.create("Other").await.unwrap().id;
    let view = "SELECT id::text FROM default_calendars";
    assert_eq!(all(&ctx, other, view).await, Vec::<String>::new());
    assert_eq!(all(&ctx, home, view).await.len(), 3);

    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE account_id=$1")
        .bind(anna.account_id().unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, MARKED).await, ["false"]);
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query(
        "UPDATE default_calendars SET left_at=now()-interval '31 days' WHERE left_at IS NOT NULL",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, all_rows).await.len(), 5);
    assert_eq!(
        all(&ctx, home, "SELECT id::text FROM calendars WHERE added")
            .await
            .len(),
        3
    );
}

/// An event names the calendar that it is in. A query that knows nothing of added calendars
/// therefore misses their events and gives them to nobody.
#[tokio::test]
async fn query_without_the_calendar_shows_too_little() {
    use stube_sdk::exports::ExportTarget::{Account, Household};
    let (_db, ctx, [anna, bert], [mine, shared, _]) = exporting().await;
    let home = anna.household_id().unwrap();
    let (club, event) = (club(&ctx, &anna).await, Uuid::now_v7());
    let mut store = Store::open(&ctx, &anna, true).await.unwrap();
    let place = store.numbered(club).unwrap();
    store.put(place, event, None, PICKUP).await.unwrap();
    store.commit().await.unwrap();
    let days = stube_ical::Window::days("2027-03-01", "2027-04-01", "UTC").unwrap();
    let seen = async |store: &mut Store| {
        let places: Vec<_> = store.places().collect();
        let budget = crate::occurrences::budget();
        let scan = store.scan(&places, &days, budget, |event, _, _| vec![event.id]);
        scan.await.unwrap().found
    };
    let mut store = Store::open(&ctx, &anna, true).await.unwrap();
    assert_eq!(seen(&mut store).await, [mine, shared, event]);
    assert!(store.stored(event).await.unwrap().is_some());
    // As if the added ones had been forgotten.
    store.added.clear();
    assert_eq!(seen(&mut store).await, [mine, shared]);
    assert!(store.stored(event).await.unwrap().is_none());
    assert_eq!(
        store
            .delete(event, Uuid::now_v7())
            .await
            .unwrap_err()
            .status(),
        404
    );
    let listed = store.places().collect::<Vec<_>>();
    assert_eq!(store.described(&ctx, &listed).await.unwrap().len(), 2);
    drop(store);

    // Everyone else, with every query as it is.
    let mut store = Store::open(&ctx, &bert, true).await.unwrap();
    assert!(!seen(&mut store).await.contains(&event));
    assert!(store.stored(event).await.unwrap().is_none());
    assert!(store.numbered(club).is_err());
    // The same name and UID are free for him, and the limit is that of his calendar.
    let place = store.shared.unwrap();
    let source = PICKUP.replace("pickup@", "other@");
    store
        .put(place, Uuid::now_v7(), None, &source)
        .await
        .unwrap();
    drop(store);
    for target in [Household, Account(bert.account_id().unwrap())] {
        let files = exported(&ctx, &bert, target).await;
        let text = format!("{files:?}");
        assert!(
            !text.contains(&event.to_string()) && !text.contains("Club"),
            "{text}"
        );
    }

    // The daily index reads every event, and tells nobody.
    let scope = TxScope::for_job(home, "calendar.index");
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("UPDATE events SET indexed=false,first_start=NULL,last_end=NULL")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    crate::index::fill(&ctx, &scope).await.unwrap();
    let left = "SELECT id::text FROM events WHERE NOT indexed";
    assert_eq!(all(&ctx, home, left).await, Vec::<String>::new());

    // A purge of the household leaves none behind, and does not trip over the view.
    let mut tx = ctx.begin(&scope).await.unwrap();
    stube_sdk::purge::default_purge(&mut tx, "calendar")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        all(&ctx, home, "SELECT id::text FROM calendars").await,
        Vec::<String>::new()
    );
    assert_eq!(
        all(&ctx, home, "SELECT id::text FROM events").await,
        Vec::<String>::new()
    );
}

/// Moves the days on which Anna left or deleted something into the past.
async fn days_ago(ctx: &ModuleCtx, scope: &TxScope, days: i32) {
    let mut tx = ctx.begin(scope).await.unwrap();
    for column in ["left_at", "deleted_at"] {
        let statement = format!(
            "UPDATE calendars SET {column}=now()-make_interval(days=>$1)
             WHERE added AND {column} IS NOT NULL"
        );
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(days)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// One event in each of two calendars that this person adds.
async fn two_clubs(ctx: &ModuleCtx, person: &Principal) -> [(Uuid, Uuid); 2] {
    let mut made = Vec::new();
    for _ in 0..2 {
        let (club, event) = (club(ctx, person).await, Uuid::now_v7());
        let mut store = Store::open(ctx, person, true).await.unwrap();
        let place = store.numbered(club).unwrap();
        store.put(place, event, None, PICKUP).await.unwrap();
        store.commit().await.unwrap();
        made.push((club, event));
    }
    made.try_into().unwrap()
}

async fn membership(db: &TestDb, person: &Principal, statement: &'static str) {
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query(statement)
        .bind(person.household_id().unwrap())
        .bind(person.account_id().unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

const LEAVE: &str = "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2";
const CLUBS: &str = "SELECT id::text FROM calendars WHERE added ORDER BY id";
const CLUB_EVENTS: &str = "SELECT e.id::text FROM events e JOIN calendars c
    ON c.household_id=e.household_id AND c.id=e.calendar_id WHERE c.added ORDER BY e.id";
const CLUB_OWNERS: &str = "SELECT object_id::text FROM core.authz_tuples
    WHERE object_type='calendar/added' ORDER BY object_id";

#[tokio::test]
async fn calendar_is_gone_after_30_days() {
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let [(gone, _), (kept, event)] = two_clubs(&ctx, &anna).await;
    let theirs = club(&ctx, &bert).await;
    let mut tx = ctx.begin(&scope).await.unwrap();
    crate::ADDED
        .delete(&ctx, &mut tx, &anna, gone)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    days_ago(&ctx, &scope, 29).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, CLUBS).await.len(), 3);
    days_ago(&ctx, &scope, 31).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    let left = [kept, theirs].map(|id| id.to_string());
    assert_eq!(all(&ctx, home, CLUBS).await, left);
    assert_eq!(all(&ctx, home, CLUB_EVENTS).await, [event.to_string()]);
    assert_eq!(all(&ctx, home, CLUB_OWNERS).await, left);

    // No event arrived: the job sees for itself who left, and the days begin then.
    membership(&db, &anna, LEAVE).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    days_ago(&ctx, &scope, 29).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, CLUBS).await, left);
    days_ago(&ctx, &scope, 31).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, CLUBS).await, left[1..]);
    assert_eq!(all(&ctx, home, CLUB_EVENTS).await, Vec::<String>::new());
    // The core kept her right for a return. It went with the calendar.
    let held = "SELECT object_id::text FROM core.authz_held_tuples
        WHERE object_type='calendar/added'";
    assert_eq!(all(&ctx, home, held).await, Vec::<String>::new());
}

#[tokio::test]
async fn added_calendars_wait_for_a_guest() {
    let (db, ctx, [anna, _], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let [(club, event), _] = two_clubs(&ctx, &anna).await;
    let role = |role: &'static str| membership(&db, &anna, role);
    role("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2").await;
    // As if she had left long ago and came back as a guest.
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("UPDATE calendars SET left_at=now()-interval '31 days' WHERE added")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, CLUBS).await.len(), 2);
    // What a guest finds is in `returning_owner_finds_added_calendars`.
    role("UPDATE core.memberships SET role='member' WHERE household_id=$1 AND account_id=$2").await;
    let mut store = Store::open(&ctx, &anna, true).await.unwrap();
    assert!(store.numbered(club).is_ok());
    assert!(store.stored(event).await.unwrap().is_some());
}

/// Lets someone else see or change an added calendar, as a share does.
async fn let_in(ctx: &ModuleCtx, scope: &TxScope, club: Uuid, role: &str, person: &Principal) {
    let person = SubjectRef::new("core/account", person.account_id().unwrap().uuid());
    share(ctx, scope, club, role, person).await;
}

async fn share(ctx: &ModuleCtx, scope: &TxScope, club: Uuid, role: &str, who: SubjectRef) {
    let share = TupleKey::new(crate::ADDED.object(club), role, who);
    let mut tx = ctx.begin(scope).await.unwrap();
    let share = TupleWrite::permanent(share);
    let authz = ctx.authz().unwrap();
    let written = authz.write_scoped(&mut tx, scope, &[share], &[]).await;
    written.unwrap();
    tx.commit().await.unwrap();
}

async fn finds(ctx: &ModuleCtx, person: &Principal, club: Uuid) -> bool {
    let store = Store::open(ctx, person, false).await.unwrap();
    store.numbered(club).is_ok()
}

const JOIN: &str = "INSERT INTO core.memberships (household_id,account_id,role,created_at)
    VALUES ($1,$2,'member',now())";
const GUEST: &str =
    "UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2";
const NOBODYS: &str = "SELECT id::text FROM calendars WHERE added AND account_id IS NULL";

#[tokio::test]
async fn shared_calendar_outlives_its_owner() {
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let other = joined(&db, home, Role::Member).await;
    let scope = TxScope::for_job(home, "calendar.added");
    let [(club, event), (alone, _)] = two_clubs(&ctx, &anna).await;
    let deleted = self::club(&ctx, &anna).await;
    for club in [club, deleted] {
        let_in(&ctx, &scope, club, "editor", &bert).await;
    }
    let mut tx = ctx.begin(&scope).await.unwrap();
    let done = crate::ADDED.delete(&ctx, &mut tx, &anna, deleted).await;
    done.unwrap();
    tx.commit().await.unwrap();
    membership(&db, &anna, LEAVE).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert!(finds(&ctx, &bert, club).await);
    // Back in time, it is hers with the same audience.
    membership(&db, &anna, JOIN).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert!(finds(&ctx, &anna, club).await && finds(&ctx, &bert, club).await);

    membership(&db, &anna, LEAVE).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    days_ago(&ctx, &scope, 31).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    // The one that only she saw is gone, and so is the one that she had deleted.
    assert!(!finds(&ctx, &bert, alone).await);
    assert_eq!(all(&ctx, home, CLUBS).await, [club.to_string()]);
    assert_eq!(all(&ctx, home, NOBODYS).await, [club.to_string()]);
    assert_eq!(all(&ctx, home, CLUB_EVENTS).await, [event.to_string()]);
    // Bert changes events as before. The calendar itself is nobody's.
    let mut store = Store::open(&ctx, &bert, true).await.unwrap();
    let place = store.numbered(club).unwrap();
    let id = Uuid::now_v7();
    let text = PICKUP.replace("UID:", "UID:second-");
    store.put(place, id, None, &text).await.unwrap();
    store.commit().await.unwrap();
    let mut tx = ctx.begin(&scope).await.unwrap();
    for person in [&anna, &bert, &other] {
        let refused = crate::ADDED.delete(&ctx, &mut tx, person, club).await;
        assert_eq!(refused.unwrap_err().status().as_u16(), 403);
        let renamed = crate::ADDED
            .change(&mut tx, person, club, Some("Mine"), &[])
            .await;
        assert_eq!(renamed.unwrap_err().status().as_u16(), 403);
    }
    drop(tx);
    // Who could not see it still cannot, and she has no right that is left over.
    membership(&db, &anna, JOIN).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    for person in [&anna, &other] {
        assert!(!finds(&ctx, person, club).await);
    }
}

#[tokio::test]
async fn calendar_that_nobody_sees_is_deleted() {
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let [(club, _), _] = two_clubs(&ctx, &anna).await;
    let_in(&ctx, &scope, club, "viewer", &bert).await;
    membership(&db, &anna, LEAVE).await;
    let later = async |days| {
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        days_ago(&ctx, &scope, days).await;
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        all(&ctx, home, CLUBS).await.len()
    };
    assert_eq!(later(31).await, 1);
    // For a while he is a guest and cannot see it. He gets it back.
    membership(&db, &bert, GUEST).await;
    assert_eq!(later(29).await, 1);
    let back = "UPDATE core.memberships SET role='member' WHERE household_id=$1 AND account_id=$2";
    membership(&db, &bert, back).await;
    assert_eq!(later(31).await, 1);
    assert!(finds(&ctx, &bert, club).await);
    membership(&db, &bert, LEAVE).await;
    assert_eq!(later(29).await, 1);
    assert_eq!(later(31).await, 0);
}

/// Waits until a statement in this database waits for a lock, so that the test and not the
/// clock decides who is first.
async fn someone_waits(db: &TestDb) {
    loop {
        let mut tx = db.db().instance_tx().await.unwrap();
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid
             WHERE NOT l.granted AND a.datname=current_database())",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        if waiting {
            return;
        }
        tokio::task::yield_now().await;
    }
}

/// The job and a return meet on the last day. Whoever gets the household's lock first wins,
/// and in both orders the calendar has one owner or none, never two and never a deleted one.
#[tokio::test]
async fn late_return_makes_no_second_owner() {
    for returns_first in [true, false] {
        let (db, ctx, [anna, bert], _) = exporting().await;
        let home = anna.household_id().unwrap();
        let scope = TxScope::for_job(home, "calendar.added");
        let club = club(&ctx, &anna).await;
        let_in(&ctx, &scope, club, "editor", &bert).await;
        membership(&db, &anna, LEAVE).await;
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        days_ago(&ctx, &scope, 31).await;
        if returns_first {
            let mut back = db.db().instance_tx().await.unwrap();
            sqlx::query(JOIN)
                .bind(home)
                .bind(anna.account_id().unwrap())
                .execute(back.conn())
                .await
                .unwrap();
            let job = async { crate::ADDED.tidy(&ctx, &scope).await.unwrap() };
            tokio::join!(job, async {
                someone_waits(&db).await;
                back.commit().await.unwrap();
            });
        } else {
            let mut tx = ctx.begin(&scope).await.unwrap();
            crate::ADDED.tidy_in(&ctx, &mut tx, &scope).await.unwrap();
            tokio::join!(membership(&db, &anna, JOIN), async {
                someone_waits(&db).await;
                tx.commit().await.unwrap();
            });
        }
        let left = if returns_first {
            vec![anna.account_id().unwrap().uuid().to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(all(&ctx, home, OWNERS).await, left);
        assert_eq!(all(&ctx, home, NOBODYS).await.is_empty(), returns_first);
        assert_eq!(finds(&ctx, &anna, club).await, returns_first);
        assert!(finds(&ctx, &bert, club).await);
    }
}

const OWNERS: &str = "SELECT subject_id::text FROM core.authz_tuples
    WHERE object_type='calendar/added' AND relation='owner'";

async fn takes_over(ctx: &ModuleCtx, tx: &mut HouseholdTx, who: &Principal, club: Uuid) -> u16 {
    match crate::ADDED.take_over(ctx, tx, who, club).await {
        Ok(()) => 200,
        Err(problem) => problem.status().as_u16(),
    }
}

/// Whoever gets the household's lock first wins. She is back in time and it stays hers, or
/// the job was first and he has it. In no order are there two owners.
#[tokio::test]
async fn take_over_during_a_return() {
    for (job_ran, returns_first) in [(false, true), (true, true), (true, false)] {
        let (db, ctx, [anna, bert], _) = exporting().await;
        let home = anna.household_id().unwrap();
        let scope = TxScope::for_job(home, "calendar.added");
        let club = club(&ctx, &anna).await;
        let_in(&ctx, &scope, club, "editor", &bert).await;
        membership(&db, &anna, LEAVE).await;
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        days_ago(&ctx, &scope, 31).await;
        if job_ran {
            crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        }
        let mut tx = ctx.begin(&scope).await.unwrap();
        if returns_first {
            let mut back = db.db().instance_tx().await.unwrap();
            sqlx::query(JOIN)
                .bind(home)
                .bind(anna.account_id().unwrap())
                .execute(back.conn())
                .await
                .unwrap();
            let (status, ()) = tokio::join!(takes_over(&ctx, &mut tx, &bert, club), async {
                someone_waits(&db).await;
                back.commit().await.unwrap();
            });
            assert_eq!(status, if job_ran { 200 } else { 409 });
            tx.commit().await.unwrap();
        } else {
            assert_eq!(takes_over(&ctx, &mut tx, &bert, club).await, 200);
            tokio::join!(membership(&db, &anna, JOIN), async {
                someone_waits(&db).await;
                tx.commit().await.unwrap();
            });
        }
        // The job changes nothing about it afterwards.
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        let owner = if job_ran { &bert } else { &anna };
        let owner = owner.account_id().unwrap().uuid().to_string();
        assert_eq!(all(&ctx, home, OWNERS).await, std::slice::from_ref(&owner));
        let row = "SELECT account_id::text FROM calendars WHERE added";
        assert_eq!(all(&ctx, home, row).await, [owner]);
        assert_eq!(finds(&ctx, &anna, club).await, !job_ran);
        assert!(finds(&ctx, &bert, club).await);
    }
}

/// Two people ask at the same moment, in both orders.
#[tokio::test]
async fn only_one_of_two_takes_it_over() {
    for swapped in [false, true] {
        let (db, ctx, [anna, bert], _) = exporting().await;
        let home = anna.household_id().unwrap();
        let carl = joined(&db, home, Role::Member).await;
        let scope = TxScope::for_job(home, "calendar.added");
        let club = club(&ctx, &anna).await;
        for person in [&bert, &carl] {
            let_in(&ctx, &scope, club, "editor", person).await;
        }
        membership(&db, &anna, LEAVE).await;
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        days_ago(&ctx, &scope, 31).await;
        crate::ADDED.tidy(&ctx, &scope).await.unwrap();
        let (one, two) = if swapped {
            (&carl, &bert)
        } else {
            (&bert, &carl)
        };
        let mut first = ctx.begin(&scope).await.unwrap();
        let mut second = ctx.begin(&scope).await.unwrap();
        assert_eq!(takes_over(&ctx, &mut first, one, club).await, 200);
        let (late, ()) = tokio::join!(takes_over(&ctx, &mut second, two, club), async {
            someone_waits(&db).await;
            first.commit().await.unwrap();
        });
        assert_eq!(late, 409);
        let owner = one.account_id().unwrap().uuid().to_string();
        assert_eq!(all(&ctx, home, OWNERS).await, [owner]);
    }
}

/// His role changes while he waits. What he was when the request began does not count.
#[tokio::test]
async fn take_over_asks_what_the_caller_is_now() {
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let club = club(&ctx, &anna).await;
    let_in(&ctx, &scope, club, "editor", &bert).await;
    membership(&db, &anna, LEAVE).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    days_ago(&ctx, &scope, 31).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    let mut tx = ctx.begin(&scope).await.unwrap();
    let mut change = db.db().instance_tx().await.unwrap();
    sqlx::query(GUEST)
        .bind(home)
        .bind(bert.account_id().unwrap())
        .execute(change.conn())
        .await
        .unwrap();
    let (status, ()) = tokio::join!(takes_over(&ctx, &mut tx, &bert, club), async {
        someone_waits(&db).await;
        change.commit().await.unwrap();
    });
    assert_eq!(status, 404);
    drop(tx);
    assert_eq!(all(&ctx, home, OWNERS).await, Vec::<String>::new());
}

#[tokio::test]
async fn guest_export_leaves_out_a_shared_calendar() {
    use stube_sdk::exports::ExportTarget::Account;
    let (db, ctx, [anna, bert], _) = exporting().await;
    let account = Account(anna.account_id().unwrap());
    let scope = TxScope::for_job(anna.household_id().unwrap(), "calendar.added");
    let [(shared, _), (alone, _)] = two_clubs(&ctx, &anna).await;
    let_in(&ctx, &scope, shared, "editor", &bert).await;
    let in_export = async |club: Uuid| {
        let files = exported(&ctx, &anna, account).await;
        let folder = format!("calendar/added/{club}/");
        files
            .iter()
            .filter(|(name, _)| name.starts_with(&folder))
            .count()
    };
    assert_eq!(in_export(shared).await, 2);
    membership(&db, &anna, GUEST).await;
    let mut store = Store::open(&ctx, &bert, true).await.unwrap();
    let place = store.numbered(shared).unwrap();
    let text = PICKUP.replace("UID:", "UID:later-");
    store.put(place, Uuid::now_v7(), None, &text).await.unwrap();
    store.commit().await.unwrap();
    // Neither its events nor its name, and nothing says that something is missing.
    assert_eq!(in_export(shared).await, 0);
    assert_eq!(in_export(alone).await, 2);
    let back = "UPDATE core.memberships SET role='member' WHERE household_id=$1 AND account_id=$2";
    membership(&db, &anna, back).await;
    assert_eq!(in_export(shared).await, 3);
}

#[tokio::test]
async fn household_export_holds_only_what_everyone_sees() {
    use stube_sdk::exports::ExportTarget::Household;
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let before = exported(&ctx, &bert, Household).await;
    let [(children, event), (club, _)] = two_clubs(&ctx, &anna).await;
    // Bert asks for the export. That he can see one himself does not put it in.
    let_in(&ctx, &scope, club, "editor", &bert).await;
    assert_eq!(exported(&ctx, &bert, Household).await, before);

    let everyone = SubjectRef::new("core/household", home.uuid()).with_relation("edit");
    share(&ctx, &scope, children, "viewer", everyone).await;
    let about = r#"{"colour":"red","name":"Club"}"#;
    let folder = format!("calendar/added/{children}");
    let mut whole = before;
    whole.push((format!("{folder}/{event}.ics"), PICKUP.to_owned()));
    whole.push((format!("{folder}/calendar.json"), about.to_owned()));
    whole.sort();
    assert_eq!(exported(&ctx, &bert, Household).await, whole);

    // It stays in while its owner is away, and after that.
    membership(&db, &anna, LEAVE).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(exported(&ctx, &bert, Household).await, whole);
    days_ago(&ctx, &scope, 31).await;
    crate::ADDED.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(all(&ctx, home, NOBODYS).await.len(), 2);
    assert_eq!(exported(&ctx, &bert, Household).await, whole);
}

#[tokio::test]
async fn household_export_leaves_out_a_deleted_calendar() {
    use stube_sdk::exports::ExportTarget::Household;
    let (_db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let before = exported(&ctx, &bert, Household).await;
    let [(club, _), _] = two_clubs(&ctx, &anna).await;
    let everyone = SubjectRef::new("core/household", home.uuid()).with_relation("edit");
    share(&ctx, &scope, club, "editor", everyone.clone()).await;
    let files = exported(&ctx, &bert, Household).await;
    assert_eq!(files.len(), before.len() + 2);
    let mut tx = ctx.begin(&scope).await.unwrap();
    let done = crate::ADDED.delete(&ctx, &mut tx, &anna, club).await;
    done.unwrap();
    tx.commit().await.unwrap();
    // Also with a share that was written just after the deletion.
    share(&ctx, &scope, club, "editor", everyone).await;
    assert_eq!(exported(&ctx, &bert, Household).await, before);
}

#[tokio::test]
async fn account_export_holds_my_added_calendars() {
    use stube_sdk::exports::ExportTarget::Account;
    let (db, ctx, [anna, bert], [mine, ..]) = exporting().await;
    let account = Account(anna.account_id().unwrap());
    let scope = TxScope::for_job(anna.household_id().unwrap(), "calendar.added");
    let [(club, event), (deleted, _)] = two_clubs(&ctx, &anna).await;
    two_clubs(&ctx, &bert).await;
    let mut tx = ctx.begin(&scope).await.unwrap();
    let done = crate::ADDED.delete(&ctx, &mut tx, &anna, deleted).await;
    done.unwrap();
    tx.commit().await.unwrap();
    let about = r#"{"colour":"red","name":"Club"}"#;
    let whole = [
        (format!("calendar/added/{club}/{event}.ics"), PICKUP),
        (format!("calendar/added/{club}/calendar.json"), about),
        (format!("calendar/private/{mine}.ics"), PICKUP),
    ]
    .map(|(name, text)| (name, text.to_owned()));
    assert_eq!(exported(&ctx, &anna, account).await, whole);
    // A guest cannot open it, and gets it out: nobody else sees it.
    let guest = "UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2";
    membership(&db, &anna, guest).await;
    assert_eq!(exported(&ctx, &anna, account).await, whole);
    // An export that was asked for before she left.
    membership(&db, &anna, LEAVE).await;
    assert_eq!(exported(&ctx, &anna, account).await, []);
}

#[test]
fn phones_get_the_colours_of_the_screens() {
    let tokens = include_str!("../../../../design/tokens/semantic.light.tokens.json");
    let tokens: Value = serde_json::from_str(tokens).unwrap();
    for colour in crate::calendars::CalendarColour::ALL {
        let token = &tokens["color"][format!("swatch-{}", colour.name())];
        let edge = format!("#{:06x}", colour.edge());
        assert_eq!(token["$value"]["hex"], edge, "{}", colour.name());
    }
}

/// While a file travels, a person who could change the calendar can lose that or all of it.
#[tokio::test]
async fn long_request_asks_again_what_the_caller_may_do() {
    let (db, ctx) = setup().await;
    let home = Households::new(db.db().clone()).create("A").await.unwrap();
    let anna = joined(&db, home.id, Role::Member).await;
    let ben = joined(&db, home.id, Role::Member).await;
    let mut store = Store::open(&ctx, &anna, true).await.unwrap();
    let club = crate::ADDED.create(&ctx, &mut store.tx, &anna, "Club", &[("colour", "red")]);
    let club = club.await.unwrap().id;
    store.commit().await.unwrap();
    let scope = TxScope::for_job(home.id, "test");
    for (role, status) in [("editor", None), ("viewer", Some(403)), ("", Some(404))] {
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.authz_tuples WHERE relation IN ('viewer','editor')")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        if !role.is_empty() {
            let_in(&ctx, &scope, club, role, &ben).await;
        }
        let mut store = Store::open(&ctx, &ben, true).await.unwrap();
        let place = crate::Place::new(club, crate::calendars::CalendarKind::Added, true);
        let still = store.still(&ctx, &ben, place, "edit").await;
        assert_eq!(still.err().map(|problem| problem.status().as_u16()), status);
    }
}

/// A share that comes at the same moment is seen, or waits for the import.
#[tokio::test]
async fn import_waits_for_a_share_before_it_takes_private_events() {
    let (db, ctx, [anna, bert], _) = exporting().await;
    let scope = TxScope::for_job(anna.household_id().unwrap(), "calendar.added");
    let club = club(&ctx, &anna).await;
    let person = SubjectRef::new("core/account", bert.account_id().unwrap().uuid());
    let share = TupleKey::new(crate::ADDED.object(club), "viewer", person);
    let share = [TupleWrite::permanent(share)];
    let mut sharing = ctx.begin(&scope).await.unwrap();
    let authz = ctx.authz().unwrap();
    let written = authz.write_scoped(&mut sharing, &scope, &share, &[]).await;
    written.unwrap();
    let args = serde_json::json!({
        "calendar": format!("stube:calendar:added:{club}"),
        "ical": PICKUP.replace("BEGIN:VEVENT", "BEGIN:VEVENT\r\nCLASS:PRIVATE"),
        "dry_run": false,
    });
    let calendar = Calendar::default();
    calendar.start(ctx.clone()).await.unwrap();
    let caller = call(anna.clone());
    let import = calendar.call_tool(&caller, "import_events", args);
    let both = async {
        tokio::join!(import, async {
            someone_waits(&db).await;
            sharing.commit().await.unwrap();
        })
    };
    let (report, ()) = tokio::time::timeout(std::time::Duration::from_secs(20), both)
        .await
        .expect("the import did not wait for the share");
    let report = report.unwrap();
    assert_eq!((&report["new"], &report["private"]), (&0.into(), &1.into()));
    let mut store = Store::open(&ctx, &bert, false).await.unwrap();
    let place = store.numbered(club).unwrap();
    assert_eq!(store.described(&ctx, &[place]).await.unwrap()[0].events, 0);
}

/// Both orders end with nobody but the owner, whoever gets the household's lock first.
#[tokio::test]
async fn share_during_a_deletion_ends_with_it() {
    let shares = "SELECT subject_id::text FROM core.authz_tuples
        WHERE object_type='calendar/added' AND relation<>'owner'";
    for shares_first in [true, false] {
        let (db, ctx, [anna, bert], _) = exporting().await;
        let home = anna.household_id().unwrap();
        let scope = TxScope::for_job(home, "calendar.added");
        let club = club(&ctx, &anna).await;
        let person = SubjectRef::new("core/account", bert.account_id().unwrap().uuid());
        let key = TupleKey::new(crate::ADDED.object(club), "editor", person);
        let share = [TupleWrite::permanent(key)];
        let authz = ctx.authz().unwrap();
        let mut sharing = ctx.begin(&scope).await.unwrap();
        let mut deleting = ctx.begin(&scope).await.unwrap();
        if shares_first {
            let written = authz.write_scoped(&mut sharing, &scope, &share, &[]).await;
            written.unwrap();
            let delete = async {
                let done = crate::ADDED.delete(&ctx, &mut deleting, &anna, club).await;
                done.unwrap();
                deleting.commit().await.unwrap();
            };
            tokio::join!(delete, async {
                someone_waits(&db).await;
                sharing.commit().await.unwrap();
            });
        } else {
            let done = crate::ADDED.delete(&ctx, &mut deleting, &anna, club).await;
            done.unwrap();
            let write = async {
                let written = authz.write_scoped(&mut sharing, &scope, &share, &[]).await;
                written.unwrap();
                sharing.commit().await.unwrap();
            };
            tokio::join!(write, async {
                someone_waits(&db).await;
                deleting.commit().await.unwrap();
            });
        }
        assert!(!finds(&ctx, &bert, club).await);
        assert_eq!(all(&ctx, home, shares).await.is_empty(), shares_first);
        let mut tx = ctx.begin(&scope).await.unwrap();
        // Only the owner, and only once.
        let refused = crate::ADDED.restore(&ctx, &mut tx, &bert, club).await;
        assert_eq!(refused.unwrap_err().status().as_u16(), 404);
        let back = crate::ADDED.restore(&ctx, &mut tx, &anna, club).await;
        back.unwrap();
        tx.commit().await.unwrap();
        assert!(finds(&ctx, &anna, club).await && !finds(&ctx, &bert, club).await);
        assert_eq!(all(&ctx, home, shares).await, Vec::<String>::new());
    }
}

/// How the core's question before a share opens. It never has the calendar's name, and a
/// number that the caller may not have is not hidden from them either.
#[tokio::test]
async fn share_question_without_a_count_says_all_its_events() {
    let (_db, ctx, [anna, bert], _) = exporting().await;
    let [(one, _), (two, _)] = two_clubs(&ctx, &anna).await;
    let mut store = Store::open(&ctx, &anna, true).await.unwrap();
    let place = store.numbered(two).unwrap();
    let other = PICKUP.replace("UID:", "UID:second-");
    let second = store.put(place, Uuid::now_v7(), None, &other).await;
    second.unwrap();
    store.commit().await.unwrap();
    let empty = club(&ctx, &anna).await;
    let calendar = Calendar::default();
    calendar.start(ctx.clone()).await.unwrap();
    let person = format!("stube:core:account:{}", bert.account_id().unwrap().uuid());
    let home = format!(
        "stube:core:household:{}",
        anna.household_id().unwrap().uuid()
    );
    let [reader, writer] = ["calendar:read", "calendar:write"].map(|scope| {
        Principal::mint(
            PrincipalKind::Agent,
            Jti::new("app"),
            Scopes::from_iter([scope]),
        )
        .with_account_id(anna.account_id().unwrap())
        .with_household_id(anna.household_id().unwrap())
        .with_membership_role(Role::Member)
    });
    let ask = async |caller: &Principal, club: Uuid, subject: &str, role: &str| {
        let args = serde_json::json!({
            "object": format!("stube:calendar:added:{club}"), "subject": subject, "role": role,
        });
        let call = call(caller.clone());
        calendar
            .call_target(&call, "core_share", &args)
            .await
            .unwrap()
    };
    let end = "also those marked private";
    let later = format!("{end}, and by people who join later");
    for (caller, club, subject, role, start) in [
        (&anna, one, &person, "viewer", "Its 1 event can be seen"),
        (
            &anna,
            two,
            &person,
            "editor",
            "All 2 events can be seen and changed",
        ),
        (&anna, two, &home, "viewer", "All 2 events can be seen"),
        (
            &anna,
            two,
            &home,
            "editor",
            "All 2 events can be seen and changed",
        ),
        (
            &anna,
            empty,
            &person,
            "viewer",
            "All its events can be seen",
        ),
        (&reader, two, &person, "viewer", "All 2 events can be seen"),
        // Someone else's, one that does not exist, and an app that may not read: the same.
        (&bert, two, &person, "viewer", "All its events can be seen"),
        (
            &anna,
            Uuid::now_v7(),
            &home,
            "viewer",
            "All its events can be seen",
        ),
        (
            &writer,
            two,
            &person,
            "viewer",
            "All its events can be seen",
        ),
    ] {
        let end = if subject == &home { &later } else { end };
        let said = ask(caller, club, subject, role).await;
        assert_eq!(said, format!("{start}, {end}"));
        // The core cuts a longer answer, and then the end is missing.
        assert!(said.len() + "000000".len() <= 120);
    }
    let raised = serde_json::json!({
        "object": format!("stube:calendar:added:{two}"),
        "subject": person, "role": "viewer", "new_role": "editor",
    });
    let call = call(anna.clone());
    let said = calendar.call_target(&call, "core_update_share", &raised);
    let changed = format!("All 2 events can be seen and changed, {end}");
    assert_eq!(said.await, Some(changed));
}
#[tokio::test]
async fn second_writer_waits_for_event_lock() {
    use std::time::Duration;
    let (db, ctx) = setup().await;
    let home = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let member = joined(&db, home, Role::Member).await;
    let init = Store::open(&ctx, &member, true).await.unwrap();
    init.commit().await.unwrap();
    let mut holder = Store::open(&ctx, &member, true).await.unwrap();
    let place = holder.shared.unwrap();
    crate::lock_events(&mut holder.tx, place).await.unwrap();
    let mut second = Store::open(&ctx, &member, false).await.unwrap();
    let waited = tokio::time::timeout(Duration::from_millis(200), second.lock(place)).await;
    assert!(waited.is_err(), "a second writer did not wait for the lock");
    drop(second);
    holder.commit().await.unwrap();
    let mut third = Store::open(&ctx, &member, false).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), third.lock(place))
        .await
        .expect("the lock was not released")
        .unwrap();
    third.commit().await.unwrap();
}
