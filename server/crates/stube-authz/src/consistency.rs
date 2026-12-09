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
use time::OffsetDateTime;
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
    pub(crate) memo: HashMap<Arc<SubjectSet>, Memo>,
    /// Candidate IDs retained only for this transaction's paginated listings.
    listed_sets: HashMap<ListedSetKey, Arc<[Uuid]>>,
    /// Approximate retained bytes, capped so unusually broad listings cannot pin an
    /// unbounded candidate set for the lifetime of a long transaction.
    pub(crate) listed_set_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ListedSetKey {
    schema: usize,
    subjects: Arc<SubjectSet>,
    type_name: String,
    permission: String,
}

/// Maximum candidate memory retained by one transaction's paginated listings.
pub(crate) const MAX_LISTED_SET_BYTES: usize = 4 * 1024 * 1024;
/// Approximate bytes retained for each subject-set member in a listing cache key.
pub(crate) const SUBJECT_SET_ENTRY_BYTES: usize = 64;

impl TxAuthz {
    pub(crate) fn listed_set(
        &self,
        schema: usize,
        subjects: &Arc<SubjectSet>,
        type_name: &str,
        permission: &str,
    ) -> Option<Arc<[Uuid]>> {
        self.listed_sets
            .get(&ListedSetKey {
                schema,
                subjects: Arc::clone(subjects),
                type_name: type_name.to_owned(),
                permission: permission.to_owned(),
            })
            .cloned()
    }

    pub(crate) fn cache_listed_set(
        &mut self,
        schema: usize,
        subjects: Arc<SubjectSet>,
        type_name: &str,
        permission: &str,
        set: Arc<[Uuid]>,
    ) {
        let subject_bytes = subjects
            .iter()
            .count()
            .saturating_mul(SUBJECT_SET_ENTRY_BYTES);
        let key_bytes = type_name
            .len()
            .saturating_add(permission.len())
            .saturating_add(128);
        let bytes = set
            .len()
            .saturating_mul(size_of::<Uuid>())
            .saturating_add(subject_bytes)
            .saturating_add(key_bytes);
        if bytes > MAX_LISTED_SET_BYTES {
            return;
        }
        let key = ListedSetKey {
            schema,
            subjects,
            type_name: type_name.to_owned(),
            permission: permission.to_owned(),
        };
        if self.listed_sets.contains_key(&key) {
            return;
        }
        if self.listed_set_bytes.saturating_add(bytes) > MAX_LISTED_SET_BYTES {
            self.listed_sets.clear();
            self.listed_set_bytes = 0;
        }
        self.listed_set_bytes += bytes;
        self.listed_sets.insert(key, set);
    }

    fn clear_listed_sets(&mut self) {
        self.listed_sets.clear();
        self.listed_set_bytes = 0;
    }
}

/// One subject set's results in a transaction: whether it holds, and the earliest
/// expiry of the tuples the answer rests on (it is void from then on).
pub(crate) type Memo = HashMap<(ObjectRef, String), (bool, Option<OffsetDateTime>)>;

/// Memoised results a transaction keeps at most before it starts over.
const MEMO_CAPACITY: usize = 100_000;

/// What a top-level call reads first: the household revision and the database's
/// clock, which decides every expiry.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Snapshot {
    pub(crate) revision: i64,
    pub(crate) now: OffsetDateTime,
}

impl TxAuthz {
    /// Adopts the revision a top-level call read; another revision (a commit by
    /// another transaction, or this one's writes) drops everything memoised.
    pub(crate) fn sync(&mut self, revision: i64) {
        let memoised: usize = self.memo.values().map(HashMap::len).sum();
        if self.revision != Some(revision) || memoised > MEMO_CAPACITY {
            self.subjects.clear();
            self.memo.clear();
            self.clear_listed_sets();
            self.revision = Some(revision);
        }
    }

    /// The transaction wrote tuples: forget everything and stay out of the cache.
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
        self.subjects.clear();
        self.memo.clear();
        self.clear_listed_sets();
        self.revision = None;
    }
}

/// How long a cached check result lives at most (D6).
pub(crate) const CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(60);
/// Entries the shared check cache holds at most.
const CACHE_CAPACITY: u64 = 200_000;

/// `(household, revision, subject set, object, permission)`: any committed change
/// moves the revision, so an entry never outlives the state it was computed on.
pub(crate) type CacheKey = (HouseholdId, i64, Arc<SubjectSet>, ObjectRef, String);

#[derive(Debug, Clone, Copy)]
struct Cached {
    granted: bool,
    ttl: std::time::Duration,
}

/// Each entry lives until the earliest expiry of the tuples it was computed from,
/// and never longer than [`CACHE_TTL`].
struct PerEntryTtl;

impl moka::Expiry<CacheKey, Cached> for PerEntryTtl {
    fn expire_after_create(
        &self,
        _: &CacheKey,
        value: &Cached,
        _: std::time::Instant,
    ) -> Option<std::time::Duration> {
        Some(value.ttl)
    }
}

/// The shared check cache across transactions; dirty transactions never use it.
#[derive(Clone)]
pub(crate) struct CheckCache(moka::sync::Cache<CacheKey, Cached>);

impl std::fmt::Debug for CheckCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckCache")
            .field("entries", &self.0.entry_count())
            .finish()
    }
}

impl CheckCache {
    pub(crate) fn new() -> Self {
        Self(
            moka::sync::Cache::builder()
                .max_capacity(CACHE_CAPACITY)
                .expire_after(PerEntryTtl)
                .build(),
        )
    }

    pub(crate) fn len(&self) -> u64 {
        self.0.run_pending_tasks();
        self.0.entry_count()
    }

    pub(crate) fn get(&self, key: &CacheKey) -> Option<bool> {
        self.0.get(key).map(|c| c.granted)
    }

    /// Stores an untainted result computed from tuples of which the earliest expires
    /// at `expires`; nothing is stored when that moment has passed.
    pub(crate) fn insert(
        &self,
        key: CacheKey,
        granted: bool,
        expires: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) {
        let ttl = match expires {
            None => CACHE_TTL,
            Some(at) => {
                let left = at - now;
                match std::time::Duration::try_from(left) {
                    Ok(left) if !left.is_zero() => left.min(CACHE_TTL),
                    _ => return,
                }
            }
        };
        self.0.insert(key, Cached { granted, ttl });
    }
}

/// The household's current revision (`0` before its first tuple; one key probe) and
/// the database clock.
pub(crate) async fn read_snapshot(
    conn: &mut PgConnection,
    household: HouseholdId,
) -> Result<Snapshot, AuthzError> {
    let (revision, now): (i64, OffsetDateTime) = sqlx::query_as(
        "SELECT coalesce((SELECT revision FROM core.authz_revisions WHERE household_id = $1), 0), \
                clock_timestamp()",
    )
    .bind(household)
    .fetch_one(conn)
    .await
    .map_err(internal)?;
    Ok(Snapshot { revision, now })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use crate::engine::Engine;
    use crate::engine::SubjectSet;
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

    #[tokio::test]
    async fn committed_revocation_not_served_from_cache() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let engine = engine();
        let key = TupleKey::new(f.clone(), "viewer", account_of(&x));
        let mut tx = fx.tx(h).await;
        engine
            .write(
                &mut tx,
                &admin(h),
                &[TupleWrite::permanent(key.clone())],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = fx.tx(h).await;
        assert!(engine.check(&mut tx, &x, "view", &f).await.unwrap());
        tx.commit().await.unwrap();
        assert_eq!(cached(&engine), 1, "the grant was cached");

        let mut tx = fx.tx(h).await;
        engine.write(&mut tx, &admin(h), &[], &[key]).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        assert!(!engine.check(&mut tx, &x, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn cache_entry_expires_with_earliest_tuple_expiry() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let engine = engine();
        let soon = time::OffsetDateTime::now_utc() + time::Duration::seconds(2);
        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::expiring(
            TupleKey::new(f.clone(), "viewer", account_of(&x)),
            soon,
        )];
        engine.write(&mut tx, &admin(h), &add, &[]).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = fx.tx(h).await;
        assert!(engine.check(&mut tx, &x, "view", &f).await.unwrap());
        tx.commit().await.unwrap();
        assert_eq!(cached(&engine), 1);

        // No write happens, so the revision stays: only the entry's own expiry can
        // stop it from answering.
        tokio::time::sleep(std::time::Duration::from_millis(2300)).await;

        let mut tx = fx.tx(h).await;
        assert!(!engine.check(&mut tx, &x, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn membership_change_invalidates_cache() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let household = ObjectRef::new("core/household", h.uuid());
        let engine = engine();
        let member = user(h, "member");
        let as_guest = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            stube_sdk::Scopes::default(),
        )
        .with_account_id(member.account_id().unwrap())
        .with_household_id(h)
        .with_membership_role(stube_sdk::principal::Role::Guest);
        let mut tx = fx.tx(h).await;
        assert!(
            engine
                .check(&mut tx, &member, "edit", &household)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();

        // The role is part of the subject set, so the cached member answer is not
        // served to the same account as a guest.
        let mut tx = fx.tx(h).await;
        assert!(
            !engine
                .check(&mut tx, &as_guest, "edit", &household)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn dirty_transaction_fills_no_cache() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let engine = engine();
        let mut tx = fx.tx(h).await;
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

        assert_eq!(cached(&engine), 0);
    }

    #[tokio::test]
    async fn long_tx_drops_memoised_grant_at_expiry() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        // X holds view through an expiring tuple; Y through an expiring membership.
        let (x, y) = (user(h, "guest"), user(h, "guest"));
        let (f, family) = (folder(), ObjectRef::new("core/group", Uuid::now_v7()));
        let engine = engine();
        let soon = time::OffsetDateTime::now_utc() + time::Duration::seconds(2);
        let members = SubjectRef::new("core/group", family.id).with_relation("member");
        let mut setup = fx.tx(h).await;
        let add = [
            TupleWrite::expiring(TupleKey::new(f.clone(), "viewer", account_of(&x)), soon),
            TupleWrite::permanent(TupleKey::new(f.clone(), "editor", members)),
            TupleWrite::expiring(
                TupleKey::new(family.clone(), "member", account_of(&y)),
                soon,
            ),
        ];
        engine
            .write(&mut setup, &admin(h), &add, &[])
            .await
            .unwrap();
        setup.commit().await.unwrap();

        let mut long = fx.tx(h).await;
        assert!(engine.check(&mut long, &x, "view", &f).await.unwrap());
        assert!(engine.check(&mut long, &y, "edit", &f).await.unwrap());
        tokio::time::sleep(std::time::Duration::from_millis(2300)).await;

        // No tuple changed, so the revision did not move: only expiry can end the
        // memoised grant and the subject set holding the expired membership.
        assert!(!engine.check(&mut long, &x, "view", &f).await.unwrap());
        assert!(!engine.check(&mut long, &y, "edit", &f).await.unwrap());
    }

    #[tokio::test]
    async fn memo_hit_carries_expiry_into_shared_cache() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let root = folder();
        let photos: Vec<ObjectRef> = (0..5).map(|_| folder()).collect();
        let engine = engine();
        let soon = time::OffsetDateTime::now_utc() + time::Duration::seconds(2);
        let mut setup = fx.tx(h).await;
        let mut add = vec![TupleWrite::expiring(
            TupleKey::new(root.clone(), "viewer", account_of(&x)),
            soon,
        )];
        add.extend(photos.iter().map(|p| {
            TupleWrite::permanent(TupleKey::new(
                p.clone(),
                "parent",
                SubjectRef::new("files/folder", root.id),
            ))
        }));
        engine
            .write(&mut setup, &admin(h), &add, &[])
            .await
            .unwrap();
        setup.commit().await.unwrap();
        let mut tx = fx.tx(h).await;
        let all = engine
            .check_batch(&mut tx, &x, "view", &photos)
            .await
            .unwrap();
        assert!(all.iter().all(|g| *g));
        tx.commit().await.unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(2300)).await;

        // Photos 2..5 got root's answer from the memo; their cache entries must
        // still end with root's expiring tuple.
        let mut tx = fx.tx(h).await;
        for photo in &photos {
            assert!(!engine.check(&mut tx, &x, "view", photo).await.unwrap());
        }
    }

    fn cached(engine: &Engine) -> u64 {
        engine.cached_entries()
    }

    #[test]
    fn request_candidate_cache_holds_large_sets_within_its_byte_budget() {
        let subjects = Arc::new(SubjectSet::default());
        let ids: Arc<[Uuid]> = (0..100_001).map(Uuid::from_u128).collect();
        let mut state = super::TxAuthz::default();

        state.cache_listed_set(
            1,
            Arc::clone(&subjects),
            "files/folder",
            "view",
            Arc::clone(&ids),
        );

        assert_eq!(
            state
                .listed_set(1, &subjects, "files/folder", "view")
                .unwrap()
                .len(),
            100_001
        );
        assert!(state.listed_set_bytes <= super::MAX_LISTED_SET_BYTES);

        let too_large: Arc<[Uuid]> = (0..(super::MAX_LISTED_SET_BYTES / 16 + 1) as u128)
            .map(Uuid::from_u128)
            .collect();
        state.cache_listed_set(1, Arc::clone(&subjects), "files/note", "view", too_large);

        assert!(
            state
                .listed_set(1, &subjects, "files/note", "view")
                .is_none()
        );
        assert!(state.listed_set_bytes <= super::MAX_LISTED_SET_BYTES);
    }
}
