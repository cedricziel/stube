//! Owner-only personal workflow rules for household actions.

use stube_sdk::{
    Actor, BoxFuture, Capability, Contributions, ExportFormat, ExportSink, ExportTarget, Exporter,
    GlobalId, Manifest, Migration, Module, ModuleCtx, ModuleError, ObjectResolver, ObjectSummary,
    Problem, TxScope,
    authz::{AuthzTypeDef, MAX_BATCH, ObjectRef, SubjectType as S},
    db::sqlx,
    settings::SettingsSchema,
    time::OffsetDateTime,
};
use uuid::Uuid;

const MODULE: &str = "workflows";
const READ_SCOPE: &str = "workflows:read";
const FORMATS: &[ExportFormat] = &[ExportFormat::new("json", "RFC 8259", "json")];
const NOTE: &str = "Workflow rules are private to their owner and are not part of a household \
export. Each member can export their own under their account.\n";

/// The personal Workflows module.
#[derive(Debug, Default, Clone, Copy)]
pub struct Workflows;

fn rule_type() -> AuthzTypeDef {
    AuthzTypeDef::new("rule")
        .relation("owner", [S::ACCOUNT])
        .permission("view", ["owner"])
        .permission("manage", ["owner"])
        .visibility("view")
}

impl Module for Workflows {
    fn manifest(&self) -> Manifest {
        Manifest::new(MODULE, env!("CARGO_PKG_VERSION"))
            .contract("^1.52")
            .default_enabled(false)
            .capabilities(&[Capability::Db, Capability::Authz])
    }

    fn migrations(&self) -> &'static [Migration] {
        &[Migration {
            version: 1,
            name: "rules",
            sql: include_str!("../migrations/0001_rules.sql"),
        }]
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(rule_type());
        out.add::<Box<dyn ObjectResolver>>(Box::new(RuleResolver));
        out.add::<Box<dyn Exporter>>(Box::new(*self));
        let empty = serde_json::json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        });
        out.add(SettingsSchema::new(empty.clone(), empty));
        Ok(())
    }
}

struct RuleResolver;

impl ObjectResolver for RuleResolver {
    fn object_type(&self) -> &'static str {
        "workflows/rule"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let Actor::Principal(caller) = scope.actor() else {
                return Ok(Vec::new());
            };
            if !caller.scopes().has(READ_SCOPE) {
                return Ok(Vec::new());
            }
            let Some(account) = caller.account_id() else {
                return Ok(Vec::new());
            };
            let wanted: Vec<Uuid> = ids
                .iter()
                .filter(|id| id.module() == MODULE && id.type_name() == "rule")
                .map(GlobalId::uuid)
                .collect();
            if wanted.is_empty() {
                return Ok(Vec::new());
            }
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
                "SELECT id, label, updated_at FROM rules \
                 WHERE id = ANY($1) AND owner_account_id = $2 ORDER BY id",
            )
            .bind(&wanted)
            .bind(account.uuid())
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            if rows.is_empty() {
                tx.commit().await?;
                return Ok(Vec::new());
            }
            let objects: Vec<ObjectRef> = rows
                .iter()
                .map(|(id, _, _)| ObjectRef::new("workflows/rule", *id))
                .collect();
            let owned = ctx
                .authz()?
                .check_batch(&mut tx, caller, "manage", &objects)
                .await?;
            tx.commit().await?;
            rows.into_iter()
                .zip(owned)
                .filter(|(_, owned)| *owned)
                .map(|((id, label, updated_at), _)| {
                    let global = GlobalId::from_parts(MODULE, "rule", id)
                        .map_err(|error| Problem::internal(&error))?;
                    Ok(ObjectSummary::new(
                        global,
                        "workflows/rule",
                        label,
                        "list",
                        updated_at,
                        "/workflows",
                    ))
                })
                .collect()
        })
    }
}

impl Exporter for Workflows {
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
            match target {
                ExportTarget::Household => {
                    out.file("workflows/private.txt")
                        .await?
                        .write_all(NOTE.as_bytes())?;
                }
                ExportTarget::Account(account) => {
                    let limit =
                        i64::try_from(MAX_BATCH).map_err(|error| Problem::internal(&error))?;
                    let mut after: Option<Uuid> = None;
                    loop {
                        let mut tx = ctx.begin(scope).await?;
                        let rows: Vec<(Uuid, String, String, bool, i64)> = sqlx::query_as(
                            "SELECT id, label, list_id, enabled, revision FROM rules \
                             WHERE owner_account_id = $1 \
                             AND ($2::uuid IS NULL OR id > $2) \
                             ORDER BY id LIMIT $3",
                        )
                        .bind(account.uuid())
                        .bind(after)
                        .bind(limit)
                        .fetch_all(tx.conn())
                        .await
                        .map_err(|error| Problem::internal(&error))?;
                        let Some(last_id) = rows.last().map(|(id, ..)| *id) else {
                            tx.commit().await?;
                            break;
                        };
                        let objects: Vec<ObjectRef> = rows
                            .iter()
                            .map(|(id, ..)| ObjectRef::new("workflows/rule", *id))
                            .collect();
                        let owned = ctx
                            .authz()?
                            .check_batch_as(&mut tx, account, "manage", &objects)
                            .await?;
                        tx.commit().await?;
                        after = Some(last_id);
                        for ((id, label, list_id, enabled, revision), _) in
                            rows.into_iter().zip(owned).filter(|(_, owned)| *owned)
                        {
                            let rule = serde_json::json!({
                                "id": id.to_string(),
                                "label": label,
                                "list_id": list_id,
                                "enabled": enabled,
                                "revision": revision,
                            });
                            let bytes = serde_json::to_vec_pretty(&rule)
                                .map_err(|error| Problem::internal(&error))?;
                            out.file(&format!("workflows/rules/{id}.json"))
                                .await?
                                .write_all(&bytes)?;
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        })
    }
}
