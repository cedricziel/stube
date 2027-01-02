//! Household and account exports over REST and in the background (core-foundation
//! tasks 21.1 to 21.3, design D17).
//!
//! `POST /exports` records the request and enqueues `core.export`; the job writes a ZIP
//! with a `manifest.json` and one folder per exporting module through `Blobs::put`, then
//! references it from a `core/export` object only the requester may view. A daily job
//! releases expired archives and deletes their rows.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::Path;
use axum::http::{Method, StatusCode};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::{
    Authz, AuthzTypeDef, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite,
};
use stube_sdk::db::sqlx;
use stube_sdk::exports::{ExportFormat, ExportSink, ExportTarget, FileWriter};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, Jobs, RecurringJob,
};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    AllContributions, BlobHash, Blobs, BoxFuture, Contributions, CoreProblem, Exporter, FieldError,
    GlobalId, HouseholdId, ModuleCtx, ModuleError, Principal, PrincipalKind, Problem, RouteMeta,
    RouteSpec, TxScope, TxSource,
};
use uuid::Uuid;

/// The job that builds one export.
pub const EXPORT_JOB: &str = "core.export";
/// The daily job that removes expired exports.
pub const EXPORT_EXPIRY_JOB: &str = "core.export-expiry";
/// How long a completed archive is kept.
const EXPORT_TTL_DAYS: i32 = 7;

/// What an export covers.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, stube_sdk::openapi::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ExportScope {
    /// The whole household.
    Household,
    /// One account's data in the household.
    Account,
}

impl ExportScope {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Household => "household",
            Self::Account => "account",
        }
    }
}

/// One compiled-in module as the manifest lists it.
#[derive(Debug, Clone)]
pub struct ExportModule {
    /// The module id, also its folder.
    pub id: &'static str,
    /// The module version.
    pub version: &'static str,
    /// Whether the instance configuration enables it.
    pub instance_enabled: bool,
    /// Whether it keeps its data in Records.
    pub records: bool,
}

/// What the core writes for a module that keeps records and has no exporter of its own.
const RECORDS: &[ExportFormat] = &[
    ExportFormat::new("json", "RFC 8259", "json"),
    ExportFormat::new("json-lines", "RFC 8259, one value on each line", "jsonl"),
];
const NOTE_FORMATS: &[ExportFormat] = &[ExportFormat::new("text", "UTF-8", "txt")];
/// The same in every household, so that it does not tell whether anyone has such records.
const NOTE: &str = "What members keep in this app is not part of a household export. Each \
member can export their own under their account.\n";

/// The rows and services the export routes and jobs use, filled once the core started.
#[derive(Clone)]
pub struct Api(Arc<Runtime>);

struct Runtime {
    db: Db,
    blobs: Arc<dyn Blobs>,
    jobs: Arc<dyn Jobs>,
    authz: Arc<dyn Authz>,
    contributions: Arc<AllContributions>,
    modules: Vec<ExportModule>,
    version: String,
    contexts: Contexts,
}

/// The started modules' contexts, filled as modules start; every exporter runs in its
/// own module's context.
#[derive(Debug, Clone, Default)]
pub struct Contexts(Arc<RwLock<BTreeMap<&'static str, ModuleCtx>>>);

impl Contexts {
    /// Makes `ctx` the context its module's exporter runs in.
    pub fn register(&self, ctx: &ModuleCtx) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(ctx.module_id(), ctx.clone());
    }

    pub(crate) fn get(&self, module: &str) -> Option<ModuleCtx> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(module)
            .cloned()
    }
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api")
            .field("modules", &self.0.modules.len())
            .finish_non_exhaustive()
    }
}

impl Api {
    /// The export API over `db`, the core's blob and job handles, the authorization
    /// engine and every module's contributions.
    #[expect(
        clippy::too_many_arguments,
        reason = "the export service needs the core's handles and every module"
    )]
    #[must_use]
    pub fn new(
        db: Db,
        blobs: Arc<dyn Blobs>,
        jobs: Arc<dyn Jobs>,
        authz: Arc<dyn Authz>,
        contributions: Arc<AllContributions>,
        modules: Vec<ExportModule>,
        version: String,
        contexts: Contexts,
    ) -> Self {
        Self(Arc::new(Runtime {
            db,
            blobs,
            jobs,
            authz,
            contributions,
            modules,
            version,
            contexts,
        }))
    }

    fn exporter(&self, module: &str) -> Option<&dyn Exporter> {
        self.0
            .contributions
            .get::<Box<dyn Exporter>>()
            .find(|(owner, _)| *owner == module)
            .map(|(_, exporter)| exporter.as_ref())
    }

    /// `POST /exports`: records the request, sets the requester's view tuple and enqueues
    /// the job in the same transaction.
    ///
    /// # Errors
    ///
    /// `forbidden` for a share link or a household export by a non-owner,
    /// `household-required` without a household, and `internal` when the database or
    /// jobs fail.
    pub async fn create(
        &self,
        principal: &Principal,
        scope: ExportScope,
    ) -> Result<ExportSummary, Problem> {
        refuse_link(principal)?;
        let tx_scope = TxScope::from_principal(principal)?;
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let mut tx = self.begin(&tx_scope).await?;
        if scope == ExportScope::Household {
            let owned = self
                .0
                .authz
                .check(
                    &mut tx,
                    principal,
                    "own",
                    &ObjectRef::new("core/household", tx_scope.household().uuid()),
                )
                .await?;
            if !owned {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
        }
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO core.exports (household_id, id, account_id, scope, status) \
             VALUES ($1, $2, $3, $4, 'pending')",
        )
        .bind(tx_scope.household())
        .bind(id)
        .bind(account)
        .bind(scope.as_str())
        .execute(tx.conn())
        .await
        .map_err(internal)?;
        self.0
            .authz
            .write(
                &mut tx,
                principal,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("core/export", id),
                    "viewer",
                    SubjectRef::new("core/account", account.uuid()),
                ))],
                &[],
            )
            .await?;
        self.0
            .jobs
            .enqueue(
                &mut tx,
                EnqueueRequest::new(EXPORT_JOB, json!({"export": id}).to_string()),
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        Ok(ExportSummary {
            id: id.to_string(),
            status: "pending".to_owned(),
            download: None,
        })
    }

    /// `GET /exports/{id}`: the requester's export, `not-found` for anyone else and for
    /// an export past its retention.
    ///
    /// # Errors
    ///
    /// `forbidden` for a share link, `not-found` for an unknown, foreign or expired
    /// export, and `internal` when the database fails.
    pub async fn status(&self, principal: &Principal, id: Uuid) -> Result<ExportSummary, Problem> {
        refuse_link(principal)?;
        let tx_scope = TxScope::from_principal(principal)?;
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let mut tx = self.begin(&tx_scope).await?;
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT status, blob_hash FROM core.exports \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 \
               AND (expires_at IS NULL OR expires_at > now())",
        )
        .bind(tx_scope.household())
        .bind(id)
        .bind(account)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        tx.rollback().await?;
        let (status, hash) = row.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        Ok(ExportSummary {
            id: id.to_string(),
            status,
            download: Self::download(id, hash.as_deref()),
        })
    }

    fn download(id: Uuid, hash: Option<&str>) -> Option<String> {
        let hash = hash?;
        let owner = export_id(id).ok()?;
        Some(format!("/api/v1/blobs/{hash}?via={owner}"))
    }

    /// Builds the archive of export `id` and stores it. Marks the row failed on error.
    ///
    /// # Errors
    ///
    /// `not-found` for an unknown export and `internal` when an exporter, blob storage or
    /// the database fails.
    pub async fn run_export(&self, household: HouseholdId, id: Uuid) -> Result<(), Problem> {
        let scope = TxScope::for_job(household, EXPORT_JOB);
        let row = self.load_for_job(household, id).await?;
        if row.status == "complete" {
            return Ok(());
        }
        {
            let mut tx = self.begin(&scope).await?;
            sqlx::query(
                "UPDATE core.exports SET status = 'running' \
                 WHERE household_id = $1 AND id = $2 AND status = 'pending'",
            )
            .bind(household)
            .bind(id)
            .execute(tx.conn())
            .await
            .map_err(internal)?;
            tx.commit().await?;
        }
        let target = match row.scope {
            ExportScope::Household => ExportTarget::Household,
            ExportScope::Account => ExportTarget::Account(row.account),
        };
        match self.archive(household, id, row.scope, target).await {
            Ok(bytes) => self.finish_export(&scope, household, id, bytes).await,
            Err(error) => {
                self.mark_failed(&scope, household, id, &error).await;
                Err(error)
            }
        }
    }

    async fn archive(
        &self,
        household: HouseholdId,
        id: Uuid,
        scope: ExportScope,
        target: ExportTarget,
    ) -> Result<Vec<u8>, Problem> {
        let scope_tx = TxScope::for_job(household, EXPORT_JOB);
        let mut sink = ZipSink::new();
        let account = match target {
            ExportTarget::Account(account) => Some(account),
            _ => None,
        };
        let manifest = self.manifest(household, id, scope, account)?;
        {
            let mut file = sink.file("manifest.json").await?;
            file.write_all(manifest.as_bytes())?;
        }
        for module in &self.0.modules {
            if !module.instance_enabled {
                continue;
            }
            if let Some(exporter) = self.exporter(module.id) {
                let ctx = self.context(module.id)?;
                exporter.export(&ctx, &scope_tx, target, &mut sink).await?;
            } else if module.records {
                self.records(module.id, &scope_tx, target, &mut sink)
                    .await?;
            }
        }
        // The core is no module of the list above, and keeps household data too.
        if let Some(exporter) = self.exporter(stube_sdk::CORE_ID) {
            let ctx = self.context(stube_sdk::CORE_ID)?;
            exporter.export(&ctx, &scope_tx, target, &mut sink).await?;
        }
        sink.finish()
    }

    async fn records(
        &self,
        module: &'static str,
        scope: &TxScope,
        target: ExportTarget,
        sink: &mut ZipSink,
    ) -> Result<(), Problem> {
        if let ExportTarget::Account(account) = target {
            let db = self.0.db.clone();
            return stube_db::records::export_owned(db, module, scope, account, sink).await;
        }
        let path = format!("{module}/private.txt");
        sink.file(&path).await?.write_all(NOTE.as_bytes())
    }

    fn context(&self, module: &str) -> Result<ModuleCtx, Problem> {
        self.0
            .contexts
            .get(module)
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    fn manifest(
        &self,
        household: HouseholdId,
        id: Uuid,
        scope: ExportScope,
        account: Option<stube_sdk::AccountId>,
    ) -> Result<String, Problem> {
        let household_id = GlobalId::from_parts("core", "household", household.uuid())
            .map_err(|e| Problem::internal(&e))?;
        let modules: Vec<Value> = self
            .0
            .modules
            .iter()
            .map(|module| {
                let formats = match self.exporter(module.id) {
                    Some(exporter) => exporter.formats(),
                    None if module.records && module.instance_enabled => match scope {
                        ExportScope::Household => NOTE_FORMATS,
                        ExportScope::Account => RECORDS,
                    },
                    None => &[],
                };
                let exported = module.instance_enabled && !formats.is_empty();
                let mut entry = json!({
                    "id": module.id,
                    "version": module.version,
                    "folder": module.id,
                    "formats": formats,
                    "exported": exported,
                });
                if !exported {
                    entry["reason"] = Value::from(if module.instance_enabled {
                        "no-exporter"
                    } else {
                        "instance-disabled"
                    });
                }
                entry
            })
            .collect();
        let mut manifest = json!({
            "stube_version": self.0.version,
            "created_at": OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .unwrap_or_default(),
            "export": id.to_string(),
            "scope": scope.as_str(),
            "household": household_id.to_string(),
            "modules": modules,
        });
        if let Some(account) = account {
            manifest["account"] = Value::from(account.to_string());
        }
        serde_json::to_string_pretty(&manifest).map_err(|error| Problem::internal(&error))
    }

    async fn finish_export(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        id: Uuid,
        bytes: Vec<u8>,
    ) -> Result<(), Problem> {
        let body = byte_stream(bytes);
        let (meta, receipt) = self
            .0
            .blobs
            .put(scope, body, None, Some("application/zip"))
            .await
            .map_err(Problem::from)?;
        let owner = export_id(id)?;
        let mut tx = self.begin(scope).await?;
        sqlx::query(
            "UPDATE core.exports SET status = 'complete', blob_hash = $3, \
                    completed_at = now(), expires_at = now() + make_interval(days => $4) \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(household)
        .bind(id)
        .bind(meta.hash.to_string())
        .bind(EXPORT_TTL_DAYS)
        .execute(tx.conn())
        .await
        .map_err(internal)?;
        self.0
            .blobs
            .reference_scoped(
                &mut tx,
                scope,
                &meta.hash,
                &owner,
                &receipt,
                Some(&format!("exports/{id}.zip")),
            )
            .await
            .map_err(Problem::from)?;
        tx.commit().await?;
        Ok(())
    }

    async fn mark_failed(
        &self,
        scope: &TxScope,
        household: HouseholdId,
        id: Uuid,
        error: &Problem,
    ) {
        let Ok(mut tx) = self.begin(scope).await else {
            return;
        };
        let value = json!({"type": error.type_uri()});
        let result = sqlx::query(
            "UPDATE core.exports SET status = 'failed', error = $3 \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(household)
        .bind(id)
        .bind(value)
        .execute(tx.conn())
        .await;
        if result.is_ok() {
            let _ = tx.commit().await;
        }
    }

    async fn load_for_job(&self, household: HouseholdId, id: Uuid) -> Result<ExportRow, Problem> {
        let mut tx = self.begin(&TxScope::for_job(household, EXPORT_JOB)).await?;
        let row: Option<(Uuid, String, String)> = sqlx::query_as(
            "SELECT account_id, scope, status FROM core.exports \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(household)
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        tx.rollback().await?;
        let (account, scope, status) = row.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        Ok(ExportRow {
            account: stube_sdk::AccountId::from_uuid(account)
                .map_err(|error| Problem::internal(&error))?,
            scope: match scope.as_str() {
                "household" => ExportScope::Household,
                _ => ExportScope::Account,
            },
            status,
        })
    }

    /// Releases and deletes every export past its retention; returns how many rows went.
    ///
    /// # Errors
    ///
    /// The database or blob store failed while listing expired exports.
    pub async fn cleanup_expired(&self) -> Result<u64, Problem> {
        let mut instance = self
            .0
            .db
            .instance_tx()
            .await
            .map_err(|e| Problem::internal(&e))?;
        let rows: Vec<(HouseholdId, Uuid, Option<String>)> = sqlx::query_as(
            "SELECT household_id, id, blob_hash FROM core.exports \
             WHERE expires_at IS NOT NULL AND expires_at <= now()",
        )
        .fetch_all(instance.conn())
        .await
        .map_err(internal)?;
        instance
            .rollback()
            .await
            .map_err(|e| Problem::internal(&e))?;
        let mut removed = 0;
        for (household, id, hash) in rows {
            let scope = TxScope::for_job(household, EXPORT_EXPIRY_JOB);
            let mut tx = self.begin(&scope).await?;
            let owner = export_id(id)?;
            if let Some(hash) = hash
                && let Ok(hash) = hash.parse::<BlobHash>()
            {
                self.0
                    .blobs
                    .release(&mut tx, &owner, Some(&hash))
                    .await
                    .map_err(Problem::from)?;
            }
            sqlx::query("DELETE FROM core.exports WHERE household_id = $1 AND id = $2")
                .bind(household)
                .bind(id)
                .execute(tx.conn())
                .await
                .map_err(internal)?;
            tx.commit().await?;
            removed += 1;
        }
        Ok(removed)
    }

    async fn begin(&self, scope: &TxScope) -> Result<stube_sdk::scope::HouseholdTx, Problem> {
        ModuleTxSource::core(self.0.db.clone()).begin(scope).await
    }
}

struct ExportRow {
    account: stube_sdk::AccountId,
    scope: ExportScope,
    status: String,
}

/// The body of `POST /exports`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateExport {
    /// `household` or `account`.
    pub scope: ExportScope,
}

/// What `POST` and `GET /exports/{id}` answer.
#[derive(Debug, Clone, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ExportSummary {
    /// The export id.
    pub id: String,
    /// `pending`, `running`, `complete` or `failed`.
    pub status: String,
    /// Where to download a complete archive; absent before completion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<String>,
}

/// The jobs service and API handle the routes and jobs answer from.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Api>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, api: Api) {
        let _ = self.0.set(api);
    }

    fn get(&self) -> Result<&Api, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The core part that contributes the export types, jobs, schedule and routes.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(
            AuthzTypeDef::new("export")
                .relation("viewer", [SubjectType::ACCOUNT])
                .permission("view", ["viewer"])
                .visibility("view"),
        );
        contributions.add(
            JobKind::new(EXPORT_JOB, Arc::new(ExportJob(handle.clone())))
                .lease(std::time::Duration::from_secs(300)),
        );
        contributions.add(
            JobKind::new(EXPORT_EXPIRY_JOB, Arc::new(ExpiryJob(handle.clone())))
                .lease(std::time::Duration::from_secs(300)),
        );
        contributions.add(RecurringJob::new(
            "core.export-expiry",
            EXPORT_EXPIRY_JOB,
            "0 3 * * *",
        ));
        for route in routes(&handle) {
            contributions.add(route);
        }
        Ok(())
    }
}

struct ExportJob(ApiHandle);

impl JobHandler for ExportJob {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(household) = ctx.household() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Ok(payload) = serde_json::from_str::<ExportPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Ok(api) = handle.get() else {
                return JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED),
                };
            };
            match api.run_export(household, payload.export).await {
                Ok(()) => JobOutcome::Done,
                Err(error) => {
                    tracing::warn!(error = ?error, export = %payload.export, "export failed");
                    JobOutcome::Permanent {
                        code: ErrorCode::new("export-failed").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        })
    }
}

#[derive(Debug, Deserialize)]
struct ExportPayload {
    export: Uuid,
}

struct ExpiryJob(ApiHandle);

impl JobHandler for ExpiryJob {
    fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(api) = handle.get() else {
                return JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED),
                };
            };
            match api.cleanup_expired().await {
                Ok(_) => JobOutcome::Done,
                Err(error) => {
                    tracing::warn!(error = ?error, "export cleanup failed");
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("database-error").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        })
    }
}

/// `POST /exports`.
async fn create_route(
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<(StatusCode, Json<ExportSummary>), Problem> {
    let request: CreateExport = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let export = handle.get()?.create(&principal, request.scope).await?;
    Ok((StatusCode::ACCEPTED, Json(export)))
}

/// `GET /exports/{id}`.
async fn status_route(
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<Json<ExportSummary>, Problem> {
    let id = id
        .parse::<Uuid>()
        .map_err(|_| Problem::core(CoreProblem::NotFound))?;
    Ok(Json(handle.get()?.status(&principal, id).await?))
}

/// The export routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    let create = stube_sdk::openapi::openapi::path::OperationBuilder::new()
        .operation_id(Some("createExport"))
        .tag("exports")
        .request_body(Some(request_body()))
        .response("202", described("The export request", "ExportSummary"))
        .build();
    let mut id = stube_sdk::openapi::openapi::path::Parameter::new("id");
    id.parameter_in = stube_sdk::openapi::openapi::path::ParameterIn::Path;
    id.required = stube_sdk::openapi::openapi::Required::True;
    id.description = Some("The export's UUID".to_owned());
    id.schema = Some(
        stube_sdk::openapi::openapi::schema::Schema::Object(
            stube_sdk::openapi::openapi::schema::ObjectBuilder::new()
                .schema_type(stube_sdk::openapi::openapi::schema::Type::String)
                .build(),
        )
        .into(),
    );
    let status = stube_sdk::openapi::openapi::path::OperationBuilder::new()
        .operation_id(Some("getExport"))
        .tag("exports")
        .parameter(id)
        .response("200", described("The export status", "ExportSummary"))
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/exports",
            post(create_route).layer(Extension(handle.clone())),
            create,
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/exports/{id}",
            get(status_route).layer(Extension(handle.clone())),
            status,
        )
        .with_meta(RouteMeta::rest(&Method::GET))
        .with_components(components),
    ]
}

fn request_body() -> stube_sdk::openapi::openapi::request_body::RequestBody {
    let mut body = stube_sdk::openapi::openapi::request_body::RequestBody::new();
    body.required = Some(stube_sdk::openapi::openapi::Required::True);
    body.content.insert(
        "application/json".to_owned(),
        stube_sdk::openapi::openapi::Content::new(Some(
            stube_sdk::openapi::openapi::Ref::from_schema_name("CreateExport"),
        ))
        .into(),
    );
    body
}

fn described(description: &str, name: &str) -> stube_sdk::openapi::openapi::response::Response {
    let mut response = stube_sdk::openapi::openapi::response::Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        stube_sdk::openapi::openapi::Content::new(Some(
            stube_sdk::openapi::openapi::Ref::from_schema_name(name),
        ))
        .into(),
    );
    response
}

fn components() -> stube_sdk::openapi::openapi::Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = stube_sdk::openapi::openapi::Components::new();
    for (name, schema) in [
        ("CreateExport", CreateExport::schema()),
        ("ExportScope", ExportScope::schema()),
        ("ExportSummary", ExportSummary::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// A ZIP writer as an [`ExportSink`].
struct ZipSink {
    writer: zip::ZipWriter<Cursor<Vec<u8>>>,
}

impl ZipSink {
    fn new() -> Self {
        Self {
            writer: zip::ZipWriter::new(Cursor::new(Vec::new())),
        }
    }

    fn finish(self) -> Result<Vec<u8>, Problem> {
        self.writer
            .finish()
            .map(Cursor::into_inner)
            .map_err(|error| Problem::internal(&error))
    }
}

impl ExportSink for ZipSink {
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>> {
        Box::pin(async move {
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            self.writer
                .start_file(path, options)
                .map_err(|error| Problem::internal(&error))?;
            Ok(FileWriter::new(&mut self.writer))
        })
    }
}

fn byte_stream(bytes: Vec<u8>) -> stube_sdk::ByteStream {
    Box::pin(futures_util::stream::once(
        async move { Ok(Bytes::from(bytes)) },
    ))
}

fn export_id(id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("core", "export", id).map_err(|error| Problem::internal(&error))
}

fn refuse_link(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "export operation failed");
    Problem::core(CoreProblem::Internal)
}
