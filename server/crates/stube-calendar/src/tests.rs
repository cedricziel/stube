use super::{Calendar, Store};
use std::sync::Arc;
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    AccountId, Capability, HouseholdId, Module, ModuleCtx, Principal, PrincipalKind, SharedMetrics,
    authz::Authz,
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    principal::{Jti, Role, Scopes},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};

async fn setup() -> (TestDb, ModuleCtx) {
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module("calendar", Calendar.migrations()),
        ],
    )
    .await
    .unwrap();
    let schema = stube_authz::schema::compile(
        stube_authz::builtins::builtins()
            .iter()
            .map(|def| ("core", def)),
    )
    .unwrap();
    let ctx = ModuleCtxBuilder::new(
        &Calendar.manifest(),
        ().into(),
        ModuleMetrics::new("calendar", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.db().clone(), "calendar").unwrap(),
    ))
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .unwrap();
    (db, ctx)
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
        let member = user(h, Role::Member);
        assert_eq!(
            Store::open(&ctx, &user(h, Role::Guest), false)
                .await
                .unwrap_err()
                .status(),
            403
        );
        let mut store = Store::open(&ctx, &member, true).await.unwrap();
        assert!(store.get(id).await.unwrap().is_none());
        store.put(id, None, PICKUP).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM events")
            .fetch_one(store.tx.conn())
            .await
            .unwrap();
        assert_eq!(count, 1);
        store.commit().await.unwrap();
        let other = user(h, Role::Member);
        let mut reader = Store::open(&ctx, &other, false).await.unwrap();
        assert_eq!(reader.get(id).await.unwrap().unwrap().1, PICKUP);
        assert_eq!(reader.put(id, None, MOVED).await.unwrap_err().status(), 403);
        assert!(
            Store::open(&ctx, &user(h, Role::Guest), true)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn stale_edit_keeps_newer_bytes() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let p = user(h, Role::Member);
    let id = Uuid::now_v7();
    let mut s = Store::open(&ctx, &p, true).await.unwrap();
    let first = s.put(id, None, PICKUP).await.unwrap();
    assert_eq!(s.put(id, None, PICKUP).await.unwrap_err().status(), 412);
    assert_eq!(
        s.put(Uuid::now_v7(), None, PICKUP)
            .await
            .unwrap_err()
            .status(),
        409
    );
    let second = s.put(id, Some(first), MOVED).await.unwrap();
    assert_eq!(
        s.put(id, Some(first), PICKUP).await.unwrap_err().status(),
        412
    );
    assert_eq!(
        s.put(id, Some(second), "invalid")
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
