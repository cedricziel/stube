//! [`Engine::check_batch_as`] and [`Engine::check_removed_batch_as`]: one permission for one account on many objects (change
//! `photos-identical-once`). `list_objects` re-verifies its pages the same way. It
//! reads the tuples of all the objects at once, a few queries per level of the schema, where [`Engine::check`] walks object by object. The rewrites,
//! subjects and depth limit are the check's; permissions are unions, so no cycle cut is
//! needed.

use crate::declines::not_left;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use stube_sdk::authz::{AuthzError, MAX_BATCH, ObjectRef, Term};
use stube_sdk::{AccountId, BoxFuture, HouseholdId, HouseholdTx};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::consistency::{Snapshot, TxAuthz};
use crate::engine::{Engine, MAX_DEPTH, MAX_NODES, SubjectSet, earliest, role_relation};
use crate::schema::{CompiledSchema, HOUSEHOLD};
use crate::write::internal;

/// The objects among `$3` with an unexpired tuple of a relation in `$4` naming a subject
/// in the set.
const DIRECT: &str = concat!(
    "SELECT object_id, min(expires_at) FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp())",
    not_left!("$6"),
    " GROUP BY object_id"
);

/// [`DIRECT`], also over removed objects' tuples valid when they were removed.
const DIRECT_WITH_REMOVED: &str = concat!(
    "SELECT object_id, NULL::timestamptz FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp())",
    not_left!("$6"),
    "UNION SELECT object_id, NULL::timestamptz FROM core.authz_removed_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > removed_at)"
);

/// What the unexpired direct tupleset tuples of the objects point at.
const TUPLESET: &str = "SELECT object_id, subject_type, subject_id, expires_at \
    FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = $4 \
      AND subject_relation IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp())";

/// [`TUPLESET`], also over removed objects' tuples valid when they were removed.
const TUPLESET_WITH_REMOVED: &str = "SELECT object_id, subject_type, subject_id, NULL::timestamptz \
    FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = $4 \
      AND subject_relation IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
    UNION SELECT object_id, subject_type, subject_id, NULL::timestamptz FROM core.authz_removed_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = $4 \
      AND subject_relation IS NULL AND (expires_at IS NULL OR expires_at > removed_at)";

impl Engine {
    /// Of up to [`MAX_BATCH`] objects, in order, whether `account` holds `permission` on
    /// each as a member of the transaction's household: [`Engine::check`] for its
    /// principal, limits included. An account that is no member holds nothing.
    ///
    /// # Errors
    ///
    /// [`AuthzError::BatchTooLarge`], [`AuthzError::Undeclared`] and
    /// [`AuthzError::Internal`].
    pub async fn check_batch_as(
        &self,
        tx: &mut HouseholdTx,
        account: AccountId,
        permission: &str,
        objects: &[ObjectRef],
    ) -> Result<Vec<bool>, AuthzError> {
        self.batch_as(tx, account, permission, objects, false).await
    }

    /// [`Engine::check_batch_as`], also over the tuples removed objects held when they
    /// were removed, as [`Engine::check_removed`] reads them: whether the account held
    /// each object that is going away.
    ///
    /// # Errors
    ///
    /// As [`Engine::check_batch_as`].
    pub async fn check_removed_batch_as(
        &self,
        tx: &mut HouseholdTx,
        account: AccountId,
        permission: &str,
        objects: &[ObjectRef],
    ) -> Result<Vec<bool>, AuthzError> {
        self.batch_as(tx, account, permission, objects, true).await
    }

    /// Of up to [`MAX_BATCH`] objects of `type_name`, in order, whether `subjects` holds
    /// `permission` on each: what [`Engine::check_at`] answers, read for all at once.
    /// It shares that check's cache. An object whose walk could be cut, by a cycle, the
    /// depth limit or the node limit, is walked on its own, so a limit never grants.
    pub(crate) async fn check_page(
        &self,
        tx: &mut HouseholdTx,
        subjects: &Arc<SubjectSet>,
        permission: &str,
        type_name: &str,
        ids: &[Uuid],
        snapshot: Snapshot,
    ) -> Result<Vec<bool>, AuthzError> {
        let household = tx.household();
        // As in `check_at`: a dirty transaction stays out of the shared cache.
        let shared = self.cache.as_ref().filter(|_| !tx.state::<TxAuthz>().dirty);
        let key = |id: Uuid| {
            (
                household,
                snapshot.revision,
                Arc::clone(subjects),
                ObjectRef::new(type_name, id),
                permission.to_owned(),
            )
        };
        let mut answers: Vec<Option<bool>> = ids
            .iter()
            .map(|id| shared.and_then(|cache| cache.get(&key(*id))))
            .collect();
        let asked: Vec<Uuid> = ids
            .iter()
            .zip(&answers)
            .filter(|(_, answer)| answer.is_none())
            .map(|(id, _)| *id)
            .collect();
        // A cut subject set caches nothing and warns per object: leave it to the walk.
        if !asked.is_empty() && !subjects.truncated() {
            let mut batch = Batch {
                schema: self.schema(),
                household,
                subjects,
                with_removed: false,
                columns: subjects.columns(),
                memo: HashMap::new(),
                reach: Reach::default(),
            };
            let granted = batch
                .holding(tx, type_name.to_owned(), permission.to_owned(), asked, 0)
                .await?;
            let expires = earliest(batch.reach.expires, subjects.expires());
            let mut heights = HashMap::new();
            let node = (type_name.to_owned(), permission.to_owned());
            for (id, answer) in ids.iter().zip(&mut answers) {
                if answer.is_some() {
                    continue;
                }
                let root = (node.clone(), *id);
                if batch.reach.walk_fits(&root, &mut heights) {
                    let holds = granted.contains(id);
                    if let Some(cache) = shared {
                        cache.insert(key(*id), holds, expires, snapshot.now);
                    }
                    *answer = Some(holds);
                }
            }
        }
        let mut held = Vec::with_capacity(ids.len());
        for (id, answer) in ids.iter().zip(answers) {
            held.push(if let Some(holds) = answer {
                holds
            } else {
                let object = ObjectRef::new(type_name, *id);
                self.check_at(tx, subjects, permission, &object, snapshot)
                    .await?
            });
        }
        Ok(held)
    }

    async fn batch_as(
        &self,
        tx: &mut HouseholdTx,
        account: AccountId,
        permission: &str,
        objects: &[ObjectRef],
        with_removed: bool,
    ) -> Result<Vec<bool>, AuthzError> {
        if objects.len() > MAX_BATCH {
            return Err(AuthzError::BatchTooLarge { got: objects.len() });
        }
        let household = tx.household();
        let principal = crate::http::account_principal(tx, household, account)
            .await
            .map_err(|problem| AuthzError::Internal(format!("reading a member: {problem:?}")))?;
        if principal.membership_role().is_none() {
            return Ok(vec![false; objects.len()]);
        }
        let snapshot = self.sync(tx).await?;
        let subjects = self.subjects(tx, &principal, snapshot).await?;
        let mut types: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
        for object in objects {
            types.entry(&object.type_name).or_default().push(object.id);
        }
        let mut granted: HashMap<&str, HashSet<Uuid>> = HashMap::new();
        for (type_name, ids) in types {
            let holding = if with_removed {
                // Retained tuples have no walk to fall back on here.
                let mut batch = Batch {
                    schema: self.schema(),
                    household,
                    subjects: &subjects,
                    with_removed,
                    columns: subjects.columns(),
                    memo: HashMap::new(),
                    reach: Reach::default(),
                };
                batch
                    .holding(tx, type_name.to_owned(), permission.to_owned(), ids, 0)
                    .await?
            } else {
                let held = self
                    .check_page(tx, &subjects, permission, type_name, &ids, snapshot)
                    .await?;
                ids.into_iter()
                    .zip(held)
                    .filter_map(|(id, holds)| holds.then_some(id))
                    .collect()
            };
            granted.insert(type_name, holding);
        }
        Ok(objects
            .iter()
            .map(|object| granted[object.type_name.as_str()].contains(&object.id))
            .collect())
    }
}

/// One evaluation over many objects.
struct Batch<'s> {
    schema: &'s CompiledSchema,
    household: HouseholdId,
    subjects: &'s SubjectSet,
    /// Read removed objects' retained tuples too.
    with_removed: bool,
    columns: (Vec<String>, Vec<Uuid>, Vec<String>),
    /// Per node, each answered object with the depth it was answered at. A grant holds at
    /// any depth, a denial at that depth or deeper, where less of the limit is left.
    memo: HashMap<(String, String), HashMap<Uuid, (bool, usize)>>,
    reach: Reach,
}

/// A relation or permission on one object.
type Node = ((String, String), Uuid);

/// What the evaluation read: the steps a walk could take from each node, and the earliest
/// expiry among the tuples.
#[derive(Default)]
struct Reach {
    /// Per node, each node a walk evaluates from it, with the term that leads there.
    steps: HashMap<Node, HashSet<(usize, Node)>>,
    expires: Option<OffsetDateTime>,
}

impl Reach {
    fn step(&mut self, from: &(String, String), id: Uuid, term: usize, to: Node) {
        self.steps
            .entry((from.clone(), id))
            .or_default()
            .insert((term, to));
    }

    /// Whether no walk from `root` can be cut: no cycle, no path past [`MAX_DEPTH`], and
    /// no more than [`MAX_NODES`] evaluations.
    fn walk_fits<'r>(
        &'r self,
        root: &Node,
        heights: &mut HashMap<&'r Node, Option<usize>>,
    ) -> bool {
        let Some((root, _)) = self.steps.get_key_value(root) else {
            return true;
        };
        if self.height(root, heights, 0).is_none_or(|h| h > MAX_DEPTH) {
            return false;
        }
        // A walk memoises, so it evaluates the root and then each step once.
        let mut seen = HashSet::from([root]);
        let mut open = vec![root];
        let mut evaluations = 1;
        while let Some(node) = open.pop() {
            for (_, to) in self.steps.get(node).into_iter().flatten() {
                evaluations += 1;
                if seen.insert(to) {
                    open.push(to);
                }
            }
            if evaluations > MAX_NODES {
                return false;
            }
        }
        true
    }

    /// The longest path below `node`; `None` on a cycle or past [`MAX_DEPTH`].
    fn height<'r>(
        &'r self,
        node: &'r Node,
        heights: &mut HashMap<&'r Node, Option<usize>>,
        depth: usize,
    ) -> Option<usize> {
        if let Some(height) = heights.get(node) {
            return *height;
        }
        if depth > MAX_DEPTH {
            return None;
        }
        // Still `None` when met again below: a cycle.
        heights.insert(node, None);
        let mut height = 0;
        for (_, to) in self.steps.get(node).into_iter().flatten() {
            height = height.max(self.height(to, heights, depth + 1)? + 1);
        }
        heights.insert(node, Some(height));
        Some(height)
    }
}

impl Batch<'_> {
    /// The objects among `ids` of `type_name` holding the permission or relation `name`.
    fn holding<'a>(
        &'a mut self,
        tx: &'a mut HouseholdTx,
        type_name: String,
        name: String,
        ids: Vec<Uuid>,
        depth: usize,
    ) -> BoxFuture<'a, Result<HashSet<Uuid>, AuthzError>> {
        Box::pin(async move {
            if depth > MAX_DEPTH {
                tracing::warn!(type_name, name, "authz batch check cut at the depth limit");
                return Ok(HashSet::new());
            }
            let node = (type_name, name);
            let mut found = HashSet::new();
            let mut asked = HashSet::new();
            let known = self.memo.get(&node);
            for id in ids {
                match known.and_then(|known| known.get(&id)) {
                    Some((true, _)) => {
                        found.insert(id);
                    }
                    Some((false, at)) if *at <= depth => {}
                    _ => {
                        asked.insert(id);
                    }
                }
            }
            if asked.is_empty() {
                return Ok(found);
            }
            let granted = self.evaluate(tx, &node, &asked, depth).await?;
            let memo = self.memo.entry(node).or_default();
            for id in asked {
                memo.insert(id, (granted.contains(&id), depth));
            }
            found.extend(granted);
            Ok(found)
        })
    }

    /// [`Batch::holding`] without the memo.
    async fn evaluate(
        &mut self,
        tx: &mut HouseholdTx,
        node: &(String, String),
        ids: &HashSet<Uuid>,
        depth: usize,
    ) -> Result<HashSet<Uuid>, AuthzError> {
        let (type_name, name) = node;
        let schema = self.schema;
        let undeclared = |name: Option<&str>| AuthzError::Undeclared {
            type_name: type_name.clone(),
            name: name.map(str::to_owned),
        };
        let ty = schema.get(type_name).ok_or_else(|| undeclared(None))?;
        let mut pending = ids.clone();
        let mut granted = HashSet::new();
        if ty.is_virtual(name) {
            self.own_role(type_name, name, &mut pending, &mut granted);
            return Ok(granted);
        }
        if ty.relation(name).is_some() {
            return self.direct(tx, type_name, &[name], &pending).await;
        }
        let permission = ty.permission(name).ok_or_else(|| undeclared(Some(name)))?;
        let mut relations = Vec::new();
        let mut computed = Vec::new();
        let mut arrows = Vec::new();
        for (index, term) in permission.union.iter().enumerate() {
            match term {
                Term::Household(p) => {
                    let household = self.household.uuid();
                    let to = ((HOUSEHOLD.to_owned(), p.clone()), household);
                    for id in ids {
                        self.reach.step(node, *id, index, to.clone());
                    }
                    let holds = self
                        .holding(
                            tx,
                            HOUSEHOLD.to_owned(),
                            p.clone(),
                            vec![household],
                            depth + 1,
                        )
                        .await?;
                    if !holds.is_empty() {
                        return Ok(ids.clone());
                    }
                }
                Term::Ref(role) if ty.is_virtual(role) => {
                    self.own_role(type_name, role, &mut pending, &mut granted);
                }
                Term::Ref(r) if ty.relation(r).is_some() => relations.push(r.as_str()),
                Term::Ref(p) => computed.push((index, p)),
                Term::Arrow { tupleset, computed } => arrows.push((index, tupleset, computed)),
                // Unknown term kinds grant nothing.
                _ => {}
            }
        }
        if !relations.is_empty() {
            let direct = self.direct(tx, type_name, &relations, &pending).await?;
            settle(&mut pending, &mut granted, direct);
        }
        for (index, p) in computed {
            if pending.is_empty() {
                break;
            }
            for id in &pending {
                let to = ((type_name.clone(), p.clone()), *id);
                self.reach.step(node, *id, index, to);
            }
            let asked = pending.iter().copied().collect();
            let holds = self
                .holding(tx, type_name.clone(), p.clone(), asked, depth + 1)
                .await?;
            settle(&mut pending, &mut granted, holds);
        }
        for (index, tupleset, computed) in arrows {
            if pending.is_empty() {
                break;
            }
            let below = self
                .arrow(tx, node, (index, tupleset, computed), &pending, depth)
                .await?;
            settle(&mut pending, &mut granted, below);
        }
        Ok(granted)
    }

    /// The objects among `ids` with an object under `tupleset` holding `computed`.
    async fn arrow(
        &mut self,
        tx: &mut HouseholdTx,
        node: &(String, String),
        (index, tupleset, computed): (usize, &str, &str),
        ids: &HashSet<Uuid>,
        depth: usize,
    ) -> Result<HashSet<Uuid>, AuthzError> {
        let query = if self.with_removed {
            TUPLESET_WITH_REMOVED
        } else {
            TUPLESET
        };
        #[cfg(test)]
        crate::engine::record_tuple_read(self.household);
        let type_name = node.0.as_str();
        let rows: Vec<(Uuid, String, Uuid, Option<OffsetDateTime>)> = sqlx::query_as(query)
            .bind(self.household)
            .bind(type_name)
            .bind(ids.iter().copied().collect::<Vec<_>>())
            .bind(tupleset)
            .fetch_all(tx.conn())
            .await
            .map_err(internal)?;
        let mut parents: BTreeMap<String, HashMap<Uuid, Vec<Uuid>>> = BTreeMap::new();
        for (child, parent_type, parent, expires) in rows {
            self.reach.expires = earliest(self.reach.expires, expires);
            let to = ((parent_type.clone(), computed.to_owned()), parent);
            self.reach.step(node, child, index, to);
            parents
                .entry(parent_type)
                .or_default()
                .entry(parent)
                .or_default()
                .push(child);
        }
        let mut below = HashSet::new();
        for (parent_type, of) in parents {
            let asked = of.keys().copied().collect();
            let holds = match self
                .holding(tx, parent_type, computed.to_owned(), asked, depth + 1)
                .await
            {
                // As in the check: an undeclared name reached through a tuple denies
                // its branch only.
                Err(AuthzError::Undeclared { type_name, name }) => {
                    tracing::warn!(type_name, ?name, "authz walk reached an undeclared name");
                    HashSet::new()
                }
                other => other?,
            };
            below.extend(holds.iter().filter_map(|parent| of.get(parent)).flatten());
        }
        Ok(below)
    }

    /// A virtual household role holds on the household itself, for that role.
    fn own_role(
        &self,
        type_name: &str,
        role: &str,
        pending: &mut HashSet<Uuid>,
        granted: &mut HashSet<Uuid>,
    ) {
        if type_name == HOUSEHOLD && self.subjects.role().map(role_relation) == Some(role) {
            let own = HashSet::from([self.household.uuid()]);
            let holds = pending.intersection(&own).copied().collect();
            settle(pending, granted, holds);
        }
    }

    async fn direct(
        &mut self,
        tx: &mut HouseholdTx,
        type_name: &str,
        relations: &[&str],
        ids: &HashSet<Uuid>,
    ) -> Result<HashSet<Uuid>, AuthzError> {
        let (types, subjects, subject_relations) = &self.columns;
        if types.is_empty() || ids.is_empty() {
            return Ok(HashSet::new());
        }
        let ids: Vec<Uuid> = ids.iter().copied().collect();
        let query = if self.with_removed {
            DIRECT_WITH_REMOVED
        } else {
            DIRECT
        };
        #[cfg(test)]
        crate::engine::record_tuple_read(self.household);
        let rows: Vec<(Uuid, Option<OffsetDateTime>)> = sqlx::query_as(query)
            .bind(self.household)
            .bind(type_name)
            .bind(ids)
            .bind(relations)
            .bind(types)
            .bind(subjects)
            .bind(subject_relations)
            .bind(self.subjects.barred(self.schema, type_name))
            .fetch_all(tx.conn())
            .await
            .map_err(internal)?;
        Ok(rows
            .into_iter()
            .map(|(id, expires)| {
                self.reach.expires = earliest(self.reach.expires, expires);
                id
            })
            .collect())
    }
}

/// Moves `holds` from the undecided to the granted.
fn settle(pending: &mut HashSet<Uuid>, granted: &mut HashSet<Uuid>, holds: HashSet<Uuid>) {
    for id in holds {
        pending.remove(&id);
        granted.insert(id);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{AccountId, HouseholdTx, Principal};
    use uuid::Uuid;

    use crate::engine::Engine;
    use crate::test_support::{Fixture, test_schema, user};

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn note() -> ObjectRef {
        ObjectRef::new("files/note", Uuid::now_v7())
    }

    fn account(p: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", p.account_id().unwrap().uuid())
    }

    fn subject(o: &ObjectRef) -> SubjectRef {
        SubjectRef::new(o.type_name.clone(), o.id)
    }

    fn id(p: &Principal) -> AccountId {
        p.account_id().unwrap()
    }

    /// The answers for a principal, of an engine that has to read them.
    async fn uncached(
        tx: &mut HouseholdTx,
        who: &Principal,
        permission: &str,
        objects: &[ObjectRef],
    ) -> Vec<bool> {
        Engine::without_cache(Arc::new(test_schema()))
            .check_batch(tx, who, permission, objects)
            .await
            .unwrap()
    }

    /// Every rewrite of the test schema, asked for each member and permission, must answer
    /// as the check does one object at a time.
    #[tokio::test]
    async fn answers_as_check_does_object_by_object() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let member = fx.member(h, "member").await;
        let guest = fx.member(h, "guest").await;
        let other = fx.member(h, "member").await;
        let group = ObjectRef::new("core/group", Uuid::now_v7());
        let group_members = SubjectRef::new("core/group", group.id).with_relation("member");

        let [
            root,
            child,
            leaf,
            by_group,
            audience,
            private,
            cycle_a,
            cycle_b,
        ] = std::array::from_fn(|_| folder());
        let [in_leaf, in_private, commented, orphan, in_cycle] = std::array::from_fn(|_| note());
        let mut keys = vec![
            TupleKey::new(root.clone(), "viewer", account(&member)),
            TupleKey::new(child.clone(), "parent", subject(&root)),
            TupleKey::new(leaf.clone(), "parent", subject(&child)),
            TupleKey::new(in_leaf.clone(), "folder", subject(&leaf)),
            TupleKey::new(group.clone(), "member", account(&guest)),
            TupleKey::new(by_group.clone(), "editor", group_members),
            TupleKey::new(
                audience.clone(),
                "viewer",
                SubjectRef::new("core/household", h.uuid()).with_relation("edit"),
            ),
            TupleKey::new(private.clone(), "owner", account(&other)),
            TupleKey::new(in_private.clone(), "folder", subject(&private)),
            TupleKey::new(commented.clone(), "commenter", account(&member)),
            TupleKey::new(cycle_a.clone(), "parent", subject(&cycle_b)),
            TupleKey::new(cycle_b.clone(), "parent", subject(&cycle_a)),
            TupleKey::new(in_cycle.clone(), "folder", subject(&cycle_a)),
        ];
        keys.push(TupleKey::new(child.clone(), "owner", account(&other)));
        let writes: Vec<TupleWrite> = keys.into_iter().map(TupleWrite::permanent).collect();
        let mut tx = fx.tx(h).await;
        crate::write::write(&mut tx, &test_schema(), &user(h, "admin"), &writes, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        // Another household's folder, shared there with the same account.
        let elsewhere = folder();
        let away = fx.household("B").await;
        let mut tx = fx.tx(away).await;
        let shared = [TupleWrite::permanent(TupleKey::new(
            elsewhere.clone(),
            "viewer",
            account(&member),
        ))];
        crate::write::write(&mut tx, &test_schema(), &user(away, "admin"), &shared, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let engine = Engine::new(Arc::new(test_schema()));
        // `folder()` and `note()` at the end name nothing.
        let folders = vec![
            root,
            child,
            leaf,
            by_group,
            audience,
            private,
            cycle_a,
            cycle_b,
            elsewhere,
            folder(),
        ];
        let notes = vec![in_leaf, in_private, commented, orphan, in_cycle, note()];
        let mut granted = 0;
        for who in [&admin, &member, &guest, &other] {
            for (objects, permissions) in [
                (&folders, &["view", "edit", "delete", "share"][..]),
                (&notes, &["view", "comment", "manage"][..]),
            ] {
                for permission in permissions {
                    let mut tx = fx.tx(h).await;
                    let mut one_by_one = Vec::new();
                    for object in objects {
                        one_by_one.push(
                            engine
                                .check(&mut tx, who, permission, object)
                                .await
                                .unwrap(),
                        );
                    }
                    let batch = engine
                        .check_batch_as(&mut tx, id(who), permission, objects)
                        .await
                        .unwrap();
                    assert_eq!(batch, one_by_one, "{permission}");
                    let of_principal = uncached(&mut tx, who, permission, objects).await;
                    assert_eq!(of_principal, one_by_one, "{permission}");
                    granted += batch.iter().filter(|granted| **granted).count();
                }
            }
        }
        assert!(granted > 20, "the graph grants something: {granted}");
    }

    /// How often the transaction looked into the tuples.
    async fn scans(tx: &mut HouseholdTx) -> i64 {
        sqlx::query_scalar(
            "SELECT seq_scan + coalesce(idx_scan, 0) FROM pg_stat_xact_user_tables \
             WHERE schemaname = 'core' AND relname = 'authz_tuples'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn a_batch_of_a_principal_reads_all_objects_at_once() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let (shared, private) = (folder(), folder());
        let notes: Vec<ObjectRef> = (0..500).map(|_| note()).collect();
        let mut keys = vec![TupleKey::new(shared.clone(), "viewer", account(&member))];
        keys.extend(notes.iter().enumerate().map(|(n, note)| {
            let parent = if n % 5 == 0 { &shared } else { &private };
            TupleKey::new(note.clone(), "folder", subject(parent))
        }));
        let writes: Vec<TupleWrite> = keys.into_iter().map(TupleWrite::permanent).collect();
        let mut tx = fx.tx(h).await;
        for writes in writes.chunks(100) {
            crate::write::write(&mut tx, &test_schema(), &user(h, "admin"), writes, &[])
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        // Folders between the notes: the answers keep the order asked for.
        let mut objects = notes;
        objects.insert(3, shared);
        objects.insert(7, private);
        let engine = Engine::without_cache(Arc::new(test_schema()));
        let mut tx = fx.tx(h).await;
        let before = scans(&mut tx).await;

        let granted = engine
            .check_batch(&mut tx, &member, "view", &objects)
            .await
            .unwrap();

        let scans = scans(&mut tx).await - before;
        assert!(scans < 100, "{scans} looks into the tuples");
        let mut one_by_one = Vec::new();
        for object in &objects {
            one_by_one.push(
                engine
                    .check(&mut tx, &member, "view", object)
                    .await
                    .unwrap(),
            );
        }
        assert_eq!(granted, one_by_one);
        assert_eq!(granted.iter().filter(|granted| **granted).count(), 101);
    }

    #[tokio::test]
    async fn a_member_who_lost_access_loses_it_in_both() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let (shared, inside) = (folder(), note());
        let grant = TupleKey::new(shared.clone(), "viewer", account(&member));
        let writes: Vec<TupleWrite> = [
            grant.clone(),
            TupleKey::new(inside.clone(), "folder", subject(&shared)),
        ]
        .into_iter()
        .map(TupleWrite::permanent)
        .collect();
        let admin = user(h, "admin");
        let mut tx = fx.tx(h).await;
        crate::write::write(&mut tx, &test_schema(), &admin, &writes, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let engine = Engine::new(Arc::new(test_schema()));
        let objects = [inside.clone()];

        for expected in [true, false] {
            let mut tx = fx.tx(h).await;
            let one = engine.check(&mut tx, &member, "view", &inside).await;
            let batch = engine
                .check_batch_as(&mut tx, id(&member), "view", &objects)
                .await;
            assert_eq!(one.unwrap(), expected);
            assert_eq!(batch.unwrap(), [expected]);
            if expected {
                engine
                    .write(&mut tx, &admin, &[], std::slice::from_ref(&grant))
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
        }
    }

    #[tokio::test]
    async fn a_removed_object_answers_as_check_removed_does() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let (shared, inside, unshared) = (folder(), note(), folder());
        let admin = user(h, "admin");
        let revoked = TupleKey::new(unshared.clone(), "viewer", account(&member));
        let writes: Vec<TupleWrite> = [
            TupleKey::new(shared.clone(), "viewer", account(&member)),
            TupleKey::new(inside.clone(), "folder", subject(&shared)),
            revoked.clone(),
        ]
        .into_iter()
        .map(TupleWrite::permanent)
        .collect();
        let engine = Engine::new(Arc::new(test_schema()));
        let mut tx = fx.tx(h).await;
        engine.write(&mut tx, &admin, &writes, &[]).await.unwrap();
        engine
            .write(&mut tx, &admin, &[], &[revoked])
            .await
            .unwrap();
        for object in [&inside, &shared, &unshared] {
            engine.remove_object(&mut tx, &admin, object).await.unwrap();
        }
        let objects = [inside, unshared];

        let one = engine
            .check_removed(&mut tx, &member, "view", &objects)
            .await
            .unwrap();
        let batch = engine
            .check_removed_batch_as(&mut tx, id(&member), "view", &objects)
            .await
            .unwrap();
        let live = engine
            .check_batch_as(&mut tx, id(&member), "view", &objects)
            .await
            .unwrap();

        assert_eq!(one, [true, false]);
        assert_eq!(batch, one);
        assert_eq!(live, [false, false]);
    }

    #[tokio::test]
    async fn an_account_outside_the_household_holds_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let stranger = user(h, "member");
        let shared = folder();
        let writes = [TupleWrite::permanent(TupleKey::new(
            shared.clone(),
            "viewer",
            account(&stranger),
        ))];
        let mut tx = fx.tx(h).await;
        crate::write::write(&mut tx, &test_schema(), &user(h, "admin"), &writes, &[])
            .await
            .unwrap();

        let answers = Engine::new(Arc::new(test_schema()))
            .check_batch_as(&mut tx, id(&stranger), "view", &[shared])
            .await
            .unwrap();

        assert_eq!(answers, [false]);
    }
}
