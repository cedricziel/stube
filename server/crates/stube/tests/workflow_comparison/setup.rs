//! Test modules and fixtures for the host comparison service.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::json;
use stube_sdk::actions::{ActionCall, ActionDescriptor, ActionError, ActionHandler};
use stube_sdk::authz::{AuthzTypeDef, SubjectType};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::records::{ComparisonSource, FieldKind, Role, SchemaChange, Value as Cell};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, GlobalId, HouseholdId, HouseholdTx, Manifest,
    Migration, Module, ModuleCtx, ModuleError, ObjectResolver, ObjectSummary, Principal, Problem,
    TxScope,
};
use uuid::Uuid;

use crate::fixture::gid;
use crate::parity::Fixture;

pub(crate) const UPDATED: &str = "dev.stube.records.record.updated";
pub(crate) const CONSUMER: &str = "rules.stock";
pub(crate) const PLAIN_CONSUMER: &str = "rules.plain";
pub(crate) const RIVAL_CONSUMER: &str = "rivals.stock";
pub(crate) const ACTION: &str = "lists.add-item";
pub(crate) const MAPPED_ACTION: &str = "lists.add-mapped";
pub(crate) const READ_SCOPE: &str = "pantry:read";
pub(crate) const WRITE_SCOPE: &str = "lists:write";

type CtxCell = Arc<Mutex<Option<ModuleCtx>>>;

fn captured() -> CtxCell {
    Arc::new(Mutex::new(None))
}

fn context(cell: &CtxCell) -> ModuleCtx {
    cell.lock().unwrap().clone().unwrap()
}

fn capture(cell: &CtxCell, ctx: ModuleCtx) {
    *cell.lock().unwrap() = Some(ctx);
}

struct Ignore;

impl EventHandler for Ignore {
    fn handle<'a>(
        &'a self,
        _: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async { Ok(()) })
    }
}

struct Rules(CtxCell);

impl Module for Rules {
    fn manifest(&self) -> Manifest {
        Manifest::new("rules", "0.1.0")
            .contract("^1")
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Events,
                Capability::RecordComparisons,
            ])
    }

    fn migrations(&self) -> &'static [Migration] {
        &[Migration {
            version: 1,
            name: "own",
            sql: "CREATE TABLE own_rows (household_id uuid NOT NULL, id uuid NOT NULL, \
                  PRIMARY KEY (household_id, id)); \
                  SELECT core.enable_tenant_isolation('own_rows'::regclass);",
        }]
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(EventSubscriber::new(CONSUMER, [UPDATED], Arc::new(Ignore)).record_matches());
        out.add(EventSubscriber::new(
            PLAIN_CONSUMER,
            [UPDATED],
            Arc::new(Ignore),
        ));
        Ok(())
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        let cell = self.0.clone();
        Box::pin(async move {
            capture(&cell, ctx);
            Ok(())
        })
    }
}

struct Rivals(CtxCell);

impl Module for Rivals {
    fn manifest(&self) -> Manifest {
        Manifest::new("rivals", "0.1.0")
            .contract("^1")
            .capabilities(&[
                Capability::Db,
                Capability::Events,
                Capability::RecordComparisons,
            ])
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(EventSubscriber::new(RIVAL_CONSUMER, [UPDATED], Arc::new(Ignore)).record_matches());
        Ok(())
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        let cell = self.0.clone();
        Box::pin(async move {
            capture(&cell, ctx);
            Ok(())
        })
    }
}

struct Pantry(CtxCell);

impl Module for Pantry {
    fn manifest(&self) -> Manifest {
        Manifest::new("pantry", "0.1.0")
            .contract("^1")
            .capabilities(&[
                Capability::Records,
                Capability::RecordComparisons,
                Capability::Db,
                Capability::Authz,
            ])
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        let cell = self.0.clone();
        Box::pin(async move {
            capture(&cell, ctx);
            Ok(())
        })
    }
}

struct Plain(CtxCell);

impl Module for Plain {
    fn manifest(&self) -> Manifest {
        Manifest::new("plain", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Records, Capability::Db, Capability::Authz])
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        let cell = self.0.clone();
        Box::pin(async move {
            capture(&cell, ctx);
            Ok(())
        })
    }
}

struct Lists(CtxCell);

fn list_type() -> AuthzTypeDef {
    AuthzTypeDef::new("list")
        .relation("owner", [SubjectType::ACCOUNT])
        .permission("view", ["owner"])
        .visibility("view")
}

struct ListResolver;

impl ObjectResolver for ListResolver {
    fn object_type(&self) -> &'static str {
        "lists/list"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let ids: Vec<Uuid> = ids
                .iter()
                .filter(|id| id.module() == "lists" && id.type_name() == "list")
                .map(GlobalId::uuid)
                .collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String)> =
                sqlx::query_as("SELECT id, name FROM lists WHERE id = ANY($1)")
                    .bind(&ids)
                    .fetch_all(tx.conn())
                    .await
                    .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, name)| {
                    let global = GlobalId::from_parts("lists", "list", id)
                        .map_err(|e| Problem::internal(&e))?;
                    Ok(ObjectSummary::new(
                        global,
                        "lists/list",
                        name,
                        "list",
                        OffsetDateTime::now_utc(),
                        format!("/lists/{id}"),
                    ))
                })
                .collect()
        })
    }
}

struct AddItem(ActionDescriptor);

impl ActionHandler for AddItem {
    fn descriptor(&self) -> &ActionDescriptor {
        &self.0
    }

    fn invoke<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a ActionCall,
    ) -> BoxFuture<'a, Result<String, ActionError>> {
        Box::pin(async { Ok("{}".to_owned()) })
    }
}

impl Module for Lists {
    fn manifest(&self) -> Manifest {
        Manifest::new("lists", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Actions, Capability::Db, Capability::Authz])
    }

    fn migrations(&self) -> &'static [Migration] {
        &[Migration {
            version: 1,
            name: "lists",
            sql: "CREATE TABLE lists (household_id uuid NOT NULL, id uuid NOT NULL, name text NOT NULL, \
                  PRIMARY KEY (household_id, id)); \
                  SELECT core.enable_tenant_isolation('lists'::regclass);",
        }]
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(list_type());
        out.add::<Box<dyn ObjectResolver>>(Box::new(ListResolver));
        let schema = r#"{"type":"object","additionalProperties":false,"required":["list_id","label"],"properties":{"list_id":{"type":"string"},"label":{"type":"string"}}}"#;
        out.add::<Box<dyn ActionHandler>>(Box::new(AddItem(ActionDescriptor::new(
            ACTION,
            "Add item",
            "Adds one item to a list.",
            schema,
        ))));
        let mapped = r#"{"type":"object","additionalProperties":false,"required":["list_id","targets"],"properties":{"list_id":{"type":"string"},"targets":{"type":"object","additionalProperties":{"type":"string"}}}}"#;
        out.add::<Box<dyn ActionHandler>>(Box::new(AddItem(ActionDescriptor::new(
            MAPPED_ACTION,
            "Add mapped item",
            "Adds one item with a map of labels.",
            mapped,
        ))));
        Ok(())
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        let cell = self.0.clone();
        Box::pin(async move {
            capture(&cell, ctx);
            Ok(())
        })
    }
}

pub(crate) struct World {
    pub(crate) f: Fixture,
    pub(crate) rules: ModuleCtx,
    pub(crate) rivals: ModuleCtx,
    pub(crate) pantry: ModuleCtx,
    pub(crate) plain: ModuleCtx,
    pub(crate) lists: ModuleCtx,
}

impl World {
    pub(crate) async fn new() -> Self {
        Self::new_with_env(&[]).await
    }

    pub(crate) async fn new_with_env(extra: &[(&str, &str)]) -> Self {
        let rules = captured();
        let rivals = captured();
        let pantry = captured();
        let plain = captured();
        let lists = captured();
        let f = Fixture::with_modules_and_env(
            vec![
                Box::new(Rules(rules.clone())),
                Box::new(Rivals(rivals.clone())),
                Box::new(Pantry(pantry.clone())),
                Box::new(Plain(plain.clone())),
                Box::new(Lists(lists.clone())),
            ],
            extra,
        )
        .await;
        let mut tx = f.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.memberships SET role = 'owner' WHERE household_id = $1 AND account_id = $2")
            .bind(f.home)
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Self {
            f,
            rules: context(&rules),
            rivals: context(&rivals),
            pantry: context(&pantry),
            plain: context(&plain),
            lists: context(&lists),
        }
    }

    pub(crate) fn toggle(&self, module: &str, enabled: bool) {
        let token = self
            .f
            .token("user", "core:read core:write", "/api", self.f.home);
        let path = format!("/api/v1/household/modules/{module}");
        let answer = self
            .f
            .rest(&token, "PUT", &path, Some(json!({"enabled": enabled})));
        assert_eq!(answer.status, 200, "{}", answer.text);
    }

    pub(crate) async fn begin_in(ctx: &ModuleCtx, actor: &Principal) -> HouseholdTx {
        let scope = TxScope::from_principal(actor).unwrap();
        ctx.begin(&scope).await.unwrap()
    }

    pub(crate) async fn begin(&self, actor: &Principal) -> HouseholdTx {
        Self::begin_in(&self.rules, actor).await
    }
}

pub(crate) struct Table {
    pub(crate) source: ComparisonSource,
    pub(crate) id: Uuid,
    pub(crate) revision: i64,
}

pub(crate) async fn table(ctx: &ModuleCtx, module: &str, owner: &Principal, title: &str) -> Table {
    let records = ctx.records().unwrap();
    let mut collection = records.create(owner, None, title).await.unwrap();
    for name in ["Stock", "Minimum"] {
        let change = SchemaChange::Add {
            name: name.into(),
            kind: FieldKind::Decimal,
        };
        collection = records
            .alter(owner, None, collection.id, collection.revision, change)
            .await
            .unwrap();
    }
    let (stock, minimum) = (collection.fields[0].id, collection.fields[1].id);
    let cells = BTreeMap::from([
        (stock, Cell::Decimal("3".into())),
        (minimum, Cell::Decimal("3".into())),
    ]);
    let row = records
        .insert(owner, None, collection.id, cells)
        .await
        .unwrap();
    let revision = records
        .list(owner)
        .await
        .unwrap()
        .iter()
        .find(|listed| listed.id == collection.id)
        .unwrap()
        .revision;
    Table {
        source: ComparisonSource {
            collection: gid(module, "collection", collection.id),
            row: gid(module, "record", row.id),
            stock: gid(module, "field", stock),
            minimum: gid(module, "field", minimum),
        },
        id: collection.id,
        revision,
    }
}

pub(crate) async fn grant(
    ctx: &ModuleCtx,
    owner: &Principal,
    table_id: Uuid,
    revision: i64,
    account: AccountId,
    role: Option<Role>,
) -> i64 {
    ctx.records()
        .unwrap()
        .grant(owner, None, table_id, revision, account, role)
        .await
        .unwrap()
        .revision
}

pub(crate) async fn list(
    ctx: &ModuleCtx,
    household: HouseholdId,
    owner: AccountId,
    name: &str,
) -> GlobalId {
    let id = Uuid::now_v7();
    let scope = TxScope::for_job(household, "workflow-comparison.test");
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("INSERT INTO lists (household_id, id, name) VALUES ($1, $2, $3)")
        .bind(household)
        .bind(id)
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.authz_tuples \
           (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
         VALUES ($1, $2, 'lists/list', $3, 'owner', 'core/account', $4, now())",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(id)
    .bind(owner)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    gid("lists", "list", id)
}

pub(crate) use crate::checks::*;
