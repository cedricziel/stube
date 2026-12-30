//! Shared household tasks.

use std::sync::{Arc, OnceLock};

use futures_util::TryStreamExt as _;
use serde_json::json;
use stube_sdk::{
    BoxFuture, Capability, Contributions, GlobalId, Manifest, Migration, Module, ModuleCtx,
    ModuleError, ObjectResolver, ObjectSummary, Problem, TxScope,
    authz::AuthzTypeDef,
    db::sqlx::{self, AssertSqlSafe},
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
    settings::SettingsSchema,
    surface::{ClientSurface, NavEntry},
    time::OffsetDateTime,
};
use uuid::Uuid;

mod api;
mod batch;
pub mod chores;
mod corrections;
mod deletions;
mod lists;
mod moves;
mod search;
pub mod shopping;
mod store;

pub use store::Store;
use store::{HOUSEHOLD, PRIVATE};

#[cfg(test)]
mod tests;

/// The same in every household, so that it does not tell whether anyone has a private task.
const NOTE: &str = "Private task lists are not part of a household export. \
Each member can export their own under their account.\n";

/// The household Tasks module.
#[derive(Debug, Default)]
pub struct Tasks(Arc<OnceLock<ModuleCtx>>);

fn item_type() -> AuthzTypeDef {
    AuthzTypeDef::new("item")
        .permission("view", ["household:edit"])
        .permission("edit", ["household:edit"])
        .visibility("view")
}

impl Module for Tasks {
    fn manifest(&self) -> Manifest {
        Manifest::new("tasks", env!("CARGO_PKG_VERSION"))
            .contract("^1.35")
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Jobs,
                Capability::Events,
                Capability::Mcp,
                Capability::Search,
            ])
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.0
                .set(ctx)
                .map_err(|_| ModuleError("Tasks already started".into()))
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        let _ = self.0.set(ctx);
        Ok(())
    }

    fn call_tool<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            let ctx = self
                .0
                .get()
                .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::Internal))?;
            api::call(ctx, call, action, args).await
        })
    }

    fn call_target<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(
            async move { moves::question(self.0.get()?, call.principal(), action, args).await },
        )
    }

    fn migrations(&self) -> &'static [Migration] {
        &[
            Migration {
                version: 1,
                name: "shopping",
                sql: include_str!("../migrations/0001_shopping.sql"),
            },
            Migration {
                version: 2,
                name: "chores",
                sql: include_str!("../migrations/0002_chores.sql"),
            },
            Migration {
                version: 3,
                name: "lists",
                sql: include_str!("../migrations/0003_lists.sql"),
            },
            Migration {
                version: 4,
                name: "chore_revision",
                sql: include_str!("../migrations/0004_chore_revision.sql"),
            },
            Migration {
                version: 5,
                name: "deletions",
                sql: include_str!("../migrations/0005_deletions.sql"),
            },
            Migration {
                version: 6,
                name: "list_deletion",
                sql: include_str!("../migrations/0006_list_deletion.sql"),
            },
            Migration {
                version: 7,
                name: "list_owners",
                sql: include_str!("../migrations/0007_list_owners.sql"),
            },
            Migration {
                version: 8,
                name: "private_list",
                sql: include_str!("../migrations/0008_private_list.sql"),
            },
        ]
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        api::contribute(contributions)?;
        deletions::contribute(contributions, self.0.clone());
        search::contribute(contributions, &self.0);
        contributions.add(item_type());
        contributions.add(lists::list_type());
        contributions.add(PRIVATE.authz_type());
        PRIVATE.contribute(contributions, self.0.clone());
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(lists::Resolver));
        contributions.add(chores::chore_type());
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(chores::Resolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(Self::default()));
        contributions.add::<Box<dyn Exporter>>(Box::new(Self::default()));
        contributions.add(stube_web_embed::bundle!("web/dist"));
        contributions.add(
            ClientSurface::new()
                .nav_entry(NavEntry::new("Tasks", "list").named("de", "Aufgaben"))
                .route("/tasks/shopping")
                .route("/tasks/chores")
                .route("/tasks/lists/{id}"),
        );
        let empty = json!({"type":"object","properties":{},"additionalProperties":false});
        contributions.add(SettingsSchema::new(empty.clone(), empty));
        Ok(())
    }
}

impl ObjectResolver for Tasks {
    fn object_type(&self) -> &'static str {
        "tasks/item"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            // The host checked view on this batch. RLS excludes foreign and missing rows.
            let wanted: Vec<_> = ids
                .iter()
                .filter(|id| id.module() == "tasks" && id.type_name() == "item")
                .map(GlobalId::uuid)
                .collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime, Option<Uuid>)> =
                sqlx::query_as(AssertSqlSafe(format!(
                    "SELECT id,label,updated_at,list_id FROM shopping_items
                 WHERE id = ANY($1) AND deleted_at IS NULL AND {HOUSEHOLD}"
                )))
                .bind(wanted)
                .fetch_all(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, label, updated, list_id)| {
                    let global = GlobalId::from_parts("tasks", "item", id)
                        .map_err(|e| Problem::internal(&e))?;
                    Ok(ObjectSummary::new(
                        global,
                        self.object_type(),
                        label,
                        "list",
                        updated,
                        list_id.map_or_else(
                            || "/tasks/shopping".to_owned(),
                            |id| format!("/tasks/lists/stube:tasks:list:{id}"),
                        ),
                    ))
                })
                .collect()
        })
    }
}

const FORMATS: &[ExportFormat] = &[ExportFormat::new("json", "RFC 8259", "json")];

impl Exporter for Tasks {
    fn formats(&self) -> &'static [ExportFormat] {
        FORMATS
    }

    fn export<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        target: ExportTarget,
        out: &'a mut dyn ExportSink,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let mut tx = ctx.begin(scope).await?;
            let (own, tasks, lists) = match target {
                ExportTarget::Household => {
                    let mut note = out.file("tasks/private.txt").await?;
                    note.write_all(NOTE.as_bytes())?;
                    (
                        None,
                        HOUSEHOLD.to_owned(),
                        "id IN (SELECT id FROM household_lists)".to_owned(),
                    )
                }
                ExportTarget::Account(account) => {
                    let Some(id) = PRIVATE.private_of(ctx, &mut tx, account).await? else {
                        return Ok(());
                    };
                    (
                        Some(account),
                        format!("list_id='{id}'"),
                        format!("id='{id}'"),
                    )
                }
                _ => return Ok(()),
            };
            // Lists are read last and cannot be deleted meanwhile, so every exported
            // task has its list.
            lists::hold_for_export(&mut tx).await?;
            chores::export(ctx, &mut tx, own, &tasks, out).await?;
            for (path, sql) in [
                (
                    "tasks/shopping.json",
                    format!(
                        "SELECT json_build_object('id', id, 'label', label,
                         'checked', checked, 'revision', revision, 'list_id', list_id)::text
                 FROM shopping_items WHERE deleted_at IS NULL AND {tasks} ORDER BY id"
                    ),
                ),
                (
                    "tasks/lists.json",
                    format!(
                        "SELECT json_build_object('id',id,'name',name,'revision',revision,'legacy',legacy)::text FROM lists WHERE deleted_at IS NULL AND {lists} ORDER BY id"
                    ),
                ),
            ] {
                let mut file = out.file(path).await?;
                file.write_all(b"[")?;
                let mut rows = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql)).fetch(tx.conn());
                let mut first = true;
                while let Some(row) = rows.try_next().await.map_err(|e| Problem::internal(&e))? {
                    if !first {
                        file.write_all(b",")?;
                    }
                    file.write_all(row.as_bytes())?;
                    first = false;
                }
                drop(rows);
                file.write_all(b"]")?;
            }
            tx.commit().await
        })
    }
}
