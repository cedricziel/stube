//! The per-agent approvals of design D4/D2: the row a person granted for `/mcp`, and the
//! 30-second cache the request path reads it through. A change made in this process drops
//! its entry at once; one made by another process takes effect within that window.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use stube_db::ModuleTxSource;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::{AccountId, BoxFuture, ClientId, HouseholdId, Principal, Problem};

/// How long a looked-up approval is trusted.
pub const CACHE_TTL: Duration = Duration::from_secs(30);

/// Whether the stored approval of `principal`'s client covers `scope`, where `write` includes
/// `read`. The row stays as it is until `tx` ends, so a change in `tx` never outlives it.
///
/// # Errors
///
/// `internal` when the database fails.
pub async fn covers(
    tx: &mut HouseholdTx,
    principal: &Principal,
    scope: &str,
) -> Result<bool, Problem> {
    let (Some(account), Some(client)) = (principal.account_id(), principal.client_id()) else {
        return Ok(false);
    };
    let household = tx.household();
    let granted: Option<Vec<String>> = sqlx::query_scalar(
        "SELECT scopes FROM core.mcp_approvals \
          WHERE household_id = $1 AND account_id = $2 AND client_id = $3 \
            AND revoked_at IS NULL FOR SHARE",
    )
    .bind(household)
    .bind(account)
    .bind(client.as_str())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let has = |wanted: &str| granted.iter().flatten().any(|scope| scope == wanted);
    let write = scope
        .strip_suffix(":read")
        .map(|owner| format!("{owner}:write"));
    Ok(has(scope) || write.is_some_and(|write| has(&write)))
}

/// One active approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    /// The tool names shown at consent.
    pub tool_snapshot: Vec<String>,
    /// The scopes the grant carries.
    pub scopes: Vec<String>,
    /// Whether unattended write tools were accepted.
    pub unattended_writes: bool,
    /// The row's approval time in milliseconds, which changes when a grant replaces it.
    ///
    /// A replacement is seen at once in the process that stored it ([`Cache::forget`]) and
    /// after [`CACHE_TTL`] at the latest in any other.
    pub version: u64,
}

/// Where approvals come from.
pub trait Approvals: Send + Sync {
    /// The active approval of `client` for `account` in `household`, if any.
    fn lookup(
        &self,
        household: HouseholdId,
        account: AccountId,
        client: &ClientId,
    ) -> BoxFuture<'_, Result<Option<Approval>, Problem>>;
}

/// The cache key: one approval per household, account and client.
type Key = (HouseholdId, AccountId, String);

/// What a [`Cache`] holds.
#[derive(Default)]
struct Entries {
    /// When each approval was read, and what was found.
    read: HashMap<Key, (Instant, Option<Approval>)>,
    /// How often an entry was dropped. A lookup that began before the latest drop may have
    /// read what the drop was about, so its answer is not kept.
    drops: u64,
}

/// A cache of lookups, one per (household, account, client), valid for [`CACHE_TTL`].
pub struct Cache {
    source: Arc<dyn Approvals>,
    entries: Mutex<Entries>,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache").finish_non_exhaustive()
    }
}

impl Cache {
    /// A cache over `source`.
    #[must_use]
    pub fn new(source: Arc<dyn Approvals>) -> Self {
        Self {
            source,
            entries: Mutex::default(),
        }
    }

    fn entries(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets the approval of `client` for `account` in `household`, after a change to it
    /// was committed: the next lookup reads the stored one.
    pub fn forget(&self, household: HouseholdId, account: AccountId, client: &ClientId) {
        let mut entries = self.entries();
        entries.drops += 1;
        entries
            .read
            .remove(&(household, account, client.as_str().to_owned()));
    }

    /// The approval, from the cache while it is younger than [`CACHE_TTL`].
    ///
    /// # Errors
    ///
    /// What the source failed with.
    pub async fn lookup(
        &self,
        household: HouseholdId,
        account: AccountId,
        client: &ClientId,
        now: Instant,
    ) -> Result<Option<Approval>, Problem> {
        let key = (household, account, client.as_str().to_owned());
        let drops = {
            let entries = self.entries();
            if let Some((_, approval)) = entries
                .read
                .get(&key)
                .filter(|(read, _)| now.saturating_duration_since(*read) < CACHE_TTL)
            {
                return Ok(approval.clone());
            }
            entries.drops
        };
        let approval = self.source.lookup(household, account, client).await?;
        let mut entries = self.entries();
        if entries.drops == drops {
            entries.read.insert(key, (now, approval.clone()));
        }
        Ok(approval)
    }
}

/// The approvals stored in `core.mcp_approvals`.
#[derive(Debug, Clone)]
pub struct PgApprovals {
    source: ModuleTxSource,
}

impl PgApprovals {
    /// The store over `db`.
    #[must_use]
    pub fn new(db: stube_db::Db) -> Self {
        Self {
            source: ModuleTxSource::core(db),
        }
    }
}

impl Approvals for PgApprovals {
    fn lookup(
        &self,
        household: HouseholdId,
        account: AccountId,
        client: &ClientId,
    ) -> BoxFuture<'_, Result<Option<Approval>, Problem>> {
        let client = client.as_str().to_owned();
        Box::pin(async move {
            let scope = TxScope::for_job(household, "core.mcp.approval");
            let mut tx = self.source.begin(&scope).await?;
            let row: Option<(Vec<String>, Vec<String>, bool, i64)> = sqlx::query_as(
                r"SELECT tool_snapshot, scopes, unattended_writes,
                         (extract(epoch from approved_at) * 1000)::bigint
                  FROM core.mcp_approvals
                  WHERE household_id = $1 AND account_id = $2 AND client_id = $3
                    AND revoked_at IS NULL",
            )
            .bind(household.uuid())
            .bind(account.uuid())
            .bind(&client)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not read an MCP approval");
                Problem::core(stube_sdk::CoreProblem::Internal)
            })?;
            tx.commit().await?;
            Ok(row.map(
                |(tool_snapshot, scopes, unattended_writes, version)| Approval {
                    tool_snapshot,
                    scopes,
                    unattended_writes,
                    version: u64::try_from(version).unwrap_or(0),
                },
            ))
        })
    }
}

/// A member's role changed.
const MEMBERSHIP_UPDATED: &str = "dev.stube.core.membership.updated";
/// A membership ended.
const MEMBERSHIP_REMOVED: &str = "dev.stube.core.membership.removed";

/// The subscriber that ends the unattended choice with the membership it was made in.
#[must_use]
pub fn choice_subscriber() -> EventSubscriber {
    EventSubscriber::new(
        "core.mcp-unattended-choice",
        [MEMBERSHIP_UPDATED, MEMBERSHIP_REMOVED],
        Arc::new(ClearChoice),
    )
}

/// Clears the unattended choice of an account that became a guest or left, so a later
/// promotion or return does not bring it back. Calls meanwhile are held by the live role.
#[derive(Debug)]
struct ClearChoice;

impl EventHandler for ClearChoice {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            // Judged by the event: the person may already be a member again.
            let guest = event.data.get("role").and_then(|role| role.as_str()) == Some("guest");
            if event.type_ != MEMBERSHIP_REMOVED && !guest {
                return Ok(());
            }
            sqlx::query(
                "UPDATE core.mcp_approvals SET unattended_writes = false \
                 WHERE household_id = $1 AND account_id = $2 AND unattended_writes \
                   AND revoked_at IS NULL",
            )
            .bind(event.household.uuid())
            .bind(event.subject.uuid())
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not clear the unattended choice");
                ErrorCode::new("mcp-approvals").unwrap_or(ErrorCode::PANICKED)
            })?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source that counts its lookups and answers what it was told.
    struct Counting {
        approval: Mutex<Option<Approval>>,
        lookups: Mutex<u32>,
    }

    impl Approvals for Counting {
        fn lookup(
            &self,
            _: HouseholdId,
            _: AccountId,
            _: &ClientId,
        ) -> BoxFuture<'_, Result<Option<Approval>, Problem>> {
            *self.lookups.lock().unwrap() += 1;
            let approval = self.approval.lock().unwrap().clone();
            Box::pin(async move { Ok(approval) })
        }
    }

    fn approval() -> Approval {
        Approval {
            tool_snapshot: vec!["core_whoami".to_owned()],
            scopes: vec!["core:read".to_owned()],
            unattended_writes: false,
            version: 1,
        }
    }

    #[tokio::test]
    async fn a_revoked_approval_is_seen_within_thirty_seconds() {
        let source = Arc::new(Counting {
            approval: Mutex::new(Some(approval())),
            lookups: Mutex::new(0),
        });
        let cache = Cache::new(source.clone());
        let (household, account) = (HouseholdId::new(), AccountId::new());
        let client = ClientId::new("agent");
        let start = Instant::now();

        assert!(
            cache
                .lookup(household, account, &client, start)
                .await
                .unwrap()
                .is_some()
        );
        // Inside the window the cached answer is used.
        assert!(
            cache
                .lookup(household, account, &client, start + Duration::from_secs(29))
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(*source.lookups.lock().unwrap(), 1);

        // Revoked, and the next lookup after the window sees it.
        *source.approval.lock().unwrap() = None;
        assert!(
            cache
                .lookup(household, account, &client, start + Duration::from_secs(31))
                .await
                .unwrap()
                .is_none()
        );
    }

    /// A source whose first lookup reads the approval, then waits to be let go.
    struct Slow {
        approval: Mutex<Option<Approval>>,
        reading: tokio::sync::Notify,
        go: tokio::sync::Notify,
        first: std::sync::atomic::AtomicBool,
    }

    impl Approvals for Slow {
        fn lookup(
            &self,
            _: HouseholdId,
            _: AccountId,
            _: &ClientId,
        ) -> BoxFuture<'_, Result<Option<Approval>, Problem>> {
            Box::pin(async move {
                let approval = self.approval.lock().unwrap().clone();
                if self.first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    self.reading.notify_one();
                    self.go.notified().await;
                }
                Ok(approval)
            })
        }
    }

    /// A lookup that read the old approval before the change does not bring it back.
    #[tokio::test]
    async fn a_late_lookup_does_not_restore_a_forgotten_approval() {
        let source = Arc::new(Slow {
            approval: Mutex::new(Some(approval())),
            reading: tokio::sync::Notify::new(),
            go: tokio::sync::Notify::new(),
            first: true.into(),
        });
        let cache = Cache::new(source.clone());
        let (household, account) = (HouseholdId::new(), AccountId::new());
        let client = ClientId::new("agent");
        let now = Instant::now();

        let (late, ()) = tokio::join!(cache.lookup(household, account, &client, now), async {
            source.reading.notified().await;
            *source.approval.lock().unwrap() = None;
            cache.forget(household, account, &client);
            source.go.notify_one();
        });

        assert_eq!(
            late.unwrap(),
            Some(approval()),
            "it began before the change"
        );
        let next = cache.lookup(household, account, &client, now).await;
        assert_eq!(next.unwrap(), None);
    }

    #[tokio::test]
    async fn a_changed_catalog_is_a_new_version() {
        let source = Arc::new(Counting {
            approval: Mutex::new(Some(approval())),
            lookups: Mutex::new(0),
        });
        let cache = Cache::new(source.clone());
        let (household, account) = (HouseholdId::new(), AccountId::new());
        let client = ClientId::new("agent");
        let start = Instant::now();
        assert_eq!(
            cache
                .lookup(household, account, &client, start)
                .await
                .unwrap()
                .unwrap()
                .version,
            1
        );

        let mut changed = approval();
        changed.version = 2;
        *source.approval.lock().unwrap() = Some(changed);
        let seen = cache
            .lookup(household, account, &client, start + CACHE_TTL)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(seen.version, 2);
    }
}
