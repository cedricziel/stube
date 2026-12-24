//! [`Engine::check_batch_as`] and [`Engine::check_removed_batch_as`]: one permission for one account on many objects (change
//! `photos-identical-once`). It reads the tuples of all the objects at once, a few queries
//! per level of the schema, where [`Engine::check`] walks object by object. The rewrites,
//! subjects and depth limit are the check's; permissions are unions, so no cycle cut is
//! needed.

use std::collections::{BTreeMap, HashMap, HashSet};

use stube_sdk::authz::{AuthzError, MAX_BATCH, ObjectRef, Term};
use stube_sdk::{AccountId, BoxFuture, HouseholdId, HouseholdTx};
use uuid::Uuid;

use crate::engine::{Engine, MAX_DEPTH, SubjectSet, role_relation};
use crate::schema::{CompiledSchema, HOUSEHOLD};
use crate::write::internal;

/// The objects among `$3` with an unexpired tuple of a relation in `$4` naming a subject
/// in the set.
const DIRECT: &str = "SELECT DISTINCT object_id FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp())";

/// [`DIRECT`], also over removed objects' tuples valid when they were removed.
const DIRECT_WITH_REMOVED: &str = "SELECT object_id FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
    UNION SELECT object_id FROM core.authz_removed_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = ANY($4) \
      AND NOT (subject_type = 'core/account' AND relation = ANY($8)) \
      AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
          (SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[])) \
      AND (expires_at IS NULL OR expires_at > removed_at)";

/// What the unexpired direct tupleset tuples of the objects point at.
const TUPLESET: &str = "SELECT object_id, subject_type, subject_id FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = $4 \
      AND subject_relation IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp())";

/// [`TUPLESET`], also over removed objects' tuples valid when they were removed.
const TUPLESET_WITH_REMOVED: &str = "SELECT object_id, subject_type, subject_id \
    FROM core.authz_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = $4 \
      AND subject_relation IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
    UNION SELECT object_id, subject_type, subject_id FROM core.authz_removed_tuples \
    WHERE household_id = $1 AND object_type = $2 AND object_id = ANY($3) AND relation = $4 \
      AND subject_relation IS NULL AND (expires_at IS NULL OR expires_at > removed_at)";

impl Engine {
    /// Of up to [`MAX_BATCH`] objects, in order, whether `account` holds `permission` on
    /// each as a member of the transaction's household: [`Engine::check`] for its
    /// principal. An account that is no member holds nothing.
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
        let mut batch = Batch {
            schema: self.schema(),
            household,
            subjects: &subjects,
            with_removed,
            columns: subjects.columns(),
            memo: HashMap::new(),
        };
        let mut types: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
        for object in objects {
            types.entry(&object.type_name).or_default().push(object.id);
        }
        let mut granted = HashMap::new();
        for (type_name, ids) in types {
            let holding = batch
                .holding(tx, type_name.to_owned(), permission.to_owned(), ids, 0)
                .await?;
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
        (type_name, name): &(String, String),
        ids: &HashSet<Uuid>,
        depth: usize,
    ) -> Result<HashSet<Uuid>, AuthzError> {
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
        for term in &permission.union {
            match term {
                Term::Household(p) => {
                    let household = self.household.uuid();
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
                Term::Ref(p) => computed.push(p),
                Term::Arrow { tupleset, computed } => arrows.push((tupleset, computed)),
                // Unknown term kinds grant nothing.
                _ => {}
            }
        }
        if !relations.is_empty() {
            let direct = self.direct(tx, type_name, &relations, &pending).await?;
            settle(&mut pending, &mut granted, direct);
        }
        for p in computed {
            if pending.is_empty() {
                break;
            }
            let asked = pending.iter().copied().collect();
            let holds = self
                .holding(tx, type_name.clone(), p.clone(), asked, depth + 1)
                .await?;
            settle(&mut pending, &mut granted, holds);
        }
        for (tupleset, computed) in arrows {
            if pending.is_empty() {
                break;
            }
            let below = self
                .arrow(tx, type_name, tupleset, computed, &pending, depth)
                .await?;
            settle(&mut pending, &mut granted, below);
        }
        Ok(granted)
    }

    /// The objects among `ids` with an object under `tupleset` holding `computed`.
    async fn arrow(
        &mut self,
        tx: &mut HouseholdTx,
        type_name: &str,
        tupleset: &str,
        computed: &str,
        ids: &HashSet<Uuid>,
        depth: usize,
    ) -> Result<HashSet<Uuid>, AuthzError> {
        let query = if self.with_removed {
            TUPLESET_WITH_REMOVED
        } else {
            TUPLESET
        };
        let rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(query)
            .bind(self.household)
            .bind(type_name)
            .bind(ids.iter().copied().collect::<Vec<_>>())
            .bind(tupleset)
            .fetch_all(tx.conn())
            .await
            .map_err(internal)?;
        let mut parents: BTreeMap<String, HashMap<Uuid, Vec<Uuid>>> = BTreeMap::new();
        for (child, parent_type, parent) in rows {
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
        &self,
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
        let rows: Vec<Uuid> = sqlx::query_scalar(query)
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
        Ok(rows.into_iter().collect())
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
    use stube_sdk::{AccountId, Principal};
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
                    granted += batch.iter().filter(|granted| **granted).count();
                }
            }
        }
        assert!(granted > 20, "the graph grants something: {granted}");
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
