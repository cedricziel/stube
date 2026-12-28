use serde_json::{Value, json};
use std::sync::Arc;
use stube_sdk::{
    AccountId, Authz, BoxFuture, Capability, GlobalId, Jti, ModuleCtx, ObjectResolver, Principal,
    PrincipalKind, Problem, Role, SharedMetrics,
    authz::ObjectRef,
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    exports::{ExportSink, ExportTarget, Exporter, FileWriter},
};
use stube_testkit::fakes::{AllModulesOn, NoSealer};

use super::Tasks;
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{Module, TxScope, TxSource, db::sqlx, purge::default_purge};
use uuid::Uuid;

async fn fixture() -> (TestDb, TxScope, TxScope) {
    fixture_at(Tasks::default().migrations()).await
}

async fn fixture_at(migrations: &'static [stube_sdk::Migration]) -> (TestDb, TxScope, TxScope) {
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module("tasks", migrations),
        ],
    )
    .await
    .unwrap();
    let homes = Households::new(db.db().clone());
    let a = homes.create("A").await.unwrap().id;
    let b = homes.create("B").await.unwrap().id;
    (
        db,
        TxScope::for_job(a, "tasks.test"),
        TxScope::for_job(b, "tasks.test"),
    )
}

#[tokio::test]
async fn shopping_isolated_by_household() {
    let (db, a, b) = fixture().await;
    let source = ModuleTxSource::new(db.db().clone(), "tasks").unwrap();
    let id = Uuid::now_v7();
    for scope in [&a, &b] {
        let mut tx = source.begin(scope).await.unwrap();
        sqlx::query("INSERT INTO lists(household_id,id,name) VALUES ($1,$2,'Trip')")
            .bind(scope.household().uuid())
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO shopping_items(household_id,id,label,list_id) VALUES ($1,$2,'Milk',$2)",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let mut tx = source.begin(&a).await.unwrap();
    let row: (bool, i64) = sqlx::query_as(
        "SELECT relforcerowsecurity, (SELECT count(*) FROM shopping_items)
         FROM pg_class WHERE oid='shopping_items'::regclass",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(row, (true, 1));
    default_purge(&mut tx, "tasks").await.unwrap();
    tx.commit().await.unwrap();
    for (scope, count) in [(&a, 0_i64), (&b, 1)] {
        let mut tx = source.begin(scope).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM lists")
                .fetch_one(tx.conn())
                .await
                .unwrap(),
            count
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM shopping_items")
                .fetch_one(tx.conn())
                .await
                .unwrap(),
            count
        );
    }
}

fn context(db: &TestDb) -> ModuleCtx {
    let core = stube_authz::builtins::builtins();
    let schema = stube_authz::schema::compile(core.iter().map(|def| ("core", def)).chain([
        ("tasks", &super::item_type()),
        ("tasks", &super::chores::chore_type()),
    ]))
    .unwrap();
    ModuleCtxBuilder::new(
        &Tasks::default().manifest(),
        json!({}),
        ModuleMetrics::new("tasks", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.db().clone(), "tasks").unwrap(),
    ))
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<()>(Capability::Jobs, Arc::new(()))
    .service::<()>(Capability::Search, Arc::new(()))
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::new(
        stube_db::sealer::PgSealer::new(stube_db::sealer::KeyRing::generate(1).unwrap().0),
    ))))
    .build()
    .unwrap()
}

async fn insert(ctx: &ModuleCtx, scope: &TxScope) -> GlobalId {
    let mut tx = ctx.begin(scope).await.unwrap();
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO shopping_items(household_id,id,label,checked,revision) VALUES ($1,$2,'Milk',true,1)")
        .bind(scope.household()).bind(id).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    GlobalId::from_parts("tasks", "item", id).unwrap()
}

#[tokio::test]
async fn mixed_shopping_resolution_hides_denials() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let local = insert(&ctx, &a).await;
    let foreign = insert(&ctx, &b).await;
    let missing = GlobalId::from_parts("tasks", "item", Uuid::now_v7()).unwrap();
    let ids = [local.clone(), foreign, missing];
    for role in [Role::Member, Role::Guest] {
        let caller = Principal::mint(
            PrincipalKind::User,
            Jti::new("test"),
            ["tasks:read"].into_iter().collect(),
        )
        .with_account_id(AccountId::new())
        .with_household_id(a.household())
        .with_membership_role(role);
        let scope = TxScope::from_principal(&caller).unwrap();
        let mut tx = ctx.begin(&scope).await.unwrap();
        let objects = ids
            .iter()
            .map(|id| ObjectRef::new("tasks/item", id.uuid()))
            .collect::<Vec<_>>();
        let permitted = ctx
            .authz()
            .unwrap()
            .check_batch(&mut tx, &caller, "view", &objects)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let visible = ids
            .iter()
            .zip(permitted)
            .filter(|(_, ok)| *ok)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        let found = Tasks::default()
            .resolve(&ctx, &scope, &visible)
            .await
            .unwrap();
        if role == Role::Guest {
            assert_eq!(visible, Vec::<GlobalId>::new());
        } else {
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].id, local);
            assert_eq!(found[0].title, "Milk");
        }
    }
}

#[derive(Default)]
struct Archive(Vec<u8>, Vec<u8>, Vec<u8>);
impl ExportSink for Archive {
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>> {
        let bytes = match path {
            "tasks/shopping.json" => &mut self.0,
            "tasks/lists.json" => &mut self.2,
            "tasks/chores.json" => &mut self.1,
            _ => panic!("unexpected archive entry"),
        };
        Box::pin(async move { Ok(FileWriter::new(bytes)) })
    }
}

#[tokio::test]
async fn account_exports_omit_shopping() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    insert(&ctx, &a).await;
    let mut archive = Archive::default();
    Tasks::default()
        .export(
            &ctx,
            &a,
            ExportTarget::Account(AccountId::new()),
            &mut archive,
        )
        .await
        .unwrap();
    assert!(archive.0.is_empty() && archive.2.is_empty());
}

#[tokio::test]
async fn shopping_json_preserves_state() {
    let migrations = Tasks::default().migrations();
    let (db, a, b) = fixture_at(&migrations[..2]).await;
    let ctx = context(&db);
    let milk = insert(&ctx, &a).await;
    insert(&ctx, &b).await;
    let bins = chores::bins(&ctx, &a, Uuid::now_v7()).await;
    migrate(db.db(), &[MigrationSource::module("tasks", migrations)])
        .await
        .unwrap();
    let id = Uuid::now_v7();
    for (scope, name) in [(&a, "Trip"), (&b, "Private")] {
        let mut tx = ctx.begin(scope).await.unwrap();
        sqlx::query("INSERT INTO lists(household_id,id,name) VALUES ($1,$2,$3)")
            .bind(scope.household())
            .bind(id)
            .bind(name)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let tent = Uuid::now_v7();
    let mut tx = ctx.begin(&a).await.unwrap();
    sqlx::query(
        "INSERT INTO shopping_items(household_id,id,label,list_id) VALUES ($1,$2,'Tent',$3)",
    )
    .bind(a.household())
    .bind(tent)
    .bind(id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut archive = Archive::default();
    Tasks::default()
        .export(&ctx, &a, ExportTarget::Household, &mut archive)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&archive.2).unwrap(),
        json!([{"id":id,"name":"Trip","revision":0,"legacy":null}])
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&archive.0).unwrap(),
        json!([{"id":milk.uuid(),"label":"Milk","checked":true,"revision":1,"list_id":null},
               {"id":tent,"label":"Tent","checked":false,"revision":0,"list_id":id}])
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&archive.1).unwrap(),
        json!([{"id":bins.uuid(),"title":"Bins","due_on":"2026-12-29","assignee":null,"frequency":"weekly","list_id":null}])
    );
}

#[tokio::test]
async fn deleted_tasks_leave_export_and_resolution() {
    use super::deletions::{Kind, delete};
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let milk = insert(&ctx, &a).await;
    let bins = chores::bins(&ctx, &a, Uuid::now_v7()).await;
    let mut tx = ctx.begin(&a).await.unwrap();
    delete(&mut tx, Kind::Item, milk.uuid(), 1).await.unwrap();
    delete(&mut tx, Kind::Chore, bins.uuid(), 0).await.unwrap();
    let trip = super::lists::save(&mut tx, "Trip", None).await.unwrap();
    super::lists::delete(&mut tx, trip.id, 0).await.unwrap();
    tx.commit().await.unwrap();
    let mut archive = Archive::default();
    Tasks::default()
        .export(&ctx, &a, ExportTarget::Household, &mut archive)
        .await
        .unwrap();
    assert_eq!([&archive.0, &archive.1, &archive.2], [b"[]", b"[]", b"[]"]);
    let items = Tasks::default().resolve(&ctx, &a, &[milk]).await.unwrap();
    let chores = super::chores::Resolver
        .resolve(&ctx, &a, &[bins])
        .await
        .unwrap();
    assert_eq!((items.len(), chores.len()), (0, 0));
}

fn shopper(scope: &TxScope, role: Role) -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("shopping"),
        ["tasks:read", "tasks:write"].into_iter().collect(),
    )
    .with_account_id(AccountId::new())
    .with_household_id(scope.household())
    .with_membership_role(role)
}

#[tokio::test]
async fn second_member_reads_milk() {
    use super::shopping::{Shopping, list};
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let mut shop = Shopping::open(&ctx, &shopper(&a, Role::Member))
        .await
        .unwrap();
    let milk = shop.add(" Milk ").await.unwrap();
    shop.into_transaction().commit().await.unwrap();
    assert_eq!(milk.label, "Milk");
    assert!(!milk.checked);
    assert_eq!(milk.revision, 0);
    let page = list(
        &ctx,
        &shopper(&a, Role::Member),
        &stube_sdk::PageRequest::default(),
    )
    .await
    .unwrap();
    assert_eq!(page.items, [milk]);
    let other = list(
        &ctx,
        &shopper(&b, Role::Member),
        &stube_sdk::PageRequest::default(),
    )
    .await
    .unwrap();
    assert_eq!(other.items.len(), 0);
}

#[tokio::test]
async fn guest_cannot_add_or_read() {
    use super::shopping::{Shopping, list};
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    insert(&ctx, &a).await;
    let guest = shopper(&a, Role::Guest);
    for failure in [
        Shopping::open(&ctx, &guest).await.err().unwrap(),
        list(&ctx, &guest, &stube_sdk::PageRequest::default())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(failure.status().as_u16(), 403);
        assert_eq!(failure.type_uri(), "urn:stube:problem:forbidden");
    }
}

#[tokio::test]
async fn invalid_label_rejected() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let mut shop = super::shopping::Shopping::open(&ctx, &shopper(&a, Role::Member))
        .await
        .unwrap();
    for label in ["  \t", "milk\0", &"ä".repeat(201)] {
        let failure = shop.add(label).await.unwrap_err();
        assert_eq!(failure.status().as_u16(), 400);
        assert_eq!(failure.type_uri(), "urn:stube:problem:validation");
    }
    assert_eq!(
        shop.add(&"ä".repeat(200))
            .await
            .unwrap()
            .label
            .chars()
            .count(),
        200
    );
}

#[tokio::test]
async fn shopping_cursor_is_personal() {
    use super::shopping::list;
    use stube_sdk::PageRequest;
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let user = shopper(&a, Role::Member);
    let first = insert(&ctx, &a).await;
    let second = insert(&ctx, &a).await;
    let mut request = PageRequest {
        cursor: None,
        limit: Some(1),
    };
    let page = list(&ctx, &user, &request).await.unwrap();
    assert_eq!(page.items[0].id, first.uuid());
    request.cursor = page.next_cursor;
    let other = shopper(&a, Role::Member);
    assert_eq!(
        list(&ctx, &other, &request)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        400
    );
    let end = list(&ctx, &user, &request).await.unwrap();
    assert_eq!(end.items[0].id, second.uuid());
    assert_eq!(end.next_cursor, None);
}

mod chores;
