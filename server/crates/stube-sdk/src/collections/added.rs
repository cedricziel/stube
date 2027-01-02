//! Collections that a person adds beside the ones that [`Collections`](super::Collections)
//! makes, each with a name. Only the person who adds one sees it, until they share it.
//!
//! The table has the columns of [`collections`](super) and these, and those that the module
//! needs beside them. [`Collections`](super::Collections) gets a view of the rows that are not
//! `added`, and its unique key counts only those.
//!
//! ```sql
//! added boolean NOT NULL DEFAULT false,
//! name text, -- null: not added
//! deleted_at timestamptz
//! ```
//!
//! The module declares `Capability::Search`: what is in a deleted one leaves search with it.
//! `account_id` is null in an added row whose owner deleted their account while others could
//! see it.
use crate::{
    AccountId, BoxFuture, Contributions, CoreProblem, GlobalId, HouseholdTx, ModuleCtx, Principal,
    Problem, TxScope,
    authz::{AuthzTypeDef, MAX_BATCH, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx::{self, AssertSqlSafe, QueryBuilder},
    events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber},
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
    time::{Duration, OffsetDateTime},
};
use std::{
    sync::{Arc, OnceLock},
    time::Duration as Lease,
};
use uuid::Uuid;

/// What a module calls the collections that people add.
#[derive(Debug, Clone, Copy)]
pub struct Added {
    module: &'static str,
    name: &'static str,
    table: &'static str,
}

/// How many one person can have. Deleted ones count until they are gone for good.
pub const LIMIT: i64 = 20;
/// How long a deleted one can come back, and one whose owner left waits for them.
const KEPT_DAYS: i32 = 30;

/// Columns that only the module knows, with their values.
pub type Columns<'a> = &'a [(&'static str, &'a str)];

/// Why [`valid_name`] refuses a name. The words for a person are the module's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NameRefused {
    /// It shows nothing, or is too long.
    Length,
    /// It has a character that is invisible or changes the direction of text.
    Hidden,
    /// It is Private or Household, which say who sees the collections that everyone has.
    Reserved,
}

/// Whether `c` hides or reorders what stands around it. Joiners and variation selectors are
/// checked apart, because an emoji can need them.
fn hides_text(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200c}' | '\u{200e}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// The name without spaces around it, when it says nothing false in a list or a question.
/// `longest` counts characters.
///
/// # Errors
/// Says why the name is refused.
pub fn valid_name(name: &str, longest: usize) -> Result<String, NameRefused> {
    let name = name.trim();
    let shown: String = name
        .chars()
        .filter(|c| !matches!(c, '\u{200d}' | '\u{fe00}'..='\u{fe0f}'))
        .collect();
    let shown = shown.trim();
    if shown.is_empty() || name.chars().count() > longest {
        return Err(NameRefused::Length);
    }
    if name.chars().any(hides_text) {
        return Err(NameRefused::Hidden);
    }
    if ["private", "household"].contains(&shown.to_lowercase().as_str()) {
        return Err(NameRefused::Reserved);
    }
    Ok(name.to_owned())
}

/// A collection that the caller may use.
#[derive(Debug, Clone, sqlx::FromRow)]
#[non_exhaustive]
pub struct Row {
    /// The local ID.
    pub id: Uuid,
    /// What its owner calls it.
    pub name: String,
    /// Whose it is. None once their account is gone.
    #[sqlx(rename = "account_id")]
    pub owner: Option<Uuid>,
    /// When its owner deleted it.
    pub deleted_at: Option<OffsetDateTime>,
    /// Whether the caller can change what is in it now.
    #[sqlx(default)]
    pub edits: bool,
}

/// Who sees one now. A guest sees none, whatever names them.
#[derive(Debug)]
#[non_exhaustive]
pub struct Audience {
    /// Everyone in the household except guests, also who joins later.
    pub household: bool,
    /// The people themselves, the owner among them.
    pub accounts: Vec<Uuid>,
}

impl Row {
    /// When a deleted one is gone for good.
    #[must_use]
    pub fn kept_until(&self) -> Option<OffsetDateTime> {
        let days = Duration::days(KEPT_DAYS.into());
        self.deleted_at.map(|deleted| deleted + days)
    }
}

fn failed(error: sqlx::Error) -> Problem {
    crate::database::note(&error);
    // A diagnostic can contain the name.
    drop(error);
    Problem::core(CoreProblem::Internal)
}

fn keep(rows: Vec<Row>, held: Vec<bool>) -> Vec<Row> {
    let rows = rows.into_iter().zip(held);
    rows.filter_map(|(row, held)| held.then_some(row)).collect()
}

fn account(principal: &Principal) -> Result<Uuid, Problem> {
    let account = principal.account_id();
    Ok(account
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?
        .uuid())
}

impl Added {
    /// Those of `module`, whose object type has the local name `name` and whose rows are in
    /// `table`.
    ///
    /// # Panics
    /// When `table` is not a plain lower-case name. In a constant, that stops the build.
    #[must_use]
    pub const fn new(module: &'static str, name: &'static str, table: &'static str) -> Self {
        super::plain(table);
        Self {
            module,
            name,
            table,
        }
    }

    /// The local name of the object type.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The object of one, for a check or a grant.
    #[must_use]
    pub fn object(self, id: Uuid) -> ObjectRef {
        ObjectRef::new(format!("{}/{}", self.module, self.name), id)
    }

    /// Managing the household gives no access to one, and a guest has none.
    #[must_use]
    pub fn authz_type(self) -> AuthzTypeDef {
        let people = [SubjectType::ACCOUNT, SubjectType::HOUSEHOLD_EDIT];
        AuthzTypeDef::new(self.name)
            .relation("owner", [SubjectType::ACCOUNT])
            .relation("viewer", people.clone())
            .relation("editor", people)
            .members_only_relation("owner")
            .members_only_relation("viewer")
            .members_only_relation("editor")
            .permission("edit", ["owner", "editor"])
            .permission("view", ["viewer", "edit"])
            .permission("share", ["owner"])
            .permission("delete", ["owner"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit")
    }

    fn sql(self, statement: &str) -> AssertSqlSafe<String> {
        AssertSqlSafe(statement.replace("{table}", self.table))
    }

    /// Every one of the household that is not deleted, without any access check, the oldest
    /// first. Only for a caller that checks each of them itself, as [`Self::open`] and an export
    /// do. For what a person can use, call [`Self::open`].
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn all(self, tx: &mut HouseholdTx) -> Result<Vec<Row>, Problem> {
        sqlx::query_as(self.sql(
            "SELECT id,name,account_id,deleted_at FROM {table}
             WHERE household_id=$1 AND added AND deleted_at IS NULL ORDER BY id",
        ))
        .bind(tx.household().uuid())
        .fetch_all(tx.conn())
        .await
        .map_err(failed)
    }

    /// Those that the caller can use, the oldest first. All other access goes through these.
    /// `reads` and `edits` are what the token may do. One that may not read finds only those
    /// that the caller can change, so that it does not learn of the others.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn open(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        (reads, edits): (bool, bool),
    ) -> Result<Vec<Row>, Problem> {
        let rows = self.all(tx).await?;
        let mut rows = if reads {
            let held = self.held(ctx, tx, principal, "view", &rows).await?;
            keep(rows, held)
        } else {
            rows
        };
        let held = if edits {
            self.held(ctx, tx, principal, "edit", &rows).await?
        } else {
            vec![false; rows.len()]
        };
        for (row, held) in rows.iter_mut().zip(held) {
            row.edits = held;
        }
        rows.retain(|row| reads || row.edits);
        Ok(rows)
    }

    /// Those that the caller deleted and can still bring back, the oldest first.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn deleted(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
    ) -> Result<Vec<Row>, Problem> {
        let rows = sqlx::query_as(self.sql(
            "SELECT id,name,account_id,deleted_at FROM {table}
             WHERE household_id=$1 AND added AND deleted_at>now()-make_interval(days=>$2)
             ORDER BY id",
        ))
        .bind(tx.household().uuid())
        .bind(KEPT_DAYS)
        .fetch_all(tx.conn())
        .await
        .map_err(failed)?;
        let held = self.held(ctx, tx, principal, "delete", &rows).await?;
        Ok(keep(rows, held))
    }

    async fn held(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        rows: &[Row],
    ) -> Result<Vec<bool>, Problem> {
        let objects: Vec<_> = rows.iter().map(|row| self.object(row.id)).collect();
        let mut held = Vec::with_capacity(rows.len());
        for objects in objects.chunks(MAX_BATCH) {
            let authz = ctx.authz()?;
            held.extend(
                authz
                    .check_batch(tx, principal, permission, objects)
                    .await?,
            );
        }
        Ok(held)
    }

    /// One request at a time in which this person gets one, so that they stay within the
    /// limit. It comes after the lock on the access of the household.
    async fn one_at_a_time(self, tx: &mut HouseholdTx, account: Uuid) -> Result<(), Problem> {
        let household = tx.household().uuid();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("{}:added:{household}:{account}", self.module))
            .execute(tx.conn())
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn room_for_one(self, tx: &mut HouseholdTx, account: Uuid) -> Result<(), Problem> {
        let count: i64 =
            sqlx::query_scalar(self.sql(
                "SELECT count(*) FROM {table} WHERE household_id=$1 AND account_id=$2 AND added",
            ))
            .bind(tx.household().uuid())
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .map_err(failed)?;
        if count >= LIMIT {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        Ok(())
    }

    /// Makes one that only the caller sees. The caller of this function refuses guests.
    ///
    /// # Errors
    /// Refuses more than [`LIMIT`], and propagates database and authorization failures.
    pub async fn create(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        name: &str,
        more: Columns<'_>,
    ) -> Result<Row, Problem> {
        let (household, account) = (tx.household().uuid(), account(principal)?);
        // Holds back every change of members and access, as each write of a grant does.
        ctx.authz()?.write(tx, principal, &[], &[]).await?;
        self.one_at_a_time(tx, account).await?;
        self.room_for_one(tx, account).await?;
        let id = Uuid::now_v7();
        let mut insert = QueryBuilder::new("INSERT INTO ");
        insert.push(self.table);
        insert.push("(household_id,id,account_id,added,name");
        for (column, _) in more {
            insert.push(",").push(column);
        }
        insert.push(") VALUES (").push_bind(household);
        insert.push(",").push_bind(id);
        insert.push(",").push_bind(account);
        insert.push(",true,").push_bind(name);
        for (_, value) in more {
            insert.push(",").push_bind(*value);
        }
        insert.push(")");
        insert.build().execute(tx.conn()).await.map_err(failed)?;
        let owner = SubjectRef::new("core/account", account);
        let owns = TupleWrite::permanent(TupleKey::new(self.object(id), "owner", owner));
        ctx.authz()?.write(tx, principal, &[owns], &[]).await?;
        Ok(Row {
            id,
            name: name.to_owned(),
            owner: Some(account),
            deleted_at: None,
            edits: true,
        })
    }

    /// Changes one that the caller owns, for everyone who sees it.
    ///
    /// # Errors
    /// Refuses one that somebody else owns, and propagates database failures.
    pub async fn change(
        self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
        name: Option<&str>,
        more: Columns<'_>,
    ) -> Result<Row, Problem> {
        let mut update = QueryBuilder::new("UPDATE ");
        update.push(self.table);
        update.push(" SET name=coalesce(").push_bind(name);
        update.push(",name)");
        for (column, value) in more {
            update.push(",").push(column);
            update.push("=").push_bind(*value);
        }
        update.push(" WHERE household_id=");
        update.push_bind(tx.household().uuid());
        update.push(" AND id=").push_bind(id);
        update.push(" AND account_id=");
        update.push_bind(account(principal)?);
        update.push(" AND added AND deleted_at IS NULL RETURNING id,name,account_id,deleted_at");
        let changed = update.build_query_as().fetch_optional(tx.conn()).await;
        let row: Option<Row> = changed.map_err(failed)?;
        let row = row.ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        Ok(Row { edits: true, ..row })
    }

    /// Deletes one that the caller can see, and ends every share of it. It is unknown from
    /// then on, and everything in it is kept for its owner's change of mind.
    ///
    /// # Errors
    /// Refuses one that somebody else owns, and propagates database and authorization failures.
    pub async fn delete(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<(), Problem> {
        if !self.owned(ctx, tx, principal, id).await? {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        self.set_deleted(tx, id, "now()", "deleted_at IS NULL")
            .await?;
        self.unshare(ctx, tx, principal, id).await?;
        self.unfound(ctx, tx, id).await
    }

    /// Brings one back that the caller deleted, for them only. A share that was checked
    /// before the deletion can have been written after it, so shares end here again. Nobody
    /// finds anything in it before [`Added::found_again`].
    ///
    /// # Errors
    /// Finds none that is not deleted or not the caller's, and propagates database and authorization failures.
    pub async fn restore(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<(), Problem> {
        if !self.owned(ctx, tx, principal, id).await? {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        self.set_deleted(tx, id, "NULL", "deleted_at IS NOT NULL")
            .await?;
        self.unshare(ctx, tx, principal, id).await
    }

    /// Lets search take in what is in a restored one. The module then tells it about all of it.
    ///
    /// # Errors
    /// Propagates search failures.
    pub async fn found_again(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        id: Uuid,
    ) -> Result<(), Problem> {
        let search = ctx.search().map_err(|e| Problem::internal(&e))?;
        let done = search.restore_audience(tx, &self.global(id)?).await;
        done.map_err(|e| Problem::internal(&e))
    }

    /// Lets nobody find anything in it from the end of this transaction on.
    async fn unfound(self, ctx: &ModuleCtx, tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
        let search = ctx.search().map_err(|e| Problem::internal(&e))?;
        let done = search.remove_audience(tx, &self.global(id)?).await;
        done.map_err(|e| Problem::internal(&e))
    }

    fn global(self, id: Uuid) -> Result<GlobalId, Problem> {
        GlobalId::from_parts(self.module, self.name, id).map_err(|e| Problem::internal(&e))
    }

    /// Why this person may not become the owner of one that has none. Who can change it may.
    /// Who can only see it may when nobody can change it. It asks who that is now, and not
    /// what the caller was when the request began.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn take_over_refusal(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        id: Uuid,
        account: Uuid,
    ) -> Result<Option<CoreProblem>, Problem> {
        let (authz, object) = (ctx.authz()?, self.object(id));
        let has = |people: &[SubjectRef]| people.iter().any(|person| person.id == account);
        if !has(&authz.list_subjects(tx, &object, "view").await?) {
            return Ok(Some(CoreProblem::NotFound));
        }
        let editors = authz.list_subjects(tx, &object, "edit").await?;
        Ok((!editors.is_empty() && !has(&editors)).then_some(CoreProblem::Forbidden))
    }

    /// Makes the caller the owner of one that has none. Everyone else sees and changes what
    /// they did. A share that names the caller ends, because the owner needs none, and could
    /// otherwise be found among the people whose access they can end.
    ///
    /// # Errors
    /// Refuses as [`Self::take_over_refusal`] does, one that has an owner, and more than
    /// [`LIMIT`]. Propagates database and authorization failures.
    pub async fn take_over(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<(), Problem> {
        let account = account(principal)?;
        let authz = ctx.authz()?;
        // Holds back every change of members and access, before the row is locked.
        authz.write(tx, principal, &[], &[]).await?;
        self.one_at_a_time(tx, account).await?;
        let owner: Option<Option<Uuid>> = sqlx::query_scalar(self.sql(
            "SELECT account_id FROM {table}
             WHERE household_id=$1 AND id=$2 AND added AND deleted_at IS NULL FOR UPDATE",
        ))
        .bind(tx.household().uuid())
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(failed)?;
        let owner = owner.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        let refusal = match self.take_over_refusal(ctx, tx, id, account).await? {
            Some(CoreProblem::NotFound) => Some(CoreProblem::NotFound),
            _ if owner.is_some() => Some(CoreProblem::Conflict),
            refusal => refusal,
        };
        if let Some(refusal) = refusal {
            return Err(Problem::core(refusal));
        }
        self.room_for_one(tx, account).await?;
        let person = SubjectRef::new("core/account", account);
        let key = |relation| TupleKey::new(self.object(id), relation, person.clone());
        let owns = [TupleWrite::permanent(key("owner"))];
        let ends = [key("viewer"), key("editor")];
        authz.write(tx, principal, &owns, &ends).await?;
        sqlx::query(
            self.sql(
                "UPDATE {table} SET account_id=$3,left_at=NULL WHERE household_id=$1 AND id=$2",
            ),
        )
        .bind(tx.household().uuid())
        .bind(id)
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        Ok(())
    }

    /// Whether the caller may delete it. Holds back every change of members and access until
    /// the end of the transaction, before the row is locked.
    async fn owned(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<bool, Problem> {
        let authz = ctx.authz()?;
        authz.write(tx, principal, &[], &[]).await?;
        Ok(authz
            .check(tx, principal, "delete", &self.object(id))
            .await?)
    }

    /// Ends every share. It names everyone who can have one, because the core does not list a
    /// share that gives a guest nothing. The owner's own right stays, and the audit shows
    /// only what was there.
    async fn unshare(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<(), Problem> {
        let authz = ctx.authz()?;
        let home = ObjectRef::new("core/household", tx.household().uuid());
        let mut subjects = authz.list_subjects(tx, &home, "view").await?;
        subjects.push(SubjectRef::new("core/household", home.id).with_relation("edit"));
        let ends: Vec<_> = subjects
            .iter()
            .flat_map(|subject| {
                ["viewer", "editor"]
                    .map(|role| TupleKey::new(self.object(id), role, subject.clone()))
            })
            .collect();
        authz.write(tx, principal, &[], &ends).await?;
        Ok(())
    }

    async fn set_deleted(
        self,
        tx: &mut HouseholdTx,
        id: Uuid,
        to: &'static str,
        from: &'static str,
    ) -> Result<(), Problem> {
        let changed = sqlx::query(self.sql(&format!(
            "UPDATE {{table}} SET deleted_at={to}
             WHERE household_id=$1 AND id=$2 AND added AND {from}"
        )))
        .bind(tx.household().uuid())
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        // Another request was first.
        if changed.rows_affected() == 0 {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        Ok(())
    }
}

/// A table with the deleted rows of a module.
#[derive(Debug, Clone, Copy)]
pub struct DeletionTable {
    /// The table's name.
    pub table: &'static str,
    /// The column with the ID of the collection that the row was in.
    pub collection: &'static str,
    /// The column with the time of the deletion.
    pub time: &'static str,
    /// The `uuid[]` column with the accounts that [`Deletions::seen_by`] named.
    pub people: &'static str,
}

/// Who may still see what was deleted from an [`Added`] collection: those who saw the
/// collection then, and since. The rows are the module's own.
#[derive(Debug, Clone, Copy)]
pub struct Deletions {
    subscriber: &'static str,
    added: Added,
    tables: &'static [DeletionTable],
}

impl Deletions {
    /// The deletions in the collections of `added`. `subscriber` names the event subscriber
    /// and never changes, because its place among the events belongs to that name.
    ///
    /// # Panics
    /// When a table or column is not a plain lower-case name.
    #[must_use]
    pub const fn new(
        subscriber: &'static str,
        added: Added,
        tables: &'static [DeletionTable],
    ) -> Self {
        let mut at = 0;
        while at < tables.len() {
            let names = tables[at];
            super::plain(names.table);
            super::plain(names.collection);
            super::plain(names.time);
            super::plain(names.people);
            at += 1;
        }
        Self {
            subscriber,
            added,
            tables,
        }
    }

    /// Everyone who sees the collection now, its owner included, to store with a row that is
    /// deleted now. `None` for a private or household collection, where nobody comes later by
    /// a share.
    ///
    /// # Errors
    /// Refuses a collection that is unknown or deleted. Propagates database and authorization
    /// failures.
    pub async fn seen_by(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        collection: Option<Uuid>,
    ) -> Result<Option<Vec<Uuid>>, Problem> {
        let Some(id) = collection else {
            return Ok(None);
        };
        let added: Option<bool> = sqlx::query_scalar(self.added.sql(
            "SELECT added FROM {table} WHERE household_id=$1 AND id=$2 AND deleted_at IS NULL",
        ))
        .bind(tx.household().uuid())
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(failed)?;
        if !added.ok_or_else(|| Problem::core(CoreProblem::NotFound))? {
            return Ok(None);
        }
        Ok(Some(self.added.audience(ctx, tx, id).await?.accounts))
    }

    /// Adds the subscriber that hides older rows from people whose access ended, also when it
    /// is given back, and from those who left the household. `ctx` is set when the module
    /// starts.
    pub fn contribute(self, c: &mut Contributions, ctx: Arc<OnceLock<ModuleCtx>>) {
        let types = [
            "dev.stube.core.share.created",
            "dev.stube.core.share.updated",
            "dev.stube.core.share.deleted",
            "dev.stube.core.share.left",
            REMOVED,
        ];
        let handler = Arc::new(Shares {
            deletions: self,
            ctx,
        });
        c.add(EventSubscriber::new(self.subscriber, types, handler));
    }

    async fn hide(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        collection: Uuid,
        gained: &[Uuid],
        before: OffsetDateTime,
    ) -> Result<(), Problem> {
        let mut people = self.added.audience(ctx, tx, collection).await?.accounts;
        people.retain(|person| !gained.contains(person));
        for names in self.tables {
            let sql = names.sql(
                "UPDATE {table} SET {people}=ARRAY(
                     SELECT person FROM unnest({people}) AS person WHERE person=ANY($2))
                 WHERE {collection}=$1 AND {time}<$3 AND NOT {people}<@$2",
            );
            sqlx::query(sql)
                .bind(collection)
                .bind(&people)
                .bind(before)
                .execute(tx.conn())
                .await
                .map_err(failed)?;
        }
        Ok(())
    }

    /// Someone who left finds nothing older when they come back.
    async fn forget(
        self,
        tx: &mut HouseholdTx,
        who: Uuid,
        before: OffsetDateTime,
    ) -> Result<(), Problem> {
        for names in self.tables {
            let sql = names.sql(
                "UPDATE {table} SET {people}=array_remove({people},$1)
                 WHERE $1=ANY({people}) AND {time}<$2",
            );
            sqlx::query(sql)
                .bind(who)
                .bind(before)
                .execute(tx.conn())
                .await
                .map_err(failed)?;
        }
        Ok(())
    }
}

impl DeletionTable {
    fn sql(self, statement: &str) -> AssertSqlSafe<String> {
        AssertSqlSafe(
            statement
                .replace("{table}", self.table)
                .replace("{collection}", self.collection)
                .replace("{time}", self.time)
                .replace("{people}", self.people),
        )
    }
}

struct Shares {
    deletions: Deletions,
    ctx: Arc<OnceLock<ModuleCtx>>,
}

impl EventHandler for Shares {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let named = |field| event.data[field].as_str()?.parse::<GlobalId>().ok();
            let (deletions, added) = (self.deletions, self.deletions.added);
            if event.type_ == REMOVED {
                let account = named("account").ok_or_else(|| code("account"))?;
                let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
                let done = deletions.forget(tx, account.uuid(), event.time).await;
                return done.map_err(|_| code("deletions"));
            }
            let Some(collection) = named("object")
                .filter(|id| id.module() == added.module && id.type_name() == added.name)
            else {
                return Ok(());
            };
            let ctx = self.ctx.get().ok_or_else(|| code("not-ready"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            // An expired share ends without an event, so a new one counts, too.
            let gained = event.data["newly_viewing"].as_array().into_iter().flatten();
            let gained: Vec<Uuid> = gained
                .filter_map(|who| who.as_str()?.rsplit(':').next()?.parse().ok())
                .collect();
            deletions
                .hide(ctx, tx, collection.uuid(), &gained, event.time)
                .await
                .map_err(|_| code("deletions"))
        })
    }
}

const REMOVED: &str = "dev.stube.core.membership.removed";
const ACCOUNT_DELETED: &str = "dev.stube.core.account.deleted";

/// What happens to them when people come and go. It follows the private ones of
/// [`Collections`](super::Collections), except that a guest cannot use what they added.
impl Added {
    /// Those that this account owns and has not deleted, while it belongs to the household,
    /// also as a guest. For a job, which has no caller, such as an export.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn owned_by(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        account: AccountId,
    ) -> Result<Vec<Row>, Problem> {
        let home = [ObjectRef::new("core/household", tx.household().uuid())];
        let belongs = ctx.authz()?.check_batch_as(tx, account, "view", &home);
        if belongs.await? != [true] {
            return Ok(Vec::new());
        }
        sqlx::query_as(self.sql(
            "SELECT id,name,account_id,deleted_at FROM {table}
             WHERE household_id=$1 AND account_id=$2 AND added AND deleted_at IS NULL ORDER BY id",
        ))
        .bind(tx.household().uuid())
        .bind(account.uuid())
        .fetch_all(tx.conn())
        .await
        .map_err(failed)
    }

    /// Notes who left, and forgets it for who is back. `gone` left just now. The caller holds
    /// back changes of members.
    async fn note_leavers(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        gone: Option<Uuid>,
    ) -> Result<(), Problem> {
        let home = ObjectRef::new("core/household", tx.household().uuid());
        let members = ctx.authz()?.list_subjects(tx, &home, "view").await?;
        sqlx::query(self.sql(
            "UPDATE {table} SET left_at=CASE WHEN account_id=ANY($2) THEN NULL
               WHEN account_id=$3 THEN now() ELSE coalesce(left_at,now()) END
             WHERE household_id=$1 AND added AND account_id IS NOT NULL",
        ))
        .bind(home.id)
        .bind(members.iter().map(|member| member.id).collect::<Vec<_>>())
        .bind(gone)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        Ok(())
    }

    /// Whether it is shared with everyone in the household except guests. That each of them
    /// has a share by name does not count: who joins later would not see it.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn seen_by_household(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        id: Uuid,
    ) -> Result<bool, Problem> {
        let everyone = SubjectRef::new("core/household", tx.household().uuid());
        let everyone = everyone.with_relation("edit");
        let object = self.object(id);
        Ok(ctx.authz()?.has_subject(tx, &object, &everyone).await?)
    }

    /// Who sees it now.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn audience(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        id: Uuid,
    ) -> Result<Audience, Problem> {
        let household = self.seen_by_household(ctx, tx, id).await?;
        let object = self.object(id);
        let viewers = ctx.authz()?.list_subjects(tx, &object, "view").await?;
        let accounts = viewers.iter().map(|viewer| viewer.id).collect();
        Ok(Audience {
            household,
            accounts,
        })
    }

    /// Whether anyone but `owner` can see it now. A guest cannot, whatever names them.
    async fn seen_by_others(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        id: Uuid,
        owner: Option<Uuid>,
    ) -> Result<bool, Problem> {
        let object = self.object(id);
        let viewers = ctx.authz()?.list_subjects(tx, &object, "view").await?;
        Ok(viewers.iter().any(|viewer| Some(viewer.id) != owner))
    }

    /// Whether the export of its owner may hold it. A guest reads nothing that others can go
    /// on adding to. One that nobody else sees is only theirs.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn may_export(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        owner: AccountId,
        id: Uuid,
    ) -> Result<bool, Problem> {
        let object = [self.object(id)];
        let reads = ctx.authz()?.check_batch_as(tx, owner, "view", &object);
        if reads.await? == [true] {
            return Ok(true);
        }
        let shared = self.seen_by_others(ctx, tx, id, Some(owner.uuid()));
        Ok(!shared.await?)
    }

    /// Notes since when nobody sees one that has no owner. It is kept as long as one whose
    /// owner left, so that a person who is a guest for a day finds it again.
    async fn note_unseen(self, ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), Problem> {
        let ids: Vec<Uuid> =
            sqlx::query_scalar(self.sql(
                "SELECT id FROM {table} WHERE household_id=$1 AND added AND account_id IS NULL",
            ))
            .bind(tx.household().uuid())
            .fetch_all(tx.conn())
            .await
            .map_err(failed)?;
        for id in ids {
            let seen = self.seen_by_others(ctx, tx, id, None).await?;
            sqlx::query(self.sql(
                "UPDATE {table} SET left_at=CASE WHEN $3 THEN NULL ELSE coalesce(left_at,now()) END
                 WHERE household_id=$1 AND id=$2",
            ))
            .bind(tx.household().uuid())
            .bind(id)
            .bind(seen)
            .execute(tx.conn())
            .await
            .map_err(failed)?;
        }
        Ok(())
    }

    /// Ends what a deleted account had, and what was deleted or left too long ago. One that
    /// others can see stays for them without an owner. The rest is removed for good. The
    /// access that the core keeps for a return goes in both cases.
    async fn purge(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        scope: &TxScope,
        account: Option<Uuid>,
    ) -> Result<(), Problem> {
        let ended: Vec<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(self.sql(
            "SELECT id,account_id,deleted_at IS NOT NULL FROM {table}
             WHERE household_id=$1 AND added
               AND (account_id=$2 OR ($2 IS NULL
                 AND least(left_at,deleted_at)<=now()-make_interval(days=>$3))) FOR UPDATE",
        ))
        .bind(tx.household().uuid())
        .bind(account)
        .bind(KEPT_DAYS)
        .fetch_all(tx.conn())
        .await
        .map_err(failed)?;
        for (id, owner, deleted) in ended {
            let object = self.object(id);
            if let (Some(owner), false) = (owner, deleted)
                && self.seen_by_others(ctx, tx, id, Some(owner)).await?
            {
                let owner = SubjectRef::new("core/account", owner);
                let owns = [TupleKey::new(object, "owner", owner)];
                ctx.authz()?.write_scoped(tx, scope, &[], &owns).await?;
                sqlx::query(self.sql(
                    "UPDATE {table} SET account_id=NULL,left_at=NULL
                     WHERE household_id=$1 AND id=$2",
                ))
                .bind(tx.household().uuid())
                .bind(id)
                .execute(tx.conn())
                .await
                .map_err(failed)?;
                continue;
            }
            ctx.authz()?
                .remove_object_scoped(tx, scope, &object)
                .await?;
            self.unfound(ctx, tx, id).await?;
            sqlx::query(self.sql("DELETE FROM {table} WHERE household_id=$1 AND id=$2"))
                .bind(tx.household().uuid())
                .bind(id)
                .execute(tx.conn())
                .await
                .map_err(failed)?;
        }
        Ok(())
    }

    /// Brings everything in line with who belongs to the household, also when an event about
    /// it never came.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn tidy(self, ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
        let mut tx = ctx.begin(scope).await?;
        self.tidy_in(ctx, &mut tx, scope).await?;
        tx.commit().await
    }

    /// As [`Self::tidy`], in this transaction.
    ///
    /// # Errors
    /// Propagates database and authorization failures.
    pub async fn tidy_in(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        scope: &TxScope,
    ) -> Result<(), Problem> {
        // Holds back every change of members and access until this one is done.
        ctx.authz()?.write_scoped(tx, scope, &[], &[]).await?;
        self.note_leavers(ctx, tx, None).await?;
        self.note_unseen(ctx, tx).await?;
        self.purge(ctx, tx, scope, None).await
    }

    async fn follow(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        scope: &TxScope,
        event: &EventEnvelope,
    ) -> Result<(), Problem> {
        let account = event.data["account"].as_str();
        let account = account.and_then(|id| id.parse::<GlobalId>().ok());
        let account = account
            .ok_or_else(|| Problem::core(CoreProblem::Validation))?
            .uuid();
        ctx.authz()?.write_scoped(tx, scope, &[], &[]).await?;
        if event.type_ == ACCOUNT_DELETED {
            return self.purge(ctx, tx, scope, Some(account)).await;
        }
        let gone = (event.type_ == REMOVED).then_some(account);
        self.note_leavers(ctx, tx, gone).await
    }

    /// Follows who belongs to the household, also while the module is off, and tidies up each
    /// day. `ctx` is set when the module starts and when its worker is ready.
    pub fn contribute(self, c: &mut Contributions, ctx: Arc<OnceLock<ModuleCtx>>) {
        let name = format!("{}.{}", self.module, self.name);
        let owners = Arc::new(Owners(self, ctx));
        let types = [
            "dev.stube.core.membership.created",
            REMOVED,
            ACCOUNT_DELETED,
        ];
        c.add(EventSubscriber::new(name.clone(), types, owners.clone()));
        c.add(JobKind::new(&name, owners).lease(Lease::from_secs(300)));
        c.add(RecurringJob::new(&name, &name, "47 3 * * *").per_household());
    }
}

struct Owners(Added, Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Owners {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let ctx = self.1.get().ok_or_else(|| code("not-ready"))?;
            let scope = delivery.household_scope().cloned();
            let (Some(scope), Some(tx)) = (scope, delivery.household_tx()) else {
                return Err(code("wrong-scope"));
            };
            let done = self.0.follow(ctx, tx, &scope, event).await;
            done.map_err(|_| code("owners"))
        })
    }
}

impl JobHandler for Owners {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let (added, ctx) = (self.0, self.1.clone());
        Box::pin(async move {
            if let (Some(ctx), Some(scope)) = (ctx.get(), job.scope())
                && added.tidy(ctx, &scope).await.is_ok()
            {
                return JobOutcome::Done;
            }
            JobOutcome::Retry {
                after: None,
                code: code("owners"),
            }
        })
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}
