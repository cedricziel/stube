//! Check evaluation (design D5): expand the principal into its subject set, then walk
//! the object's permission graph. Every error denies.

use crate::declines::not_left;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use prometheus_client::metrics::counter::Counter;
use sqlx::PgConnection;
use stube_sdk::BoxFuture;
use stube_sdk::authz::{
    AuthzError, ObjectRef, SubjectRef, SubjectType, Term, TupleKey, TupleWrite,
};
use stube_sdk::principal::Role;
use stube_sdk::{Cursors, HouseholdId, HouseholdTx, Principal, PrincipalKind};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::consistency::{
    CacheKey, CheckCache, Memo, PrincipalKey, Snapshot, TxAuthz, read_snapshot,
};
use crate::list::{CursorService, SetCache};
use crate::schema::{CompiledSchema, HOUSEHOLD};
use crate::write::internal;

/// The most nested steps (computed usersets, arrows, group nesting) a walk takes.
pub const MAX_DEPTH: usize = 32;

/// The most nodes one top-level walk evaluates. Cut branches are not memoised, so a
/// wide graph near the depth limit could otherwise revisit shared ancestors along
/// exponentially many paths; past the budget the walk denies (fail closed).
pub const MAX_NODES: usize = 2_000;

/// The relation name of a household role.
#[must_use]
pub const fn role_relation(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
        Role::Guest => "guest",
    }
}

/// `S(principal)`: every subject a tuple may name to grant the principal something.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct SubjectSet {
    /// The household it was expanded in; it applies to no other.
    household: Option<HouseholdId>,
    subjects: BTreeSet<SubjectRef>,
    /// The principal's household role, read by virtual household relations.
    role: Option<Role>,
    /// Group nesting went deeper than [`MAX_DEPTH`]; results are not cached.
    truncated: bool,
    /// The earliest expiry of the group memberships the set rests on.
    expires: Option<OffsetDateTime>,
}

impl SubjectSet {
    /// Whether `subject` is in the set.
    #[must_use]
    pub fn contains(&self, subject: &SubjectRef) -> bool {
        self.subjects.contains(subject)
    }

    /// The subjects.
    pub fn iter(&self) -> impl Iterator<Item = &SubjectRef> {
        self.subjects.iter()
    }

    /// The household role the set was expanded with.
    #[must_use]
    pub const fn role(&self) -> Option<Role> {
        self.role
    }

    /// The relations of `type_name` on which an account tuple grants this set nothing:
    /// its members-only ones, for a guest (bound as `barred` in the tuple queries).
    pub(crate) fn barred<'s>(&self, schema: &'s CompiledSchema, type_name: &str) -> &'s [String] {
        match (self.role, schema.get(type_name)) {
            (Some(Role::Guest), Some(ty)) => &ty.def().members_only_relations,
            _ => &[],
        }
    }

    /// Whether group nesting was cut at [`MAX_DEPTH`].
    #[must_use]
    pub const fn truncated(&self) -> bool {
        self.truncated
    }

    /// The earliest expiry of the group memberships the set rests on.
    pub(crate) const fn expires(&self) -> Option<OffsetDateTime> {
        self.expires
    }

    /// The set as parallel arrays `(types, ids, relations)` for SQL, with `''` for a
    /// direct subject.
    pub(crate) fn columns(&self) -> (Vec<String>, Vec<Uuid>, Vec<String>) {
        let mut columns = (Vec::new(), Vec::new(), Vec::new());
        for s in &self.subjects {
            columns.0.push(s.type_name.clone());
            columns.1.push(s.id);
            columns.2.push(s.relation.clone().unwrap_or_default());
        }
        columns
    }
}

/// Expands `principal` in the transaction's household (design D5).
///
/// # Errors
///
/// [`AuthzError::HouseholdRequired`] for a principal bound to no household or to
/// another household than the transaction; [`AuthzError::Forbidden`] for a
/// non-link principal without an account; [`AuthzError::Internal`] when the
/// database fails.
pub async fn expand(tx: &mut HouseholdTx, principal: &Principal) -> Result<SubjectSet, AuthzError> {
    let household = tx.household();
    if principal.household_id() != Some(household) {
        return Err(AuthzError::HouseholdRequired);
    }
    if principal.kind() == PrincipalKind::Link {
        // A link holds only itself, re-checked against the live row every time: a
        // revoked, expired or removed link evaluates as the empty set (design D13).
        let Some(link_id) = principal.link_id() else {
            return Ok(SubjectSet::default());
        };
        let live: Option<bool> = sqlx::query_scalar(
            "SELECT revoked_at IS NULL AND expires_at > clock_timestamp() \
               FROM core.share_links WHERE id = $1 AND household_id = $2",
        )
        .bind(link_id.uuid())
        .bind(household)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        let mut set = SubjectSet {
            household: Some(household),
            ..SubjectSet::default()
        };
        if live.unwrap_or(false) {
            set.subjects
                .insert(SubjectRef::new("core/link", link_id.uuid()));
        }
        return Ok(set);
    }
    let Some(account) = principal.account_id() else {
        return Err(AuthzError::Forbidden);
    };
    let role = principal.membership_role();
    let mut set = SubjectSet {
        household: Some(household),
        role,
        ..SubjectSet::default()
    };
    set.subjects.insert(SubjectRef::new(
        SubjectType::ACCOUNT.type_name.as_ref(),
        account.uuid(),
    ));
    for relation in role.map(household_usersets).unwrap_or_default() {
        set.subjects
            .insert(SubjectRef::new(HOUSEHOLD, household.uuid()).with_relation(*relation));
    }
    expand_groups(tx.conn(), household, &mut set).await?;
    Ok(set)
}

/// The earlier of two optional instants (`None` = never).
pub(crate) fn earliest(
    a: Option<OffsetDateTime>,
    b: Option<OffsetDateTime>,
) -> Option<OffsetDateTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The household audiences a role belongs to: members `view` and `edit`, guests
/// `view` only.
const fn household_usersets(role: Role) -> &'static [&'static str] {
    match role {
        Role::Owner | Role::Admin | Role::Member => &["view", "edit"],
        Role::Guest => &["view"],
    }
}

/// Adds `core/group:G#member` for every group whose unexpired `member` tuples name a
/// subject already in the set, level by level up to [`MAX_DEPTH`]; the set doubles as
/// the visited set, so cycles end.
async fn expand_groups(
    conn: &mut PgConnection,
    household: HouseholdId,
    set: &mut SubjectSet,
) -> Result<(), AuthzError> {
    let mut frontier: Vec<SubjectRef> = set
        .subjects
        .iter()
        .filter(|s| s.type_name == SubjectType::ACCOUNT.type_name)
        .cloned()
        .collect();
    let mut depth = 0;
    // One probe past the limit tells a chain exactly MAX_DEPTH deep from a deeper one.
    while !frontier.is_empty() && depth <= MAX_DEPTH {
        let frontier_set = SubjectSet {
            subjects: frontier.iter().cloned().collect(),
            ..SubjectSet::default()
        };
        let (types, ids, relations) = frontier_set.columns();
        let groups: Vec<(Uuid, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT object_id, min(expires_at) FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = 'core/group' AND relation = 'member' \
                AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
                    (SELECT * FROM unnest($2::text[], $3::uuid[], $4::text[])) \
                AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
              GROUP BY object_id",
        )
        .bind(household)
        .bind(types)
        .bind(ids)
        .bind(relations)
        .fetch_all(&mut *conn)
        .await
        .map_err(internal)?;
        let found: Vec<SubjectRef> = groups
            .into_iter()
            .map(|(g, expires)| {
                if depth < MAX_DEPTH {
                    set.expires = earliest(set.expires, expires);
                }
                SubjectRef::new("core/group", g).with_relation("member")
            })
            .collect();
        let found = found.into_iter();
        if depth == MAX_DEPTH {
            // Groups beyond the limit stay out of the set; their existence marks it.
            if found.into_iter().any(|g| !set.subjects.contains(&g)) {
                set.truncated = true;
                tracing::warn!(%household, "group nesting deeper than {MAX_DEPTH}");
            }
            break;
        }
        frontier = found.filter(|g| set.subjects.insert(g.clone())).collect();
        depth += 1;
    }
    Ok(())
}

/// The check engine over one compiled schema.
#[derive(Debug, Clone)]
pub struct Engine {
    schema: Arc<CompiledSchema>,
    depth_exceeded: Counter,
    /// `None` disables the shared caches (the perf test's cold runs).
    pub(crate) cache: Option<CheckCache>,
    /// Listed object sets per type revision (D7); `None` with `cache`.
    pub(crate) sets: Option<SetCache>,
    /// Seals listing cursors (R30); without it a listing that needs a second page
    /// fails (`Internal`) rather than silently returning a partial list.
    pub(crate) cursors: Option<CursorService>,
}

impl Engine {
    /// An engine evaluating `schema`.
    #[must_use]
    pub fn new(schema: Arc<CompiledSchema>) -> Self {
        Self {
            schema,
            depth_exceeded: Counter::default(),
            cache: Some(CheckCache::new()),
            sets: Some(SetCache::new()),
            cursors: None,
        }
    }

    /// Entries in the shared check cache, after pending maintenance.
    #[must_use]
    pub fn cached_entries(&self) -> u64 {
        self.cache.as_ref().map_or(0, CheckCache::len)
    }

    /// An engine without the shared check cache (per-transaction memo only).
    #[must_use]
    pub fn without_cache(schema: Arc<CompiledSchema>) -> Self {
        Self {
            cache: None,
            sets: None,
            ..Self::new(schema)
        }
    }

    /// The engine sealing listing cursors with `cursors` (the gateway's helper, R30).
    #[must_use]
    pub fn with_cursors(mut self, cursors: Arc<dyn Cursors>) -> Self {
        self.cursors = Some(CursorService(cursors));
        self
    }

    /// The schema it evaluates.
    #[must_use]
    pub fn schema(&self) -> &CompiledSchema {
        &self.schema
    }

    /// The schema it evaluates, shared.
    #[must_use]
    pub fn schema_arc(&self) -> Arc<CompiledSchema> {
        Arc::clone(&self.schema)
    }

    /// `stube_authz_depth_exceeded_total`: denials decided by a cut at [`MAX_DEPTH`],
    /// [`MAX_NODES`] or truncated group nesting.
    #[must_use]
    pub fn depth_exceeded(&self) -> &Counter {
        &self.depth_exceeded
    }

    /// Registers the engine's metrics as owner `core`.
    pub fn register_metrics(&self, metrics: &stube_sdk::SharedMetrics) {
        metrics.register(
            stube_sdk::CORE_ID,
            "stube_authz_depth_exceeded",
            "Authorization checks denied after a cut at the depth or node limit",
            self.depth_exceeded.clone(),
        );
    }

    /// Whether `principal` holds `permission` on `object`.
    ///
    /// # Errors
    ///
    /// [`AuthzError::Undeclared`] for an undeclared type or permission (never a
    /// grant), the errors of [`expand`], and [`AuthzError::Internal`].
    pub async fn check(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        object: &ObjectRef,
    ) -> Result<bool, AuthzError> {
        let snapshot = self.sync(tx).await?;
        let subjects = self.subjects(tx, principal, snapshot).await?;
        self.check_at(tx, &subjects, permission, object, snapshot)
            .await
    }

    /// `S(principal)`, expanded once per transaction and revision, and again once a
    /// membership it rests on expired.
    pub(crate) async fn subjects(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        snapshot: Snapshot,
    ) -> Result<Arc<SubjectSet>, AuthzError> {
        let key = PrincipalKey::of(principal);
        let own = principal.household_id() == Some(tx.household());
        let live = |set: &&Arc<SubjectSet>| set.expires.is_none_or(|at| at > snapshot.now);
        if let Some(set) = tx
            .state::<TxAuthz>()
            .subjects
            .get(&key)
            .filter(|_| own)
            .filter(live)
        {
            return Ok(Arc::clone(set));
        }
        let set = Arc::new(expand(tx, principal).await?);
        tx.state::<TxAuthz>().subjects.insert(key, Arc::clone(&set));
        Ok(set)
    }

    /// Reads the household revision and the database clock, once per top-level
    /// call (D6).
    pub(crate) async fn sync(&self, tx: &mut HouseholdTx) -> Result<Snapshot, AuthzError> {
        let household = tx.household();
        let (conn, state) = tx.conn_and_state::<TxAuthz>();
        let snapshot = read_snapshot(conn, household).await?;
        state.sync(snapshot.revision);
        Ok(snapshot)
    }

    /// Writes tuples (see [`crate::write::write`]) and makes the transaction dirty:
    /// its memo and subject sets are dropped, and it no longer uses the shared cache.
    ///
    /// # Errors
    ///
    /// As [`crate::write::write`].
    pub async fn write(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        add: &[TupleWrite],
        remove: &[TupleKey],
    ) -> Result<(), AuthzError> {
        let result = crate::write::write(tx, &self.schema, actor, add, remove).await;
        tx.state::<TxAuthz>().mark_dirty();
        result.map(|_| ())
    }

    /// Removes an object's tuples (see [`crate::write::remove_object`]) and makes
    /// the transaction dirty.
    ///
    /// # Errors
    ///
    /// As [`crate::write::remove_object`].
    pub async fn remove_object(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        object: &ObjectRef,
    ) -> Result<(), AuthzError> {
        let result = crate::write::remove_object(tx, &self.schema, actor, object).await;
        tx.state::<TxAuthz>().mark_dirty();
        result.map(|_| ())
    }

    /// [`Engine::check`] for up to 1000 objects, in order, read for all of them at once.
    ///
    /// # Errors
    ///
    /// [`AuthzError::BatchTooLarge`] above 1000 objects, and as [`Engine::check`].
    pub async fn check_batch(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        objects: &[ObjectRef],
    ) -> Result<Vec<bool>, AuthzError> {
        if objects.len() > stube_sdk::authz::MAX_BATCH {
            return Err(AuthzError::BatchTooLarge { got: objects.len() });
        }
        let snapshot = self.sync(tx).await?;
        let subjects = self.subjects(tx, principal, snapshot).await?;
        let mut by_type = BTreeMap::<&str, Vec<usize>>::new();
        for (at, object) in objects.iter().enumerate() {
            by_type.entry(&object.type_name).or_default().push(at);
        }
        let mut granted = vec![false; objects.len()];
        for (type_name, places) in by_type {
            let ids: Vec<Uuid> = places.iter().map(|at| objects[*at].id).collect();
            let answers = self
                .check_page(tx, &subjects, permission, type_name, &ids, snapshot)
                .await?;
            for (at, answer) in places.into_iter().zip(answers) {
                granted[at] = answer;
            }
        }
        Ok(granted)
    }

    /// [`Engine::check`] for an expanded subject set.
    ///
    /// # Errors
    ///
    /// As [`Engine::check`].
    pub async fn check_subjects(
        &self,
        tx: &mut HouseholdTx,
        subjects: &SubjectSet,
        permission: &str,
        object: &ObjectRef,
    ) -> Result<bool, AuthzError> {
        if subjects.household != Some(tx.household()) {
            return Err(AuthzError::HouseholdRequired);
        }
        let snapshot = self.sync(tx).await?;
        self.check_at(tx, subjects, permission, object, snapshot)
            .await
    }

    /// The same answer [`Engine::check`] gives, with every node the walk evaluated
    /// (design D5, task 8.2): no short-circuit, no memo and no cache, so an explained
    /// denial shows each term that failed.
    ///
    /// # Errors
    ///
    /// As [`Engine::check`].
    pub async fn explain(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        object: &ObjectRef,
    ) -> Result<Explained, AuthzError> {
        let snapshot = self.sync(tx).await?;
        let subjects = self.subjects(tx, principal, snapshot).await?;
        let mut walk = TraceWalk {
            schema: &self.schema,
            household: tx.household(),
            subjects: &subjects,
            columns: subjects.columns(),
            path: Vec::new(),
            nodes: 0,
        };
        let tree = walk
            .eval(tx.conn(), object.clone(), permission.to_owned(), 0, "union")
            .await?;
        Ok(Explained {
            allowed: tree.allowed,
            tree,
        })
    }

    /// Whether `object` has an unexpired tuple naming `subject` as its direct subject,
    /// whatever the relation (files design D15): the single tuple probe behind
    /// `Content::read_for`.
    ///
    /// # Errors
    ///
    /// [`AuthzError::Internal`] when the database fails.
    pub async fn has_direct_subject(
        &self,
        tx: &mut HouseholdTx,
        object: &ObjectRef,
        subject: &ObjectRef,
    ) -> Result<bool, AuthzError> {
        let found: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
                AND subject_type = $4 AND subject_id = $5 AND subject_relation IS NULL \
                AND (expires_at IS NULL OR expires_at > clock_timestamp()) LIMIT 1",
        )
        .bind(tx.household().uuid())
        .bind(&object.type_name)
        .bind(object.id)
        .bind(&subject.type_name)
        .bind(subject.id)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        Ok(found.is_some())
    }

    /// Whether `object` has a tuple of `relation` naming `subject`.
    pub(crate) async fn has_relation(
        &self,
        tx: &mut HouseholdTx,
        object: &ObjectRef,
        relation: &str,
        subject: &SubjectRef,
    ) -> Result<bool, AuthzError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
                AND relation = $4 AND subject_type = $5 AND subject_id = $6)",
        )
        .bind(tx.household().uuid())
        .bind(&object.type_name)
        .bind(object.id)
        .bind(relation)
        .bind(&subject.type_name)
        .bind(subject.id)
        .fetch_one(tx.conn())
        .await
        .map_err(internal)
    }

    /// Whether an unexpired tuple of `object` names exactly `subject`, behind
    /// `Authz::has_subject`.
    ///
    /// # Errors
    ///
    /// [`AuthzError::Internal`] when the database fails.
    pub async fn has_subject(
        &self,
        tx: &mut HouseholdTx,
        object: &ObjectRef,
        subject: &SubjectRef,
    ) -> Result<bool, AuthzError> {
        let found: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
                AND subject_type = $4 AND subject_id = $5 \
                AND subject_relation IS NOT DISTINCT FROM $6 \
                AND (expires_at IS NULL OR expires_at > clock_timestamp()) LIMIT 1",
        )
        .bind(tx.household().uuid())
        .bind(&object.type_name)
        .bind(object.id)
        .bind(&subject.type_name)
        .bind(subject.id)
        .bind(subject.relation.as_deref())
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        Ok(found.is_some())
    }

    /// One check at the snapshot its top-level call read.
    pub(crate) async fn check_at(
        &self,
        tx: &mut HouseholdTx,
        subjects: &SubjectSet,
        permission: &str,
        object: &ObjectRef,
        snapshot: Snapshot,
    ) -> Result<bool, AuthzError> {
        // A dirty transaction holds uncommitted tuples: it neither reads nor fills
        // the shared cache.
        let shared = self.cache.as_ref().filter(|_| !tx.state::<TxAuthz>().dirty);
        let key: CacheKey = (
            tx.household(),
            snapshot.revision,
            Arc::new(subjects.clone()),
            object.clone(),
            permission.to_owned(),
        );
        if let Some(granted) = shared.and_then(|cache| cache.get(&key)) {
            return Ok(granted);
        }
        let walked = self
            .walk(tx, subjects, permission, object, Tuples::Live, snapshot)
            .await?;
        if let Some(cache) = shared
            && !walked.tainted
            && !subjects.truncated()
        {
            cache.insert(
                key,
                walked.granted,
                earliest(walked.expires, subjects.expires),
                snapshot.now,
            );
        }
        Ok(walked.granted)
    }

    /// For each removed object, whether `principal` held `permission` on it when it
    /// was removed (design D11): the objects' own retained tuples, and those of
    /// removed ancestors, count as of their removal; everything else, groups and
    /// memberships included, comes from the live graph. Only the change filter
    /// (`/changes` destroyed ids) uses this.
    ///
    /// # Errors
    ///
    /// [`AuthzError::BatchTooLarge`] above 1000 objects, and as [`Engine::check`].
    pub async fn check_removed(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        objects: &[ObjectRef],
    ) -> Result<Vec<bool>, AuthzError> {
        if objects.len() > stube_sdk::authz::MAX_BATCH {
            return Err(AuthzError::BatchTooLarge { got: objects.len() });
        }
        let snapshot = self.sync(tx).await?;
        let subjects = self.subjects(tx, principal, snapshot).await?;
        let mut granted = Vec::with_capacity(objects.len());
        for object in objects {
            granted.push(
                self.walk(
                    tx,
                    &subjects,
                    permission,
                    object,
                    Tuples::WithRemoved,
                    snapshot,
                )
                .await?
                .granted,
            );
        }
        Ok(granted)
    }

    async fn walk(
        &self,
        tx: &mut HouseholdTx,
        subjects: &SubjectSet,
        permission: &str,
        object: &ObjectRef,
        tuples: Tuples,
        snapshot: Snapshot,
    ) -> Result<Walked, AuthzError> {
        let household = tx.household();
        let (conn, state) = tx.conn_and_state::<TxAuthz>();
        // Removed-tuple walks answer another question: they never share the memo.
        let mut removed_memo = HashMap::new();
        let memo = match tuples {
            Tuples::Live => state.memo.entry(Arc::new(subjects.clone())).or_default(),
            Tuples::WithRemoved => &mut removed_memo,
        };
        let mut walk = Walk {
            schema: &self.schema,
            household,
            subjects,
            tuples,
            columns: subjects.columns(),
            path: Vec::new(),
            memo,
            nodes: 0,
            now: snapshot.now,
            expires: None,
            depth_exceeded: false,
        };
        let outcome = walk
            .eval(conn, object.clone(), permission.to_owned(), 0)
            .await?;
        // Counted only when a cut decided a denial, or the subject set was cut.
        let cut = walk.depth_exceeded && !outcome.granted;
        if cut || (subjects.truncated() && !outcome.granted) {
            self.depth_exceeded.inc();
            tracing::warn!(%object, permission, "authz check denied after a cut at the limits");
        }
        Ok(Walked {
            granted: outcome.granted,
            tainted: outcome.tainted,
            expires: walk.expires,
        })
    }
}

/// One node of an explanation (design D5, task 8.2): the object evaluated, the
/// relation or permission, how the evaluator reached it, its result, the tuple that
/// granted it, and whether a limit or a cycle cut the branch.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TraceNode {
    /// The object, in global ID form.
    pub object: String,
    /// The relation or permission evaluated on it.
    pub name: String,
    /// `permission`, `relation` or `cut` (a branch a limit ended).
    pub kind: &'static str,
    /// How the node was reached: `union` for the root, else `household`, `role`,
    /// `relation`, `computed`, `tuple_to_userset` or `cut`.
    pub rewrite: &'static str,
    /// The result of evaluating the node.
    pub allowed: bool,
    /// The tuple that granted it, when one did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuple: Option<String>,
    /// The walk stopped at the depth or node limit here.
    pub depth_exceeded: bool,
    /// The walk cut a cycle here.
    pub cycle: bool,
    /// The nodes evaluated below this one.
    pub children: Vec<TraceNode>,
}

/// The result of [`Engine::explain`].
#[derive(Debug, Clone, serde::Serialize)]
pub struct Explained {
    /// The top-level result, the same `check` answers.
    pub allowed: bool,
    /// The tree, every node of the walk included.
    pub tree: TraceNode,
}

/// The result of a top-level walk.
struct Walked {
    granted: bool,
    tainted: bool,
    expires: Option<OffsetDateTime>,
}

/// Tuple queries per household, for the regression guard on a listing's queries.
#[cfg(test)]
static TUPLE_READS: std::sync::LazyLock<std::sync::Mutex<HashMap<Uuid, usize>>> =
    std::sync::LazyLock::new(Default::default);

#[cfg(test)]
pub(crate) fn record_tuple_read(household: HouseholdId) {
    *TUPLE_READS
        .lock()
        .unwrap()
        .entry(household.uuid())
        .or_default() += 1;
}

#[cfg(test)]
pub(crate) fn tuple_reads(household: Uuid) -> usize {
    TUPLE_READS
        .lock()
        .unwrap()
        .get(&household)
        .copied()
        .unwrap_or_default()
}

/// Which tuples a walk reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tuples {
    /// Live tuples only: every check, listing and explanation.
    Live,
    /// Live tuples plus removed objects' retained tuples, valid as of their removal.
    WithRemoved,
}

/// The result of evaluating one node.
#[derive(Debug, Clone, Copy)]
struct Outcome {
    granted: bool,
    /// A cycle cut or the depth limit decided a `false` below this node.
    tainted: bool,
}

impl Outcome {
    const GRANTED: Self = Self {
        granted: true,
        tainted: false,
    };
    const DENIED: Self = Self {
        granted: false,
        tainted: false,
    };
    const CUT: Self = Self {
        granted: false,
        tainted: true,
    };
}

/// One top-level evaluation: the memo holds untainted results only.
struct Walk<'s> {
    schema: &'s CompiledSchema,
    household: HouseholdId,
    subjects: &'s SubjectSet,
    tuples: Tuples,
    /// The subject set as SQL arrays, built once per walk.
    columns: (Vec<String>, Vec<Uuid>, Vec<String>),
    /// The nodes on the current path, for cycle cuts.
    path: Vec<(ObjectRef, String)>,
    memo: &'s mut Memo,
    /// The database clock of the top-level call: memo entries void before it.
    now: OffsetDateTime,
    /// Nodes evaluated so far, against [`MAX_NODES`].
    nodes: usize,
    /// The earliest expiry among the tuples read; a cached result lives no longer.
    expires: Option<OffsetDateTime>,
    depth_exceeded: bool,
}

/// One probe: an unexpired tuple on the object with one of the relations naming a
/// subject in the set.
/// It yields the longest-lived granting tuple's expiry: any one of them grants.
const DIRECT_LIVE: &str = concat!(
    "SELECT true, expires_at FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 AND relation = ANY($4) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8))",
    not_left!("$6"),
    " ORDER BY expires_at DESC NULLS FIRST LIMIT 1"
);

/// [`DIRECT_LIVE`], also over removed objects' tuples valid when they were removed.
const DIRECT_WITH_REMOVED: &str = concat!(
    "SELECT EXISTS (SELECT 1 FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp())",
    not_left!("$6"),
    ") OR EXISTS (SELECT 1 FROM core.authz_removed_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > removed_at)), NULL::timestamptz"
);

/// The objects the unexpired direct tupleset tuples of the object point at.
const TUPLESET_LIVE: &str = "SELECT subject_type, subject_id, expires_at FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
      AND relation = $4 AND subject_relation IS NULL \
      AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
    ORDER BY subject_type, subject_id";

/// [`TUPLESET_LIVE`], also over removed objects' tuples valid when they were removed.
const TUPLESET_WITH_REMOVED: &str = "SELECT subject_type, subject_id, NULL::timestamptz \
    FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
      AND relation = $4 AND subject_relation IS NULL \
      AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
    UNION SELECT subject_type, subject_id, NULL::timestamptz FROM core.authz_removed_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
      AND relation = $4 AND subject_relation IS NULL \
      AND (expires_at IS NULL OR expires_at > removed_at) \
    ORDER BY subject_type, subject_id";

impl Walk<'_> {
    fn eval<'a>(
        &'a mut self,
        conn: &'a mut PgConnection,
        object: ObjectRef,
        permission: String,
        depth: usize,
    ) -> BoxFuture<'a, Result<Outcome, AuthzError>> {
        Box::pin(async move {
            self.nodes += 1;
            if depth > MAX_DEPTH || self.nodes > MAX_NODES {
                self.depth_exceeded = true;
                return Ok(Outcome::CUT);
            }
            let key = (object, permission);
            if self.path.contains(&key) {
                return Ok(Outcome::CUT);
            }
            if let Some(&(granted, expires)) = self.memo.get(&key)
                && expires.is_none_or(|at| at > self.now)
            {
                self.expires = earliest(self.expires, expires);
                return Ok(Outcome {
                    granted,
                    tainted: false,
                });
            }
            // The node's own earliest expiry, kept with its memo entry.
            let outer = self.expires.take();
            self.path.push(key.clone());
            let outcome = self.node(conn, &key.0, &key.1, depth).await;
            self.path.pop();
            let outcome = match outcome {
                // A type or name reached through a tuple but no longer declared (a
                // removed module, an older schema) denies its branch only.
                Err(AuthzError::Undeclared { type_name, name }) if depth > 0 => {
                    tracing::warn!(type_name, ?name, "authz walk reached an undeclared name");
                    Outcome::DENIED
                }
                other => other?,
            };
            let own_expires = self.expires;
            self.expires = earliest(outer, own_expires);
            if !outcome.tainted && !self.subjects.truncated() {
                self.memo.insert(key, (outcome.granted, own_expires));
            }
            Ok(outcome)
        })
    }

    /// Evaluates `permission` (or relation) on `object` without the memo.
    async fn node(
        &mut self,
        conn: &mut PgConnection,
        object: &ObjectRef,
        name: &str,
        depth: usize,
    ) -> Result<Outcome, AuthzError> {
        let schema = self.schema;
        let undeclared = |name: Option<&str>| AuthzError::Undeclared {
            type_name: object.type_name.clone(),
            name: name.map(str::to_owned),
        };
        let ty = schema
            .get(&object.type_name)
            .ok_or_else(|| undeclared(None))?;
        if ty.is_virtual(name) {
            return Ok(self.role_grants(object, name));
        }
        if ty.relation(name).is_some() {
            let granted = self.direct(conn, object, &[name]).await?;
            return Ok(if granted {
                Outcome::GRANTED
            } else {
                Outcome::DENIED
            });
        }
        let permission = ty.permission(name).ok_or_else(|| undeclared(Some(name)))?;
        let mut tainted = false;
        let mut relations = Vec::new();
        let mut computed = Vec::new();
        let mut arrows = Vec::new();
        // Cheapest first: household terms and virtual roles need no query.
        for term in &permission.union {
            match term {
                Term::Household(p) => {
                    let household = ObjectRef::new(HOUSEHOLD, self.household.uuid());
                    let outcome = self.eval(conn, household, p.clone(), depth + 1).await?;
                    if outcome.granted {
                        return Ok(Outcome::GRANTED);
                    }
                    tainted |= outcome.tainted;
                }
                Term::Ref(r) if ty.is_virtual(r) => {
                    if self.role_grants(object, r).granted {
                        return Ok(Outcome::GRANTED);
                    }
                }
                Term::Ref(r) if ty.relation(r).is_some() => relations.push(r.as_str()),
                Term::Ref(p) => computed.push(p.as_str()),
                Term::Arrow { tupleset, computed } => arrows.push((tupleset, computed)),
                // Unknown term kinds grant nothing.
                _ => {}
            }
        }
        if !relations.is_empty() && self.direct(conn, object, &relations).await? {
            return Ok(Outcome::GRANTED);
        }
        for p in computed {
            let outcome = self
                .eval(conn, object.clone(), p.to_owned(), depth + 1)
                .await?;
            if outcome.granted {
                return Ok(Outcome::GRANTED);
            }
            tainted |= outcome.tainted;
        }
        for (tupleset, computed) in arrows {
            for parent in self.tupleset(conn, object, tupleset).await? {
                let outcome = self.eval(conn, parent, computed.clone(), depth + 1).await?;
                if outcome.granted {
                    return Ok(Outcome::GRANTED);
                }
                tainted |= outcome.tainted;
            }
        }
        Ok(Outcome {
            granted: false,
            tainted,
        })
    }

    /// A virtual household role holds for the transaction's own household when the
    /// principal's role is that role (design D3).
    fn role_grants(&self, object: &ObjectRef, role: &str) -> Outcome {
        let own = object.type_name == HOUSEHOLD && object.id == self.household.uuid();
        let holds = own && self.subjects.role().map(role_relation) == Some(role);
        if holds {
            Outcome::GRANTED
        } else {
            Outcome::DENIED
        }
    }

    /// One probe: an unexpired tuple on `object` with one of `relations` naming a
    /// subject in the set.
    async fn direct(
        &mut self,
        conn: &mut PgConnection,
        object: &ObjectRef,
        relations: &[&str],
    ) -> Result<bool, AuthzError> {
        let (types, ids, subject_relations) = &self.columns;
        if types.is_empty() {
            return Ok(false);
        }
        let sql = match self.tuples {
            Tuples::Live => DIRECT_LIVE,
            Tuples::WithRemoved => DIRECT_WITH_REMOVED,
        };
        #[cfg(test)]
        record_tuple_read(self.household);
        let row: Option<(bool, Option<OffsetDateTime>)> = sqlx::query_as(sql)
            .bind(self.household)
            .bind(&object.type_name)
            .bind(object.id)
            .bind(relations)
            .bind(types)
            .bind(ids)
            .bind(subject_relations)
            .bind(self.subjects.barred(self.schema, &object.type_name))
            .fetch_optional(conn)
            .await
            .map_err(internal)?;
        let Some((true, expires)) = row else {
            return Ok(false);
        };
        self.expires = earliest(self.expires, expires);
        Ok(true)
    }

    /// The objects the unexpired direct `tupleset` tuples of `object` point at.
    async fn tupleset(
        &mut self,
        conn: &mut PgConnection,
        object: &ObjectRef,
        tupleset: &str,
    ) -> Result<Vec<ObjectRef>, AuthzError> {
        let sql = match self.tuples {
            Tuples::Live => TUPLESET_LIVE,
            Tuples::WithRemoved => TUPLESET_WITH_REMOVED,
        };
        #[cfg(test)]
        record_tuple_read(self.household);
        let rows: Vec<(String, Uuid, Option<OffsetDateTime>)> = sqlx::query_as(sql)
            .bind(self.household)
            .bind(&object.type_name)
            .bind(object.id)
            .bind(tupleset)
            .fetch_all(conn)
            .await
            .map_err(internal)?;
        Ok(rows
            .into_iter()
            .map(|(type_name, id, expires)| {
                self.expires = earliest(self.expires, expires);
                ObjectRef::new(type_name, id)
            })
            .collect())
    }
}

/// [`DIRECT_LIVE`], also naming the tuple that grants, for an explanation.
const DIRECT_TRACE: &str = concat!(
    "SELECT id, expires_at FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 AND relation = ANY($4) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8))",
    not_left!("$6"),
    " ORDER BY expires_at DESC NULLS FIRST LIMIT 1"
);

/// One evaluation that records every node instead of short-circuiting or memoising.
struct TraceWalk<'s> {
    schema: &'s CompiledSchema,
    household: HouseholdId,
    subjects: &'s SubjectSet,
    /// The subject set as SQL arrays, built once per walk.
    columns: (Vec<String>, Vec<Uuid>, Vec<String>),
    /// The nodes on the current path, for cycle cuts.
    path: Vec<(ObjectRef, String)>,
    /// Nodes evaluated so far, against [`MAX_NODES`].
    nodes: usize,
}

impl TraceWalk<'_> {
    fn eval<'a>(
        &'a mut self,
        conn: &'a mut PgConnection,
        object: ObjectRef,
        name: String,
        depth: usize,
        rewrite: &'static str,
    ) -> BoxFuture<'a, Result<TraceNode, AuthzError>> {
        Box::pin(async move {
            self.nodes += 1;
            if depth > MAX_DEPTH || self.nodes > MAX_NODES {
                return Ok(TraceNode {
                    object: object.to_string(),
                    name,
                    kind: "cut",
                    rewrite: "cut",
                    allowed: false,
                    tuple: None,
                    depth_exceeded: true,
                    cycle: false,
                    children: Vec::new(),
                });
            }
            let key = (object.clone(), name.clone());
            if self.path.contains(&key) {
                return Ok(TraceNode {
                    object: object.to_string(),
                    name,
                    kind: "cut",
                    rewrite: "cut",
                    allowed: false,
                    tuple: None,
                    depth_exceeded: false,
                    cycle: true,
                    children: Vec::new(),
                });
            }
            self.path.push(key);
            let traced = self.node(conn, &object, &name, depth, rewrite).await;
            self.path.pop();
            match traced {
                Ok(node) => Ok(node),
                // A type or name reached through a tuple but no longer declared denies
                // its branch only, as in `Walk::eval`.
                Err(AuthzError::Undeclared { .. }) if depth > 0 => Ok(TraceNode {
                    object: object.to_string(),
                    name,
                    kind: "cut",
                    rewrite: "cut",
                    allowed: false,
                    tuple: None,
                    depth_exceeded: false,
                    cycle: false,
                    children: Vec::new(),
                }),
                Err(error) => Err(error),
            }
        })
    }

    async fn node(
        &mut self,
        conn: &mut PgConnection,
        object: &ObjectRef,
        name: &str,
        depth: usize,
        rewrite: &'static str,
    ) -> Result<TraceNode, AuthzError> {
        let undeclared = |name: Option<&str>| AuthzError::Undeclared {
            type_name: object.type_name.clone(),
            name: name.map(str::to_owned),
        };
        let ty = self
            .schema
            .get(&object.type_name)
            .ok_or_else(|| undeclared(None))?;
        if ty.is_virtual(name) {
            let allowed = object.type_name == HOUSEHOLD
                && object.id == self.household.uuid()
                && self.subjects.role().map(role_relation) == Some(name);
            return Ok(traced(object, name, "relation", rewrite, allowed, None));
        }
        if ty.relation(name).is_some() {
            let tuple = self.direct(conn, object, &[name]).await?;
            return Ok(traced(
                object,
                name,
                "relation",
                rewrite,
                tuple.is_some(),
                tuple,
            ));
        }
        let permission = ty.permission(name).ok_or_else(|| undeclared(Some(name)))?;
        let mut children = Vec::new();
        for term in &permission.union {
            match term {
                Term::Household(p) => {
                    let household = ObjectRef::new(HOUSEHOLD, self.household.uuid());
                    children.push(
                        self.eval(conn, household, p.clone(), depth + 1, "household")
                            .await?,
                    );
                }
                Term::Ref(r) if ty.is_virtual(r) => {
                    children.push(
                        self.eval(conn, object.clone(), r.clone(), depth + 1, "role")
                            .await?,
                    );
                }
                Term::Ref(r) if ty.relation(r).is_some() => {
                    children.push(
                        self.eval(conn, object.clone(), r.clone(), depth + 1, "relation")
                            .await?,
                    );
                }
                Term::Ref(p) => {
                    children.push(
                        self.eval(conn, object.clone(), p.clone(), depth + 1, "computed")
                            .await?,
                    );
                }
                Term::Arrow { tupleset, computed } => {
                    for parent in self.tupleset(conn, object, tupleset).await? {
                        children.push(
                            self.eval(
                                conn,
                                parent,
                                computed.clone(),
                                depth + 1,
                                "tuple_to_userset",
                            )
                            .await?,
                        );
                    }
                }
                // Unknown term kinds grant nothing.
                _ => {}
            }
        }
        let allowed = children.iter().any(|child| child.allowed);
        Ok(traced(object, name, "permission", rewrite, allowed, None).with_children(children))
    }

    /// The tuple granting `object#relations`, for the node.
    async fn direct(
        &mut self,
        conn: &mut PgConnection,
        object: &ObjectRef,
        relations: &[&str],
    ) -> Result<Option<String>, AuthzError> {
        let (types, ids, subject_relations) = &self.columns;
        if types.is_empty() {
            return Ok(None);
        }
        let row: Option<(Uuid, Option<OffsetDateTime>)> = sqlx::query_as(DIRECT_TRACE)
            .bind(self.household)
            .bind(&object.type_name)
            .bind(object.id)
            .bind(relations)
            .bind(types)
            .bind(ids)
            .bind(subject_relations)
            .bind(self.subjects.barred(self.schema, &object.type_name))
            .fetch_optional(conn)
            .await
            .map_err(internal)?;
        Ok(row.map(|(id, _)| id.hyphenated().to_string()))
    }

    /// The objects the unexpired direct `tupleset` tuples of `object` point at.
    async fn tupleset(
        &mut self,
        conn: &mut PgConnection,
        object: &ObjectRef,
        tupleset: &str,
    ) -> Result<Vec<ObjectRef>, AuthzError> {
        let rows: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT subject_type, subject_id FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
                AND relation = $4 AND subject_relation IS NULL \
                AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
              ORDER BY subject_type, subject_id",
        )
        .bind(self.household)
        .bind(&object.type_name)
        .bind(object.id)
        .bind(tupleset)
        .fetch_all(conn)
        .await
        .map_err(internal)?;
        Ok(rows
            .into_iter()
            .map(|(type_name, id)| ObjectRef::new(type_name, id))
            .collect())
    }
}

/// A node without children.
fn traced(
    object: &ObjectRef,
    name: &str,
    kind: &'static str,
    rewrite: &'static str,
    allowed: bool,
    tuple: Option<String>,
) -> TraceNode {
    TraceNode {
        object: object.to_string(),
        name: name.to_owned(),
        kind,
        rewrite,
        allowed,
        tuple,
        depth_exceeded: false,
        cycle: false,
        children: Vec::new(),
    }
}

impl TraceNode {
    fn with_children(mut self, children: Vec<TraceNode>) -> Self {
        self.children = children;
        self
    }
}

#[cfg(test)]
#[expect(
    clippy::many_single_char_names,
    reason = "tests follow the spec's names: H, X, A, B"
)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdId, HouseholdTx, Principal};
    use uuid::Uuid;

    use crate::consistency::{MAX_LISTED_SET_BYTES, TxAuthz};
    use crate::test_support::{Fixture, link_principal, test_schema, user};

    fn group() -> ObjectRef {
        ObjectRef::new("core/group", Uuid::now_v7())
    }

    fn members(g: &ObjectRef) -> SubjectRef {
        SubjectRef::new("core/group", g.id).with_relation("member")
    }

    fn account_of(p: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", p.account_id().unwrap().uuid())
    }

    async fn add(tx: &mut HouseholdTx, h: HouseholdId, keys: Vec<TupleKey>) {
        let writes: Vec<TupleWrite> = keys.into_iter().map(TupleWrite::permanent).collect();
        crate::write::write(tx, &test_schema(), &user(h, "admin"), &writes, &[])
            .await
            .unwrap();
    }

    fn engine() -> super::Engine {
        super::Engine::new(Arc::new(test_schema()))
    }

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn as_subject(o: &ObjectRef) -> SubjectRef {
        SubjectRef::new(o.type_name.clone(), o.id)
    }

    #[test]
    fn candidate_cache_counts_retained_subject_set_membership() {
        fn subjects(first_id: u128, count: u128) -> Arc<super::SubjectSet> {
            let subjects = (first_id..first_id.saturating_add(count))
                .map(|id| {
                    SubjectRef::new("core/group", Uuid::from_u128(id)).with_relation("member")
                })
                .collect();
            Arc::new(super::SubjectSet {
                subjects,
                ..super::SubjectSet::default()
            })
        }

        let mut authz = TxAuthz::default();
        let first = subjects(1, 50_000);
        let empty_candidates: Arc<[Uuid]> = Arc::from([]);
        authz.cache_listed_set(
            1,
            Arc::clone(&first),
            "files/folder",
            "viewer",
            Arc::clone(&empty_candidates),
        );

        assert!(authz.listed_set_bytes > 3 * 1024 * 1024);
        assert!(
            authz
                .listed_set(1, &first, "files/folder", "viewer")
                .is_some()
        );

        let second = subjects(100_000, 20_000);
        authz.cache_listed_set(
            1,
            Arc::clone(&second),
            "files/folder",
            "viewer",
            empty_candidates,
        );

        assert!(authz.listed_set_bytes <= MAX_LISTED_SET_BYTES);
        assert!(
            authz
                .listed_set(1, &first, "files/folder", "viewer")
                .is_none()
        );
        assert!(
            authz
                .listed_set(1, &second, "files/folder", "viewer")
                .is_some()
        );
    }

    /// A parent chain of `n` folders, root first.
    async fn chain(tx: &mut HouseholdTx, h: HouseholdId, n: usize) -> Vec<ObjectRef> {
        let folders: Vec<ObjectRef> = (0..n).map(|_| folder()).collect();
        let keys = folders
            .windows(2)
            .map(|w| TupleKey::new(w[1].clone(), "parent", as_subject(&w[0])))
            .collect();
        add(tx, h, keys).await;
        folders
    }

    #[tokio::test]
    async fn editors_can_view() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f.clone(), "editor", account_of(&x))],
        )
        .await;

        let engine = engine();
        assert!(engine.check(&mut tx, &x, "edit", &f).await.unwrap());
        assert!(engine.check(&mut tx, &x, "view", &f).await.unwrap());
        assert!(!engine.check(&mut tx, &x, "delete", &f).await.unwrap());
        assert!(
            !engine
                .check(&mut tx, &user(h, "member"), "view", &f)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn inherits_from_parent_chain() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let mut tx = fx.tx(h).await;
        let f = chain(&mut tx, h, 3).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f[0].clone(), "viewer", account_of(&x))],
        )
        .await;

        assert!(engine().check(&mut tx, &x, "view", &f[2]).await.unwrap());
        assert!(!engine().check(&mut tx, &x, "edit", &f[2]).await.unwrap());
    }

    #[tokio::test]
    async fn sibling_grant_does_not_leak() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (f1, f2a, f2b, f3) = (folder(), folder(), folder(), folder());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f2a.clone(), "parent", as_subject(&f1)),
                TupleKey::new(f2b.clone(), "parent", as_subject(&f1)),
                TupleKey::new(f3.clone(), "parent", as_subject(&f2b)),
                TupleKey::new(f2a.clone(), "viewer", account_of(&x)),
            ],
        )
        .await;

        assert!(engine().check(&mut tx, &x, "view", &f2a).await.unwrap());
        assert!(!engine().check(&mut tx, &x, "view", &f3).await.unwrap());
        assert!(!engine().check(&mut tx, &x, "view", &f1).await.unwrap());
    }

    #[tokio::test]
    async fn household_edit_audience_excludes_guest() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (f, g) = (folder(), folder());
        let audience = |r: &str| SubjectRef::new("core/household", h.uuid()).with_relation(r);
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "viewer", audience("edit")),
                TupleKey::new(g.clone(), "viewer", audience("view")),
            ],
        )
        .await;

        let engine = engine();
        assert!(
            engine
                .check(&mut tx, &user(h, "member"), "view", &f)
                .await
                .unwrap()
        );
        assert!(
            !engine
                .check(&mut tx, &user(h, "guest"), "view", &f)
                .await
                .unwrap()
        );
        assert!(
            engine
                .check(&mut tx, &user(h, "guest"), "view", &g)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn guest_gets_nothing_from_members_only_tuple() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let guest = fx.member(h, "guest").await;
        let shelf = ObjectRef::new("files/shelf", Uuid::now_v7());
        let book = ObjectRef::new("files/book", Uuid::now_v7());
        let account =
            |p: &Principal| SubjectRef::new("core/account", p.account_id().unwrap().uuid());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(shelf.clone(), "viewer", account(&member)),
                TupleKey::new(shelf.clone(), "viewer", account(&guest)),
                TupleKey::new(book.clone(), "shelf", as_subject(&shelf)),
            ],
        )
        .await;
        let engine = engine();

        for (who, sees) in [(&member, true), (&guest, false)] {
            let id = who.account_id().unwrap();
            for object in [&shelf, &book] {
                let checked = engine.check(&mut tx, who, "view", object).await.unwrap();
                assert_eq!(checked, sees, "check {object}");
                let batch = engine
                    .check_batch_as(&mut tx, id, "view", std::slice::from_ref(object))
                    .await
                    .unwrap();
                assert_eq!(batch, [sees], "batch {object}");
                let listed = engine
                    .list_objects(&mut tx, who, "view", &object.type_name, None, 10)
                    .await
                    .unwrap();
                assert_eq!(listed.items.len(), usize::from(sees), "list {object}");
                let subjects = engine.list_subjects(&mut tx, object, "view").await.unwrap();
                assert_eq!(subjects.contains(&account(who)), sees, "subjects {object}");
            }
        }
    }

    #[tokio::test]
    async fn household_term_grants_admin_without_tuple_query() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let mut tx = fx.tx(h).await;
        let engine = engine();

        assert!(
            engine
                .check(&mut tx, &user(h, "admin"), "share", &f)
                .await
                .unwrap()
        );
        assert!(
            engine
                .check(&mut tx, &user(h, "owner"), "share", &f)
                .await
                .unwrap()
        );
        assert!(
            !engine
                .check(&mut tx, &user(h, "member"), "share", &f)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();

        // Hold a conflicting table lock from another connection. The revision
        // snapshot query remains available, while any tuple-table query fails
        // promptly with lock_timeout.
        let mut tuple_lock = fx.db().pool().begin().await.unwrap();
        sqlx::query("LOCK TABLE core.authz_tuples IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *tuple_lock)
            .await
            .unwrap();

        // The household term is decided from the role alone, even when the
        // subject set is empty and no tuple-table read is possible.
        let admin = super::SubjectSet {
            household: Some(h),
            role: Some(stube_sdk::principal::Role::Admin),
            ..super::SubjectSet::default()
        };
        let mut tx = fx.tx(h).await;
        sqlx::query("SET LOCAL lock_timeout = '100ms'")
            .execute(tx.conn())
            .await
            .unwrap();
        assert!(
            engine
                .check_subjects(&mut tx, &admin, "share", &f)
                .await
                .unwrap()
        );
        tuple_lock.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn expired_tuple_grants_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (f, kids) = (folder(), group());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "viewer", account_of(&x)),
                TupleKey::new(kids.clone(), "member", account_of(&x)),
            ],
        )
        .await;
        assert!(engine().check(&mut tx, &x, "view", &f).await.unwrap());

        sqlx::query("UPDATE core.authz_tuples SET expires_at = now() - interval '1 second'")
            .execute(tx.conn())
            .await
            .unwrap();

        assert!(!engine().check(&mut tx, &x, "view", &f).await.unwrap());
        let set = super::expand(&mut tx, &x).await.unwrap();
        assert!(!set.contains(&members(&kids)));
    }

    #[tokio::test]
    async fn role_change_takes_effect_without_tuples() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let household = ObjectRef::new("core/household", h.uuid());
        let mut tx = fx.tx(h).await;
        let engine = engine();
        let member = user(h, "member");
        let account = member.account_id().unwrap();
        let as_guest = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            stube_sdk::Scopes::default(),
        )
        .with_account_id(account)
        .with_household_id(h)
        .with_membership_role(stube_sdk::principal::Role::Guest);

        assert!(
            engine
                .check(&mut tx, &member, "edit", &household)
                .await
                .unwrap()
        );
        assert!(
            !engine
                .check(&mut tx, &as_guest, "edit", &household)
                .await
                .unwrap()
        );
        assert!(
            engine
                .check(&mut tx, &as_guest, "view", &household)
                .await
                .unwrap()
        );
        // Another household's roles grant nothing here.
        let other = ObjectRef::new("core/household", Uuid::now_v7());
        assert!(
            !engine
                .check(&mut tx, &member, "view", &other)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn chain_of_40_is_denied_and_counted() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let mut tx = fx.tx(h).await;
        let f = chain(&mut tx, h, 40).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f[0].clone(), "viewer", account_of(&x))],
        )
        .await;
        let engine = engine();

        assert!(!engine.check(&mut tx, &x, "view", &f[39]).await.unwrap());

        assert_eq!(engine.depth_exceeded().get(), 1);
    }

    #[tokio::test]
    async fn truncated_walk_does_not_poison_shallower_check() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let mut tx = fx.tx(h).await;
        let f = chain(&mut tx, h, 40).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f[0].clone(), "viewer", account_of(&x))],
        )
        .await;
        let engine = engine();
        assert!(!engine.check(&mut tx, &x, "view", &f[39]).await.unwrap());

        assert!(engine.check(&mut tx, &x, "view", &f[7]).await.unwrap());
        assert_eq!(engine.depth_exceeded().get(), 1);
    }

    #[tokio::test]
    async fn cycle_cut_is_not_memoised() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (a, b, c) = (folder(), folder(), folder());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(a.clone(), "parent", as_subject(&b)),
                TupleKey::new(b.clone(), "parent", as_subject(&a)),
                TupleKey::new(b.clone(), "parent", as_subject(&c)),
                TupleKey::new(c.clone(), "viewer", account_of(&x)),
            ],
        )
        .await;
        let engine = engine();

        assert!(engine.check(&mut tx, &x, "view", &b).await.unwrap());
        assert!(engine.check(&mut tx, &x, "view", &a).await.unwrap());
        // A cycle with no grant anywhere terminates and denies.
        assert!(
            !engine
                .check(&mut tx, &user(h, "member"), "view", &a)
                .await
                .unwrap()
        );
        assert_eq!(engine.depth_exceeded().get(), 0);
    }

    #[tokio::test]
    async fn undeclared_permission_is_error_not_grant() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "owner");
        let f = folder();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f.clone(), "owner", account_of(&x))],
        )
        .await;

        let error = engine().check(&mut tx, &x, "veiw", &f).await.unwrap_err();

        assert_eq!(
            error,
            stube_sdk::AuthzError::Undeclared {
                type_name: "files/folder".into(),
                name: Some("veiw".into()),
            }
        );
        let missing = ObjectRef::new("photos/album", Uuid::now_v7());
        assert!(matches!(
            engine().check(&mut tx, &x, "view", &missing).await,
            Err(stube_sdk::AuthzError::Undeclared { name: None, .. })
        ));
    }

    #[tokio::test]
    async fn check_on_core_account_grants_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "owner");
        let mut tx = fx.tx(h).await;
        let own_account = ObjectRef::new("core/account", x.account_id().unwrap().uuid());

        for permission in ["view", "edit", "owner"] {
            let result = engine().check(&mut tx, &x, permission, &own_account).await;
            assert!(
                matches!(result, Err(stube_sdk::AuthzError::Undeclared { .. })),
                "{permission}: {result:?}"
            );
        }
    }

    async fn remove(tx: &mut HouseholdTx, h: HouseholdId, object: &ObjectRef) {
        crate::write::remove_object(tx, &test_schema(), &user(h, "admin"), object)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn removed_viewer_check_removed_true() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (y, through_group) = (user(h, "member"), user(h, "member"));
        let (root, f, kids) = (folder(), folder(), group());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "parent", as_subject(&root)),
                TupleKey::new(root.clone(), "viewer", account_of(&y)),
                TupleKey::new(kids.clone(), "member", account_of(&through_group)),
                TupleKey::new(f.clone(), "viewer", members(&kids)),
            ],
        )
        .await;
        // The folder goes first, then its parent: removed ancestors count too.
        remove(&mut tx, h, &f).await;
        remove(&mut tx, h, &root).await;

        let engine = engine();
        let removed = engine
            .check_removed(&mut tx, &y, "view", std::slice::from_ref(&f))
            .await
            .unwrap();
        assert_eq!(removed, [true]);
        let removed = engine
            .check_removed(&mut tx, &through_group, "view", &[f, root])
            .await
            .unwrap();
        assert_eq!(removed, [true, false]);
    }

    #[tokio::test]
    async fn never_shared_member_check_removed_false() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (y, z) = (user(h, "member"), user(h, "member"));
        let f = folder();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f.clone(), "viewer", account_of(&y))],
        )
        .await;
        remove(&mut tx, h, &f).await;

        let removed = engine()
            .check_removed(&mut tx, &z, "view", std::slice::from_ref(&f))
            .await
            .unwrap();

        assert_eq!(removed, [false]);
        let too_many = vec![f; 1001];
        assert_eq!(
            engine()
                .check_removed(&mut tx, &z, "view", &too_many)
                .await
                .unwrap_err(),
            stube_sdk::AuthzError::BatchTooLarge { got: 1001 }
        );
    }

    #[tokio::test]
    async fn removed_tuples_ignored_by_check_list_and_explain() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let y = user(h, "member");
        let f = folder();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f.clone(), "viewer", account_of(&y))],
        )
        .await;
        remove(&mut tx, h, &f).await;

        // Listings (6.x) and explanations (8.2) run the same live walk as check.
        assert!(!engine().check(&mut tx, &y, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn check_removed_of_other_household_not_readable() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let f = folder();
        let mut tx = fx.tx(a).await;
        let y = user(a, "member");
        add(
            &mut tx,
            a,
            vec![TupleKey::new(f.clone(), "viewer", account_of(&y))],
        )
        .await;
        remove(&mut tx, a, &f).await;
        tx.commit().await.unwrap();

        // The same account as a member of B, asking in B's transaction.
        let in_b = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            stube_sdk::Scopes::default(),
        )
        .with_account_id(y.account_id().unwrap())
        .with_household_id(b)
        .with_membership_role(stube_sdk::principal::Role::Member);
        let mut tx = fx.tx(b).await;
        let removed = engine()
            .check_removed(&mut tx, &in_b, "view", std::slice::from_ref(&f))
            .await
            .unwrap();
        assert_eq!(removed, [false]);
    }

    #[tokio::test]
    async fn wide_graph_past_the_depth_limit_stays_bounded() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let mut tx = fx.tx(h).await;
        // 40 levels of two folders, each with both folders of the level above as
        // parents: 2^40 paths, no grant anywhere.
        let levels: Vec<[ObjectRef; 2]> = (0..40).map(|_| [folder(), folder()]).collect();
        let mut keys = Vec::new();
        for pair in levels.windows(2) {
            for child in &pair[1] {
                for parent in &pair[0] {
                    keys.push(TupleKey::new(child.clone(), "parent", as_subject(parent)));
                }
            }
        }
        add(&mut tx, h, keys).await;
        let engine = engine();

        let started = std::time::Instant::now();
        assert!(
            !engine
                .check(&mut tx, &x, "view", &levels[39][0])
                .await
                .unwrap()
        );

        assert!(started.elapsed() < std::time::Duration::from_secs(60));
        assert_eq!(engine.depth_exceeded().get(), 1);
    }

    #[tokio::test]
    async fn undeclared_type_behind_a_tuple_denies_only_its_branch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (f, live) = (folder(), folder());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "parent", as_subject(&live)),
                TupleKey::new(live.clone(), "viewer", account_of(&x)),
            ],
        )
        .await;
        // A parent of a type the schema no longer declares (a purged module).
        sqlx::query(
            "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
               subject_type, subject_id) VALUES ($1, $2, 'files/folder', $3, 'parent', \
               'gone/thing', $4)",
        )
        .bind(Uuid::now_v7())
        .bind(h)
        .bind(f.id)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();

        assert!(engine().check(&mut tx, &x, "view", &f).await.unwrap());
    }

    #[tokio::test]
    async fn subject_set_of_another_household_is_refused() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let admin = user(a, "admin");
        let mut tx = fx.tx(a).await;
        let set = super::expand(&mut tx, &admin).await.unwrap();
        drop(tx);

        let mut tx = fx.tx(b).await;
        let result = engine()
            .check_subjects(&mut tx, &set, "share", &folder())
            .await;

        assert_eq!(
            result.unwrap_err(),
            stube_sdk::AuthzError::HouseholdRequired
        );
    }

    #[tokio::test]
    async fn removing_a_parent_first_drops_inherited_change_reporting() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let y = user(h, "member");
        let (root, f) = (folder(), folder());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "parent", as_subject(&root)),
                TupleKey::new(root.clone(), "viewer", account_of(&y)),
            ],
        )
        .await;
        remove(&mut tx, h, &root).await;
        remove(&mut tx, h, &f).await;

        // Deliberate (design D11): when f was removed it had no parent any more.
        // Every removal moves the ACL epoch, so Y's client resyncs fully anyway.
        let removed = engine()
            .check_removed(&mut tx, &y, "view", std::slice::from_ref(&f))
            .await
            .unwrap();
        assert_eq!(removed, [false]);
    }

    #[test]
    fn depth_exceeded_metric_is_registered() {
        let metrics = stube_sdk::SharedMetrics::default();
        let engine = engine();
        engine.register_metrics(&metrics);
        engine.depth_exceeded().inc();

        let text = metrics.encode().unwrap();
        assert!(
            text.contains("stube_authz_depth_exceeded_total 1"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn batch_equals_individual_checks() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let mut tx = fx.tx(h).await;
        let root = folder();
        let photos: Vec<ObjectRef> = (0..50).map(|_| folder()).collect();
        let mut keys = vec![TupleKey::new(root.clone(), "viewer", account_of(&x))];
        keys.extend(
            photos[..30]
                .iter()
                .map(|p| TupleKey::new(p.clone(), "parent", as_subject(&root))),
        );
        add(&mut tx, h, keys).await;
        tx.commit().await.unwrap();
        let mut tx = fx.tx(h).await;
        let engine = engine();

        let batch = engine
            .check_batch(&mut tx, &x, "view", &photos)
            .await
            .unwrap();

        assert_eq!(batch.iter().filter(|g| **g).count(), 30);
        for (photo, granted) in photos.iter().zip(&batch) {
            let fresh = super::Engine::without_cache(engine.schema_arc());
            let mut own = fx.tx(h).await;
            assert_eq!(
                fresh.check(&mut own, &x, "view", photo).await.unwrap(),
                *granted
            );
        }
    }

    #[tokio::test]
    async fn batch_over_1000_rejected() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let mut tx = fx.tx(h).await;
        let objects = vec![folder(); 1001];

        let error = engine()
            .check_batch(&mut tx, &user(h, "member"), "view", &objects)
            .await
            .unwrap_err();

        assert_eq!(error, stube_sdk::AuthzError::BatchTooLarge { got: 1001 });
        let problem = stube_sdk::Problem::from(error);
        assert_eq!(problem.status().as_u16(), 400);
        assert!(
            engine()
                .check_batch(&mut tx, &user(h, "member"), "view", &objects[..1000])
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn nested_group_member_is_expanded() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (kids, family, other) = (group(), group(), group());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(kids.clone(), "member", account_of(&x)),
                TupleKey::new(family.clone(), "member", members(&kids)),
                TupleKey::new(
                    other.clone(),
                    "member",
                    SubjectRef::new("core/account", Uuid::now_v7()),
                ),
            ],
        )
        .await;

        let set = super::expand(&mut tx, &x).await.unwrap();

        assert!(set.contains(&account_of(&x)));
        assert!(set.contains(&members(&kids)) && set.contains(&members(&family)));
        assert!(!set.contains(&members(&other)));
        let view = SubjectRef::new("core/household", h.uuid()).with_relation("view");
        let edit = SubjectRef::new("core/household", h.uuid()).with_relation("edit");
        assert!(set.contains(&view) && set.contains(&edit));
        assert!(!set.truncated());

        // A guest is in the household's `view` audience only.
        let guest = user(h, "guest");
        let set = super::expand(&mut tx, &guest).await.unwrap();
        assert!(set.contains(&view) && !set.contains(&edit));
    }

    #[tokio::test]
    async fn group_chain_of_exactly_32_is_not_truncated() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let groups: Vec<ObjectRef> = (0..33).map(|_| group()).collect();
        let mut keys = vec![TupleKey::new(groups[0].clone(), "member", account_of(&x))];
        keys.extend(
            groups
                .windows(2)
                .map(|w| TupleKey::new(w[1].clone(), "member", members(&w[0]))),
        );
        let mut tx = fx.tx(h).await;
        // 32 levels: the account's group and 31 above it.
        add(&mut tx, h, keys[..32].to_vec()).await;

        let set = super::expand(&mut tx, &x).await.unwrap();
        assert!(!set.truncated());
        assert!(set.contains(&members(&groups[31])));

        // One more level is cut and marks the set.
        add(&mut tx, h, keys[32..].to_vec()).await;
        let set = super::expand(&mut tx, &x).await.unwrap();
        assert!(set.truncated());
        assert!(!set.contains(&members(&groups[32])));
    }

    #[tokio::test]
    async fn group_cycle_terminates() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (a, b) = (group(), group());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(a.clone(), "member", members(&b)),
                TupleKey::new(b.clone(), "member", members(&a)),
                TupleKey::new(a.clone(), "member", account_of(&x)),
            ],
        )
        .await;

        let set = super::expand(&mut tx, &x).await.unwrap();

        assert!(set.contains(&members(&a)) && set.contains(&members(&b)));
        assert!(!set.truncated());
        // Someone in neither group gets neither.
        let y = user(h, "member");
        let set = super::expand(&mut tx, &y).await.unwrap();
        assert!(!set.contains(&members(&a)) && !set.contains(&members(&b)));
    }

    #[tokio::test]
    async fn instance_admin_flag_adds_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let mut tx = fx.tx(h).await;
        let admin = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            ["instance:admin"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::AccountId::new())
        .with_household_id(h)
        .with_membership_role(stube_sdk::principal::Role::Guest);
        let plain = user(h, "guest");

        let with_flag = super::expand(&mut tx, &admin).await.unwrap();
        let without = super::expand(&mut tx, &plain).await.unwrap();

        let view = SubjectRef::new("core/household", h.uuid()).with_relation("view");
        let expected = |p: &Principal| vec![account_of(p), view.clone()];
        assert_eq!(
            with_flag.iter().cloned().collect::<Vec<_>>(),
            expected(&admin)
        );
        assert_eq!(
            without.iter().cloned().collect::<Vec<_>>(),
            expected(&plain)
        );
        assert_eq!(with_flag.role(), without.role());
    }

    #[tokio::test]
    async fn agent_principal_expands_to_its_account() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let mut tx = fx.tx(h).await;
        let account = stube_sdk::AccountId::new();
        let agent = Principal::mint(
            stube_sdk::PrincipalKind::Agent,
            stube_sdk::Jti::new("t"),
            stube_sdk::Scopes::default(),
        )
        .with_account_id(account)
        .with_household_id(h)
        .with_membership_role(stube_sdk::principal::Role::Member);

        let set = super::expand(&mut tx, &agent).await.unwrap();

        assert!(set.contains(&SubjectRef::new("core/account", account.uuid())));
        // Until share links exist, a link principal holds nothing.
        let set = super::expand(&mut tx, &link_principal(h)).await.unwrap();
        assert_eq!(set.iter().count(), 0);
    }

    #[tokio::test]
    async fn household_less_principal_is_error() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let other = fx.household("O").await;
        let mut tx = fx.tx(h).await;
        let admin = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            ["instance:admin"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::AccountId::new());

        assert_eq!(
            super::expand(&mut tx, &admin).await.unwrap_err(),
            stube_sdk::AuthzError::HouseholdRequired
        );
        assert_eq!(
            super::expand(&mut tx, &user(other, "owner"))
                .await
                .unwrap_err(),
            stube_sdk::AuthzError::HouseholdRequired
        );
    }

    #[tokio::test]
    async fn has_direct_subject_matches_only_direct_tuples() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let engine = engine();
        let mut tx = fx.tx(h).await;
        let (child, parent, unrelated) = (folder(), folder(), folder());
        add(
            &mut tx,
            h,
            vec![TupleKey::new(child.clone(), "parent", as_subject(&parent))],
        )
        .await;

        assert!(
            engine
                .has_direct_subject(&mut tx, &child, &parent)
                .await
                .unwrap()
        );
        assert!(
            !engine
                .has_direct_subject(&mut tx, &child, &unrelated)
                .await
                .unwrap()
        );
        // The relation is directed: the parent does not name the child.
        assert!(
            !engine
                .has_direct_subject(&mut tx, &parent, &child)
                .await
                .unwrap()
        );
    }
}
