//! The engine as the SDK's [`Authz`] service, which modules reach through
//! `ModuleCtx::authz()`.

use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::{AccountId, BoxFuture, HouseholdTx, Principal};

use crate::engine::Engine;

impl Authz for Engine {
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(Self::check(self, tx, p, permission, object))
    }

    fn check_batch<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(Self::check_batch(self, tx, p, permission, objects))
    }

    fn check_batch_as<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        account: AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(Self::check_batch_as(self, tx, account, permission, objects))
    }

    fn check_removed_batch_as<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        account: AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(Self::check_removed_batch_as(
            self, tx, account, permission, objects,
        ))
    }

    fn access<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        required: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        Box::pin(Self::access(self, tx, p, required, object))
    }

    fn list_objects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        type_name: &'a str,
        cursor: Option<&'a str>,
        limit: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        Box::pin(Self::list_objects(
            self, tx, p, permission, type_name, cursor, limit,
        ))
    }

    fn list_subjects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        permission: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        Box::pin(Self::list_subjects(self, tx, object, permission))
    }

    fn write<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        add: &'a [TupleWrite],
        remove: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(Self::write(self, tx, actor, add, remove))
    }

    fn remove_object<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(Self::remove_object(self, tx, actor, object))
    }

    fn acl_epoch<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        Box::pin(crate::write::acl_epoch(tx, self.schema()))
    }

    fn has_subject<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a SubjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(Self::has_subject(self, tx, object, subject))
    }

    fn has_direct_subject<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(Self::has_direct_subject(self, tx, object, subject))
    }

    fn check_removed<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(Self::check_removed(self, tx, p, permission, objects))
    }
}
