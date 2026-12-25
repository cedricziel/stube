use serde_json::{Value, json};
use std::sync::Arc;
use stube_sdk::{
    AccountId, Authz, BoxFuture, Capability, GlobalId, Jti, ModuleCtx, ObjectResolver, Principal,
    PrincipalKind, Problem, Role, SharedMetrics,
    authz::ObjectRef,
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    exports::{ExportSink, ExportTarget, Exporter, FileWriter},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};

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
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module("tasks", Tasks.migrations()),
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
        sqlx::query("INSERT INTO shopping_items(household_id,id,label) VALUES ($1,$2,'Milk')")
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
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| ("core", def))
            .chain([("tasks", &super::item_type())]),
    )
    .unwrap();
    ModuleCtxBuilder::new(
        &Tasks.manifest(),
        json!({}),
        ModuleMetrics::new("tasks", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.db().clone(), "tasks").unwrap(),
    ))
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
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
        let found = Tasks.resolve(&ctx, &scope, &visible).await.unwrap();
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
struct Archive(Vec<u8>);
impl ExportSink for Archive {
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>> {
        assert_eq!(path, "tasks/shopping.json");
        Box::pin(async move { Ok(FileWriter::new(&mut self.0)) })
    }
}

#[tokio::test]
async fn account_exports_omit_shopping() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    insert(&ctx, &a).await;
    let mut archive = Archive::default();
    Tasks
        .export(
            &ctx,
            &a,
            ExportTarget::Account(AccountId::new()),
            &mut archive,
        )
        .await
        .unwrap();
    assert_eq!(archive.0, Vec::<u8>::new());
}

#[tokio::test]
async fn shopping_json_preserves_state() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let milk = insert(&ctx, &a).await;
    insert(&ctx, &b).await;
    let mut archive = Archive::default();
    Tasks
        .export(&ctx, &a, ExportTarget::Household, &mut archive)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&archive.0).unwrap(),
        json!([{"id":milk.uuid().to_string(),"label":"Milk","checked":true,"revision":1}])
    );
}
