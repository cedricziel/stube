//! Test doubles for the search service.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;
use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::contributions::AllContributions;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::page::Cursors;
use stube_sdk::search::SearchSource;
use stube_sdk::{BoxFuture, FieldError, HouseholdId, HouseholdTx, Principal, Problem};
use uuid::Uuid;

#[derive(Debug, Default)]
pub(crate) struct EnabledModules(
    RwLock<BTreeSet<String>>,
    /// The pool every answer takes a connection of, as the server's does on a miss of
    /// its cache.
    RwLock<Option<stube_db::Db>>,
);

impl EnabledModules {
    pub(crate) fn with_ids(modules: &[&str]) -> Self {
        Self(
            RwLock::new(modules.iter().map(|module| (*module).to_owned()).collect()),
            RwLock::default(),
        )
    }

    pub(crate) fn read_from(&self, db: stube_db::Db) {
        *self.1.write().unwrap() = Some(db);
    }

    async fn read(&self) -> Result<(), Problem> {
        let db = self.1.read().unwrap().clone();
        if let Some(db) = db {
            let tx = db.instance_tx().await;
            tx.map_err(|error| Problem::internal(&error))?;
        }
        Ok(())
    }

    pub(crate) fn enable(&self, module: &str) {
        self.0.write().unwrap().insert(module.to_owned());
    }

    pub(crate) fn disable(&self, module: &str) {
        self.0.write().unwrap().remove(module);
    }

    pub(crate) fn for_sources(contributions: &AllContributions) -> Self {
        let modules = contributions
            .get::<SearchSource>()
            .map(|(module, _)| module.to_owned())
            .collect();
        Self(RwLock::new(modules), RwLock::default())
    }
}

impl HouseholdModules for EnabledModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        let enabled = self.0.read().unwrap().contains(module);
        Box::pin(async move { self.read().await.map(|()| enabled) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        let enabled = self.0.read().unwrap().clone();
        Box::pin(async move { self.read().await.map(|()| enabled) })
    }
}

/// What a post-filter request did, in order, for tests that check the response floor
/// without a clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TimingEvent {
    /// A permission-check batch of this many objects.
    Batch(usize),
    /// The response floor decision, taken whether or not it sleeps.
    Pad,
}

thread_local! {
    static TIMING: RefCell<Vec<TimingEvent>> = const { RefCell::new(Vec::new()) };
}

/// Records `event` for the current test thread (`#[tokio::test]` runs on one).
pub(crate) fn record_timing(event: TimingEvent) {
    TIMING.with(|log| log.borrow_mut().push(event));
}

/// The events recorded on this thread since the last call.
pub(crate) fn take_timing() -> Vec<TimingEvent> {
    TIMING.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

#[derive(Debug, Default)]
pub(crate) struct Grants {
    permissions: BTreeSet<&'static str>,
    objects: Mutex<BTreeMap<Uuid, bool>>,
    /// Grants that apply to one principal and win over `objects`.
    principal_objects: Mutex<Vec<(Principal, Uuid, bool)>>,
    listing: Mutex<VecDeque<ListedObjects>>,
    list_calls: Mutex<Vec<(String, Option<String>)>>,
    /// The type whose listing fails, with a statement that spoils the transaction.
    failing: Mutex<Option<&'static str>>,
    checked: AtomicUsize,
    batch_sizes: Mutex<Vec<usize>>,
}

impl Grants {
    /// Grants `permissions` and nothing else.
    pub(crate) fn allowing(permissions: &[&'static str]) -> Self {
        Self {
            permissions: permissions.iter().copied().collect(),
            ..Self::default()
        }
    }

    pub(crate) fn grant(&self, id: Uuid, allowed: bool) {
        self.objects.lock().unwrap().insert(id, allowed);
    }

    /// Grants or denies `id` to `principal` only; other principals keep `grant`'s answer.
    pub(crate) fn grant_for(&self, principal: &Principal, id: Uuid, allowed: bool) {
        self.principal_objects
            .lock()
            .unwrap()
            .push((principal.clone(), id, allowed));
    }

    /// Whether `principal` may see `id`: its own grant, else the shared one, else no.
    fn granted(&self, principal: &Principal, id: Uuid) -> bool {
        self.principal_objects
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(owner, object, _)| owner == principal && *object == id)
            .map(|(_, _, allowed)| *allowed)
            .or_else(|| self.objects.lock().unwrap().get(&id).copied())
            .unwrap_or(false)
    }

    pub(crate) fn listing(&self, listed: ListedObjects) {
        self.listings([listed]);
    }

    pub(crate) fn listings(&self, pages: impl IntoIterator<Item = ListedObjects>) {
        *self.listing.lock().unwrap() = pages.into_iter().collect();
    }

    pub(crate) fn fail_listing(&self, type_name: &'static str) {
        *self.failing.lock().unwrap() = Some(type_name);
    }

    pub(crate) fn list_calls(&self) -> Vec<(String, Option<String>)> {
        self.list_calls.lock().unwrap().clone()
    }

    pub(crate) fn checked(&self) -> usize {
        self.checked.load(Ordering::SeqCst)
    }

    pub(crate) fn batch_sizes(&self) -> Vec<usize> {
        self.batch_sizes.lock().unwrap().clone()
    }
}

fn unsupported<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T, AuthzError>> {
    Box::pin(async { Err(AuthzError::Invalid(Vec::new())) })
}

impl Authz for Grants {
    fn check<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        permission: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        let granted = self.permissions.contains(permission);
        Box::pin(async move { Ok(granted) })
    }

    fn check_batch<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        principal: &'a Principal,
        _: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(async move {
            self.checked.fetch_add(objects.len(), Ordering::SeqCst);
            self.batch_sizes.lock().unwrap().push(objects.len());
            record_timing(TimingEvent::Batch(objects.len()));
            Ok(objects
                .iter()
                .map(|object| self.granted(principal, object.id))
                .collect())
        })
    }

    fn access<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        unsupported()
    }

    fn list_objects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a str,
        object_type: &'a str,
        cursor: Option<&'a str>,
        _: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        self.list_calls
            .lock()
            .unwrap()
            .push((object_type.to_owned(), cursor.map(str::to_owned)));
        if *self.failing.lock().unwrap() == Some(object_type) {
            return Box::pin(async move {
                let error = sqlx::query("SELECT 1 / 0").execute(tx.conn()).await;
                Err(AuthzError::Internal(format!("{error:?}")))
            });
        }
        let listed = self.listing.lock().unwrap().pop_front().unwrap_or_default();
        Box::pin(async move { Ok(listed) })
    }

    fn list_subjects<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ObjectRef,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        unsupported()
    }

    fn write<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a [TupleWrite],
        _: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        unsupported()
    }

    fn remove_object<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        unsupported()
    }

    fn acl_epoch<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        unsupported()
    }
}

/// A cursor service that seals any number of cursors, each as its own token, and opens
/// a token only for the principal, operation and query it was sealed for.
#[derive(Debug, Default)]
pub(crate) struct TokenCursors {
    sealed: Mutex<Vec<SealedCursor>>,
}

#[derive(Debug)]
struct SealedCursor {
    principal: Principal,
    op: String,
    query_fp: [u8; 32],
    keyset: serde_json::Value,
}

impl Cursors for TokenCursors {
    fn seal(
        &self,
        principal: &Principal,
        op: &str,
        query_fp: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, Problem> {
        let mut sealed = self.sealed.lock().unwrap();
        sealed.push(SealedCursor {
            principal: principal.clone(),
            op: op.to_owned(),
            query_fp,
            keyset: keyset.clone(),
        });
        Ok(format!("token-{}", sealed.len() - 1))
    }

    fn open(
        &self,
        principal: &Principal,
        op: &str,
        query_fp: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, Problem> {
        let invalid = || Problem::validation([FieldError::new("/cursor", "invalid")]);
        let index: usize = cursor
            .strip_prefix("token-")
            .and_then(|index| index.parse().ok())
            .ok_or_else(invalid)?;
        let sealed = self.sealed.lock().unwrap();
        let sealed = sealed.get(index).ok_or_else(invalid)?;
        if sealed.principal != *principal || sealed.op != op || sealed.query_fp != query_fp {
            return Err(invalid());
        }
        Ok(sealed.keyset.clone())
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::{Jti, PrincipalKind, Scopes};

    use super::*;

    fn principal(name: &str) -> Principal {
        Principal::mint(PrincipalKind::User, Jti::new(name), Scopes::default())
    }

    #[test]
    fn bound_cursors_reject_another_principal_or_fingerprint() {
        let cursors = TokenCursors::default();
        let (alice, bob) = (principal("alice"), principal("bob"));
        let keyset = serde_json::json!({"id": 1});
        let token = cursors.seal(&alice, "search", [1; 32], &keyset).unwrap();

        assert_eq!(
            cursors.open(&alice, "search", [1; 32], &token).unwrap(),
            keyset
        );
        assert!(cursors.open(&bob, "search", [1; 32], &token).is_err());
        assert!(cursors.open(&alice, "search", [2; 32], &token).is_err());
        assert!(cursors.open(&alice, "feed", [1; 32], &token).is_err());
        assert!(cursors.open(&alice, "search", [1; 32], "token-9").is_err());
        assert!(cursors.open(&alice, "search", [1; 32], "other").is_err());
    }

    #[test]
    fn bound_cursors_seal_many_and_open_each() {
        let cursors = TokenCursors::default();
        let alice = principal("alice");
        let tokens: Vec<_> = (0..3)
            .map(|index| {
                cursors
                    .seal(&alice, "search", [7; 32], &serde_json::json!(index))
                    .unwrap()
            })
            .collect();

        assert_eq!(tokens.len(), 3);
        for (index, token) in tokens.iter().enumerate() {
            assert_eq!(
                cursors.open(&alice, "search", [7; 32], token).unwrap(),
                serde_json::json!(index)
            );
        }
    }

    #[test]
    fn grants_are_per_principal() {
        let grants = Grants::default();
        let (alice, bob) = (principal("alice"), principal("bob"));
        let (open, held, unknown) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        grants.grant(open, true);
        grants.grant(held, true);
        grants.grant_for(&alice, held, false);
        grants.grant_for(&bob, unknown, true);

        assert!(grants.granted(&alice, open));
        assert!(!grants.granted(&alice, held));
        assert!(grants.granted(&bob, held));
        assert!(!grants.granted(&alice, unknown));
        assert!(grants.granted(&bob, unknown));
    }
}
