//! The authorization engine as one module sees it (files design D24): `ctx.authz()`
//! hands out this handle, so a job or event scope can write tuples only for the
//! calling module's own object types, audited as `system` with client `module:<id>`.
//! Every other call is the engine's.

use std::sync::Arc;

use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::{AccountId, BoxFuture, HouseholdTx, Principal, TxScope};

use crate::engine::Engine;

/// [`Authz`] bound to the module that asked for it.
#[derive(Clone)]
pub struct ModuleAuthz {
    engine: Arc<Engine>,
    module: &'static str,
}

impl ModuleAuthz {
    /// The engine as module `module` sees it.
    #[must_use]
    pub fn new(engine: Arc<Engine>, module: &'static str) -> Self {
        Self { engine, module }
    }

    /// The module this handle is bound to.
    #[must_use]
    pub const fn module(&self) -> &'static str {
        self.module
    }
}

impl std::fmt::Debug for ModuleAuthz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleAuthz")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl Authz for ModuleAuthz {
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(self.engine.check(tx, p, permission, object))
    }

    fn check_batch<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(self.engine.check_batch(tx, p, permission, objects))
    }

    fn check_batch_as<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        account: AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(self.engine.check_batch_as(tx, account, permission, objects))
    }

    fn check_removed_batch_as<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        account: AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(
            self.engine
                .check_removed_batch_as(tx, account, permission, objects),
        )
    }

    fn access<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        required: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        Box::pin(self.engine.access(tx, p, required, object))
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
        Box::pin(
            self.engine
                .list_objects(tx, p, permission, type_name, cursor, limit),
        )
    }

    fn list_subjects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        permission: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        Box::pin(self.engine.list_subjects(tx, object, permission))
    }

    fn write<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        add: &'a [TupleWrite],
        remove: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async move {
            self.engine.write(tx, actor, add, remove).await?;
            Ok(())
        })
    }

    fn remove_object<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async move {
            self.engine.remove_object(tx, actor, object).await?;
            Ok(())
        })
    }

    fn write_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        add: &'a [TupleWrite],
        remove: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async move {
            crate::write::write_scoped(tx, self.engine.schema(), self.module, scope, add, remove)
                .await?;
            Ok(())
        })
    }

    fn remove_object_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async move {
            crate::write::remove_object_scoped(
                tx,
                self.engine.schema(),
                self.module,
                scope,
                object,
            )
            .await?;
            Ok(())
        })
    }

    fn acl_epoch<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        Box::pin(crate::write::acl_epoch(tx, self.engine.schema()))
    }

    fn has_subject<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a SubjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(self.engine.has_subject(tx, object, subject))
    }

    fn has_direct_subject<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(self.engine.has_direct_subject(tx, object, subject))
    }

    fn check_removed<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        Box::pin(self.engine.check_removed(tx, p, permission, objects))
    }
}
