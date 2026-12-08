//! Test doubles for the search service.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;
use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::contributions::AllContributions;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::search::SearchSource;
use stube_sdk::{BoxFuture, HouseholdId, HouseholdTx, Principal, Problem};
use uuid::Uuid;

#[derive(Debug, Default)]
pub(crate) struct EnabledModules(RwLock<BTreeSet<String>>);

impl EnabledModules {
    pub(crate) fn with_ids(modules: &[&str]) -> Self {
        Self(RwLock::new(
            modules.iter().map(|module| (*module).to_owned()).collect(),
        ))
    }

    pub(crate) fn enable(&self, module: &str) {
        self.0.write().unwrap().insert(module.to_owned());
    }

    pub(crate) fn for_sources(contributions: &AllContributions) -> Self {
        let modules = contributions
            .get::<SearchSource>()
            .map(|(module, _)| module.to_owned())
            .collect();
        Self(RwLock::new(modules))
    }
}

impl HouseholdModules for EnabledModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        let enabled = self.0.read().unwrap().contains(module);
        Box::pin(async move { Ok(enabled) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        let enabled = self.0.read().unwrap().clone();
        Box::pin(async move { Ok(enabled) })
    }
}

#[derive(Debug, Default)]
pub(crate) struct Grants {
    permissions: BTreeSet<&'static str>,
    objects: Mutex<BTreeMap<Uuid, bool>>,
    listing: Mutex<VecDeque<ListedObjects>>,
    list_calls: Mutex<Vec<(String, Option<String>)>>,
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

    pub(crate) fn listing(&self, listed: ListedObjects) {
        self.listings([listed]);
    }

    pub(crate) fn listings(&self, pages: impl IntoIterator<Item = ListedObjects>) {
        *self.listing.lock().unwrap() = pages.into_iter().collect();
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
        _: &'a Principal,
        _: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(async move {
            self.checked.fetch_add(objects.len(), Ordering::SeqCst);
            self.batch_sizes.lock().unwrap().push(objects.len());
            let grants = self.objects.lock().unwrap();
            Ok(objects
                .iter()
                .map(|object| grants.get(&object.id).copied().unwrap_or(false))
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
        _: &'a mut HouseholdTx,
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
