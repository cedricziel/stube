//! One collection that a household shares, and a private one for each member. A collection
//! decides who reads and changes its items; an item has no access rule of its own.
//!
//! This file names nothing of the module, so that another one can use it.
use stube_sdk::{
    CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem,
    authz::{AuthzTypeDef, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx::{self, AssertSqlSafe},
};
use uuid::Uuid;

/// What a module calls its collections.
#[derive(Debug)]
pub(crate) struct Collections {
    pub(crate) module: &'static str,
    /// The local name of the object type.
    pub(crate) name: &'static str,
    /// Has `household_id`, `id` and `account_id`, which is null for the shared one.
    pub(crate) table: &'static str,
}

/// The collections on which a caller holds the permission that they asked for.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Opened {
    pub(crate) shared: Option<Uuid>,
    pub(crate) private: Option<Uuid>,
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
            self.complete(ctx, tx, principal).await?;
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
        principal: &Principal,
    ) -> Result<(), Problem> {
        let household = home(tx);
        let authz = ctx.authz()?;
        // Holds back every change of members and access until this one is done.
        authz.write(tx, principal, &[], &[]).await?;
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
        authz.write(tx, principal, &add, &[]).await?;
        Ok(())
    }
}
