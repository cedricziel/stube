//! The tool-call audit log (mcp-host design D4, task 8.2): one row per `tools/call` that
//! the pipeline resolved, written in its own household transaction after the call so a
//! rolled-back or cancelled call is still recorded.
//!
//! A row holds who called which tool, a keyed hash of the arguments, and the outcome. It
//! never holds argument values, results, tokens or problem detail.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use stube_db::ModuleTxSource;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::sealer::{DerivedKey, Sealer};
use stube_sdk::{AccountId, BoxFuture, ClientId, CoreProblem, HouseholdId, Problem};
use uuid::Uuid;

use crate::aggregate::{Aggregator, Rejected};
use crate::pipeline::{Output, PipelineError, is_tool_problem};

/// The purpose the argument-hash key is derived for (design D4).
pub const HMAC_PURPOSE: &str = "mcp/audit-hmac/v1";

/// The argument the host strips before dispatch, so it never changes the hash.
const IDEMPOTENCY_KEY: &str = "idempotency_key";

/// The key version `KeyOps::mac` puts in front of the HMAC.
const MAC_VERSION_BYTES: usize = 4;

/// How a call ended; the values of the `outcome` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Outcome {
    /// The tool returned a result.
    Ok,
    /// The tool failed with a problem the client can act on.
    ToolError,
    /// The call lacked a scope (aggregated).
    DeniedScope,
    /// The call was throttled (aggregated).
    RateLimited,
    /// The person was asked to confirm first.
    InputRequired,
    /// The call needs a confirmation the client cannot ask for.
    ConfirmationRequired,
    /// The person did not confirm.
    Declined,
    /// The client cancelled the call.
    Cancelled,
    /// The host or the tool failed; the detail is only in the logs.
    InternalError,
}

impl Outcome {
    /// The column value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::ToolError => "tool_error",
            Self::DeniedScope => "denied_scope",
            Self::RateLimited => "rate_limited",
            Self::InputRequired => "input_required",
            Self::ConfirmationRequired => "confirmation_required",
            Self::Declined => "declined",
            Self::Cancelled => "cancelled",
            Self::InternalError => "internal_error",
        }
    }
}

/// What a finished call is recorded as: its outcome and, for a problem, its type URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// How the call ended.
    pub outcome: Outcome,
    /// The type URI of the problem, if the call failed with one.
    pub problem_type: Option<String>,
}

impl Verdict {
    /// The verdict of a pipeline result, or `None` when the tool was never resolved (an
    /// unknown tool is not audited, design D7).
    #[must_use]
    pub fn of(result: &Result<Output, PipelineError>) -> Option<Self> {
        match result {
            Ok(_) => Some(Self::bare(Outcome::Ok)),
            Err(PipelineError::Unknown(_)) => None,
            Err(PipelineError::Problem(problem)) => Some(Self {
                outcome: match problem.type_uri() {
                    crate::confirm::REQUIRED => Outcome::ConfirmationRequired,
                    crate::confirm::DECLINED => Outcome::Declined,
                    _ if is_tool_problem(problem) => Outcome::ToolError,
                    _ => Outcome::InternalError,
                },
                problem_type: Some(problem.type_uri().to_owned()),
            }),
            Err(PipelineError::Internal) => Some(Self::bare(Outcome::InternalError)),
            Err(PipelineError::Ask(_)) => Some(Self::bare(Outcome::InputRequired)),
        }
    }

    /// The verdict of a call that panicked.
    #[must_use]
    pub const fn panicked() -> Self {
        Self::bare(Outcome::InternalError)
    }

    /// This verdict, or `cancelled` when the client cancelled and the call did not succeed.
    #[must_use]
    pub fn or_cancelled(self, cancelled: bool) -> Self {
        if cancelled && self.outcome != Outcome::Ok {
            return Self::bare(Outcome::Cancelled);
        }
        self
    }

    const fn bare(outcome: Outcome) -> Self {
        Self {
            outcome,
            problem_type: None,
        }
    }
}

/// One audit row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The household the call ran in.
    pub household: HouseholdId,
    /// The account behind the token.
    pub account: AccountId,
    /// The client the token was issued to.
    pub client: ClientId,
    /// The tool name.
    pub tool: String,
    /// HMAC-SHA-256 of the canonical arguments; `None` for aggregated rows.
    pub arguments_hmac: Option<[u8; 32]>,
    /// How the call ended.
    pub outcome: Outcome,
    /// The type URI of the problem, if any.
    pub problem_type: Option<String>,
    /// The protocol revision of the request.
    pub protocol_version: String,
    /// How long the call took, in milliseconds.
    pub duration_ms: i32,
    /// How many calls the row stands for.
    pub count: i32,
}

/// Where audit rows go.
pub trait AuditStore: Send + Sync {
    /// Writes `entry` in its own household transaction.
    fn write(&self, entry: Entry) -> BoxFuture<'_, Result<(), Problem>>;
}

/// The Postgres audit store.
#[derive(Debug, Clone)]
pub struct PgAuditStore {
    source: ModuleTxSource,
}

impl PgAuditStore {
    /// The store over `db`.
    #[must_use]
    pub fn new(db: stube_db::Db) -> Self {
        Self {
            source: ModuleTxSource::core(db),
        }
    }
}

impl AuditStore for PgAuditStore {
    fn write(&self, entry: Entry) -> BoxFuture<'_, Result<(), Problem>> {
        Box::pin(async move {
            let scope = TxScope::for_job(entry.household, "core.mcp.audit");
            let mut tx = self.source.begin(&scope).await?;
            sqlx::query(
                r"INSERT INTO core.mcp_audit
                  (id, household_id, account_id, client_id, tool, arguments_hmac, outcome,
                   problem_type, protocol_version, duration_ms, count)
                  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            )
            .bind(Uuid::now_v7())
            .bind(entry.household.uuid())
            .bind(entry.account.uuid())
            .bind(entry.client.as_str())
            .bind(&entry.tool)
            .bind(entry.arguments_hmac.as_ref().map(<[u8; 32]>::as_slice))
            .bind(entry.outcome.as_str())
            .bind(entry.problem_type.as_deref())
            .bind(&entry.protocol_version)
            .bind(entry.duration_ms)
            .bind(entry.count)
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not write an MCP audit row");
                Problem::core(CoreProblem::Internal)
            })?;
            tx.commit().await?;
            Ok(())
        })
    }
}

/// A store that keeps rows in memory, for tests and for hosts that do not persist.
#[derive(Debug, Default)]
pub struct Memory {
    entries: Mutex<Vec<Entry>>,
}

impl Memory {
    /// The rows written so far.
    #[must_use]
    pub fn entries(&self) -> Vec<Entry> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl AuditStore for Memory {
    fn write(&self, entry: Entry) -> BoxFuture<'_, Result<(), Problem>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(entry);
        Box::pin(async { Ok(()) })
    }
}

/// How often the flusher looks for aggregated keys whose window closed.
const FLUSH_EVERY: Duration = Duration::from_secs(10);

/// The audit log: a store, the key that hashes arguments, and the aggregator for rejected
/// calls.
pub struct Audit {
    store: Arc<dyn AuditStore>,
    key: DerivedKey,
    rejected: Aggregator,
}

impl std::fmt::Debug for Audit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audit").finish_non_exhaustive()
    }
}

impl Audit {
    /// An audit log over `store`, hashing arguments with the key `sealer` derives for
    /// [`HMAC_PURPOSE`].
    #[must_use]
    pub fn new(store: Arc<dyn AuditStore>, sealer: &dyn Sealer) -> Self {
        Self {
            store,
            key: sealer.derive(HMAC_PURPOSE, &[]),
            rejected: Aggregator::default(),
        }
    }

    /// The keyed hash of `arguments`: HMAC-SHA-256 over their RFC 8785 form without
    /// `idempotency_key`, so key order and the retry key do not change it.
    ///
    /// `KeyOps::mac` puts a four-byte key version in front of the HMAC; the column holds
    /// the HMAC alone, so the hash is for equality only and is not re-verified across a key
    /// rotation (design D4). `None` when the arguments cannot be canonicalised.
    #[must_use]
    pub fn arguments_hmac(&self, arguments: &Value) -> Option<[u8; 32]> {
        let canonical = if arguments.get(IDEMPOTENCY_KEY).is_some() {
            let mut copy = arguments.clone();
            if let Some(object) = copy.as_object_mut() {
                object.remove(IDEMPOTENCY_KEY);
            }
            Cow::Owned(copy)
        } else {
            Cow::Borrowed(arguments)
        };
        let bytes = serde_json_canonicalizer::to_vec(&*canonical).ok()?;
        self.key
            .mac(&bytes)
            .get(MAC_VERSION_BYTES..)?
            .try_into()
            .ok()
    }

    /// Counts a call rejected before dispatch; it becomes a row when its minute closes.
    pub fn note_rejected(&self, call: Rejected<'_>) {
        self.rejected.note(call, Instant::now());
    }

    /// Writes one row for every rejected key whose window closed by `now`. A failed write
    /// is logged and its count is lost.
    pub async fn flush(&self, now: Instant) {
        for entry in self.rejected.take_due(now) {
            if let Err(problem) = self.store.write(entry).await {
                tracing::error!(
                    problem = problem.type_uri(),
                    "an aggregated MCP audit row was not written"
                );
            }
        }
    }

    /// Flushes every few seconds until `audit` is dropped. Counts still open at shutdown
    /// are lost.
    pub fn spawn_flusher(audit: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let audit = Arc::downgrade(audit);
        tokio::spawn(async move {
            let mut ticks = tokio::time::interval(FLUSH_EVERY);
            loop {
                ticks.tick().await;
                let Some(audit) = audit.upgrade() else { return };
                audit.flush(Instant::now()).await;
            }
        })
    }

    /// Writes `entry`. The write is spawned and awaited: the request waits for it, but it
    /// still completes if the request future is dropped, so a cancelled request leaves its
    /// row. A failure is logged and never reaches the caller.
    pub async fn record(&self, entry: Entry) {
        let store = Arc::clone(&self.store);
        match tokio::spawn(async move { store.write(entry).await }).await {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => {
                tracing::error!(
                    problem = problem.type_uri(),
                    "an MCP audit row was not written"
                );
            }
            Err(error) => tracing::error!(%error, "an MCP audit write did not finish"),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_db::sealer::{KeyRing, PgSealer};

    use super::*;

    fn audit() -> Audit {
        let sealer = PgSealer::new(KeyRing::generate(1).unwrap().0);
        Audit::new(Arc::new(Memory::default()), &sealer)
    }

    /// `serde_json` already orders keys, so this pins what only RFC 8785 gives: one form for
    /// numbers that are written differently.
    #[test]
    fn number_spelling_does_not_change_hash() {
        let audit = audit();
        let spelled = serde_json::from_str(r#"{"n":1.0,"m":1e2,"s":"é"}"#).unwrap();
        let plain = serde_json::from_str(r#"{"m":100,"n":1,"s":"é"}"#).unwrap();

        assert_eq!(audit.arguments_hmac(&spelled), audit.arguments_hmac(&plain));
        assert_ne!(
            audit.arguments_hmac(&plain),
            audit.arguments_hmac(&json!({"m": 100, "n": 2, "s": "é"}))
        );
    }

    #[test]
    fn retry_key_does_not_change_hash() {
        let audit = audit();

        assert_eq!(
            audit.arguments_hmac(&json!({"a": 1, "idempotency_key": "k"})),
            audit.arguments_hmac(&json!({"a": 1}))
        );
    }
}
