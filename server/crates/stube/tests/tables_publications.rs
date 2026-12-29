//! Publication service against the module-bound Records and authorization engines.
#![cfg(feature = "tables")]
#![expect(clippy::unwrap_used, reason = "a failed fixture aborts the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::sync::{Arc, OnceLock};
use stube_sdk::{
    BoxFuture, Contributions, Jti, Manifest, Migration, ModuleCtx, ModuleError, Principal,
    PrincipalKind, Role, records::Role as Access,
};
use stube_sdk::{Module, TxScope};
use stube_tables::{Tables, apps};
use uuid::Uuid;

// Capture the host's real Tables context before the public adapters land.
struct Probe(Arc<OnceLock<ModuleCtx>>);

impl Module for Probe {
    fn manifest(&self) -> Manifest {
        Tables::default().manifest().default_enabled(true)
    }
    fn migrations(&self) -> &'static [Migration] {
        Tables::default().migrations()
    }
    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        Tables::default().contribute(out)
    }
    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        self.0.get_or_init(|| ctx);
        Box::pin(async { Ok(()) })
    }
}

async fn inventory() -> (parity::Fixture, ModuleCtx, Principal, Principal, Uuid) {
    let capture = Arc::new(OnceLock::new());
    let f = parity::Fixture::with_modules(vec![Box::new(Probe(capture.clone()))]).await;
    let ctx = capture.get().unwrap().clone();
    let member = |account| {
        Principal::mint(
            PrincipalKind::User,
            Jti::new("test"),
            ["tables:read", "tables:write"].into_iter().collect(),
        )
        .with_account_id(account)
        .with_household_id(f.home)
        .with_membership_role(Role::Member)
    };
    let owner = member(f.account);
    let reader = member(f.new_member().await);
    let table = ctx
        .records()
        .unwrap()
        .create(&owner, None, "Inventory")
        .await
        .unwrap();
    (f, ctx, owner, reader, table.id)
}

async fn epoch(ctx: &ModuleCtx, actor: &Principal) -> u64 {
    let mut tx = ctx
        .begin(&TxScope::from_principal(actor).unwrap())
        .await
        .unwrap();
    let value = ctx.authz().unwrap().acl_epoch(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    value
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hidden_table_is_missing_before_owner_check() {
    let (_f, ctx, owner, reader, table) = inventory().await;
    let app = apps::publish(&ctx, &owner, table, "Tools", "files", None)
        .await
        .unwrap();
    let records = ctx.records().unwrap();
    let account = reader.account_id().unwrap();
    for (revision, role, status) in [
        (1, None, 404),
        (2, Some(Access::Reader), 403),
        (3, Some(Access::Editor), 403),
        (4, None, 404),
    ] {
        if revision > 1 {
            records
                .grant(&owner, None, table, revision - 1, account, role)
                .await
                .unwrap();
        }
        let before = epoch(&ctx, &owner).await;
        assert_eq!(
            apps::publish(&ctx, &reader, table, "Duplicate", "files", None)
                .await
                .unwrap_err()
                .status(),
            status
        );
        assert_eq!(
            apps::unpublish(&ctx, &reader, app.id.uuid(), None)
                .await
                .unwrap_err()
                .status(),
            status
        );
        assert_eq!(epoch(&ctx, &owner).await, before);
        let found = apps::get(&ctx, &reader, app.id.uuid()).await;
        if role.is_none() {
            assert_eq!(found.unwrap_err().status(), 404);
            assert!(apps::list(&ctx, &reader).await.unwrap().is_empty());
        } else {
            assert_eq!(found.unwrap(), app);
            assert_eq!(
                apps::list(&ctx, &reader).await.unwrap(),
                std::slice::from_ref(&app)
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unpublish_preserves_grants_and_invalidates_link() {
    let (_f, ctx, owner, reader, table) = inventory().await;
    let records = ctx.records().unwrap();
    let shared = records
        .grant(
            &owner,
            None,
            table,
            1,
            reader.account_id().unwrap(),
            Some(Access::Reader),
        )
        .await
        .unwrap();
    let before = epoch(&ctx, &owner).await;
    for (name, icon) in [
        (" ", "files"),
        ("Tools", "unknown"),
        ("Home\nInventory", "files"),
        (&"x".repeat(81)[..], "files"),
    ] {
        assert_eq!(
            apps::publish(&ctx, &owner, table, name, icon, None)
                .await
                .unwrap_err()
                .status(),
            400
        );
    }
    assert_eq!(epoch(&ctx, &owner).await, before);
    let app = apps::publish(&ctx, &owner, table, " Tools ", "files", None)
        .await
        .unwrap();
    assert_eq!(app.name, "Tools");
    let published = epoch(&ctx, &owner).await;
    assert!(published > before);
    assert_eq!(
        apps::publish(&ctx, &owner, table, "Second", "files", None)
            .await
            .unwrap_err()
            .status(),
        409
    );
    apps::unpublish(&ctx, &owner, app.id.uuid(), None)
        .await
        .unwrap();
    assert!(epoch(&ctx, &owner).await > published);
    assert_eq!(records.open(&owner, table).await.unwrap(), shared);
    assert_eq!(
        records.open(&reader, table).await.unwrap().role,
        Access::Reader
    );
    let new = apps::publish(&ctx, &owner, table, "Tools", "files", None)
        .await
        .unwrap();
    assert_ne!(new.id, app.id);
    assert_eq!(
        apps::get(&ctx, &owner, app.id.uuid())
            .await
            .unwrap_err()
            .status(),
        404
    );
}
