//! Tuple writes (design D4): validated against the compiled schema, applied in the
//! caller's household transaction, audited only for real changes, and moving the
//! type revisions and the ACL epoch they affect.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use stube_sdk::authz::{AuthzError, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite};
use stube_sdk::problem::FieldError;
use stube_sdk::scope::{Actor, TxScope};
use stube_sdk::{HouseholdId, HouseholdTx, Principal, PrincipalKind};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::schema::{CompiledSchema, HOUSEHOLD};

/// Who made a change, as recorded in the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuditActor {
    pub(crate) actor_type: &'static str,
    pub(crate) actor_id: Option<Uuid>,
    pub(crate) client_id: Option<String>,
}

impl AuditActor {
    /// The account behind the change, recorded as the tuple's `created_by`; links
    /// and the system create tuples without one.
    fn account_id(&self) -> Option<Uuid> {
        (self.actor_type == "account")
            .then_some(self.actor_id)
            .flatten()
    }

    pub(crate) fn of(principal: &Principal) -> Self {
        let (actor_type, actor_id) = match principal.kind() {
            PrincipalKind::Link => ("link", principal.link_id().map(stube_sdk::GlobalId::uuid)),
            _ => ("account", principal.account_id().map(|a| a.uuid())),
        };
        Self {
            actor_type,
            actor_id,
            client_id: principal.client_id().map(|c| c.as_str().to_owned()),
        }
    }

    /// The module behind a scoped write or removal (files design D24): no account, the
    /// client names the module.
    pub(crate) fn system(module: &str) -> Self {
        Self {
            actor_type: "system",
            actor_id: None,
            client_id: Some(format!("module:{module}")),
        }
    }
}

/// One audited change.
pub(crate) struct AuditEntry<'a> {
    pub(crate) action: &'static str,
    pub(crate) key: &'a TupleKey,
    pub(crate) expires_at: Option<OffsetDateTime>,
}

/// Appends an audit entry in the transaction.
pub(crate) async fn audit(
    conn: &mut PgConnection,
    household: HouseholdId,
    actor: &AuditActor,
    entry: &AuditEntry<'_>,
) -> Result<(), AuthzError> {
    let key = entry.key;
    sqlx::query(
        "INSERT INTO core.authz_audit (id, household_id, actor_type, actor_id, client_id, \
           action, object_type, object_id, relation, subject_type, subject_id, \
           subject_relation, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(actor.actor_type)
    .bind(actor.actor_id)
    .bind(actor.client_id.as_deref())
    .bind(entry.action)
    .bind(&key.object.type_name)
    .bind(key.object.id)
    .bind(&key.relation)
    .bind(&key.subject.type_name)
    .bind(key.subject.id)
    .bind(key.subject.relation.as_deref())
    .bind(entry.expires_at)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

#[expect(clippy::needless_pass_by_value, reason = "used as `map_err(internal)`")]
pub(crate) fn internal(error: sqlx::Error) -> AuthzError {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "authz store failure");
    AuthzError::Internal(error.to_string())
}

/// Checks one tuple against the schema and the transaction's household.
fn validate(
    schema: &CompiledSchema,
    household: HouseholdId,
    key: &TupleKey,
    pointer: &str,
) -> Result<(), FieldError> {
    let invalid = |detail: String| FieldError::new(pointer, detail);
    let Some(ty) = schema.get(&key.object.type_name) else {
        return Err(invalid(format!(
            "object type `{}` is not declared",
            key.object.type_name
        )));
    };
    if !ty.is_writable(&key.relation) {
        let what = if ty.permission(&key.relation).is_some() {
            "is a permission, not a relation"
        } else if ty.is_virtual(&key.relation) {
            "is a household role, read from memberships"
        } else {
            "is not declared"
        };
        return Err(invalid(format!("`{}#{}` {what}", ty.name(), key.relation)));
    }
    let subject = match &key.subject.relation {
        Some(relation) => SubjectType::userset(key.subject.type_name.clone(), relation.clone()),
        None => SubjectType::type_(key.subject.type_name.clone()),
    };
    let accepted = ty
        .relation(&key.relation)
        .is_some_and(|r| r.allowed.contains(&subject));
    if !accepted {
        return Err(invalid(format!(
            "`{}#{}` does not accept subjects of type `{subject}`",
            ty.name(),
            key.relation
        )));
    }
    if names_foreign_household(household, key) {
        return Err(invalid("the tuple names another household".to_owned()));
    }
    Ok(())
}

/// Checks the actor (when a principal acts) and every tuple before anything changes,
/// and returns the removals that are not re-added in the same write. A `None`
/// `principal` is a scoped write or removal from a job or event, already checked
/// against its module and household (D24).
fn validate_write<'a>(
    schema: &CompiledSchema,
    household: HouseholdId,
    principal: Option<&Principal>,
    add: &[TupleWrite],
    remove: &'a [TupleKey],
) -> Result<Vec<&'a TupleKey>, AuthzError> {
    if let Some(actor) = principal {
        check_actor(actor, household)?;
    }
    let now = OffsetDateTime::now_utc();
    let mut errors = Vec::new();
    for (i, w) in add.iter().enumerate() {
        let pointer = format!("/add/{i}");
        if let Err(error) = validate(schema, household, &w.key, &pointer) {
            errors.push(error);
        } else if w.expires_at.is_some_and(|at| at <= now) {
            errors.push(FieldError::new(
                format!("{pointer}/expires_at"),
                "the expiry is in the past",
            ));
        } else if principal.is_some_and(|actor| {
            actor.kind() == PrincipalKind::Link && is_share_role(schema, &w.key)
        }) {
            // Share links never share further (D9); modules still write structural
            // tuples, such as `parent`, for objects a link editor creates.
            return Err(AuthzError::Forbidden);
        }
    }
    // Removals only need to stay in the household: a tuple stored under an older
    // schema must remain removable.
    for (i, key) in remove.iter().enumerate() {
        if names_foreign_household(household, key) {
            errors.push(FieldError::new(
                format!("/remove/{i}"),
                "the tuple names another household",
            ));
        }
    }
    if !errors.is_empty() {
        return Err(AuthzError::Invalid(errors));
    }
    // A key both removed and added ends up added: only the upsert runs, so an
    // unchanged tuple is neither audited nor moves any epoch.
    let added: BTreeSet<&TupleKey> = add.iter().map(|w| &w.key).collect();
    Ok(remove.iter().filter(|k| !added.contains(k)).collect())
}

/// Whether `key` names a `core/household` other than `household`.
fn names_foreign_household(household: HouseholdId, key: &TupleKey) -> bool {
    let foreign = |type_name: &str, id: Uuid| type_name == HOUSEHOLD && id != household.uuid();
    foreign(&key.object.type_name, key.object.id) || foreign(&key.subject.type_name, key.subject.id)
}

/// Whether `key` is a share of its object (its relation is a declared share role).
fn is_share_role(schema: &CompiledSchema, key: &TupleKey) -> bool {
    schema.get(&key.object.type_name).is_some_and(|ty| {
        ty.def()
            .share_roles
            .iter()
            .any(|role| role.relation == key.relation)
    })
}

/// Refuses principals that may not write in `household`: none bound to no household
/// (D9), to another household, or claiming no account without being a link.
pub(crate) fn check_actor(actor: &Principal, household: HouseholdId) -> Result<(), AuthzError> {
    match actor.household_id() {
        None => Err(AuthzError::HouseholdRequired),
        Some(h) if h != household => Err(AuthzError::Invalid(vec![FieldError::new(
            "",
            "the principal belongs to another household",
        )])),
        Some(_) if actor.kind() != PrincipalKind::Link && actor.account_id().is_none() => {
            Err(AuthzError::Forbidden)
        }
        Some(_) => Ok(()),
    }
}

/// What a write changed, for the caches and epochs.
#[derive(Debug, Default)]
pub struct Changed {
    /// `(object type, relation)` of every tuple inserted, updated or deleted.
    pub relations: BTreeSet<(String, String)>,
}

/// Validates every tuple first, then applies the removals and additions and audits
/// each real change. Any error leaves the transaction to be rolled back.
///
/// # Errors
///
/// [`AuthzError::Invalid`] for any tuple the schema or household refuses (nothing is
/// written); [`AuthzError::Internal`] when the database fails.
pub async fn write(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &Principal,
    add: &[TupleWrite],
    remove: &[TupleKey],
) -> Result<Changed, AuthzError> {
    let household = tx.household();
    let remove = validate_write(schema, household, Some(actor), add, remove)?;
    write_validated(tx, schema, &AuditActor::of(actor), &remove, add).await
}

/// [`write()`] for a job or event scope of the transaction's household (files design
/// D24): every written or removed tuple's object must belong to `module`, and the audit
/// rows say `system` with client `module:<id>`. Nothing is written otherwise.
///
/// # Errors
///
/// [`AuthzError::Forbidden`] for a request scope, another household's scope or a
/// foreign object type; otherwise as [`write()`].
pub async fn write_scoped(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    module: &str,
    scope: &TxScope,
    add: &[TupleWrite],
    remove: &[TupleKey],
) -> Result<Changed, AuthzError> {
    let household = tx.household();
    check_scope(scope, household)?;
    if !add
        .iter()
        .all(|write| is_own_type(module, &write.key.object.type_name))
        || !remove
            .iter()
            .all(|key| is_own_type(module, &key.object.type_name))
    {
        return Err(AuthzError::Forbidden);
    }
    let remove = validate_write(schema, household, None, add, remove)?;
    write_validated(tx, schema, &AuditActor::system(module), &remove, add).await
}

/// Applies removals and additions already validated, auditing each real change.
async fn write_validated(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &AuditActor,
    remove: &[&TupleKey],
    add: &[TupleWrite],
) -> Result<Changed, AuthzError> {
    let household = tx.household();
    lock_household(tx.conn(), household).await?;
    let mut changed = Changed::default();
    for key in remove {
        let removed: Option<Option<OffsetDateTime>> = sqlx::query_scalar(
            "DELETE FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
                AND relation = $4 AND subject_type = $5 AND subject_id = $6 \
                AND subject_relation IS NOT DISTINCT FROM $7 \
             RETURNING expires_at",
        )
        .bind(household)
        .bind(&key.object.type_name)
        .bind(key.object.id)
        .bind(&key.relation)
        .bind(&key.subject.type_name)
        .bind(key.subject.id)
        .bind(key.subject.relation.as_deref())
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        forget_held(tx.conn(), household, key).await?;
        if let Some(expires_at) = removed {
            let entry = AuditEntry {
                action: "tuple.removed",
                key,
                expires_at,
            };
            audit(tx.conn(), household, actor, &entry).await?;
            changed.note(key);
        }
    }
    for write in add {
        let key = &write.key;
        let upserted: Option<bool> = sqlx::query_scalar(
            "INSERT INTO core.authz_tuples AS t (id, household_id, object_type, object_id, \
               relation, subject_type, subject_id, subject_relation, expires_at, created_by, \
               created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, clock_timestamp()) \
             ON CONFLICT ON CONSTRAINT authz_tuples_key DO UPDATE \
               SET expires_at = EXCLUDED.expires_at \
               WHERE t.expires_at IS DISTINCT FROM EXCLUDED.expires_at \
             RETURNING (xmax = 0)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(&key.object.type_name)
        .bind(key.object.id)
        .bind(&key.relation)
        .bind(&key.subject.type_name)
        .bind(key.subject.id)
        .bind(key.subject.relation.as_deref())
        .bind(write.expires_at)
        .bind(actor.account_id())
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        if let Some(inserted) = upserted {
            let entry = AuditEntry {
                action: if inserted {
                    "tuple.added"
                } else {
                    "tuple.updated"
                },
                key,
                expires_at: write.expires_at,
            };
            audit(tx.conn(), household, actor, &entry).await?;
            changed.note(key);
        }
    }
    bump(tx.conn(), schema, household, &changed).await?;
    Ok(changed)
}

/// Refuses a scope that is not a job or event of `household`; a request scope keeps
/// using the principal methods.
fn check_scope(scope: &TxScope, household: HouseholdId) -> Result<(), AuthzError> {
    match scope.actor() {
        Actor::Job(_) | Actor::Event(_) if scope.household() == household => Ok(()),
        _ => Err(AuthzError::Forbidden),
    }
}

/// Whether `object_type` is one of `module`'s own types, `<module>/<type>`.
fn is_own_type(module: &str, object_type: &str) -> bool {
    object_type
        .split_once('/')
        .is_some_and(|(owner, _)| owner == module)
}

/// Removes every tuple naming `object` as object or subject, auditing each, and moves
/// the ACL epoch (D11, D16). Call it in the transaction that deletes the object. The
/// tuples move to `core.authz_removed_tuples`, which only `check_removed` reads, for
/// the 30-day change-log window.
///
/// # Errors
///
/// [`AuthzError::Invalid`] when the object's type is not declared or names another
/// household; [`AuthzError::Internal`] when the database fails.
pub async fn remove_object(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &Principal,
    object: &ObjectRef,
) -> Result<Changed, AuthzError> {
    check_actor(actor, tx.household())?;
    remove_object_as(tx, schema, &AuditActor::of(actor), object).await
}

/// [`remove_object`] for a job or event scope of the transaction's household (files
/// design D24), whose `object` must belong to `module`. The audit rows say `system`
/// with client `module:<id>`.
///
/// # Errors
///
/// [`AuthzError::Forbidden`] for a request scope, another household's scope or a
/// foreign object type; otherwise as [`remove_object`].
pub async fn remove_object_scoped(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    module: &str,
    scope: &TxScope,
    object: &ObjectRef,
) -> Result<Changed, AuthzError> {
    check_scope(scope, tx.household())?;
    if !is_own_type(module, &object.type_name) {
        return Err(AuthzError::Forbidden);
    }
    remove_object_as(tx, schema, &AuditActor::system(module), object).await
}

async fn remove_object_as(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &AuditActor,
    object: &ObjectRef,
) -> Result<Changed, AuthzError> {
    let household = tx.household();
    let invalid = |detail: &str| AuthzError::Invalid(vec![FieldError::new("/object", detail)]);
    if schema.get(&object.type_name).is_none() {
        return Err(invalid("the object type is not declared"));
    }
    if object.type_name == HOUSEHOLD {
        return Err(invalid("a household is not removed through authz"));
    }
    lock_household(tx.conn(), household).await?;
    // A link to the object stops working with it (D13).
    sqlx::query(
        "UPDATE core.share_links SET revoked_at = now() \
          WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
            AND revoked_at IS NULL",
    )
    .bind(household)
    .bind(&object.type_name)
    .bind(object.id)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    sqlx::query(
        "DELETE FROM core.authz_held_tuples \
          WHERE household_id = $1 AND object_type = $2 AND object_id = $3",
    )
    .bind(household)
    .bind(&object.type_name)
    .bind(object.id)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    let removed: Vec<TupleRow> = sqlx::query_as(
        "WITH removed AS ( \
           DELETE FROM core.authz_tuples \
            WHERE household_id = $1 \
              AND ((object_type = $2 AND object_id = $3) \
                OR (subject_type = $2 AND subject_id = $3)) \
           RETURNING *), \
         retained AS ( \
           INSERT INTO core.authz_removed_tuples (id, household_id, object_type, object_id, \
             relation, subject_type, subject_id, subject_relation, expires_at, created_at, \
             created_by, removed_at) \
           SELECT id, household_id, object_type, object_id, relation, subject_type, \
                  subject_id, subject_relation, expires_at, created_at, created_by, \
                  clock_timestamp() \
             FROM removed WHERE object_type = $2 AND object_id = $3) \
         SELECT object_type, object_id, relation, subject_type, subject_id, \
                subject_relation, expires_at FROM removed",
    )
    .bind(household)
    .bind(&object.type_name)
    .bind(object.id)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    let mut changed = Changed::default();
    let keys: Vec<(TupleKey, Option<OffsetDateTime>)> = removed
        .iter()
        .map(|row| (row.key(), row.expires_at))
        .collect();
    for (key, _) in &keys {
        changed.note(key);
    }
    audit_removed(tx.conn(), household, actor, &keys).await?;
    bump(tx.conn(), schema, household, &changed).await?;
    // Removing an object changes what exists, so sync states reset even without
    // tuples (D16); `bump` moved the epoch already when a visibility tuple went.
    let visible = changed
        .relations
        .iter()
        .any(|(t, r)| schema.affects_visibility(t, r));
    if !visible {
        bump_epoch(tx.conn(), household).await?;
    }
    Ok(changed)
}

/// One batch of a module's purge (D17), of rows written at or before `before`: removes up
/// to `limit` tuples that name a type of `module` as object or subject, auditing each and
/// moving the ACL epoch, revokes up to `limit` links to the module's objects and drops up
/// to `limit` retained tuples of its removed objects. Returns how many rows it changed;
/// zero means none are left.
///
/// Inserts set `created_at` and `removed_at` to `clock_timestamp()`: the columns' `now()`
/// default is the start of the writing transaction, which can precede the purge.
pub(crate) async fn purge_module(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    module: &str,
    before: OffsetDateTime,
    limit: i64,
) -> Result<u64, AuthzError> {
    let household = tx.household();
    lock_household(tx.conn(), household).await?;
    let links = sqlx::query(
        "UPDATE core.share_links SET revoked_at = now() WHERE id IN ( \
           SELECT id FROM core.share_links \
            WHERE household_id = $1 AND starts_with(object_type, $2 || '/') \
              AND created_at <= $3 AND revoked_at IS NULL \
            LIMIT $4)",
    )
    .bind(household)
    .bind(module)
    .bind(before)
    .bind(limit)
    .execute(tx.conn())
    .await
    .map_err(internal)?
    .rows_affected();
    let retained = sqlx::query(
        "DELETE FROM core.authz_removed_tuples WHERE id IN ( \
           SELECT id FROM core.authz_removed_tuples \
            WHERE household_id = $1 AND removed_at <= $3 \
              AND (starts_with(object_type, $2 || '/') OR starts_with(subject_type, $2 || '/')) \
            LIMIT $4)",
    )
    .bind(household)
    .bind(module)
    .bind(before)
    .bind(limit)
    .execute(tx.conn())
    .await
    .map_err(internal)?
    .rows_affected();
    let held = sqlx::query(
        "DELETE FROM core.authz_held_tuples WHERE id IN ( \
           SELECT id FROM core.authz_held_tuples \
            WHERE household_id = $1 AND created_at <= $3 \
              AND starts_with(object_type, $2 || '/') \
            LIMIT $4)",
    )
    .bind(household)
    .bind(module)
    .bind(before)
    .bind(limit)
    .execute(tx.conn())
    .await
    .map_err(internal)?
    .rows_affected();
    let removed: Vec<TupleRow> = sqlx::query_as(
        "DELETE FROM core.authz_tuples WHERE id IN ( \
           SELECT id FROM core.authz_tuples \
            WHERE household_id = $1 AND created_at <= $3 \
              AND (starts_with(object_type, $2 || '/') OR starts_with(subject_type, $2 || '/')) \
            LIMIT $4) \
         RETURNING object_type, object_id, relation, subject_type, subject_id, \
                   subject_relation, expires_at",
    )
    .bind(household)
    .bind(module)
    .bind(before)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    if removed.is_empty() {
        return Ok(links + retained + held);
    }
    let mut changed = Changed::default();
    let keys: Vec<(TupleKey, Option<OffsetDateTime>)> = removed
        .iter()
        .map(|row| (row.key(), row.expires_at))
        .collect();
    for (key, _) in &keys {
        changed.note(key);
    }
    audit_removed(tx.conn(), household, &AuditActor::system(module), &keys).await?;
    bump(tx.conn(), schema, household, &changed).await?;
    // The module's types may be undeclared here, so their visibility is unknown.
    bump_epoch(tx.conn(), household).await?;
    Ok(links + retained + held + keys.len() as u64)
}

/// Drops `key` from what is held aside for an account that left the household.
async fn forget_held(
    conn: &mut PgConnection,
    household: HouseholdId,
    key: &TupleKey,
) -> Result<(), AuthzError> {
    if key.relation != "owner" || key.subject.relation.is_some() {
        return Ok(());
    }
    sqlx::query(
        "DELETE FROM core.authz_held_tuples \
          WHERE household_id = $1 AND object_type = $2 AND object_id = $3 AND subject_id = $4",
    )
    .bind(household)
    .bind(&key.object.type_name)
    .bind(key.object.id)
    .bind(key.subject.id)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

/// A stored tuple as `DELETE … RETURNING` yields it.
#[derive(sqlx::FromRow)]
struct TupleRow {
    object_type: String,
    object_id: Uuid,
    relation: String,
    subject_type: String,
    subject_id: Uuid,
    subject_relation: Option<String>,
    expires_at: Option<OffsetDateTime>,
}

impl TupleRow {
    fn key(&self) -> TupleKey {
        let mut subject = SubjectRef::new(self.subject_type.clone(), self.subject_id);
        subject.relation.clone_from(&self.subject_relation);
        TupleKey::new(
            ObjectRef::new(self.object_type.clone(), self.object_id),
            self.relation.clone(),
            subject,
        )
    }
}

/// Audits many removals in one statement, so removing a widely shared object does
/// not hold the household lock for one round trip per tuple.
async fn audit_removed(
    conn: &mut PgConnection,
    household: HouseholdId,
    actor: &AuditActor,
    keys: &[(TupleKey, Option<OffsetDateTime>)],
) -> Result<(), AuthzError> {
    if keys.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = keys.iter().map(|_| Uuid::now_v7()).collect();
    let column = |f: fn(&TupleKey) -> String| keys.iter().map(|(k, _)| f(k)).collect::<Vec<_>>();
    let object_types = column(|k| k.object.type_name.clone());
    let relations = column(|k| k.relation.clone());
    let subject_types = column(|k| k.subject.type_name.clone());
    let object_ids: Vec<Uuid> = keys.iter().map(|(k, _)| k.object.id).collect();
    let subject_ids: Vec<Uuid> = keys.iter().map(|(k, _)| k.subject.id).collect();
    let subject_relations: Vec<Option<String>> = keys
        .iter()
        .map(|(k, _)| k.subject.relation.clone())
        .collect();
    let expires: Vec<Option<OffsetDateTime>> = keys.iter().map(|(_, e)| *e).collect();
    sqlx::query(
        "INSERT INTO core.authz_audit (id, household_id, actor_type, actor_id, client_id, \
           action, object_type, object_id, relation, subject_type, subject_id, \
           subject_relation, expires_at) \
         SELECT id, $1, $2, $3, $4, 'tuple.removed', ot, oi, r, st, si, sr, e \
           FROM unnest($5::uuid[], $6::text[], $7::uuid[], $8::text[], $9::text[], \
                       $10::uuid[], $11::text[], $12::timestamptz[]) \
             AS u(id, ot, oi, r, st, si, sr, e)",
    )
    .bind(household)
    .bind(actor.actor_type)
    .bind(actor.actor_id)
    .bind(actor.client_id.as_deref())
    .bind(ids)
    .bind(object_types)
    .bind(object_ids)
    .bind(relations)
    .bind(subject_types)
    .bind(subject_ids)
    .bind(subject_relations)
    .bind(expires)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

/// The ACL epoch of the transaction's household (R70, D16); there is no way to name
/// another household. A visibility tuple that passed its expiry since the last read
/// moves the epoch once, as deleting it would, before the prune removes it. Epoch
/// values come from the global revision sequence, so a value from a rolled-back
/// transaction is never reused. Folding locks the household's revision row like a
/// write, so read the epoch late in a long transaction or commit soon after.
///
/// # Errors
///
/// [`AuthzError::Internal`] when the database fails.
pub async fn acl_epoch(tx: &mut HouseholdTx, schema: &CompiledSchema) -> Result<u64, AuthzError> {
    let household = tx.household();
    let (types, relations) = schema.visibility_pairs();
    let folded: Option<i64> = sqlx::query_scalar(
        "UPDATE core.authz_revisions r \
            SET acl_epoch = nextval('core.authz_revision_seq'), expiry_watermark = now() \
          WHERE r.household_id = $1 AND EXISTS ( \
            SELECT 1 FROM core.authz_tuples t \
             WHERE t.household_id = $1 \
               AND (t.object_type, t.relation) IN (SELECT * FROM unnest($2::text[], $3::text[])) \
               AND t.expires_at > r.expiry_watermark AND t.expires_at <= now()) \
         RETURNING acl_epoch",
    )
    .bind(household)
    .bind(&types)
    .bind(&relations)
    .fetch_optional(tx.conn())
    .await
    .map_err(internal)?;
    let epoch = match folded {
        Some(epoch) => Some(epoch),
        None => {
            sqlx::query_scalar("SELECT acl_epoch FROM core.authz_revisions WHERE household_id = $1")
                .bind(household)
                .fetch_optional(tx.conn())
                .await
                .map_err(internal)?
        }
    };
    Ok(epoch.map_or(0, i64::cast_unsigned))
}

/// What a share write did.
#[derive(Debug)]
pub struct ShareWrite {
    /// The tuple id, kept when an existing share is promoted or re-expired.
    pub id: Uuid,
    /// When the share was first created.
    pub created_at: OffsetDateTime,
    /// Whether a tuple was inserted, updated or removed.
    pub changed: bool,
    /// Whether the subject already held a share on the object.
    pub replaced: bool,
}

/// Writes the share (`object#relation@subject`) as a tuple, replacing any other share
/// role for the same object and subject and keeping that share's id (design D12).
///
/// # Errors
///
/// [`AuthzError::Invalid`] when the tuple is not a writable share of the type, names
/// another household, or expires in the past; [`AuthzError::Forbidden`] for a link
/// principal or one bound elsewhere; [`AuthzError::Internal`] when the database fails.
pub async fn replace_share(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &Principal,
    object: &ObjectRef,
    subject: &SubjectRef,
    relation: &str,
    expires_at: Option<OffsetDateTime>,
) -> Result<ShareWrite, AuthzError> {
    let household = tx.household();
    let key = TupleKey::new(object.clone(), relation, subject.clone());
    let write = TupleWrite {
        key: key.clone(),
        expires_at,
    };
    validate_write(
        schema,
        household,
        Some(actor),
        std::slice::from_ref(&write),
        &[],
    )?;
    let roles = share_roles(schema, object)?;
    let share = ShareSpec {
        object,
        subject,
        relation,
        expires_at,
    };
    lock_household(tx.conn(), household).await?;
    let existing = existing_share(tx.conn(), household, &share, &roles).await?;
    let reused = existing.first().map(|row| (row.id, row.created_at));
    // An unchanged share writes nothing: no audit entry, no revision move.
    if existing.len() == 1
        && existing[0].relation == relation
        && existing[0].expires_at == expires_at
    {
        return Ok(ShareWrite {
            id: existing[0].id,
            created_at: existing[0].created_at,
            changed: false,
            replaced: true,
        });
    }
    let audit_actor = AuditActor::of(actor);
    // Those who left a share still standing stay out; an expired one starts over.
    let standing = existing
        .iter()
        .filter(|row| {
            row.expires_at
                .is_none_or(|at| at > OffsetDateTime::now_utc())
        })
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let left: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT account_id FROM core.share_declines \
          WHERE household_id = $1 AND tuple_id = ANY($2)",
    )
    .bind(household)
    .bind(&standing)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    sqlx::query("DELETE FROM core.share_declines WHERE household_id = $1 AND tuple_id = ANY($2)")
        .bind(household)
        .bind(existing.iter().map(|row| row.id).collect::<Vec<_>>())
        .execute(tx.conn())
        .await
        .map_err(internal)?;
    let (keep, mut changed) =
        retire_shares(tx.conn(), household, &share, &existing, &audit_actor).await?;
    let id = keep
        .or_else(|| reused.map(|(id, _)| id))
        .unwrap_or_else(Uuid::now_v7);
    let inserted = if keep.is_some() {
        None
    } else {
        Some(insert_share(tx.conn(), household, &share, id, &audit_actor).await?)
    };
    if inserted.is_some() {
        let entry = AuditEntry {
            action: "tuple.added",
            key: &key,
            expires_at,
        };
        audit(tx.conn(), household, &audit_actor, &entry).await?;
        changed.note(&key);
    }
    sqlx::query(
        "INSERT INTO core.share_declines (household_id, tuple_id, account_id) \
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(household)
    .bind(id)
    .bind(&left)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    bump(tx.conn(), schema, household, &changed).await?;
    Ok(ShareWrite {
        id,
        created_at: inserted
            .or_else(|| reused.map(|(_, created_at)| created_at))
            .unwrap_or_else(OffsetDateTime::now_utc),
        changed: true,
        replaced: !existing.is_empty(),
    })
}

/// Makes the share `id` of `object#relation` grant `account` nothing from now on.
pub(crate) async fn decline(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    id: Uuid,
    object: &ObjectRef,
    relation: &str,
    account: Uuid,
) -> Result<bool, AuthzError> {
    let household = tx.household();
    let added = sqlx::query(
        "INSERT INTO core.share_declines (household_id, tuple_id, account_id) \
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(household)
    .bind(id)
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(internal)?
    .rows_affected();
    if added == 0 {
        return Ok(false);
    }
    // No tuple changed, so no trigger moves the revision that keys the check cache.
    sqlx::query(
        "UPDATE core.authz_revisions SET revision = nextval('core.authz_revision_seq') \
          WHERE household_id = $1",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    tx.state::<crate::consistency::TxAuthz>().dirty = true;
    let mut changed = Changed::default();
    changed
        .relations
        .insert((object.type_name.clone(), relation.to_owned()));
    bump(tx.conn(), schema, household, &changed).await?;
    Ok(true)
}

/// Turns the share `id` from `before` into `after`, keeping its id and who made it.
/// Returns whether anything changed. The caller holds the household's lock and read
/// `before` under it.
///
/// # Errors
///
/// [`AuthzError::Invalid`] and [`AuthzError::Forbidden`] as for [`replace_share`];
/// [`ShareUpdateError::Taken`] when the new subject has another share on the object.
pub(crate) async fn update_share(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &Principal,
    id: Uuid,
    before: &TupleWrite,
    after: &TupleWrite,
) -> Result<bool, ShareUpdateError> {
    let household = tx.household();
    if before == after {
        return Ok(false);
    }
    validate_write(
        schema,
        household,
        Some(actor),
        std::slice::from_ref(after),
        &[],
    )?;
    let share = ShareSpec {
        object: &after.key.object,
        subject: &after.key.subject,
        relation: &after.key.relation,
        expires_at: after.expires_at,
    };
    let roles = share_roles(schema, share.object)?;
    let others = existing_share(tx.conn(), household, &share, &roles).await?;
    if others.iter().any(|other| other.id != id) {
        return Err(ShareUpdateError::Taken);
    }
    sqlx::query(
        "UPDATE core.authz_tuples SET relation = $2, subject_relation = $3, expires_at = $4 \
          WHERE id = $1",
    )
    .bind(id)
    .bind(share.relation)
    .bind(share.subject.relation.as_deref())
    .bind(share.expires_at)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    let entries: &[(&'static str, &TupleWrite)] = if before.key == after.key {
        &[("tuple.updated", after)]
    } else {
        &[("tuple.removed", before), ("tuple.added", after)]
    };
    let audit_actor = AuditActor::of(actor);
    let mut changed = Changed::default();
    for (action, tuple) in entries {
        let entry = AuditEntry {
            action,
            key: &tuple.key,
            expires_at: tuple.expires_at,
        };
        audit(tx.conn(), household, &audit_actor, &entry).await?;
        changed.note(&tuple.key);
    }
    bump(tx.conn(), schema, household, &changed).await?;
    Ok(true)
}

/// Why [`update_share`] refused.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ShareUpdateError {
    /// The new subject has another share on the object.
    #[error("the subject has another share on the object")]
    Taken,
    /// The write itself failed.
    #[error(transparent)]
    Authz(#[from] AuthzError),
}

/// The share being written.
struct ShareSpec<'a> {
    object: &'a ObjectRef,
    subject: &'a SubjectRef,
    relation: &'a str,
    expires_at: Option<OffsetDateTime>,
}

/// One stored share tuple, read under the household lock.
struct ExistingShare {
    id: Uuid,
    relation: String,
    expires_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

/// The declared share-role relations of the object's type.
fn share_roles(schema: &CompiledSchema, object: &ObjectRef) -> Result<Vec<String>, AuthzError> {
    Ok(schema
        .get(&object.type_name)
        .ok_or_else(|| {
            AuthzError::Invalid(vec![FieldError::new(
                "/object",
                "the object type is not declared",
            )])
        })?
        .def()
        .share_roles
        .iter()
        .map(|role| role.relation.clone())
        .collect())
}

/// The share-role tuples for `object#subject`, locked for the replacement.
async fn existing_share(
    conn: &mut PgConnection,
    household: HouseholdId,
    share: &ShareSpec<'_>,
    roles: &[String],
) -> Result<Vec<ExistingShare>, AuthzError> {
    let rows: Vec<(Uuid, String, Option<OffsetDateTime>, OffsetDateTime)> = sqlx::query_as(
        "SELECT id, relation, expires_at, created_at FROM core.authz_tuples \
          WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
            AND subject_type = $4 AND subject_id = $5 \
            AND subject_relation IS NOT DISTINCT FROM $6 AND relation = ANY($7) \
          ORDER BY id FOR UPDATE",
    )
    .bind(household)
    .bind(&share.object.type_name)
    .bind(share.object.id)
    .bind(&share.subject.type_name)
    .bind(share.subject.id)
    .bind(share.subject.relation.as_deref())
    .bind(roles)
    .fetch_all(conn)
    .await
    .map_err(internal)?;
    Ok(rows
        .into_iter()
        .map(|(id, relation, expires_at, created_at)| ExistingShare {
            id,
            relation,
            expires_at,
            created_at,
        })
        .collect())
}

/// Removes or re-expires the subject's existing share roles. Returns the id to keep
/// (when the new role was already one of them) and the changed relations.
async fn retire_shares(
    conn: &mut PgConnection,
    household: HouseholdId,
    share: &ShareSpec<'_>,
    existing: &[ExistingShare],
    actor: &AuditActor,
) -> Result<(Option<Uuid>, Changed), AuthzError> {
    let mut changed = Changed::default();
    let mut keep = None;
    for row in existing {
        let old = TupleKey::new(
            share.object.clone(),
            row.relation.clone(),
            share.subject.clone(),
        );
        if row.relation == share.relation {
            // Only the expiry changed: update in place and audit it as such.
            sqlx::query("UPDATE core.authz_tuples SET expires_at = $2 WHERE id = $1")
                .bind(row.id)
                .bind(share.expires_at)
                .execute(&mut *conn)
                .await
                .map_err(internal)?;
            let entry = AuditEntry {
                action: "tuple.updated",
                key: &old,
                expires_at: share.expires_at,
            };
            audit(&mut *conn, household, actor, &entry).await?;
            keep = Some(row.id);
        } else {
            sqlx::query("DELETE FROM core.authz_tuples WHERE id = $1")
                .bind(row.id)
                .execute(&mut *conn)
                .await
                .map_err(internal)?;
            let entry = AuditEntry {
                action: "tuple.removed",
                key: &old,
                expires_at: row.expires_at,
            };
            audit(&mut *conn, household, actor, &entry).await?;
        }
        changed.note(&old);
    }
    Ok((keep, changed))
}

/// Inserts the new share role and returns when it was created.
async fn insert_share(
    conn: &mut PgConnection,
    household: HouseholdId,
    share: &ShareSpec<'_>,
    id: Uuid,
    actor: &AuditActor,
) -> Result<OffsetDateTime, AuthzError> {
    sqlx::query_scalar(
        "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
           subject_type, subject_id, subject_relation, expires_at, created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, clock_timestamp()) \
         RETURNING created_at",
    )
    .bind(id)
    .bind(household)
    .bind(&share.object.type_name)
    .bind(share.object.id)
    .bind(share.relation)
    .bind(&share.subject.type_name)
    .bind(share.subject.id)
    .bind(share.subject.relation.as_deref())
    .bind(share.expires_at)
    .bind(actor.account_id())
    .fetch_one(&mut *conn)
    .await
    .map_err(internal)
}

impl Changed {
    fn note(&mut self, key: &TupleKey) {
        self.relations
            .insert((key.object.type_name.clone(), key.relation.clone()));
    }
}

/// Moves the type revisions of every type whose listings read a changed object
/// type (D7), and the ACL epoch once when a changed relation is in some type's
/// visibility closure (D16).
pub(crate) async fn bump(
    conn: &mut PgConnection,
    schema: &CompiledSchema,
    household: HouseholdId,
    changed: &Changed,
) -> Result<(), AuthzError> {
    let object_types: BTreeSet<&str> = changed.relations.iter().map(|(t, _)| t.as_str()).collect();
    let dependents: BTreeSet<&str> = object_types
        .iter()
        .flat_map(|t| schema.dependents_of(t))
        .map(String::as_str)
        .collect();
    if !dependents.is_empty() {
        sqlx::query(
            "INSERT INTO core.authz_type_revisions (household_id, object_type, revision) \
             SELECT $1, t, nextval('core.authz_revision_seq') FROM unnest($2::text[]) AS t \
             ON CONFLICT (household_id, object_type) DO UPDATE SET revision = EXCLUDED.revision",
        )
        .bind(household)
        .bind(dependents.into_iter().collect::<Vec<_>>())
        .execute(&mut *conn)
        .await
        .map_err(internal)?;
    }
    let visible = changed
        .relations
        .iter()
        .any(|(t, r)| schema.affects_visibility(t, r));
    if visible {
        bump_epoch(conn, household).await?;
    }
    Ok(())
}

/// Locks the household's revision row (creating it if needed) until commit, before
/// any tuple changes, so tuple writes per household serialise without deadlocks (D6).
pub(crate) async fn lock_household(
    conn: &mut PgConnection,
    household: HouseholdId,
) -> Result<(), AuthzError> {
    sqlx::query(
        "INSERT INTO core.authz_revisions AS r (household_id, revision) \
         VALUES ($1, nextval('core.authz_revision_seq')) \
         ON CONFLICT (household_id) DO UPDATE SET revision = r.revision",
    )
    .bind(household)
    .execute(conn)
    .await
    .map_err(|error| {
        tracing::error!(%error, "could not hold the access of a household");
        AuthzError::of_wait(&error)
    })?;
    Ok(())
}

/// Moves the household's ACL epoch to a fresh sequence value, never reused even when
/// the transaction rolls back.
pub(crate) async fn bump_epoch(
    conn: &mut PgConnection,
    household: HouseholdId,
) -> Result<(), AuthzError> {
    sqlx::query(
        "INSERT INTO core.authz_revisions (household_id, revision, acl_epoch) \
         VALUES ($1, nextval('core.authz_revision_seq'), nextval('core.authz_revision_seq')) \
         ON CONFLICT (household_id) DO UPDATE SET acl_epoch = EXCLUDED.acl_epoch",
    )
    .bind(household)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::scope::TxScope;
    use stube_sdk::{HouseholdTx, Principal};
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    use crate::test_support::{Fixture, link_principal, test_schema, user};

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn account() -> SubjectRef {
        SubjectRef::new("core/account", Uuid::now_v7())
    }

    async fn count(tx: &mut HouseholdTx, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM core.{table}"
        )))
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    async fn audit_actions(tx: &mut HouseholdTx) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM core.authz_audit ORDER BY id")
            .fetch_all(tx.conn())
            .await
            .unwrap()
    }

    async fn epoch(tx: &mut HouseholdTx) -> i64 {
        sqlx::query_scalar("SELECT coalesce(max(acl_epoch), 0) FROM core.authz_revisions")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    fn actor(fx_household: stube_sdk::HouseholdId) -> Principal {
        user(fx_household, "member")
    }

    #[tokio::test]
    async fn write_to_permission_rejected_and_nothing_stored() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let f = folder();
        let add = [
            TupleWrite::permanent(TupleKey::new(f.clone(), "viewer", account())),
            TupleWrite::permanent(TupleKey::new(f, "view", account())),
        ];

        let error = super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap_err();

        let stube_sdk::AuthzError::Invalid(errors) = error else {
            panic!("{error:?}");
        };
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].pointer, "/add/1");
        assert!(
            errors[0].detail.contains("is a permission"),
            "{}",
            errors[0].detail
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert_eq!(count(&mut tx, "authz_audit").await, 0);
    }

    #[tokio::test]
    async fn disallowed_subject_type_rejected() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let cases = [
            TupleKey::new(folder(), "parent", account()),
            TupleKey::new(folder(), "owner", account().with_relation("member")),
            TupleKey::new(
                folder(),
                "viewer",
                SubjectRef::new("core/group", Uuid::now_v7()).with_relation("manager"),
            ),
            TupleKey::new(
                ObjectRef::new("files/missing", Uuid::now_v7()),
                "owner",
                account(),
            ),
            TupleKey::new(
                ObjectRef::new("core/household", h.uuid()),
                "admin",
                account(),
            ),
        ];

        for key in cases {
            let add = [TupleWrite::permanent(key.clone())];
            let result = super::write(&mut tx, &schema, &actor(h), &add, &[]).await;
            assert!(
                matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
                "{key}: {result:?}"
            );
        }
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn duplicate_add_stores_one_tuple_and_one_audit_entry() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "editor", account());
        let add = [TupleWrite::permanent(key.clone())];

        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();

        assert_eq!(count(&mut tx, "authz_tuples").await, 1);
        assert_eq!(audit_actions(&mut tx).await, ["tuple.added"]);
        // Removing an absent tuple succeeds without an entry.
        let absent = TupleKey::new(folder(), "editor", account());
        super::write(&mut tx, &schema, &actor(h), &[], &[absent])
            .await
            .unwrap();
        assert_eq!(audit_actions(&mut tx).await, ["tuple.added"]);
        super::write(&mut tx, &schema, &actor(h), &[], &[key])
            .await
            .unwrap();
        assert_eq!(
            audit_actions(&mut tx).await,
            ["tuple.added", "tuple.removed"]
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn expiry_change_audited_as_updated() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "viewer", account());
        let later = OffsetDateTime::now_utc().replace_nanosecond(0).unwrap() + Duration::days(7);

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(key.clone())],
            &[],
        )
        .await
        .unwrap();
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::expiring(key.clone(), later)],
            &[],
        )
        .await
        .unwrap();

        let expires: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT expires_at FROM core.authz_tuples")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(expires, Some(later));
        assert_eq!(
            audit_actions(&mut tx).await,
            ["tuple.added", "tuple.updated"]
        );
        // Re-adding without an expiry makes it permanent again.
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(key)],
            &[],
        )
        .await
        .unwrap();
        assert_eq!(
            audit_actions(&mut tx).await,
            ["tuple.added", "tuple.updated", "tuple.updated"]
        );
    }

    #[tokio::test]
    async fn rollback_leaves_no_tuple_and_no_audit() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "owner",
            account(),
        ))];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        drop(tx);

        let mut tx = fx.tx(h).await;
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert_eq!(count(&mut tx, "authz_audit").await, 0);
    }

    #[tokio::test]
    async fn foreign_household_tuple_rejected() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let schema = test_schema();
        let mut tx = fx.tx(a).await;
        let audience = SubjectRef::new("core/household", b.uuid()).with_relation("edit");
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "viewer",
            audience,
        ))];

        let result = super::write(&mut tx, &schema, &actor(a), &add, &[]).await;
        assert!(
            matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
            "{result:?}"
        );

        // A principal of household B cannot write in A's transaction.
        let own = SubjectRef::new("core/household", a.uuid()).with_relation("edit");
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "viewer",
            own,
        ))];
        let result = super::write(&mut tx, &schema, &actor(b), &add, &[]).await;
        assert!(
            matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
            "{result:?}"
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);

        super::write(&mut tx, &schema, &actor(a), &add, &[])
            .await
            .unwrap();
        assert_eq!(count(&mut tx, "authz_tuples").await, 1);
    }

    #[tokio::test]
    async fn concurrent_writers_in_one_household_serialise() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let (x, y) = (
            TupleKey::new(folder(), "viewer", account()),
            TupleKey::new(folder(), "viewer", account()),
        );
        let mut first = fx.tx(h).await;
        super::write(
            &mut first,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(x.clone())],
            &[],
        )
        .await
        .unwrap();

        // The second writer waits for the first's revision lock before it touches
        // any tuple, so crossing writes cannot deadlock.
        let mut second = fx.tx(h).await;
        let pending = tokio::spawn({
            let (schema, y, x) = (test_schema(), y.clone(), x.clone());
            async move {
                let add = [TupleWrite::permanent(y), TupleWrite::permanent(x)];
                super::write(&mut second, &schema, &actor(h), &add, &[])
                    .await
                    .unwrap();
                second.commit().await.unwrap();
            }
        });
        // Wait until the second backend is blocked on a lock, not just scheduled.
        let mut waiting = false;
        for _ in 0..100 {
            let mut conn = fx.db().pool().acquire().await.unwrap();
            waiting = sqlx::query_scalar(
                "SELECT count(*) > 0 FROM pg_stat_activity \
                  WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&mut *conn)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(
            waiting && !pending.is_finished(),
            "the second writer did not wait"
        );
        super::write(
            &mut first,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(y)],
            &[],
        )
        .await
        .unwrap();
        first.commit().await.unwrap();
        pending.await.unwrap();

        let mut tx = fx.tx(h).await;
        assert_eq!(count(&mut tx, "authz_tuples").await, 2);
    }

    #[tokio::test]
    async fn household_less_principal_cannot_write() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let admin = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("admin"),
            ["instance:admin"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::AccountId::new());
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "owner",
            account(),
        ))];

        let result = super::write(&mut tx, &schema, &admin, &add, &[]).await;

        assert_eq!(
            result.unwrap_err(),
            stube_sdk::AuthzError::HouseholdRequired
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn link_principal_cannot_write_shares() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let link = link_principal(h);
        let f = folder();

        for role in ["viewer", "editor"] {
            let add = [TupleWrite::permanent(TupleKey::new(
                f.clone(),
                role,
                account(),
            ))];
            let result = super::write(&mut tx, &schema, &link, &add, &[]).await;
            assert_eq!(
                result.unwrap_err(),
                stube_sdk::AuthzError::Forbidden,
                "{role}"
            );
        }
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);

        // A structural tuple for an object the link editor created is written,
        // without an account as its creator.
        let parent = SubjectRef::new("files/folder", f.id);
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "parent",
            parent,
        ))];
        super::write(&mut tx, &schema, &link, &add, &[])
            .await
            .unwrap();
        let (created_by, actor_type): (Option<Uuid>, String) = sqlx::query_as(
            "SELECT t.created_by, a.actor_type FROM core.authz_tuples t, core.authz_audit a",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!((created_by, actor_type.as_str()), (None, "link"));
    }

    #[tokio::test]
    async fn past_expiry_rejected() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let past = OffsetDateTime::now_utc() - Duration::minutes(1);
        let add = [TupleWrite::expiring(
            TupleKey::new(folder(), "viewer", account()),
            past,
        )];

        let error = super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap_err();

        let stube_sdk::AuthzError::Invalid(errors) = error else {
            panic!("{error:?}");
        };
        assert_eq!(errors[0].pointer, "/add/0/expires_at");
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn remove_and_add_of_the_same_key_changes_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "viewer", account());
        let add = [TupleWrite::permanent(key.clone())];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        let before = epoch(&mut tx).await;

        super::write(&mut tx, &schema, &actor(h), &add, &[key])
            .await
            .unwrap();

        assert_eq!(audit_actions(&mut tx).await, ["tuple.added"]);
        assert_eq!(epoch(&mut tx).await, before);
        assert_eq!(count(&mut tx, "authz_tuples").await, 1);
    }

    #[tokio::test]
    async fn tuple_of_an_older_schema_stays_removable() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let stale = TupleKey::new(folder(), "commenter", account());
        sqlx::query(
            "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
               subject_type, subject_id) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(Uuid::now_v7())
        .bind(h)
        .bind(&stale.object.type_name)
        .bind(stale.object.id)
        .bind(&stale.relation)
        .bind(&stale.subject.type_name)
        .bind(stale.subject.id)
        .execute(tx.conn())
        .await
        .unwrap();

        super::write(&mut tx, &schema, &actor(h), &[], &[stale])
            .await
            .unwrap();

        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert_eq!(audit_actions(&mut tx).await, ["tuple.removed"]);
    }

    #[tokio::test]
    async fn remove_object_deletes_tuples_both_sides() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let (parent, f, child, other) = (folder(), folder(), folder(), folder());
        let as_subject = |o: &ObjectRef| SubjectRef::new(o.type_name.clone(), o.id);
        let add = [
            TupleWrite::permanent(TupleKey::new(f.clone(), "parent", as_subject(&parent))),
            TupleWrite::permanent(TupleKey::new(f.clone(), "viewer", account())),
            TupleWrite::permanent(TupleKey::new(child, "parent", as_subject(&f))),
            TupleWrite::permanent(TupleKey::new(other, "viewer", account())),
        ];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();

        let changed = super::remove_object(&mut tx, &schema, &actor(h), &f)
            .await
            .unwrap();

        assert_eq!(changed.relations.len(), 2, "{changed:?}");
        let left: Vec<(Uuid, Uuid)> =
            sqlx::query_as("SELECT object_id, subject_id FROM core.authz_tuples")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(left.len(), 1);
        assert!(left.iter().all(|(o, s)| *o != f.id && *s != f.id));
        let removed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_audit WHERE action = 'tuple.removed'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(removed, 3);

        let undeclared = ObjectRef::new("files/missing", Uuid::now_v7());
        let result = super::remove_object(&mut tx, &schema, &actor(h), &undeclared).await;
        assert!(
            matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn remove_object_retains_tuples_for_check_removed() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let (f, viewer) = (folder(), account());
        let child = folder();
        let add = [
            TupleWrite::permanent(TupleKey::new(f.clone(), "viewer", viewer.clone())),
            TupleWrite::permanent(TupleKey::new(folder(), "viewer", account())),
            // Subject-side: deleted with `f`, but not retained under the child's key.
            TupleWrite::permanent(TupleKey::new(
                child,
                "parent",
                SubjectRef::new("files/folder", f.id),
            )),
        ];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();

        super::remove_object(&mut tx, &schema, &actor(h), &f)
            .await
            .unwrap();

        let retained: Vec<(Uuid, String, Uuid)> =
            sqlx::query_as("SELECT object_id, relation, subject_id FROM core.authz_removed_tuples")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(retained, [(f.id, "viewer".to_owned(), viewer.id)]);
        // Live evaluation never sees them: they are gone from the tuple table.
        let live: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.authz_tuples WHERE object_id = $1")
                .bind(f.id)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(live, 0);
    }

    #[tokio::test]
    async fn retained_tuples_stay_in_their_household() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let schema = test_schema();
        let mut tx = fx.tx(a).await;
        let f = folder();
        let add = [TupleWrite::permanent(TupleKey::new(
            f.clone(),
            "viewer",
            account(),
        ))];
        super::write(&mut tx, &schema, &actor(a), &add, &[])
            .await
            .unwrap();
        super::remove_object(&mut tx, &schema, &actor(a), &f)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(b).await;
        assert_eq!(count(&mut tx, "authz_removed_tuples").await, 0);
        let mut tx = fx.tx(a).await;
        assert_eq!(count(&mut tx, "authz_removed_tuples").await, 1);
    }

    #[tokio::test]
    async fn remove_object_bumps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;

        // Even an object that was never shared resets sync states.
        super::remove_object(&mut tx, &schema, &actor(h), &folder())
            .await
            .unwrap();
        let first = epoch(&mut tx).await;
        assert!(first > 0);

        let f = folder();
        let add = [TupleWrite::permanent(TupleKey::new(
            f.clone(),
            "viewer",
            account(),
        ))];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        let shared = epoch(&mut tx).await;
        assert!(shared > first);
        super::remove_object(&mut tx, &schema, &actor(h), &f)
            .await
            .unwrap();
        assert!(epoch(&mut tx).await > shared);
    }

    #[tokio::test]
    async fn module_reads_acl_epoch_that_rises_after_share() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let before = super::acl_epoch(&mut tx, &schema).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "viewer",
            account(),
        ))];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        assert!(super::acl_epoch(&mut tx, &schema).await.unwrap() > before);
    }

    #[tokio::test]
    async fn acl_epoch_of_other_household_not_readable() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let schema = test_schema();
        let mut tx = fx.tx(b).await;
        for _ in 0..3 {
            super::remove_object(&mut tx, &schema, &actor(b), &folder())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = fx.tx(a).await;
        assert_eq!(super::acl_epoch(&mut tx, &schema).await.unwrap(), 0);
        // Not even by asking for B's row directly.
        let foreign: Option<i64> = sqlx::query_scalar(
            "SELECT acl_epoch FROM core.authz_revisions WHERE household_id = $1",
        )
        .bind(b)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        assert_eq!(foreign, None);
        let mut tx = fx.tx(b).await;
        assert!(super::acl_epoch(&mut tx, &schema).await.unwrap() > 0);
    }

    /// Writes `key` expiring in 300 ms, reads the epoch before and after expiry in
    /// separate transactions (`now()` is fixed per transaction).
    async fn epochs_around_expiry(
        fx: &Fixture,
        h: stube_sdk::HouseholdId,
        key: TupleKey,
    ) -> [u64; 3] {
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let later = OffsetDateTime::now_utc() + Duration::hours(1);
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::expiring(key.clone(), later)],
            &[],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let read = async || {
            let mut tx = fx.tx(h).await;
            let epoch = super::acl_epoch(&mut tx, &schema).await.unwrap();
            tx.commit().await.unwrap();
            epoch
        };
        let before = read().await;
        // Let the tuple pass its expiry by the database clock, without a write.
        let mut tx = fx.tx(h).await;
        sqlx::query(
            "UPDATE core.authz_tuples SET expires_at = now() - interval '1 second' \
              WHERE object_id = $1",
        )
        .bind(key.object.id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        [before, read().await, read().await]
    }

    #[tokio::test]
    async fn expired_visibility_tuple_bumps_epoch_before_prune() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let key = TupleKey::new(folder(), "viewer", account());

        let [before, after, _] = epochs_around_expiry(&fx, h, key).await;

        assert!(after > before);
        // The expired tuple is still stored.
        let mut tx = fx.tx(h).await;
        assert_eq!(count(&mut tx, "authz_tuples").await, 1);
        // Deleting a visibility tuple moves the epoch by the same amount.
        let other = TupleKey::new(folder(), "viewer", account());
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(other.clone())],
            &[],
        )
        .await
        .unwrap();
        let shared = super::acl_epoch(&mut tx, &schema).await.unwrap();
        super::write(&mut tx, &schema, &actor(h), &[], &[other])
            .await
            .unwrap();
        assert!(super::acl_epoch(&mut tx, &schema).await.unwrap() > shared);
    }

    #[tokio::test]
    async fn expired_non_visibility_tuple_keeps_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let note = ObjectRef::new("files/note", Uuid::now_v7());
        let key = TupleKey::new(note, "commenter", account());

        let [before, after, _] = epochs_around_expiry(&fx, h, key).await;

        assert_eq!(after, before);
    }

    #[tokio::test]
    async fn second_read_after_expiry_does_not_bump_again() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let key = TupleKey::new(folder(), "viewer", account());

        let [before, after, again] = epochs_around_expiry(&fx, h, key).await;

        assert!(after > before);
        assert_eq!(again, after);
    }

    #[tokio::test]
    async fn share_bumps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "viewer", account());

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(key.clone())],
            &[],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        let after_share = epoch(&mut tx).await;
        assert!(after_share > 0);
        super::write(&mut tx, &schema, &actor(h), &[], &[key])
            .await
            .unwrap();
        let after_unshare = epoch(&mut tx).await;
        assert!(after_unshare > after_share);
        // A no-op write changes nothing.
        let absent = TupleKey::new(folder(), "viewer", account());
        super::write(&mut tx, &schema, &actor(h), &[], &[absent])
            .await
            .unwrap();
        assert_eq!(epoch(&mut tx).await, after_unshare);
    }

    #[tokio::test]
    async fn node_create_keeps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let (child, parent) = (folder(), folder());

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(TupleKey::new(
                child,
                "parent",
                SubjectRef::new("files/folder", parent.id),
            ))],
            &[],
        )
        .await
        .unwrap();

        // A new node is announced by the module's change log, not by a full resync.
        assert_eq!(epoch(&mut tx).await, 0);
    }

    #[tokio::test]
    async fn node_move_keeps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let (child, old, new) = (folder(), folder(), folder());
        let subject = |parent: &ObjectRef| SubjectRef::new("files/folder", parent.id);

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(TupleKey::new(
                child.clone(),
                "parent",
                subject(&old),
            ))],
            &[],
        )
        .await
        .unwrap();

        // Moving swaps the containment tuple: `destroyed` and `created` in the two
        // collections express it, so no state has to be thrown away.
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(TupleKey::new(
                child.clone(),
                "parent",
                subject(&new),
            ))],
            &[TupleKey::new(child, "parent", subject(&old))],
        )
        .await
        .unwrap();

        assert_eq!(epoch(&mut tx).await, 0);
    }

    #[tokio::test]
    async fn group_nesting_write_bumps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let (group, nested) = (
            ObjectRef::new("core/group", Uuid::now_v7()),
            ObjectRef::new("core/group", Uuid::now_v7()),
        );

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(TupleKey::new(
                group,
                "member",
                SubjectRef::new("core/group", nested.id).with_relation("member"),
            ))],
            &[],
        )
        .await
        .unwrap();

        // Nesting changes who can see what, so every sync state resets.
        assert!(epoch(&mut tx).await > 0);
    }

    #[tokio::test]
    async fn non_visibility_write_keeps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let note = ObjectRef::new("files/note", Uuid::now_v7());
        let add = [TupleWrite::permanent(TupleKey::new(
            note,
            "commenter",
            account(),
        ))];

        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();

        assert_eq!(epoch(&mut tx).await, 0);
        let revisions: Vec<String> =
            sqlx::query_scalar("SELECT object_type FROM core.authz_type_revisions")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(revisions, ["files/note"]);
    }

    #[tokio::test]
    async fn scan_job_writes_parent_tuple_audited_as_system() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let (child, parent) = (folder(), folder());
        let add = [TupleWrite::permanent(TupleKey::new(
            child,
            "parent",
            SubjectRef::new("files/folder", parent.id),
        ))];
        let scope = TxScope::for_job(h, "files.mount-scan");

        super::write_scoped(&mut tx, &schema, "files", &scope, &add, &[])
            .await
            .unwrap();

        let (actor_type, actor_id, client_id, created_by): (
            String,
            Option<Uuid>,
            Option<String>,
            Option<Uuid>,
        ) = sqlx::query_as(
            "SELECT a.actor_type, a.actor_id, a.client_id, t.created_by \
               FROM core.authz_audit a, core.authz_tuples t",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(actor_type, "system");
        assert_eq!(actor_id, None);
        assert_eq!(client_id.as_deref(), Some("module:files"));
        assert_eq!(created_by, None);
        assert_eq!(audit_actions(&mut tx).await, ["tuple.added"]);
    }

    #[tokio::test]
    async fn scoped_write_on_foreign_type_is_forbidden() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "owner",
            account(),
        ))];
        let scope = TxScope::for_job(h, "photos.ingest");

        let result = super::write_scoped(&mut tx, &schema, "photos", &scope, &add, &[]).await;

        assert!(matches!(result, Err(stube_sdk::AuthzError::Forbidden)));
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert_eq!(count(&mut tx, "authz_audit").await, 0);
    }

    #[tokio::test]
    async fn scoped_write_with_request_scope_is_forbidden() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "owner",
            account(),
        ))];
        let scope = TxScope::from_principal(&actor(h)).unwrap();

        let result = super::write_scoped(&mut tx, &schema, "files", &scope, &add, &[]).await;

        assert!(matches!(result, Err(stube_sdk::AuthzError::Forbidden)));
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn scoped_write_of_other_household_scope_is_refused() {
        let fx = Fixture::new().await;
        let (h, other) = (fx.household("H").await, fx.household("Other").await);
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "owner",
            account(),
        ))];
        let scope = TxScope::for_job(other, "files.mount-scan");

        let result = super::write_scoped(&mut tx, &schema, "files", &scope, &add, &[]).await;

        assert!(matches!(result, Err(stube_sdk::AuthzError::Forbidden)));
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn scoped_remove_object_revokes_links_and_bumps_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let file = ObjectRef::new("files/folder", Uuid::now_v7());
        let add = [
            TupleWrite::permanent(TupleKey::new(
                file.clone(),
                "viewer",
                SubjectRef::new("core/link", Uuid::now_v7()),
            )),
            TupleWrite::permanent(TupleKey::new(file.clone(), "owner", account())),
        ];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        let before = epoch(&mut tx).await;
        let scope = TxScope::for_job(h, "files.purge");

        super::remove_object_scoped(&mut tx, &schema, "files", &scope, &file)
            .await
            .unwrap();

        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert!(epoch(&mut tx).await > before);
    }

    #[tokio::test]
    async fn a_purge_keeps_tuples_written_later_in_an_older_transaction() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let removed = folder();
        let grant = |object| TupleWrite::permanent(TupleKey::new(object, "viewer", account()));
        let mut tx = fx.tx(h).await;
        super::write(&mut tx, &schema, &actor(h), &[grant(removed.clone())], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        // Began before the purge, as a request that is still running can.
        let mut old = fx.tx(h).await;
        // The purge event's `created_at`; the module is on again from here.
        let mut purge = fx.tx(h).await;
        let before: OffsetDateTime = sqlx::query_scalar("SELECT now()")
            .fetch_one(purge.conn())
            .await
            .unwrap();
        purge.commit().await.unwrap();

        super::write(&mut old, &schema, &actor(h), &[grant(folder())], &[])
            .await
            .unwrap();
        super::replace_share(
            &mut old,
            &schema,
            &actor(h),
            &folder(),
            &account(),
            "viewer",
            None,
        )
        .await
        .unwrap();
        super::remove_object(&mut old, &schema, &actor(h), &removed)
            .await
            .unwrap();
        old.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        super::purge_module(&mut tx, &schema, "files", before, 100)
            .await
            .unwrap();
        assert_eq!(count(&mut tx, "authz_tuples").await, 2);
        assert_eq!(count(&mut tx, "authz_removed_tuples").await, 1);
    }

    #[tokio::test]
    async fn a_purge_batch_bounds_links_and_retained_tuples() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        for _ in 0..5 {
            let object = folder();
            let grant = TupleWrite::permanent(TupleKey::new(object.clone(), "viewer", account()));
            super::write(&mut tx, &schema, &actor(h), &[grant], &[])
                .await
                .unwrap();
            super::remove_object(&mut tx, &schema, &actor(h), &object)
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO core.share_links (id, household_id, object_type, object_id, \
                   relation, token_hash, expires_at, created_by) \
                 VALUES ($1, $2, $3, $4, 'viewer', $5, now() + interval '1 day', $6)",
            )
            .bind(Uuid::now_v7())
            .bind(h)
            .bind(&object.type_name)
            .bind(object.id)
            .bind(Uuid::now_v7().as_bytes().to_vec())
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        let before: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);

        let mut batches = Vec::new();
        loop {
            let changed = super::purge_module(&mut tx, &schema, "files", before, 2)
                .await
                .unwrap();
            if changed == 0 {
                break;
            }
            batches.push(changed);
        }

        assert_eq!(batches, [4, 4, 2]);
        assert_eq!(count(&mut tx, "authz_removed_tuples").await, 0);
        let live: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.share_links WHERE revoked_at IS NULL")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(live, 0);
    }
}
