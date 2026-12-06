//! Read-your-writes and freshness (design D6): every top-level call reads the
//! household revision first; a transaction's memo and subject sets live with the
//! transaction, keyed by that revision, and are cleared by its own writes, after
//! which the transaction is dirty and stays out of the shared cache.

use std::collections::HashMap;
use std::sync::Arc;

use sqlx::PgConnection;
use stube_sdk::authz::{AuthzError, ObjectRef};
use stube_sdk::principal::Role;
use stube_sdk::{HouseholdId, Principal, PrincipalKind};
use uuid::Uuid;

use crate::engine::SubjectSet;
use crate::write::internal;

/// Identifies a principal's subject set within one transaction.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PrincipalKey {
    link: bool,
    account: Option<Uuid>,
    link_id: Option<Uuid>,
    role: Option<Role>,
}

impl PrincipalKey {
    pub(crate) fn of(principal: &Principal) -> Self {
        Self {
            link: principal.kind() == PrincipalKind::Link,
            account: principal.account_id().map(|a| a.uuid()),
            link_id: principal.link_id().map(stube_sdk::GlobalId::uuid),
            role: principal.membership_role(),
        }
    }
}

/// The engine's state in one household transaction.
#[derive(Debug, Default)]
pub(crate) struct TxAuthz {
    /// The household revision the memo and subject sets belong to.
    revision: Option<i64>,
    /// The transaction wrote tuples: it never reads or fills the shared cache.
    pub(crate) dirty: bool,
    pub(crate) subjects: HashMap<PrincipalKey, Arc<SubjectSet>>,
    pub(crate) memo: HashMap<Arc<SubjectSet>, HashMap<(ObjectRef, String), bool>>,
}

impl TxAuthz {
    /// Adopts the revision a top-level call read; another revision (a commit by
    /// another transaction, or this one's writes) drops everything memoised.
    pub(crate) fn sync(&mut self, revision: i64) {
        if self.revision != Some(revision) {
            self.subjects.clear();
            self.memo.clear();
            self.revision = Some(revision);
        }
    }

    /// The transaction wrote tuples: forget everything and stay out of the cache.
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
        self.subjects.clear();
        self.memo.clear();
        self.revision = None;
    }
}

/// The household's current revision, `0` before its first tuple (one key probe).
pub(crate) async fn read_revision(
    conn: &mut PgConnection,
    household: HouseholdId,
) -> Result<i64, AuthzError> {
    let revision: Option<i64> =
        sqlx::query_scalar("SELECT revision FROM core.authz_revisions WHERE household_id = $1")
            .bind(household)
            .fetch_optional(conn)
            .await
            .map_err(internal)?;
    Ok(revision.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use crate::engine::Engine;
    use crate::test_support::{Fixture, test_schema, user};

    fn engine() -> Engine {
        Engine::new(Arc::new(test_schema()))
    }

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn account_of(p: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", p.account_id().unwrap().uuid())
    }

    fn grant(f: &ObjectRef, relation: &str, subject: SubjectRef) -> [TupleWrite; 1] {
        [TupleWrite::permanent(TupleKey::new(
            f.clone(),
            relation,
            subject,
        ))]
    }

    fn admin(h: HouseholdId) -> Principal {
        user(h, "admin")
    }

    #[tokio::test]
    async fn false_then_grant_then_true_in_same_tx() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let engine = engine();
        let mut tx = fx.tx(h).await;

        assert!(!engine.check(&mut tx, &x, "view", &f).await.unwrap());
        engine
            .write(
                &mut tx,
                &admin(h),
                &grant(&f, "viewer", account_of(&x)),
                &[],
            )
            .await
            .unwrap();

        assert!(engine.check(&mut tx, &x, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn group_add_then_check_in_same_tx() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (f, family) = (folder(), ObjectRef::new("core/group", Uuid::now_v7()));
        let engine = engine();
        let mut tx = fx.tx(h).await;
        let family_members = SubjectRef::new("core/group", family.id).with_relation("member");
        engine
            .write(
                &mut tx,
                &admin(h),
                &grant(&f, "viewer", family_members),
                &[],
            )
            .await
            .unwrap();
        assert!(!engine.check(&mut tx, &x, "view", &f).await.unwrap());

        engine
            .write(
                &mut tx,
                &admin(h),
                &grant(&family, "member", account_of(&x)),
                &[],
            )
            .await
            .unwrap();

        assert!(engine.check(&mut tx, &x, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn uncommitted_write_not_visible_to_other_tx_cache() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let engine = engine();
        let mut writer = fx.tx(h).await;
        engine
            .write(
                &mut writer,
                &admin(h),
                &grant(&f, "viewer", account_of(&x)),
                &[],
            )
            .await
            .unwrap();
        assert!(engine.check(&mut writer, &x, "view", &f).await.unwrap());

        let mut reader = fx.tx(h).await;
        assert!(!engine.check(&mut reader, &x, "view", &f).await.unwrap());
        drop(writer);
        assert!(!engine.check(&mut reader, &x, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn long_tx_sees_revocation_committed_after_it_began() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let engine = engine();
        let key = TupleKey::new(f.clone(), "viewer", account_of(&x));
        let mut setup = fx.tx(h).await;
        engine
            .write(
                &mut setup,
                &admin(h),
                &[TupleWrite::permanent(key.clone())],
                &[],
            )
            .await
            .unwrap();
        setup.commit().await.unwrap();

        let mut long = fx.tx(h).await;
        assert!(engine.check(&mut long, &x, "view", &f).await.unwrap());
        let mut revoke = fx.tx(h).await;
        engine
            .write(&mut revoke, &admin(h), &[], &[key])
            .await
            .unwrap();
        revoke.commit().await.unwrap();

        assert!(!engine.check(&mut long, &x, "view", &f).await.unwrap());
    }
}
