//! Listing (design D7, D8): the objects of a type on which a principal holds a
//! permission, and the accounts and links holding a permission on an object.

use crate::declines::not_left;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use stube_sdk::authz::{AuthzError, ListedObjects, ObjectRef, SubjectRef, SubjectType, Term};
use stube_sdk::{Cursors, FieldError, HouseholdId, HouseholdTx, Principal};
use uuid::Uuid;

#[cfg(test)]
use std::sync::{Mutex, OnceLock};

use crate::consistency::{CACHE_TTL, SUBJECT_SET_ENTRY_BYTES, Snapshot, TxAuthz};
use crate::engine::{Engine, MAX_DEPTH, SubjectSet, role_relation};
use crate::schema::{CompiledSchema, CompiledType, HOUSEHOLD};
use crate::write::internal;

/// The largest page `list_objects` returns.
pub const MAX_LIST_LIMIT: u16 = 500;

/// The operation listing cursors are sealed for (R30).
const LIST_OBJECTS_OP: &str = "core/authz.list_objects";

/// Sets larger than this are recomputed for every page rather than cached.
const MAX_CACHED_SET: usize = 100_000;

/// The byte budget of the listed-set cache.
const SET_CACHE_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(test)]
static REVERSE_WALKS: OnceLock<Mutex<HashMap<Uuid, usize>>> = OnceLock::new();

/// The gateway's cursor service, sealing a listing's position to the principal and
/// query (R30).
#[derive(Clone)]
pub(crate) struct CursorService(pub(crate) Arc<dyn Cursors>);

impl std::fmt::Debug for CursorService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CursorService")
    }
}

/// `(household, type revision, membership revision, subject set, type, permission)`:
/// the type revision moves whenever a tuple some permission of the type reads is
/// written, so an entry never outlives the tuples it was computed from.
type SetKey = (HouseholdId, i64, i64, Arc<SubjectSet>, String, String);

/// Listed object sets, sorted, weighed by bytes (design D7).
#[derive(Clone)]
pub(crate) struct SetCache(moka::sync::Cache<SetKey, Arc<[Uuid]>>);

impl std::fmt::Debug for SetCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetCache")
            .field("entries", &self.0.entry_count())
            .finish()
    }
}

impl SetCache {
    pub(crate) fn new() -> Self {
        Self(
            moka::sync::Cache::builder()
                .weigher(|key: &SetKey, set: &Arc<[Uuid]>| {
                    // The key holds the whole subject set; weigh it with the IDs.
                    let key_bytes = key
                        .3
                        .iter()
                        .count()
                        .saturating_mul(SUBJECT_SET_ENTRY_BYTES)
                        .saturating_add(key.4.len())
                        .saturating_add(key.5.len());
                    u32::try_from(set.len() * 16 + key_bytes + 256).unwrap_or(u32::MAX)
                })
                .max_capacity(SET_CACHE_BYTES)
                .time_to_live(CACHE_TTL)
                .build(),
        )
    }
}

/// The fingerprint a cursor is bound to: the listed type and permission.
fn query_fingerprint(type_name: &str, permission: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(type_name.as_bytes());
    hash.update([0]);
    hash.update(permission.as_bytes());
    hash.finalize().into()
}

/// Fails closed unless `type_name` declares `name` as a relation or permission.
fn declared(schema: &CompiledSchema, type_name: &str, name: &str) -> Result<(), AuthzError> {
    let ty = schema
        .get(type_name)
        .ok_or_else(|| AuthzError::Undeclared {
            type_name: type_name.to_owned(),
            name: None,
        })?;
    if ty.permission(name).is_none() && ty.relation(name).is_none() {
        return Err(AuthzError::Undeclared {
            type_name: type_name.to_owned(),
            name: Some(name.to_owned()),
        });
    }
    Ok(())
}

fn invalid_cursor() -> AuthzError {
    AuthzError::Invalid(vec![FieldError::new(
        "/cursor",
        "the cursor is not valid for this listing",
    )])
}

impl Engine {
    /// The objects of `type_name` on which `principal` holds `permission`, one page of
    /// at most `limit` (clamped to `1..=`[`MAX_LIST_LIMIT`]) after the sealed `cursor`
    /// (design D7). Every listed object is re-verified as [`Engine::check`] would, the page
    /// at once.
    ///
    /// # Errors
    ///
    /// As [`Engine::check`], and [`AuthzError::Invalid`] for a cursor not sealed for
    /// this principal and query.
    pub async fn list_objects(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        type_name: &str,
        cursor: Option<&str>,
        limit: u16,
    ) -> Result<ListedObjects, AuthzError> {
        let limit = usize::from(limit.clamp(1, MAX_LIST_LIMIT));
        let snapshot = self.sync(tx).await?;
        let subjects = self.subjects(tx, principal, snapshot).await?;
        declared(self.schema(), type_name, permission)?;
        let fingerprint = query_fingerprint(type_name, permission);
        let after = cursor
            .map(|cursor| self.open_cursor(principal, fingerprint, cursor))
            .transpose()?;
        if self
            .holds_everywhere(tx, &subjects, type_name, permission, snapshot)
            .await?
        {
            return Ok(ListedObjects::all());
        }
        let Some(candidates) = self
            .candidates(tx, &subjects, type_name, permission)
            .await?
        else {
            return Ok(ListedObjects::all());
        };
        let mut next = after.map_or(0, |after| candidates.partition_point(|id| *id <= after));
        let mut items = Vec::new();
        while items.len() < limit && next < candidates.len() {
            let chunk = &candidates[next..candidates.len().min(next + limit)];
            // Re-verification guards against reverse-walk bugs: only a check grants.
            let held = self
                .check_page(tx, &subjects, permission, type_name, chunk, snapshot)
                .await?;
            for (id, holds) in chunk.iter().zip(held) {
                if items.len() == limit {
                    break;
                }
                next += 1;
                if holds {
                    items.push(*id);
                }
            }
        }
        let next_cursor = match items.last() {
            Some(last) if items.len() == limit && next < candidates.len() => {
                Some(self.seal_cursor(principal, fingerprint, *last)?)
            }
            _ => None,
        };
        Ok(ListedObjects::page(items, next_cursor))
    }

    fn open_cursor(
        &self,
        principal: &Principal,
        fingerprint: [u8; 32],
        cursor: &str,
    ) -> Result<Uuid, AuthzError> {
        let cursors = self.cursors.as_ref().ok_or_else(invalid_cursor)?;
        let keyset = cursors
            .0
            .open(principal, LIST_OBJECTS_OP, fingerprint, cursor)
            .map_err(|_| invalid_cursor())?;
        keyset["after"]
            .as_str()
            .and_then(|after| after.parse().ok())
            .ok_or_else(invalid_cursor)
    }

    fn seal_cursor(
        &self,
        principal: &Principal,
        fingerprint: [u8; 32],
        last: Uuid,
    ) -> Result<String, AuthzError> {
        let cursors = self
            .cursors
            .as_ref()
            .ok_or_else(|| AuthzError::Internal("no cursor service to seal a listing".into()))?;
        cursors
            .0
            .seal(
                principal,
                LIST_OBJECTS_OP,
                fingerprint,
                &serde_json::json!({ "after": last.to_string() }),
            )
            .map_err(|problem| AuthzError::Internal(format!("sealing a cursor: {problem:?}")))
    }

    /// Step 1 of D7: a satisfied `Household(p)` term reachable from `permission`
    /// through `Ref` terms on the type grants it on every object of the type.
    async fn holds_everywhere(
        &self,
        tx: &mut HouseholdTx,
        subjects: &SubjectSet,
        type_name: &str,
        permission: &str,
        snapshot: Snapshot,
    ) -> Result<bool, AuthzError> {
        let Some(ty) = self.schema().get(type_name) else {
            return Ok(false);
        };
        let mut household_terms = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut stack = vec![permission];
        while let Some(name) = stack.pop() {
            if !seen.insert(name) {
                continue;
            }
            for term in ty.permission(name).map_or(&[][..], |p| &p.union[..]) {
                match term {
                    Term::Ref(next) => stack.push(next),
                    Term::Household(p) => {
                        household_terms.insert(p.as_str());
                    }
                    _ => {}
                }
            }
        }
        let household = ObjectRef::new(HOUSEHOLD, tx.household().uuid());
        for p in household_terms {
            if self.check_at(tx, subjects, p, &household, snapshot).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The sorted IDs the reverse walk finds, from the set cache when the transaction
    /// is clean; `None` when every object holds the permission.
    async fn candidates(
        &self,
        tx: &mut HouseholdTx,
        subjects: &Arc<SubjectSet>,
        type_name: &str,
        permission: &str,
    ) -> Result<Option<Arc<[Uuid]>>, AuthzError> {
        let household = tx.household();
        let dirty = tx.state::<TxAuthz>().dirty;
        let is_permission = self
            .schema()
            .get(type_name)
            .is_some_and(|ty| ty.permission(permission).is_some());
        let schema_key = std::ptr::from_ref(self.schema()) as usize;
        let local_key_allowed = !dirty && !subjects.truncated() && is_permission;
        if local_key_allowed
            && let Some(set) = tx
                .state::<TxAuthz>()
                .listed_set(schema_key, subjects, type_name, permission)
        {
            return Ok(Some(set));
        }
        // Uncommitted tuples never reach the shared cache; nor do truncated sets.
        let cached = match self
            .sets
            .as_ref()
            // A relation listed directly may belong to a type whose permissions
            // never read it, so its writes move no type revision: never cached.
            .filter(|_| !dirty && !subjects.truncated() && is_permission)
        {
            Some(cache) => {
                // Read before any tuple, like the check revision (D6).
                let (type_revision, membership_revision): (i64, i64) = sqlx::query_as(
                    "SELECT coalesce((SELECT revision FROM core.authz_type_revisions \
                                       WHERE household_id = $1 AND object_type = $2), 0), \
                            coalesce((SELECT membership_revision FROM core.authz_revisions \
                                       WHERE household_id = $1), 0)",
                )
                .bind(household)
                .bind(type_name)
                .fetch_one(tx.conn())
                .await
                .map_err(internal)?;
                let key = (
                    household,
                    type_revision,
                    membership_revision,
                    Arc::clone(subjects),
                    type_name.to_owned(),
                    permission.to_owned(),
                );
                Some((cache, key))
            }
            None => None,
        };
        if let Some((cache, key)) = &cached
            && let Some(set) = cache.0.get(key)
        {
            if local_key_allowed {
                tx.state::<TxAuthz>().cache_listed_set(
                    schema_key,
                    Arc::clone(subjects),
                    type_name,
                    permission,
                    Arc::clone(&set),
                );
            }
            return Ok(Some(set));
        }
        #[cfg(test)]
        Self::record_reverse_walk(household.uuid());
        let mut walk = ReverseWalk::new(self.schema(), household, subjects);
        let target = (type_name.to_owned(), permission.to_owned());
        let holders = walk.run(tx.conn(), &target).await?;
        if holders.all {
            return Ok(None);
        }
        let set: Arc<[Uuid]> = holders.ids.into_iter().collect();
        if local_key_allowed {
            tx.state::<TxAuthz>().cache_listed_set(
                schema_key,
                Arc::clone(subjects),
                type_name,
                permission,
                Arc::clone(&set),
            );
        }
        if let Some((cache, key)) = cached
            && set.len() <= MAX_CACHED_SET
        {
            cache.0.insert(key, Arc::clone(&set));
        }
        Ok(Some(set))
    }

    #[cfg(test)]
    fn record_reverse_walk(household: Uuid) {
        *REVERSE_WALKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .entry(household)
            .or_default() += 1;
    }

    #[cfg(test)]
    fn reverse_walks(household: Uuid) -> usize {
        REVERSE_WALKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .get(&household)
            .copied()
            .unwrap_or_default()
    }

    /// The accounts and links holding `permission` on `object`, each once, sorted:
    /// groups, household audiences and household terms expanded (design D8).
    ///
    /// # Errors
    ///
    /// [`AuthzError::Undeclared`] for an undeclared type or permission, and
    /// [`AuthzError::Internal`].
    pub async fn list_subjects(
        &self,
        tx: &mut HouseholdTx,
        object: &ObjectRef,
        permission: &str,
    ) -> Result<Vec<SubjectRef>, AuthzError> {
        declared(self.schema(), &object.type_name, permission)?;
        let mut expansion = Expansion {
            schema: self.schema(),
            household: tx.household(),
            visited: HashMap::new(),
            found: BTreeSet::new(),
        };
        expansion
            .expand(
                tx.conn(),
                object.clone(),
                permission.to_owned(),
                Depth::default(),
            )
            .await?;
        Ok(expansion.found.into_iter().collect())
    }
}

/// Forward expansion (Zanzibar `Expand`, design D8) of one object's permission.
struct Expansion<'s> {
    schema: &'s CompiledSchema,
    household: HouseholdId,
    /// Nodes already expanded: the union is monotone, so once is enough, and cycles end.
    visited: HashMap<(ObjectRef, String), Depth>,
    /// The accounts and links found.
    found: BTreeSet<SubjectRef>,
}

/// How deep an expansion went: walk steps, and group nesting counted apart as the
/// check's subject expansion does.
#[derive(Debug, Clone, Copy, Default)]
struct Depth {
    walk: usize,
    groups: usize,
}

impl Depth {
    const fn step(self) -> Self {
        Self {
            walk: self.walk + 1,
            ..self
        }
    }
}

/// Unexpired tuples of one relation on one object.
const SUBJECTS: &str = "SELECT subject_type, subject_id, subject_relation FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = $3 AND relation = $4 \
      AND (expires_at IS NULL OR expires_at > clock_timestamp())";

/// The household's members with one role; tenant isolation limits the read to the
/// transaction's household.
const MEMBERS_WITH_ROLE: &str =
    "SELECT account_id FROM core.memberships WHERE household_id = $1 AND role = $2";

impl Expansion<'_> {
    /// Records a visit; `false` when an earlier visit had at least as much budget left.
    /// A node is expanded again only when reached shallower, so a deep first visit
    /// cannot hide a shallow path.
    fn visit(&mut self, object: &ObjectRef, name: &str, depth: Depth) -> bool {
        let key = (object.clone(), name.to_owned());
        let shallowest = match self.visited.get(&key) {
            Some(seen) if seen.walk <= depth.walk && seen.groups <= depth.groups => {
                return false;
            }
            Some(seen) => Depth {
                walk: seen.walk.min(depth.walk),
                groups: seen.groups.min(depth.groups),
            },
            None => depth,
        };
        self.visited.insert(key, shallowest);
        true
    }

    /// The household's accounts with `role` now.
    async fn members_with_role(
        &self,
        conn: &mut PgConnection,
        role: &str,
    ) -> Result<Vec<Uuid>, AuthzError> {
        sqlx::query_scalar(MEMBERS_WITH_ROLE)
            .bind(self.household)
            .bind(role)
            .fetch_all(conn)
            .await
            .map_err(internal)
    }

    /// Expands the tuples of `relation` on `object`.
    async fn relation(
        &mut self,
        conn: &mut PgConnection,
        ty: &CompiledType,
        object: ObjectRef,
        name: String,
        depth: Depth,
    ) -> Result<(), AuthzError> {
        let schema = self.schema;
        let rows: Vec<(String, Uuid, Option<String>)> = sqlx::query_as(SUBJECTS)
            .bind(self.household)
            .bind(&object.type_name)
            .bind(object.id)
            .bind(&name)
            .fetch_all(&mut *conn)
            .await
            .map_err(internal)?;
        let left = if ty.def().leavable {
            declines(conn, self.household, &object, &name).await?
        } else {
            Vec::new()
        };
        // A members-only relation counts no account that is a guest now.
        let guests = if ty.def().members_only_relations.contains(&name) {
            self.members_with_role(conn, "guest").await?
        } else {
            Vec::new()
        };
        let links: Vec<Uuid> = rows
            .iter()
            .filter(|(type_name, _, relation)| {
                relation.is_none() && *type_name == SubjectType::LINK.type_name
            })
            .map(|(_, id, _)| *id)
            .collect();
        let live = live_links(conn, self.household, &links).await?;
        for (type_name, id, relation) in rows {
            match relation {
                Some(relation) => {
                    // As in the check: group nesting has its own budget, and
                    // household audiences cost nothing.
                    let next = if type_name == SubjectType::GROUP_MEMBERS.type_name {
                        Depth {
                            groups: depth.groups + 1,
                            ..depth
                        }
                    } else {
                        depth
                    };
                    let without: Vec<Uuid> = left
                        .iter()
                        .filter(|(subject, _)| type_name == HOUSEHOLD && *subject == relation)
                        .map(|(_, account)| *account)
                        .collect();
                    let userset = ObjectRef::new(type_name, id);
                    if without.is_empty() {
                        self.expand(conn, userset, relation, next).await?;
                        continue;
                    }
                    // Expanded apart, so those who left keep what else names them.
                    let mut apart = Expansion {
                        schema,
                        household: self.household,
                        visited: HashMap::new(),
                        found: BTreeSet::new(),
                    };
                    apart.expand(conn, userset, relation, next).await?;
                    self.found
                        .extend(apart.found.into_iter().filter(|s| !without.contains(&s.id)));
                }
                None if type_name == SubjectType::ACCOUNT.type_name && guests.contains(&id) => {}
                None if type_name == SubjectType::LINK.type_name && !live.contains(&id) => {}
                None if type_name == SubjectType::ACCOUNT.type_name
                    || type_name == SubjectType::LINK.type_name =>
                {
                    self.found.insert(SubjectRef::new(type_name, id));
                }
                // Objects (a parent folder) hold nothing themselves.
                None => {}
            }
        }
        Ok(())
    }

    fn expand<'a>(
        &'a mut self,
        conn: &'a mut PgConnection,
        object: ObjectRef,
        name: String,
        depth: Depth,
    ) -> stube_sdk::BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(async move {
            if depth.walk > MAX_DEPTH || depth.groups > MAX_DEPTH {
                tracing::warn!(%object, name, "authz subject listing cut at the depth limit");
                return Ok(());
            }
            if !self.visit(&object, &name, depth) {
                return Ok(());
            }
            // A type reached through a tuple but no longer declared adds nobody.
            let schema = self.schema;
            let Some(ty) = schema.get(&object.type_name) else {
                return Ok(());
            };
            if ty.is_virtual(&name) {
                if object.type_name == HOUSEHOLD && object.id == self.household.uuid() {
                    let accounts = self.members_with_role(conn, &name).await?;
                    self.found.extend(
                        accounts
                            .into_iter()
                            .map(|a| SubjectRef::new(SubjectType::ACCOUNT.type_name.as_ref(), a)),
                    );
                }
                return Ok(());
            }
            if ty.relation(&name).is_some() {
                return self.relation(conn, ty, object, name, depth).await;
            }
            let Some(permission) = ty.permission(&name) else {
                return Ok(());
            };
            for term in &permission.union {
                match term {
                    Term::Ref(next) => {
                        self.expand(conn, object.clone(), next.clone(), depth.step())
                            .await?;
                    }
                    Term::Household(p) => {
                        let household = ObjectRef::new(HOUSEHOLD, self.household.uuid());
                        self.expand(conn, household, p.clone(), depth.step())
                            .await?;
                    }
                    Term::Arrow { tupleset, computed } => {
                        let parents: Vec<(String, Uuid, Option<String>)> = sqlx::query_as(SUBJECTS)
                            .bind(self.household)
                            .bind(&object.type_name)
                            .bind(object.id)
                            .bind(tupleset)
                            .fetch_all(&mut *conn)
                            .await
                            .map_err(internal)?;
                        // Arrows follow direct subjects only, as the check does.
                        for (type_name, id, _) in parents.into_iter().filter(|p| p.2.is_none()) {
                            let parent = ObjectRef::new(type_name, id);
                            self.expand(conn, parent, computed.clone(), depth.step())
                                .await?;
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        })
    }
}

/// Those of `links` that still open something. A revoked link keeps its tuple when its
/// creator left the household, and grants nothing, as in the check (design D13).
async fn live_links(
    conn: &mut PgConnection,
    household: HouseholdId,
    links: &[Uuid],
) -> Result<Vec<Uuid>, AuthzError> {
    if links.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT id FROM core.share_links \
          WHERE household_id = $1 AND id = ANY($2) \
            AND revoked_at IS NULL AND expires_at > clock_timestamp()",
    )
    .bind(household)
    .bind(links)
    .fetch_all(conn)
    .await
    .map_err(internal)
}

/// The accounts that left a household share of `object#relation`, by the household
/// audience they left.
async fn declines(
    conn: &mut PgConnection,
    household: HouseholdId,
    object: &ObjectRef,
    relation: &str,
) -> Result<Vec<(String, Uuid)>, AuthzError> {
    sqlx::query_as(
        "SELECT t.subject_relation, d.account_id FROM core.share_declines d \
           JOIN core.authz_tuples t ON t.id = d.tuple_id \
          WHERE d.household_id = $1 AND t.object_type = $2 AND t.object_id = $3 \
            AND t.relation = $4 AND t.subject_type = 'core/household'",
    )
    .bind(household)
    .bind(&object.type_name)
    .bind(object.id)
    .bind(relation)
    .fetch_all(conn)
    .await
    .map_err(internal)
}

/// A node of the reverse walk: a relation or permission on a type.
type Node = (String, String);

/// The objects of a node's type holding it.
#[derive(Debug, Default, Clone)]
struct Holders {
    /// Every object of the type holds it (through a household permission).
    all: bool,
    ids: BTreeSet<Uuid>,
}

/// Unexpired direct tuples of one relation on one type naming a subject in the set.
const SEEDS: &str = concat!(
    "SELECT DISTINCT object_id FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND relation = $3 \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($4::text[], $5::uuid[], $6::text[]))",
    not_left!("$5"),
    " AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($7))"
);

/// Objects of a type whose unexpired direct tupleset tuples point at an object of the
/// subject type with one of the given IDs, or at any (a wildcard seed) for `NULL`.
const ARROW: &str = "SELECT DISTINCT object_id FROM core.authz_tuples \
    WHERE household_id = $1 AND relation = $2 AND subject_type = $3 AND object_type = $4 \
      AND subject_relation IS NULL AND ($5::uuid[] IS NULL OR subject_id = ANY($5)) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp())";

/// Step 2 of D7: seeds from the subject set, propagated along the reverse graph to a
/// fixpoint or [`MAX_DEPTH`] rounds.
struct ReverseWalk<'s> {
    schema: &'s CompiledSchema,
    household: HouseholdId,
    subjects: &'s SubjectSet,
    holders: HashMap<Node, Holders>,
    /// What each arrow edge `(permission node, tupleset, subject type)` already
    /// queried.
    edges: HashMap<(Node, String, String), Holders>,
    /// The subject set as SQL arrays, built once per walk.
    columns: (Vec<String>, Vec<Uuid>, Vec<String>),
}

impl<'s> ReverseWalk<'s> {
    fn new(schema: &'s CompiledSchema, household: HouseholdId, subjects: &'s SubjectSet) -> Self {
        Self {
            schema,
            household,
            subjects,
            holders: HashMap::new(),
            edges: HashMap::new(),
            columns: subjects.columns(),
        }
    }

    /// The declared nodes `target` reads, through every term kind.
    fn nodes(&self, target: &Node) -> Vec<Node> {
        let mut seen: HashSet<Node> = HashSet::new();
        let mut order = Vec::new();
        let mut stack = vec![target.clone()];
        while let Some(node) = stack.pop() {
            let Some(ty) = self.schema.get(&node.0) else {
                continue;
            };
            if !seen.insert(node.clone()) {
                continue;
            }
            if let Some(permission) = ty.permission(&node.1).filter(|_| !ty.is_virtual(&node.1)) {
                for term in &permission.union {
                    match term {
                        Term::Ref(next) => stack.push((node.0.clone(), next.clone())),
                        Term::Household(p) => stack.push((HOUSEHOLD.to_owned(), p.clone())),
                        Term::Arrow { tupleset, computed } => {
                            let allowed = ty.relation(tupleset).map(|r| r.allowed.as_slice());
                            for subject in allowed.unwrap_or_default() {
                                // Arrows follow direct subjects only, as the check does.
                                if subject.relation.is_none() {
                                    stack.push((subject.type_name.to_string(), computed.clone()));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            order.push(node);
        }
        order
    }

    async fn run(&mut self, conn: &mut PgConnection, target: &Node) -> Result<Holders, AuthzError> {
        let nodes = self.nodes(target);
        let mut permissions = Vec::new();
        for node in nodes {
            // `nodes` collects declared types only.
            let Some(ty) = self.schema.get(&node.0) else {
                continue;
            };
            let mut holders = Holders::default();
            if ty.is_virtual(&node.1) {
                let own = node.0 == HOUSEHOLD;
                if own && self.subjects.role().map(role_relation) == Some(node.1.as_str()) {
                    holders.ids.insert(self.household.uuid());
                }
            } else if ty.relation(&node.1).is_some() {
                holders.ids = self.seeds(conn, &node).await?;
            } else if ty.permission(&node.1).is_some() {
                permissions.push(node.clone());
            }
            self.holders.insert(node, holders);
        }
        // Collected target first: evaluate dependencies first, so most schemas settle
        // in a round or two. Each round takes every permission at least one step
        // further; MAX_DEPTH + 1 rounds reach at least as deep as a check does.
        permissions.reverse();
        for round in 0..=MAX_DEPTH {
            let mut changed = false;
            for node in &permissions {
                changed |= self.step(conn, node).await?;
            }
            if !changed {
                break;
            }
            if round == MAX_DEPTH {
                tracing::warn!(?target, "authz listing cut at the depth limit");
            }
        }
        Ok(self.holders.remove(target).unwrap_or_default())
    }

    async fn seeds(
        &self,
        conn: &mut PgConnection,
        node: &Node,
    ) -> Result<BTreeSet<Uuid>, AuthzError> {
        let (types, ids, relations) = &self.columns;
        if types.is_empty() {
            return Ok(BTreeSet::new());
        }
        let rows: Vec<Uuid> = sqlx::query_scalar(SEEDS)
            .bind(self.household)
            .bind(&node.0)
            .bind(&node.1)
            .bind(types)
            .bind(ids)
            .bind(relations)
            .bind(self.subjects.barred(self.schema, &node.0))
            .fetch_all(conn)
            .await
            .map_err(internal)?;
        Ok(rows.into_iter().collect())
    }

    /// Recomputes one permission node from its terms; whether it grew.
    async fn step(&mut self, conn: &mut PgConnection, node: &Node) -> Result<bool, AuthzError> {
        let schema = self.schema;
        let Some(ty) = schema.get(&node.0) else {
            return Ok(false);
        };
        let Some(permission) = ty.permission(&node.1) else {
            return Ok(false);
        };
        let mut all = false;
        let mut found = BTreeSet::new();
        for term in &permission.union {
            match term {
                Term::Ref(name) => {
                    if let Some(h) = self.holders.get(&(node.0.clone(), name.clone())) {
                        all |= h.all;
                        found.extend(h.ids.iter().copied());
                    }
                }
                Term::Household(p) => {
                    if let Some(h) = self.holders.get(&(HOUSEHOLD.to_owned(), p.clone())) {
                        all |= h.all || h.ids.contains(&self.household.uuid());
                    }
                }
                Term::Arrow { tupleset, computed } => {
                    let allowed = ty.relation(tupleset).map(|r| r.allowed.as_slice());
                    for subject in allowed.unwrap_or_default() {
                        if subject.relation.is_some() {
                            continue;
                        }
                        let source = (subject.type_name.to_string(), computed.clone());
                        let edge_key = (
                            node.clone(),
                            tupleset.clone(),
                            subject.type_name.to_string(),
                        );
                        found.extend(self.arrow(conn, &edge_key, &source).await?);
                    }
                }
                _ => {}
            }
        }
        let holders = self.holders.entry(node.clone()).or_default();
        let before = (holders.all, holders.ids.len());
        holders.all |= all;
        holders.ids.extend(found);
        Ok(before != (holders.all, holders.ids.len()))
    }

    /// The objects of the edge's permission type whose `tupleset` tuples point at an
    /// object of the subject type holding the computed permission, querying only the
    /// holders the edge has not seen yet.
    async fn arrow(
        &mut self,
        conn: &mut PgConnection,
        edge_key: &(Node, String, String),
        source: &Node,
    ) -> Result<Vec<Uuid>, AuthzError> {
        let Some(source) = self.holders.get(source) else {
            return Ok(Vec::new());
        };
        let edge = self.edges.entry(edge_key.clone()).or_default();
        let ids = if edge.all {
            return Ok(Vec::new());
        } else if source.all {
            edge.all = true;
            None
        } else {
            let new: Vec<Uuid> = source.ids.difference(&edge.ids).copied().collect();
            if new.is_empty() {
                return Ok(Vec::new());
            }
            edge.ids.extend(new.iter().copied());
            Some(new)
        };
        let ((object_type, _), tupleset, subject_type) = edge_key;
        sqlx::query_scalar(ARROW)
            .bind(self.household)
            .bind(tupleset)
            .bind(subject_type)
            .bind(object_type)
            .bind(ids)
            .fetch_all(conn)
            .await
            .map_err(internal)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use stube_sdk::authz::{AuthzError, ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdId, HouseholdTx, Principal, Problem};
    use uuid::Uuid;

    use crate::consistency::TxAuthz;
    use crate::engine::{Engine, MAX_DEPTH, MAX_NODES};
    use crate::test_support::{Fixture, TestCursors, link_principal, test_schema, user};

    fn engine() -> Engine {
        Engine::new(Arc::new(test_schema())).with_cursors(Arc::new(TestCursors))
    }

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn note() -> ObjectRef {
        ObjectRef::new("files/note", Uuid::now_v7())
    }

    fn account_of(p: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", p.account_id().unwrap().uuid())
    }

    fn as_subject(o: &ObjectRef) -> SubjectRef {
        SubjectRef::new(o.type_name.clone(), o.id)
    }

    async fn add(tx: &mut HouseholdTx, h: HouseholdId, keys: Vec<TupleKey>) {
        let writes: Vec<TupleWrite> = keys.into_iter().map(TupleWrite::permanent).collect();
        crate::write::write(tx, &test_schema(), &user(h, "admin"), &writes, &[])
            .await
            .unwrap();
        // As `Engine::write` does: the transaction stays out of the shared caches.
        tx.state::<TxAuthz>().mark_dirty();
    }

    /// Every page of a listing, followed to the end; `None` for `all_objects`.
    async fn list_all(
        engine: &Engine,
        tx: &mut HouseholdTx,
        p: &Principal,
        permission: &str,
        type_name: &str,
        limit: u16,
    ) -> Option<Vec<Uuid>> {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = engine
                .list_objects(tx, p, permission, type_name, cursor.as_deref(), limit)
                .await
                .unwrap();
            if page.all_objects {
                assert!(page.items.is_empty() && page.next_cursor.is_none());
                return None;
            }
            assert!(page.items.len() <= usize::from(limit));
            items.extend(page.items);
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => return Some(items),
            }
        }
    }

    /// The listing as one check per object gives it, each in a transaction of its own so
    /// that no earlier walk helps a later one past a limit.
    async fn checked_one_by_one(
        fx: &Fixture,
        h: HouseholdId,
        p: &Principal,
        permission: &str,
        type_name: &str,
        all: &[ObjectRef],
    ) -> Vec<Uuid> {
        let engine = Engine::without_cache(Arc::new(test_schema()));
        let mut granted = Vec::new();
        for object in all.iter().filter(|o| o.type_name == type_name) {
            let mut tx = fx.tx(h).await;
            if engine.check(&mut tx, p, permission, object).await.unwrap() {
                granted.push(object.id);
            }
        }
        granted.sort_unstable();
        granted
    }

    /// Direct, group and household-wide shares, inheritance, expiry, revocation, a moved
    /// folder, a removed member, a cycle, the depth limit and a members-only share: the listing
    /// equals the one-by-one checks for every principal, in the same order, page by page.
    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one graph, every principal and permission"
    )]
    async fn a_listing_equals_one_check_per_object() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let member = fx.member(h, "member").await;
        let guest = fx.member(h, "guest").await;
        let other = fx.member(h, "member").await;
        let gone = fx.member(h, "member").await;
        let nobody = user(h, "guest");
        let link = link_principal(h);
        let group = ObjectRef::new("core/group", Uuid::now_v7());
        let group_members = SubjectRef::new("core/group", group.id).with_relation("member");
        let everyone = SubjectRef::new("core/household", h.uuid()).with_relation("edit");

        let mut all = Vec::new();
        let mut keys = Vec::new();
        let mut keep = |object: ObjectRef| {
            all.push(object.clone());
            object
        };
        let [root, moving, by_group, shared, revoked, expired, removed] =
            std::array::from_fn(|_| keep(folder()));
        let [hidden, cycle_a, cycle_b] = std::array::from_fn(|_| keep(folder()));
        keys.extend([
            TupleKey::new(root.clone(), "viewer", account_of(&member)),
            TupleKey::new(moving.clone(), "parent", as_subject(&root)),
            TupleKey::new(group.clone(), "member", account_of(&guest)),
            TupleKey::new(by_group.clone(), "editor", group_members),
            TupleKey::new(shared.clone(), "viewer", everyone),
            TupleKey::new(revoked.clone(), "viewer", account_of(&member)),
            TupleKey::new(removed.clone(), "owner", account_of(&gone)),
            TupleKey::new(hidden.clone(), "owner", account_of(&other)),
            TupleKey::new(cycle_a.clone(), "parent", as_subject(&cycle_b)),
            TupleKey::new(cycle_b.clone(), "parent", as_subject(&cycle_a)),
            TupleKey::new(cycle_b.clone(), "viewer", account_of(&member)),
        ]);
        // A chain past the depth limit, shared at its top.
        let mut above = keep(folder());
        keys.push(TupleKey::new(above.clone(), "viewer", account_of(&member)));
        for _ in 0..MAX_DEPTH + 4 {
            let below = keep(folder());
            keys.push(TupleKey::new(below.clone(), "parent", as_subject(&above)));
            above = below;
        }
        for parent in [
            &root, &moving, &by_group, &shared, &revoked, &expired, &removed, &hidden, &cycle_a,
            &above,
        ] {
            for _ in 0..3 {
                let note = keep(note());
                keys.push(TupleKey::new(note, "folder", as_subject(parent)));
            }
        }
        let barred = keep(ObjectRef::new("files/shelf", Uuid::now_v7()));
        let shelf = keep(ObjectRef::new("files/shelf", Uuid::now_v7()));
        let book = keep(ObjectRef::new("files/book", Uuid::now_v7()));
        keys.extend([
            TupleKey::new(shelf.clone(), "viewer", account_of(&member)),
            TupleKey::new(book, "shelf", as_subject(&barred)),
        ]);

        let mut tx = fx.tx(h).await;
        add(&mut tx, h, keys).await;
        // A members-only share that still names a guest, as after a demotion.
        sqlx::query(
            "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
               subject_type, subject_id) \
             VALUES (gen_random_uuid(), $1, 'files/shelf', $2, 'viewer', 'core/account', $3)",
        )
        .bind(h)
        .bind(barred.id)
        .bind(guest.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        let soon = time::OffsetDateTime::now_utc() + time::Duration::seconds(3);
        let admin_user = user(h, "admin");
        let expiring = TupleWrite::expiring(
            TupleKey::new(expired.clone(), "viewer", account_of(&member)),
            soon,
        );
        crate::write::write(&mut tx, &test_schema(), &admin_user, &[expiring], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        // Revoke one share, move a folder away from the shared one, remove a member.
        let mut tx = fx.tx(h).await;
        crate::write::write(
            &mut tx,
            &test_schema(),
            &admin_user,
            &[TupleWrite::permanent(TupleKey::new(
                moving.clone(),
                "parent",
                as_subject(&hidden),
            ))],
            &[
                TupleKey::new(revoked.clone(), "viewer", account_of(&member)),
                TupleKey::new(moving.clone(), "parent", as_subject(&root)),
            ],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.memberships WHERE account_id = $1")
            .bind(gone.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        // Listed before the share expires, so that only the page check can drop it.
        let engine = engine();
        let mut tx = fx.tx(h).await;
        let before = list_all(&engine, &mut tx, &member, "view", "files/folder", 500).await;
        assert!(before.unwrap().contains(&expired.id));
        drop(tx);
        tokio::time::sleep(std::time::Duration::from_millis(3500)).await;

        let principals = [
            ("admin", &admin),
            ("member", &member),
            ("guest", &guest),
            ("other", &other),
            ("gone", &gone),
            ("nobody", &nobody),
            ("link", &link),
        ];
        let mut granted = 0;
        for (who, p) in principals {
            for (type_name, permissions) in [
                ("files/folder", &["view", "edit", "delete", "share"][..]),
                ("files/note", &["view", "comment", "manage"][..]),
                ("files/shelf", &["view", "share"][..]),
                ("files/book", &["view"][..]),
            ] {
                for permission in permissions {
                    let mut tx = fx.tx(h).await;
                    let listed = list_all(&engine, &mut tx, p, permission, type_name, 7).await;
                    let checked = checked_one_by_one(&fx, h, p, permission, type_name, &all).await;
                    match listed {
                        Some(listed) => {
                            assert_eq!(listed, checked, "{who} {permission} {type_name}");
                            granted += listed.len();
                        }
                        None => assert_eq!(
                            checked.len(),
                            all.iter().filter(|o| o.type_name == type_name).count(),
                            "{who} {permission} {type_name} listed all objects"
                        ),
                    }
                    // The page check itself, over every object and not only the
                    // candidates, so that the reverse walk cannot hide a wrong rule.
                    let objects: Vec<ObjectRef> = all
                        .iter()
                        .filter(|o| o.type_name == type_name)
                        .cloned()
                        .collect();
                    let ids: Vec<Uuid> = objects.iter().map(|o| o.id).collect();
                    let cold = Engine::without_cache(Arc::new(test_schema()));
                    let mut tx = fx.tx(h).await;
                    let snapshot = cold.sync(&mut tx).await.unwrap();
                    let subjects = cold.subjects(&mut tx, p, snapshot).await.unwrap();
                    let held = cold
                        .check_page(&mut tx, &subjects, permission, type_name, &ids, snapshot)
                        .await
                        .unwrap();
                    // One transaction's walks, as the listing ran them before: what an
                    // earlier walk remembers can carry a later one past the depth limit.
                    let mut tx = fx.tx(h).await;
                    let mut in_turn = Vec::new();
                    for object in &objects {
                        in_turn.push(cold.check(&mut tx, p, permission, object).await.unwrap());
                    }
                    for ((id, held), in_turn) in ids.iter().zip(held).zip(in_turn) {
                        let alone = checked.binary_search(id).is_ok();
                        assert!(
                            (held || !alone) && (in_turn || !held),
                            "{who} {permission} {type_name} {id}: page {held}, alone {alone}, \
                             in turn {in_turn}"
                        );
                    }
                    if who == "nobody" {
                        assert!(checked.is_empty(), "{permission} {type_name}");
                    }
                }
            }
        }
        assert!(granted > 100, "the graph grants something: {granted}");
    }

    /// A walk gives up after [`MAX_NODES`] evaluations; a listing must not grant what
    /// lies past that, although all of it is read at once.
    #[tokio::test]
    async fn a_listing_grants_nothing_past_the_node_limit() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let crowded = note();
        // More parents than a walk may visit, of which only the last can be read.
        let mut parents: Vec<ObjectRef> = (0..=MAX_NODES).map(|_| folder()).collect();
        parents.sort_by_key(|folder| folder.id);
        let readable = parents.last().unwrap().clone();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(readable, "viewer", account_of(&member))],
        )
        .await;
        // In one statement: the write path would take a minute over this many.
        sqlx::query(
            "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
               subject_type, subject_id) \
             SELECT gen_random_uuid(), $1, 'files/note', $2, 'folder', 'files/folder', parent \
               FROM unnest($3::uuid[]) AS parent",
        )
        .bind(h)
        .bind(crowded.id)
        .bind(parents.iter().map(|folder| folder.id).collect::<Vec<_>>())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let engine = engine();
        let mut tx = fx.tx(h).await;
        let alone = engine
            .check(&mut tx, &member, "view", &crowded)
            .await
            .unwrap();
        assert!(
            !alone,
            "the walk is cut before it reaches the readable folder"
        );
        let mut tx = fx.tx(h).await;
        let listed = list_all(&engine, &mut tx, &member, "view", "files/note", 7).await;
        assert_eq!(listed, Some(Vec::new()));
        let mut tx = fx.tx(h).await;
        let batch = Engine::without_cache(Arc::new(test_schema()))
            .check_batch_as(
                &mut tx,
                member.account_id().unwrap(),
                "view",
                std::slice::from_ref(&crowded),
            )
            .await
            .unwrap();
        assert_eq!(batch, vec![false]);
    }

    /// A page is read at once: its queries grow with the schema's depth, not its size.
    #[tokio::test]
    async fn a_page_is_checked_in_a_few_queries() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let top = folder();
        let inner = folder();
        let mut keys = vec![
            TupleKey::new(top.clone(), "viewer", account_of(&member)),
            TupleKey::new(inner.clone(), "parent", as_subject(&top)),
        ];
        for _ in 0..200 {
            keys.push(TupleKey::new(note(), "folder", as_subject(&inner)));
        }
        let mut tx = fx.tx(h).await;
        add(&mut tx, h, keys).await;
        tx.commit().await.unwrap();
        let engine = engine();
        let mut tx = fx.tx(h).await;
        let page = engine
            .list_objects(&mut tx, &member, "view", "files/note", None, 500)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 200);
        let reads = crate::engine::tuple_reads(h.uuid());
        assert!(reads <= 20, "{reads} tuple queries for a page of 200");
    }

    #[tokio::test]
    async fn paginates_250_albums_in_three_pages_without_duplicates() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let folders: Vec<ObjectRef> = (0..250).map(|_| folder()).collect();
        let mut tx = fx.tx(h).await;
        let mut keys: Vec<TupleKey> = folders
            .iter()
            .map(|f| TupleKey::new(f.clone(), "viewer", account_of(&x)))
            .collect();
        // Folders X cannot view stay out of the listing.
        keys.push(TupleKey::new(
            folder(),
            "viewer",
            account_of(&user(h, "member")),
        ));
        add(&mut tx, h, keys).await;
        tx.commit().await.unwrap();
        let engine = engine();

        let mut tx = fx.tx(h).await;
        let mut pages = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = engine
                .list_objects(&mut tx, &x, "view", "files/folder", cursor.as_deref(), 100)
                .await
                .unwrap();
            assert!(!page.all_objects);
            cursor.clone_from(&page.next_cursor);
            pages.push(page);
            if cursor.is_none() {
                break;
            }
        }

        let sizes: Vec<usize> = pages.iter().map(|p| p.items.len()).collect();
        assert_eq!(sizes, [100, 100, 50]);
        let listed: Vec<Uuid> = pages.into_iter().flat_map(|p| p.items).collect();
        let mut expected: Vec<Uuid> = folders.iter().map(|f| f.id).collect();
        expected.sort_unstable();
        assert_eq!(listed, expected, "ascending, distinct, complete");
    }

    #[tokio::test]
    async fn admin_share_listing_is_all_objects() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let z = user(h, "admin");
        let mut tx = fx.tx(h).await;

        let page = engine()
            .list_objects(&mut tx, &z, "share", "files/folder", None, 100)
            .await
            .unwrap();

        assert!(page.all_objects);
        assert_eq!(page.items, Vec::<Uuid>::new());
        assert!(page.next_cursor.is_none());
        // A plain member holds `share` only where a tuple grants it.
        let member = engine()
            .list_objects(
                &mut tx,
                &user(h, "member"),
                "share",
                "files/folder",
                None,
                100,
            )
            .await
            .unwrap();
        assert!(!member.all_objects);
    }

    #[tokio::test]
    async fn empty_page_for_guest_without_shares() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let y = user(h, "guest");
        let mut tx = fx.tx(h).await;
        // Shared with the members' audience, which excludes guests.
        add(
            &mut tx,
            h,
            vec![TupleKey::new(
                folder(),
                "viewer",
                SubjectRef::new("core/household", h.uuid()).with_relation("edit"),
            )],
        )
        .await;

        let page = engine()
            .list_objects(&mut tx, &y, "view", "files/folder", None, 100)
            .await
            .unwrap();

        assert!(!page.all_objects);
        assert_eq!(page.items, Vec::<Uuid>::new());
        assert!(page.next_cursor.is_none());
    }

    #[tokio::test]
    async fn link_principal_lists_nothing_and_undeclared_fails_closed() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(
                folder(),
                "viewer",
                SubjectRef::new("core/household", h.uuid()).with_relation("view"),
            )],
        )
        .await;
        let engine = engine();

        let page = engine
            .list_objects(
                &mut tx,
                &link_principal(h),
                "view",
                "files/folder",
                None,
                10,
            )
            .await
            .unwrap();
        assert!(!page.all_objects && page.items.is_empty());

        let admin = user(h, "admin");
        let undeclared = engine
            .list_objects(&mut tx, &admin, "teleport", "files/folder", None, 10)
            .await;
        assert!(matches!(undeclared, Err(AuthzError::Undeclared { .. })));
        let undeclared = engine
            .list_objects(&mut tx, &admin, "view", "files/nothing", None, 10)
            .await;
        assert!(matches!(undeclared, Err(AuthzError::Undeclared { .. })));
        let other = engine
            .list_objects(
                &mut tx,
                &user(fx.household("O").await, "admin"),
                "view",
                "files/folder",
                None,
                10,
            )
            .await;
        assert!(matches!(other, Err(AuthzError::HouseholdRequired)));
    }

    #[tokio::test]
    async fn foreign_cursor_rejected_400() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (x, y) = (user(h, "member"), user(h, "member"));
        let mut tx = fx.tx(h).await;
        let shared = SubjectRef::new("core/household", h.uuid()).with_relation("view");
        add(
            &mut tx,
            h,
            (0..3)
                .map(|_| TupleKey::new(folder(), "viewer", shared.clone()))
                .collect(),
        )
        .await;
        let engine = engine();
        let first = engine
            .list_objects(&mut tx, &x, "view", "files/folder", None, 1)
            .await
            .unwrap();
        let cursor = first.next_cursor.expect("more pages");

        let foreign = engine
            .list_objects(&mut tx, &y, "view", "files/folder", Some(&cursor), 1)
            .await
            .unwrap_err();
        let other_query = engine
            .list_objects(&mut tx, &x, "edit", "files/folder", Some(&cursor), 1)
            .await
            .unwrap_err();
        let garbage = engine
            .list_objects(&mut tx, &x, "view", "files/folder", Some("garbage"), 1)
            .await
            .unwrap_err();

        for error in [foreign, other_query, garbage] {
            let problem = Problem::from(error);
            assert_eq!(problem.status(), 400);
            assert_eq!(problem.type_uri(), "urn:stube:problem:validation");
        }
    }

    #[tokio::test]
    async fn candidate_set_is_reused_and_revocation_still_denies_next_page() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let mut folders: Vec<_> = (0..3).map(|_| folder()).collect();
        folders.sort_by_key(|folder| folder.id);
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            folders
                .iter()
                .map(|folder| TupleKey::new(folder.clone(), "viewer", account_of(&x)))
                .collect(),
        )
        .await;
        tx.commit().await.unwrap();
        let engine =
            Engine::without_cache(Arc::new(test_schema())).with_cursors(Arc::new(TestCursors));
        let mut tx = fx.tx(h).await;
        let first = engine
            .list_objects(&mut tx, &x, "view", "files/folder", None, 1)
            .await
            .unwrap();
        let cursor = first.next_cursor.unwrap();
        assert_eq!(Engine::reverse_walks(h.uuid()), 1);

        let second = engine
            .list_objects(&mut tx, &x, "view", "files/folder", Some(&cursor), 1)
            .await
            .unwrap();
        assert_eq!(second.items.len(), 1);
        assert_eq!(Engine::reverse_walks(h.uuid()), 1);
        let cursor = second.next_cursor.unwrap();

        let mut revoke = fx.tx(h).await;
        crate::write::write(
            &mut revoke,
            &test_schema(),
            &user(h, "admin"),
            &[],
            &[TupleKey::new(folders[2].clone(), "viewer", account_of(&x))],
        )
        .await
        .unwrap();
        revoke.commit().await.unwrap();

        let final_page = engine
            .list_objects(&mut tx, &x, "view", "files/folder", Some(&cursor), 1)
            .await
            .unwrap();
        assert_eq!(final_page.items, Vec::<Uuid>::new());
        assert!(final_page.next_cursor.is_none());
        assert_eq!(Engine::reverse_walks(h.uuid()), 2);
        let state = tx.state::<TxAuthz>();
        assert!(state.listed_set_bytes <= crate::consistency::MAX_LISTED_SET_BYTES);
    }

    #[tokio::test]
    async fn unrelated_type_write_keeps_cached_set() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let f = folder();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(f.clone(), "viewer", account_of(&x))],
        )
        .await;
        tx.commit().await.unwrap();
        let engine = engine();
        let mut tx = fx.tx(h).await;
        let listed = list_all(&engine, &mut tx, &x, "view", "files/folder", 10).await;
        assert_eq!(listed, Some(vec![f.id]));
        tx.commit().await.unwrap();

        // A grant on a folder that bypasses the type revision, so only a recomputed set
        // would contain it, then a write of a type no folder permission reads.
        let hidden = folder();
        let mut tx = fx.tx(h).await;
        sqlx::query(
            "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
                 subject_type, subject_id) VALUES ($1, $2, 'files/folder', $3, 'viewer', 'core/account', $4)",
        )
        .bind(Uuid::now_v7())
        .bind(h)
        .bind(hidden.id)
        .bind(x.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        add(
            &mut tx,
            h,
            vec![TupleKey::new(note(), "folder", as_subject(&f))],
        )
        .await;
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        let listed = list_all(&engine, &mut tx, &x, "view", "files/folder", 10).await;
        assert_eq!(listed, Some(vec![f.id]), "served from the cached set");
        tx.commit().await.unwrap();

        // A folder write moves the folder type revision and recomputes the set.
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![TupleKey::new(
                folder(),
                "owner",
                account_of(&user(h, "member")),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        let mut tx = fx.tx(h).await;
        let listed: BTreeSet<Uuid> = list_all(&engine, &mut tx, &x, "view", "files/folder", 10)
            .await
            .unwrap()
            .into_iter()
            .collect();
        assert_eq!(listed, BTreeSet::from([f.id, hidden.id]));
    }

    #[tokio::test]
    async fn listing_reflects_own_uncommitted_write() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let engine = engine();
        let mut tx = fx.tx(h).await;
        assert_eq!(
            list_all(&engine, &mut tx, &x, "view", "files/folder", 10).await,
            Some(vec![])
        );

        let f = folder();
        engine
            .write(
                &mut tx,
                &user(h, "admin"),
                &[TupleWrite::permanent(TupleKey::new(
                    f.clone(),
                    "viewer",
                    account_of(&x),
                ))],
                &[],
            )
            .await
            .unwrap();

        assert_eq!(
            list_all(&engine, &mut tx, &x, "view", "files/folder", 10).await,
            Some(vec![f.id])
        );
        tx.rollback().await.unwrap();
        let mut tx = fx.tx(h).await;
        assert_eq!(
            list_all(&engine, &mut tx, &x, "view", "files/folder", 10).await,
            Some(vec![])
        );
    }

    fn accounts(principals: &[&Principal]) -> Vec<SubjectRef> {
        let mut subjects: Vec<SubjectRef> = principals.iter().map(|p| account_of(p)).collect();
        subjects.sort();
        subjects
    }

    #[tokio::test]
    async fn group_members_listed_once() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (x, y) = (fx.member(h, "member").await, fx.member(h, "member").await);
        let outsider = fx.member(h, "member").await;
        let (family, inner) = (
            ObjectRef::new("core/group", Uuid::now_v7()),
            ObjectRef::new("core/group", Uuid::now_v7()),
        );
        let members_of =
            |g: &ObjectRef| SubjectRef::new("core/group", g.id).with_relation("member");
        let f = folder();
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(family.clone(), "member", account_of(&x)),
                TupleKey::new(family.clone(), "member", members_of(&inner)),
                TupleKey::new(inner.clone(), "member", account_of(&y)),
                TupleKey::new(inner.clone(), "member", account_of(&x)),
                TupleKey::new(f.clone(), "viewer", members_of(&family)),
                TupleKey::new(f.clone(), "editor", account_of(&x)),
                // Another folder's grant does not leak.
                TupleKey::new(folder(), "viewer", account_of(&outsider)),
            ],
        )
        .await;
        let expired = TupleWrite::expiring(
            TupleKey::new(f.clone(), "viewer", account_of(&outsider)),
            time::OffsetDateTime::now_utc() + time::Duration::milliseconds(50),
        );
        crate::write::write(&mut tx, &test_schema(), &user(h, "admin"), &[expired], &[])
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let subjects = engine().list_subjects(&mut tx, &f, "view").await.unwrap();

        assert_eq!(subjects, accounts(&[&x, &y]));
        let editors = engine().list_subjects(&mut tx, &f, "edit").await.unwrap();
        assert_eq!(editors, accounts(&[&x]));
    }

    #[tokio::test]
    async fn household_everyone_expands_to_all_members() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let o = fx.household("O").await;
        let owner = fx.member(h, "owner").await;
        let x = fx.member(h, "member").await;
        let guest = fx.member(h, "guest").await;
        let _foreign = fx.member(o, "member").await;
        let (everyone, members) = (folder(), folder());
        let audience = |r: &str| SubjectRef::new("core/household", h.uuid()).with_relation(r);
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(everyone.clone(), "viewer", audience("view")),
                TupleKey::new(members.clone(), "viewer", audience("edit")),
            ],
        )
        .await;
        let engine = engine();

        let all = engine
            .list_subjects(&mut tx, &everyone, "view")
            .await
            .unwrap();
        let without_guests = engine
            .list_subjects(&mut tx, &members, "view")
            .await
            .unwrap();

        assert_eq!(all, accounts(&[&owner, &x, &guest]));
        assert_eq!(without_guests, accounts(&[&owner, &x]));
    }

    #[tokio::test]
    async fn household_manage_term_expands_to_admins() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let owner = fx.member(h, "owner").await;
        let admin = fx.member(h, "admin").await;
        let x = fx.member(h, "member").await;
        let _guest = fx.member(h, "guest").await;
        let (parent, f) = (folder(), folder());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "parent", as_subject(&parent)),
                TupleKey::new(parent.clone(), "owner", account_of(&x)),
            ],
        )
        .await;

        let sharers = engine().list_subjects(&mut tx, &f, "share").await.unwrap();

        assert_eq!(sharers, accounts(&[&owner, &admin, &x]));
        let undeclared = engine().list_subjects(&mut tx, &f, "teleport").await;
        assert!(matches!(undeclared, Err(AuthzError::Undeclared { .. })));
    }

    #[tokio::test]
    async fn deep_group_nesting_listed_like_check() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = fx.member(h, "member").await;
        let groups: Vec<ObjectRef> = (0..31)
            .map(|_| ObjectRef::new("core/group", Uuid::now_v7()))
            .collect();
        let members_of =
            |g: &ObjectRef| SubjectRef::new("core/group", g.id).with_relation("member");
        let f = folder();
        let mut keys: Vec<TupleKey> = groups
            .windows(2)
            .map(|w| TupleKey::new(w[0].clone(), "member", members_of(&w[1])))
            .collect();
        keys.push(TupleKey::new(groups[30].clone(), "member", account_of(&x)));
        keys.push(TupleKey::new(f.clone(), "viewer", members_of(&groups[0])));
        let mut tx = fx.tx(h).await;
        add(&mut tx, h, keys).await;
        let engine = engine();

        assert!(engine.check(&mut tx, &x, "view", &f).await.unwrap());
        let subjects = engine.list_subjects(&mut tx, &f, "view").await.unwrap();

        assert_eq!(subjects, accounts(&[&x]));
    }

    #[tokio::test]
    async fn links_are_listed_and_cycles_end() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (a, b) = (folder(), folder());
        let link = SubjectRef::new("core/link", Uuid::now_v7());
        let mut tx = fx.tx(h).await;
        insert_link(&mut tx, link.id, &b, "NULL", "1 day").await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(a.clone(), "parent", as_subject(&b)),
                TupleKey::new(b.clone(), "parent", as_subject(&a)),
                TupleKey::new(b.clone(), "viewer", link.clone()),
            ],
        )
        .await;

        let subjects = engine().list_subjects(&mut tx, &a, "view").await.unwrap();

        assert_eq!(subjects, vec![link]);
    }

    async fn insert_link(
        tx: &mut HouseholdTx,
        id: Uuid,
        object: &ObjectRef,
        revoked_at: &str,
        expires_in: &str,
    ) {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, revoked_at, created_by) \
             VALUES ($1, core.current_household(), $2, $3, 'viewer', $4, \
                     now() + interval '{expires_in}', {revoked_at}, $1)"
        )))
        .bind(id)
        .bind(&object.type_name)
        .bind(object.id)
        .bind(id.as_bytes().as_slice())
        .execute(tx.conn())
        .await
        .unwrap();
    }

    /// The tuple of a link outlives its revocation when the creator leaves the household.
    #[tokio::test]
    async fn a_link_that_opens_nothing_is_not_listed() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let engine = engine();
        for (revoked_at, expires_in, listed) in [
            ("NULL", "1 day", true),
            ("now()", "1 day", false),
            ("NULL", "-1 day", false),
        ] {
            let f = folder();
            let link = link_principal(h);
            let subject = SubjectRef::new("core/link", link.link_id().unwrap().uuid());
            let mut tx = fx.tx(h).await;
            insert_link(&mut tx, subject.id, &f, revoked_at, expires_in).await;
            let keys = vec![TupleKey::new(f.clone(), "viewer", subject.clone())];
            add(&mut tx, h, keys).await;

            let subjects = engine.list_subjects(&mut tx, &f, "view").await.unwrap();

            assert_eq!(
                subjects.contains(&subject),
                listed,
                "{revoked_at} {expires_in}"
            );
            let checked = engine.check(&mut tx, &link, "view", &f).await.unwrap();
            assert_eq!(
                checked, listed,
                "the check agrees: {revoked_at} {expires_in}"
            );
        }
    }

    /// A small deterministic generator (no extra dependency): xorshift64*.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            let x = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
            usize::try_from(x).unwrap() % n
        }

        fn chance(&mut self, percent: usize) -> bool {
            self.below(100) < percent
        }
    }

    /// Random tuples over `folders` and `notes`: parent forests with the odd cycle,
    /// grants to the principals, their groups and the household audiences.
    fn random_graph(
        rng: &mut Rng,
        h: HouseholdId,
        principals: &[Principal],
        folders: &[ObjectRef],
        notes: &[ObjectRef],
    ) -> Vec<TupleKey> {
        let groups: Vec<ObjectRef> = (0..3)
            .map(|_| ObjectRef::new("core/group", Uuid::now_v7()))
            .collect();
        let audiences = [
            SubjectRef::new("core/household", h.uuid()).with_relation("view"),
            SubjectRef::new("core/household", h.uuid()).with_relation("edit"),
        ];
        let mut keys = Vec::new();
        for (i, f) in folders.iter().enumerate() {
            // Mostly a forest, sometimes a cycle back to a later folder.
            if i > 0 && rng.chance(70) {
                let parent = &folders[rng.below(i)];
                keys.push(TupleKey::new(f.clone(), "parent", as_subject(parent)));
            } else if rng.chance(10) {
                let parent = &folders[rng.below(folders.len())];
                keys.push(TupleKey::new(f.clone(), "parent", as_subject(parent)));
            }
            for relation in ["owner", "editor", "viewer"] {
                if rng.chance(8) {
                    let p = &principals[rng.below(principals.len())];
                    keys.push(TupleKey::new(f.clone(), relation, account_of(p)));
                }
            }
            for relation in ["editor", "viewer"] {
                if rng.chance(6) {
                    let g = &groups[rng.below(groups.len())];
                    let members = SubjectRef::new("core/group", g.id).with_relation("member");
                    keys.push(TupleKey::new(f.clone(), relation, members));
                }
                if rng.chance(4) {
                    let audience = audiences[rng.below(audiences.len())].clone();
                    keys.push(TupleKey::new(f.clone(), relation, audience));
                }
            }
        }
        for n in notes {
            if rng.chance(80) {
                let f = &folders[rng.below(folders.len())];
                keys.push(TupleKey::new(n.clone(), "folder", as_subject(f)));
            }
            if rng.chance(15) {
                let p = &principals[rng.below(principals.len())];
                keys.push(TupleKey::new(n.clone(), "commenter", account_of(p)));
            }
        }
        for g in &groups {
            for p in principals {
                if rng.chance(30) {
                    keys.push(TupleKey::new(g.clone(), "member", account_of(p)));
                }
            }
        }
        keys
    }

    #[tokio::test]
    async fn matches_check_for_every_object() {
        let fx = Fixture::new().await;
        for seed in 1..=6_u64 {
            let h = fx.household(&format!("H{seed}")).await;
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let principals = [user(h, "member"), user(h, "guest"), user(h, "admin")];
            let folders: Vec<ObjectRef> = (0..24).map(|_| folder()).collect();
            let notes: Vec<ObjectRef> = (0..12).map(|_| note()).collect();
            let mut keys = random_graph(&mut rng, h, &principals, &folders, &notes);
            let mut tx = fx.tx(h).await;
            keys.sort();
            keys.dedup();
            add(&mut tx, h, keys).await;
            tx.commit().await.unwrap();

            let engine = engine();
            let cases = [
                ("files/folder", "view", &folders),
                ("files/folder", "edit", &folders),
                ("files/folder", "delete", &folders),
                ("files/folder", "share", &folders),
                ("files/note", "view", &notes),
                ("files/note", "comment", &notes),
                ("files/note", "manage", &notes),
            ];
            let mut tx = fx.tx(h).await;
            for p in &principals {
                for (type_name, permission, objects) in cases {
                    let checked = engine
                        .check_batch(&mut tx, p, permission, objects)
                        .await
                        .unwrap();
                    let listed = list_all(&engine, &mut tx, p, permission, type_name, 5).await;
                    let expected: BTreeSet<Uuid> = objects
                        .iter()
                        .zip(&checked)
                        .filter(|(_, granted)| **granted)
                        .map(|(o, _)| o.id)
                        .collect();
                    let context = format!(
                        "seed {seed}, {:?}, {type_name}#{permission}",
                        p.membership_role()
                    );
                    match listed {
                        None => assert!(
                            checked.iter().all(|g| *g),
                            "all_objects but a check denies: {context}"
                        ),
                        Some(listed) => {
                            let set: BTreeSet<Uuid> = listed.iter().copied().collect();
                            assert_eq!(set.len(), listed.len(), "duplicates: {context}");
                            assert!(listed.is_sorted(), "unsorted: {context}");
                            assert_eq!(set, expected, "{context}");
                        }
                    }
                }
            }
        }
    }
}
