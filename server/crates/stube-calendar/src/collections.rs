//! One collection that a household shares, and a private one for each member. A collection
//! decides who reads and changes its items; an item has no access rule of its own.
//!
//! This file names nothing of the module, so that another one can use it.
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_sdk::{
    AccountId, BoxFuture, Contributions, CoreProblem, GlobalId, HouseholdTx, ModuleCtx, Principal,
    Problem, TxScope,
    authz::{AuthzTypeDef, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx::{self, AssertSqlSafe},
    events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber},
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
};
use uuid::Uuid;

/// What a module calls its collections.
#[derive(Debug)]
pub(crate) struct Collections {
    pub(crate) module: &'static str,
    /// The local name of the object type.
    pub(crate) name: &'static str,
    /// Has `household_id`, `id`, `left_at` and `account_id`, which is null for the shared one.
    /// Deleting a row deletes its items.
    pub(crate) table: &'static str,
}

/// How long the private one of someone who left is kept for their return.
const KEPT_DAYS: i32 = 30;

/// The collections on which a caller holds the permission that they asked for.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Opened {
    pub(crate) shared: Option<Uuid>,
    pub(crate) private: Option<Uuid>,
}

/// Who the audit names for a change of access.
#[derive(Clone, Copy)]
enum Actor<'a> {
    Person(&'a Principal),
    Module(&'a TxScope),
}

fn home(tx: &HouseholdTx) -> ObjectRef {
    ObjectRef::new("core/household", tx.household().uuid())
}

impl Collections {
    /// Nobody can share a collection, and managing the household gives no access to one.
    pub(crate) fn authz_type(&self) -> AuthzTypeDef {
        AuthzTypeDef::new(self.name)
            .relation("owner", [SubjectType::ACCOUNT])
            .relation("member", [SubjectType::HOUSEHOLD_EDIT])
            .permission("view", ["owner", "member"])
            .permission("edit", ["owner", "member"])
            .visibility("view")
    }

    fn object(&self, id: Uuid) -> ObjectRef {
        ObjectRef::new(format!("{}/{}", self.module, self.name), id)
    }

    fn sql(&self, statement: &str) -> AssertSqlSafe<String> {
        AssertSqlSafe(statement.replace("{table}", self.table))
    }

    /// The collections that the caller may use. All other access goes through these two.
    pub(crate) async fn open(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
    ) -> Result<Opened, Problem> {
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?
            .uuid();
        let mut found = self.find(tx, account).await?;
        let household = home(tx);
        if found.len() < 2
            && ctx
                .authz()?
                .check(tx, principal, "edit", &household)
                .await?
        {
            self.complete(ctx, tx, Actor::Person(principal)).await?;
            found = self.find(tx, account).await?;
        }
        let objects: Vec<_> = found.iter().map(|(id, _)| self.object(*id)).collect();
        let held = ctx
            .authz()?
            .check_batch(tx, principal, permission, &objects)
            .await?;
        let mut opened = Opened::default();
        for ((id, owner), _) in found.into_iter().zip(held).filter(|(_, held)| *held) {
            match owner {
                Some(_) => opened.private = Some(id),
                None => opened.shared = Some(id),
            }
        }
        Ok(opened)
    }

    async fn find(
        &self,
        tx: &mut HouseholdTx,
        account: Uuid,
    ) -> Result<Vec<(Uuid, Option<Uuid>)>, Problem> {
        sqlx::query_as(self.sql(
            "SELECT id,account_id FROM {table}
             WHERE household_id=$1 AND (account_id IS NULL OR account_id=$2)",
        ))
        .bind(tx.household().uuid())
        .bind(account)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))
    }

    /// Makes what is missing for every member except guests at once. One for the caller alone
    /// would tell who reads the audit when each person first came here.
    async fn complete(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        actor: Actor<'_>,
    ) -> Result<(), Problem> {
        let household = home(tx);
        let authz = ctx.authz()?;
        // Holds back every change of members and access until this one is done.
        write(ctx, tx, actor, &[]).await?;
        let members = authz.list_subjects(tx, &household, "edit").await?;
        let owners: Vec<Option<Uuid>> = std::iter::once(None)
            .chain(
                members
                    .iter()
                    .filter(|member| member.type_name == "core/account")
                    .map(|member| Some(member.id)),
            )
            .collect();
        let ids: Vec<_> = owners.iter().map(|_| Uuid::now_v7()).collect();
        let made: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(self.sql(
            "INSERT INTO {table}(household_id,id,account_id)
             SELECT $1,id,account_id FROM unnest($2::uuid[],$3::uuid[]) AS n(id,account_id)
             ON CONFLICT DO NOTHING RETURNING id,account_id",
        ))
        .bind(household.id)
        .bind(ids)
        .bind(owners)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let add: Vec<_> = made
            .into_iter()
            .map(|(id, owner)| {
                let (relation, subject) = match owner {
                    Some(account) => ("owner", SubjectRef::new("core/account", account)),
                    None => (
                        "member",
                        SubjectRef::new("core/household", household.id).with_relation("edit"),
                    ),
                };
                TupleWrite::permanent(TupleKey::new(self.object(id), relation, subject))
            })
            .collect();
        write(ctx, tx, actor, &add).await
    }
}

impl Collections {
    /// The private collection of this account, while the account can use it. For a job, which
    /// has no caller.
    pub(crate) async fn private_of(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        account: AccountId,
    ) -> Result<Option<Uuid>, Problem> {
        let found = self.find(tx, account.uuid()).await?;
        let Some((id, _)) = found.into_iter().find(|(_, owner)| owner.is_some()) else {
            return Ok(None);
        };
        let held = ctx
            .authz()?
            .check_batch_as(tx, account, "view", &[self.object(id)])
            .await?;
        Ok((held == [true]).then_some(id))
    }
}

async fn write(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    actor: Actor<'_>,
    add: &[TupleWrite],
) -> Result<(), Problem> {
    let authz = ctx.authz()?;
    match actor {
        Actor::Person(principal) => authz.write(tx, principal, add, &[]).await?,
        Actor::Module(scope) => authz.write_scoped(tx, scope, add, &[]).await?,
    }
    Ok(())
}

impl Collections {
    /// Notes who left, and forgets it for who is back. `gone` left just now. It looks at who
    /// belongs to the household now, so a late or repeated event does no harm. The caller
    /// holds back changes of members.
    async fn note_leavers(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        gone: Option<Uuid>,
    ) -> Result<(), Problem> {
        let household = home(tx);
        let members = ctx.authz()?.list_subjects(tx, &household, "view").await?;
        sqlx::query(self.sql(
            "UPDATE {table} SET left_at=CASE WHEN account_id=ANY($2) THEN NULL
               WHEN account_id=$3 THEN now() ELSE coalesce(left_at,now()) END
             WHERE household_id=$1 AND account_id IS NOT NULL",
        ))
        .bind(household.id)
        .bind(members.iter().map(|member| member.id).collect::<Vec<_>>())
        .bind(gone)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        Ok(())
    }

    /// Deletes the private collections of a deleted account, or those whose owner left too
    /// long ago, with the access that the core keeps for a return.
    async fn delete(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        scope: &TxScope,
        account: Option<Uuid>,
    ) -> Result<(), Problem> {
        let ids: Vec<Uuid> = sqlx::query_scalar(self.sql(
            "SELECT id FROM {table} WHERE household_id=$1
               AND (account_id=$2 OR ($2 IS NULL AND left_at<=now()-make_interval(days=>$3)))",
        ))
        .bind(tx.household().uuid())
        .bind(account)
        .bind(KEPT_DAYS)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        for id in ids {
            let object = self.object(id);
            ctx.authz()?
                .remove_object_scoped(tx, scope, &object)
                .await?;
            sqlx::query(self.sql("DELETE FROM {table} WHERE household_id=$1 AND id=$2"))
                .bind(tx.household().uuid())
                .bind(id)
                .execute(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
        }
        Ok(())
    }

    /// Brings everything in line with who belongs to the household, also when an event about
    /// it never came.
    pub(crate) async fn tidy(&self, ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
        let mut tx = ctx.begin(scope).await?;
        self.complete(ctx, &mut tx, Actor::Module(scope)).await?;
        self.note_leavers(ctx, &mut tx, None).await?;
        self.delete(ctx, &mut tx, scope, None).await?;
        tx.commit().await
    }

    async fn follow(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        scope: &TxScope,
        event: &EventEnvelope,
    ) -> Result<(), Problem> {
        let account = event.data["account"]
            .as_str()
            .and_then(|id| id.parse::<GlobalId>().ok())
            .ok_or_else(|| Problem::core(CoreProblem::Validation))?
            .uuid();
        if event.type_ == ACCOUNT_DELETED {
            return self.delete(ctx, tx, scope, Some(account)).await;
        }
        let removed = event.type_ == REMOVED;
        let on = ctx.household_modules();
        if !removed && on.is_enabled(event.household, self.module).await? {
            self.complete(ctx, tx, Actor::Module(scope)).await?;
        } else {
            // Holds back changes of members, as completing does.
            write(ctx, tx, Actor::Module(scope), &[]).await?;
        }
        // Also while the module is off: the event comes once.
        self.note_leavers(ctx, tx, removed.then_some(account)).await
    }
}

const REMOVED: &str = "dev.stube.core.membership.removed";
const ACCOUNT_DELETED: &str = "dev.stube.core.account.deleted";

/// Follows who belongs to the household.
pub(crate) fn contribute(
    c: &mut Contributions,
    collections: &'static Collections,
    ctx: Arc<OnceLock<ModuleCtx>>,
) {
    c.add(EventSubscriber::new(
        format!("{}.members", collections.module),
        [
            "dev.stube.core.membership.created",
            // A guest who becomes a member.
            "dev.stube.core.membership.updated",
            REMOVED,
            ACCOUNT_DELETED,
        ],
        Arc::new(Members(collections, ctx.clone())),
    ));
    let job = format!("{}.members", collections.module);
    c.add(JobKind::new(&job, Arc::new(Members(collections, ctx))).lease(Duration::from_secs(300)));
    c.add(RecurringJob::new(&job, &job, "41 3 * * *").per_household());
}

struct Members(&'static Collections, Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Members {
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
            done.map_err(|_| code("members"))
        })
    }
}

impl JobHandler for Members {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let (collections, ctx) = (self.0, self.1.clone());
        Box::pin(async move {
            if let (Some(ctx), Some(scope)) = (ctx.get(), job.scope())
                && collections.tidy(ctx, &scope).await.is_ok()
            {
                return JobOutcome::Done;
            }
            JobOutcome::Retry {
                after: None,
                code: code("members"),
            }
        })
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}
