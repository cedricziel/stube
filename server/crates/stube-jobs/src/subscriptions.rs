//! Subscriptions and the router (D7): every declared subscriber gets a durable scan
//! watermark, and a router pass turns the sequenced events it matches into one delivery
//! lane per household, so one household's backlog cannot stall another's.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::Value;
use stube_db::{Db, InstanceTx};
use stube_sdk::SnapshotSource;
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::{EventSubscriber, EventType};
use stube_sdk::pattern::{InvalidPattern, TypePattern};
use tokio::sync::watch;

use crate::sequencer::NOTIFY;
use crate::wakeup::{listen, wakeup};
use crate::{backfill, registry::KindRegistry};

/// Events one router pass reads per subscriber.
pub const BATCH: i64 = 1000;

/// How often the router polls without a notification.
pub const POLL: Duration = Duration::from_secs(1);

/// How often a running server refreshes its subscribers' `last_seen_at`; retention and
/// the completion query treat a subscriber not seen for a day as gone (D7).
pub const REFRESH: Duration = Duration::from_secs(60);

/// A subscription could not be built or its snapshot declarations are incomplete.
#[derive(Debug, thiserror::Error)]
pub enum SubscriptionError {
    /// A declared event pattern is invalid.
    #[error(transparent)]
    Pattern(#[from] InvalidPattern),
    /// A backfill subscriber has no source for a matched event type.
    #[error("backfill subscriber `{subscriber}` has no SnapshotSource for `{type_}`")]
    MissingSnapshotSource {
        /// Subscriber missing a source.
        subscriber: String,
        /// Matched event type missing a source.
        type_: String,
    },
}

/// A declared subscriber with its parsed patterns and its module's default.
#[derive(Clone)]
#[non_exhaustive]
pub struct SubscriberInfo {
    /// The owning module.
    pub module: String,
    /// The subscription.
    pub subscriber: EventSubscriber,
    /// `subscriber.patterns`, parsed once.
    pub patterns: Vec<TypePattern>,
    /// Whether the module is on for households that made no choice.
    pub default_enabled: bool,
}

impl SubscriberInfo {
    /// Whether `type_` matches one of the subscriber's patterns.
    #[must_use]
    pub fn matches(&self, type_: &str) -> bool {
        self.patterns.iter().any(|pattern| pattern.matches(type_))
    }
}

impl std::fmt::Debug for SubscriberInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubscriberInfo")
            .field("module", &self.module)
            .field("subscriber", &self.subscriber)
            .finish_non_exhaustive()
    }
}

/// Every declared subscriber, by name (`<module>.<name>`).
#[derive(Clone, Debug, Default)]
pub struct Subscriptions {
    by_name: BTreeMap<String, SubscriberInfo>,
    default_off: BTreeSet<String>,
}

impl Subscriptions {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The `EventSubscriber` contributions of every enabled module.
    ///
    /// # Errors
    ///
    /// A pattern that does not parse; startup validation refuses those first.
    pub fn from_contributions(all: &AllContributions) -> Result<Self, SubscriptionError> {
        let mut subscriptions = Self::new();
        for (module, subscriber) in all.get::<EventSubscriber>() {
            subscriptions.register(module, subscriber.clone())?;
        }
        let types: Vec<String> = all
            .get::<EventType>()
            .map(|(_, event)| event.type_.clone())
            .collect();
        let sources: Vec<String> = all
            .get::<Box<dyn SnapshotSource>>()
            .map(|(_, source)| source.event_type_prefix().to_owned())
            .collect();
        for info in subscriptions.iter().filter(|info| info.subscriber.backfill) {
            validate_backfill_sources(&info.subscriber.name, &info.patterns, &types, &sources)?;
        }
        Ok(subscriptions)
    }

    /// Adds `subscriber` of `module`; startup validation has already refused duplicates
    /// and foreign names.
    ///
    /// # Errors
    ///
    /// A pattern that does not parse.
    pub fn register(
        &mut self,
        module: &str,
        subscriber: EventSubscriber,
    ) -> Result<(), InvalidPattern> {
        let patterns = subscriber
            .patterns
            .iter()
            .map(|pattern| TypePattern::parse(pattern))
            .collect::<Result<Vec<_>, _>>()?;
        self.by_name.insert(
            subscriber.name.clone(),
            SubscriberInfo {
                module: module.to_owned(),
                subscriber,
                patterns,
                default_enabled: !self.default_off.contains(module),
            },
        );
        Ok(())
    }

    /// Marks `module` as off for households that made no choice.
    pub fn default_off(&mut self, module: &str) {
        self.default_off.insert(module.to_owned());
        for info in self.by_name.values_mut() {
            if info.module == module {
                info.default_enabled = false;
            }
        }
    }

    /// The modules that are off for households that made no choice.
    pub fn default_off_modules(&self) -> impl Iterator<Item = &str> + '_ {
        self.default_off.iter().map(String::as_str)
    }

    /// The subscriber `name`, if declared.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&SubscriberInfo> {
        self.by_name.get(name)
    }

    /// Every subscriber.
    pub fn iter(&self) -> impl Iterator<Item = &SubscriberInfo> + '_ {
        self.by_name.values()
    }

    /// Whether no subscriber is declared.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

fn validate_backfill_sources(
    subscriber: &str,
    patterns: &[TypePattern],
    event_types: &[String],
    source_prefixes: &[String],
) -> Result<(), SubscriptionError> {
    for type_ in event_types {
        if patterns.iter().any(|pattern| pattern.matches(type_))
            && !source_prefixes.iter().any(|prefix| prefix == type_)
        {
            return Err(SubscriptionError::MissingSnapshotSource {
                subscriber: subscriber.to_owned(),
                type_: type_.clone(),
            });
        }
    }
    Ok(())
}

/// Registers every declared subscriber with `core.event_subscriptions`: a new one starts
/// at the current head, so it sees events committed after its registration (D7).
///
/// # Errors
///
/// The database failed.
pub async fn register_subscriptions(
    tx: &mut InstanceTx,
    subscriptions: &Subscriptions,
) -> Result<(), sqlx::Error> {
    let names: Vec<&str> = subscriptions
        .iter()
        .map(|info| info.subscriber.name.as_str())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO core.event_subscriptions (subscriber, scanned, last_seen_at) \
         SELECT n, coalesce((SELECT max(position) FROM core.events), 0), now() \
         FROM unnest($1::text[]) AS n \
         ON CONFLICT (subscriber) DO UPDATE SET last_seen_at = EXCLUDED.last_seen_at",
    )
    .bind(&names)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Refreshes the `last_seen_at` of every declared subscriber, which keeps it counted as
/// active for retention and the completion query.
///
/// # Errors
///
/// The database failed.
pub async fn touch_subscriptions(
    tx: &mut InstanceTx,
    subscriptions: &Subscriptions,
) -> Result<(), sqlx::Error> {
    let names: Vec<&str> = subscriptions
        .iter()
        .map(|info| info.subscriber.name.as_str())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE core.event_subscriptions SET last_seen_at = now()::timestamptz \
                 WHERE subscriber = ANY($1)",
    )
    .bind(&names)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// One router pass for `subscriber`: routes the next [`BATCH`] sequenced events matching
/// its patterns into one lane per household, and advances its scan watermark past them.
/// Returns how many lanes it touched.
///
/// # Errors
///
/// The database failed.
pub async fn route(tx: &mut InstanceTx, subscriber: &SubscriberInfo) -> Result<u64, sqlx::Error> {
    let Some(batch) = route_batch(tx, subscriber).await? else {
        return Ok(0);
    };
    persist_route(tx, subscriber, batch).await
}

/// Routes one pass while starting snapshots for new lanes and handling module lifecycle
/// events in the same instance transaction that advances the scan watermark.
///
/// # Errors
///
/// Returns an error if routing queries fail, the backfill job kind is not registered, or a
/// household transaction fails while starting a backfill.
pub async fn route_with_backfill(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    default_off: &[&str],
) -> Result<u64, backfill::BackfillError> {
    let Some(batch) = route_batch(tx, subscriber).await? else {
        return Ok(0);
    };
    for (household, type_, data) in &batch.events {
        let module = data
            .as_ref()
            .and_then(|data| data.get("module"))
            .and_then(Value::as_str);
        backfill::on_lifecycle_in_tx(
            tx,
            registry,
            subscriber,
            type_,
            module,
            *household,
            default_off,
        )
        .await?;
    }
    if subscriber.subscriber.backfill {
        for household in batch.lanes.keys() {
            backfill::start_if_missing(tx, registry, subscriber, *household, default_off).await?;
        }
    }
    Ok(persist_route(tx, subscriber, batch).await?)
}

struct RouteBatch {
    last: i64,
    events: Vec<(stube_sdk::HouseholdId, String, Option<Value>)>,
    lanes: BTreeMap<stube_sdk::HouseholdId, (i64, i64)>,
}

async fn route_batch(
    tx: &mut InstanceTx,
    subscriber: &SubscriberInfo,
) -> Result<Option<RouteBatch>, sqlx::Error> {
    let name = subscriber.subscriber.name.as_str();
    let Some(scanned): Option<i64> =
        sqlx::query_scalar("SELECT scanned FROM core.event_subscriptions WHERE subscriber = $1")
            .bind(name)
            .fetch_optional(tx.conn())
            .await?
    else {
        return Ok(None);
    };
    let events: Vec<(i64, stube_sdk::HouseholdId, String, Option<Value>)> = sqlx::query_as(
        "SELECT position, household_id, type, \
           CASE WHEN type IN ('dev.stube.core.module.enabled', \
                              'dev.stube.core.module.purged') THEN envelope -> 'data' END \
         FROM core.events \
         WHERE position > $1 ORDER BY position LIMIT $2",
    )
    .bind(scanned)
    .bind(BATCH)
    .fetch_all(tx.conn())
    .await?;
    let Some((last, _, _, _)) = events.last() else {
        return Ok(None);
    };
    // Per household: where its cursor starts (one before its first matching event) and
    // the highest matching position routed to it.
    let mut lanes: BTreeMap<stube_sdk::HouseholdId, (i64, i64)> = BTreeMap::new();
    for (position, household, type_, _) in &events {
        if !subscriber.matches(type_) {
            continue;
        }
        lanes
            .entry(*household)
            .and_modify(|(_, target)| *target = (*target).max(*position))
            .or_insert((position - 1, *position));
    }
    Ok(Some(RouteBatch {
        last: *last,
        events: events
            .into_iter()
            .map(|(_, household, type_, data)| (household, type_, data))
            .collect(),
        lanes,
    }))
}

async fn persist_route(
    tx: &mut InstanceTx,
    subscriber: &SubscriberInfo,
    batch: RouteBatch,
) -> Result<u64, sqlx::Error> {
    for (household, (position, target)) in &batch.lanes {
        sqlx::query(
            "INSERT INTO core.event_lanes (subscriber, household_id, position, target) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (subscriber, household_id) DO UPDATE \
             SET target = greatest(core.event_lanes.target, EXCLUDED.target)",
        )
        .bind(&subscriber.subscriber.name)
        .bind(household)
        .bind(position)
        .bind(target)
        .execute(tx.conn())
        .await?;
    }
    sqlx::query("UPDATE core.event_subscriptions SET scanned = $2 WHERE subscriber = $1")
        .bind(&subscriber.subscriber.name)
        .bind(batch.last)
        .execute(tx.conn())
        .await?;
    Ok(u64::try_from(batch.lanes.len()).unwrap_or(u64::MAX))
}

/// Runs the router until `stop` turns true: registers the subscribers (and refreshes their
/// `last_seen_at` every `refresh`), routes each of them one batch at a time, and wakes on
/// the sequencer's notification or after `poll`.
pub async fn run_router(
    db: Db,
    subscriptions: std::sync::Arc<Subscriptions>,
    registry: std::sync::Arc<KindRegistry>,
    poll: Duration,
    refresh: Duration,
    mut stop: watch::Receiver<bool>,
) {
    let mut listener = listen(&db, NOTIFY).await;
    let mut listening = tokio::time::Instant::now();
    let mut touched = tokio::time::Instant::now() - refresh;
    loop {
        if *stop.borrow() {
            return;
        }
        let refresh_now = touched.elapsed() >= refresh;
        match pass(&db, &subscriptions, &registry, refresh_now).await {
            Ok(()) => {}
            Err(error) => tracing::warn!(%error, "routing events failed"),
        }
        if refresh_now {
            touched = tokio::time::Instant::now();
        }
        if listener.is_none() && listening.elapsed() >= poll {
            listener = listen(&db, NOTIFY).await;
            listening = tokio::time::Instant::now();
        }
        tokio::select! {
            () = wakeup(&mut listener) => {}
            () = tokio::time::sleep(poll) => {}
            changed = stop.changed() => if changed.is_err() || *stop.borrow() { return },
        }
    }
}

/// Registration (with the `last_seen_at` refresh when `refresh`), then one batch per
/// subscriber; each step in a transaction of its own.
async fn pass(
    db: &Db,
    subscriptions: &Subscriptions,
    registry: &KindRegistry,
    refresh: bool,
) -> Result<(), backfill::BackfillError> {
    let mut tx = db.instance_tx().await?;
    register_subscriptions(&mut tx, subscriptions).await?;
    let default_off: Vec<&str> = subscriptions.default_off_modules().collect();
    for subscriber in subscriptions.iter().filter(|info| info.subscriber.backfill) {
        backfill::start_for_new_lanes(&mut tx, registry, subscriber, &default_off).await?;
    }
    if refresh {
        touch_subscriptions(&mut tx, subscriptions).await?;
    }
    tx.commit().await?;
    for subscriber in subscriptions.iter() {
        loop {
            let mut tx = db.instance_tx().await?;
            let touched = route_with_backfill(&mut tx, registry, subscriber, &default_off).await?;
            tx.commit().await?;
            if touched == 0 {
                break;
            }
        }
    }
    Ok(())
}

/// Whether `module` is enabled for `household`: its choice, or the module's default when
/// it made none (R51). `default_off` lists the modules that are off by default.
///
/// # Errors
///
/// The database failed.
pub async fn module_enabled(
    conn: &mut sqlx::PgConnection,
    household: stube_sdk::HouseholdId,
    module: &str,
    default_off: &[&str],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT coalesce((SELECT enabled FROM core.household_modules \
                          WHERE household_id = $1 AND module_id = $2), $2 <> ALL($3))",
    )
    .bind(household)
    .bind(module)
    .bind(default_off)
    .fetch_one(conn)
    .await
}

#[cfg(test)]
mod tests {
    use super::validate_backfill_sources;
    use std::sync::Arc;

    use super::Subscriptions;

    use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
    use stube_sdk::jobs::ErrorCode;
    use stube_sdk::pattern::TypePattern;

    /// A subscriber that does nothing; the tests here never deliver.
    #[derive(Debug)]
    struct Noop;

    impl EventHandler for Noop {
        fn handle<'a>(
            &'a self,
            _tx: &'a mut DeliveryTx,
            _ev: &'a EventEnvelope,
        ) -> stube_sdk::BoxFuture<'a, Result<(), ErrorCode>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn default_off_marks_a_module_for_households_without_a_choice() {
        let mut subscriptions = Subscriptions::new();
        subscriptions
            .register(
                "files",
                EventSubscriber::new("files.indexer", ["dev.stube.files.**"], Arc::new(Noop)),
            )
            .unwrap();
        assert!(subscriptions.get("files.indexer").unwrap().default_enabled);

        subscriptions.default_off("files");
        assert!(!subscriptions.get("files.indexer").unwrap().default_enabled);
        assert_eq!(
            subscriptions.default_off_modules().collect::<Vec<_>>(),
            ["files"]
        );
    }

    #[test]
    fn backfill_subscriber_without_snapshot_source_rejected() {
        let pattern = TypePattern::parse("dev.stube.files.file.**").unwrap();
        let result = validate_backfill_sources(
            "files.indexer",
            &[pattern],
            &["dev.stube.files.file.created".into()],
            &[],
        );

        assert!(matches!(
            result,
            Err(super::SubscriptionError::MissingSnapshotSource { .. })
        ));
    }
}
