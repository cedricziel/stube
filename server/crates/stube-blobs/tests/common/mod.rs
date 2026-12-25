//! Fixtures shared by the integration tests: a migrated test database, households and
//! household transactions. Each test binary declares it `pub mod common;`, so helpers
//! one binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

/// A test database with the core and blob migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_blobs::migrations()],
    )
    .await
    .unwrap();
    test_db
}

/// A new household named `name`.
pub async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A transaction bound to `household`, as a job of the files module would open one.
pub async fn tx(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), "files")
        .unwrap()
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap()
}

/// An authorization engine that grants `view` on a fixed set of objects and counts the
/// checks it answers; every other call fails.
#[derive(Debug, Default)]
pub struct Views {
    owner: std::sync::Mutex<Option<stube_sdk::AccountId>>,
    owner_blind: std::sync::atomic::AtomicBool,
    viewable: std::sync::Mutex<std::collections::HashSet<uuid::Uuid>>,
    checks: std::sync::atomic::AtomicUsize,
}

impl Views {
    /// An engine that grants nothing.
    #[must_use]
    pub fn none() -> std::sync::Arc<Self> {
        std::sync::Arc::default()
    }

    /// The one beneficiary allowed to retain a viewable source.
    pub fn set_owner(&self, account: stube_sdk::AccountId) {
        *self.owner.lock().unwrap() = Some(account);
    }

    /// Withholds beneficiary visibility independently of the caller's grant.
    pub fn hide_from_owner(&self, hidden: bool) {
        self.owner_blind
            .store(hidden, std::sync::atomic::Ordering::Relaxed);
    }

    /// Lets everyone view `object`.
    pub fn grant(&self, object: &stube_sdk::GlobalId) {
        self.viewable.lock().unwrap().insert(object.uuid());
    }

    /// The checks answered so far.
    #[must_use]
    pub fn checks(&self) -> usize {
        self.checks.load(std::sync::atomic::Ordering::SeqCst)
    }
}

fn unsupported<'a, T: Send + 'a>() -> stube_sdk::BoxFuture<'a, Result<T, AuthzError>> {
    Box::pin(async { Err(AuthzError::Invalid(Vec::new())) })
}

impl Authz for Views {
    fn check<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> stube_sdk::BoxFuture<'a, Result<bool, AuthzError>> {
        self.checks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let granted = permission == "view" && self.viewable.lock().unwrap().contains(&object.id);
        Box::pin(async move { Ok(granted) })
    }
    fn check_batch_as<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        account: stube_sdk::AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        let own = *self.owner.lock().unwrap() == Some(account);
        Box::pin(async move {
            Ok(objects
                .iter()
                .map(|object| match permission {
                    "own" => own,
                    "view" => {
                        !self.owner_blind.load(std::sync::atomic::Ordering::Relaxed)
                            && self.viewable.lock().unwrap().contains(&object.id)
                    }
                    _ => false,
                })
                .collect())
        })
    }
    fn check_batch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a [ObjectRef],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unsupported()
    }
    fn access<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> stube_sdk::BoxFuture<'a, Result<Access, AuthzError>> {
        unsupported()
    }
    fn list_objects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a str,
        _: &'a str,
        _: Option<&'a str>,
        _: u16,
    ) -> stube_sdk::BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        unsupported()
    }
    fn list_subjects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ObjectRef,
        _: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        unsupported()
    }
    fn write<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a [TupleWrite],
        _: &'a [TupleKey],
    ) -> stube_sdk::BoxFuture<'a, Result<(), AuthzError>> {
        unsupported()
    }
    fn remove_object<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a stube_sdk::Principal,
        _: &'a ObjectRef,
    ) -> stube_sdk::BoxFuture<'a, Result<(), AuthzError>> {
        unsupported()
    }
    fn acl_epoch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
    ) -> stube_sdk::BoxFuture<'a, Result<u64, AuthzError>> {
        unsupported()
    }
}
