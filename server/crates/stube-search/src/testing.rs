//! A fake authorization engine for this crate's tests: it answers `check` and refuses
//! everything else, which is all a service under test needs.

use std::collections::BTreeSet;

use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::{BoxFuture, HouseholdTx, Principal};

/// An engine that grants exactly the permissions it was built with, on every object.
#[derive(Debug, Default)]
pub(crate) struct Grants {
    permissions: BTreeSet<&'static str>,
}

impl Grants {
    /// Grants `permissions` and nothing else.
    pub(crate) fn allowing(permissions: &[&'static str]) -> Self {
        Self {
            permissions: permissions.iter().copied().collect(),
        }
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
        _: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        unsupported()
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
        _: &'a str,
        _: Option<&'a str>,
        _: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        unsupported()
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
