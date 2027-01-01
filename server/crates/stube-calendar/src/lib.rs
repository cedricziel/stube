//! A shared calendar in each participating household, and a private one for each member.
mod api;
mod birthdays;
mod calendars;
mod dav;
mod deleted;
mod deletions;
mod display;
mod edit;
mod export;
mod feed;
mod fields;
mod import;
mod index;
mod kept;
mod manage;
mod occurrences;
mod refresh;
mod reminders;
mod save;
mod search;
mod subscriptions;
mod take_over;
mod target;
mod transfer;
use calendars::{ADDED, COLLECTIONS, CalendarKind, Place};
use kept::{DeletedEvent, Reason};
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};
use stube_ical::{Resource, Span};
use stube_sdk::{
    Capability, CoreProblem, Hosts, HouseholdTx, Manifest, Migration, Module, ModuleCtx, Principal,
    PrincipalKind, Problem, TxScope,
    collections::{added::Row, hold_access},
    db::sqlx,
    mcp::CallConfirmation,
};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// The household Calendar module.
#[derive(Debug, Default)]
pub struct Calendar(Arc<OnceLock<ModuleCtx>>, import::Slots);

impl Module for Calendar {
    fn manifest(&self) -> Manifest {
        Manifest::new("calendar", env!("CARGO_PKG_VERSION"))
            .contract("^1.53")
            .default_enabled(false)
            .protocols(&["caldav"])
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Mcp,
                Capability::Jobs,
                Capability::Events,
                Capability::Search,
                Capability::Dates,
                Capability::HttpOutbound(Hosts::Any),
            ])
    }
    fn contribute(&self, c: &mut stube_sdk::Contributions) -> Result<(), stube_sdk::ModuleError> {
        c.add::<Box<dyn stube_sdk::exports::Exporter>>(Box::new(Self::default()));
        c.add(stube_web_embed::bundle!("web/dist"));
        c.add(
            stube_sdk::surface::ClientSurface::new()
                .nav_entry(
                    stube_sdk::surface::NavEntry::new("Calendar", "calendar")
                        .named("de", "Kalender"),
                )
                .route("/calendar/agenda")
                .route("/calendar/event/{id}")
                .route("/calendar/subscribe"),
        );
        c.add(stube_sdk::WellKnownClaim::new("caldav", "/dav/calendar/"));
        for route in dav::routes() {
            c.add(route);
        }
        for r in api::routes() {
            c.add(r);
        }
        for route in subscriptions::routes() {
            c.add(route);
        }
        c.add(refresh::route());
        c.add(import::route(&self.1));
        c.add(save::route());
        for resolver in save::Resolver::ALL {
            c.add::<Box<dyn stube_sdk::ObjectResolver>>(Box::new(resolver));
        }
        c.add(COLLECTIONS.authz_type());
        c.add(ADDED.authz_type());
        COLLECTIONS.contribute(c, self.0.clone());
        ADDED.contribute(c, self.0.clone());
        display::contribute(c, self.0.clone());
        feed::contribute(c, self.0.clone());
        index::contribute(c, self.0.clone());
        kept::contribute(c, self.0.clone());
        search::contribute(c, &self.0);
        for tool in api::tools().map_err(|e| stube_sdk::ModuleError(e.to_string()))? {
            c.add(tool);
        }
        Ok(())
    }
    fn start(
        &self,
        ctx: ModuleCtx,
    ) -> stube_sdk::BoxFuture<'_, Result<(), stube_sdk::ModuleError>> {
        Box::pin(async move {
            self.0
                .set(ctx)
                .map_err(|_| stube_sdk::ModuleError("calendar already started".into()))
        })
    }
    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), stube_sdk::ModuleError> {
        // A server that also runs jobs may have started the module already.
        let _ = self.0.set(ctx);
        Ok(())
    }
    fn call_tool<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> stube_sdk::BoxFuture<'a, Result<serde_json::Value, Problem>> {
        self.dispatch(call, action, args)
    }
    fn call_target<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> stube_sdk::BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let (ctx, principal) = (self.0.get()?, call.principal());
            if action == "import_events" {
                return Some(import::question(ctx, &self.1, principal, args).await);
            }
            target::target(ctx, principal, action, args).await
        })
    }
    fn call_confirmation<'a>(
        &'a self,
        call: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> stube_sdk::BoxFuture<'a, CallConfirmation> {
        Box::pin(async move {
            let Some(ctx) = self.0.get() else {
                return CallConfirmation::Always;
            };
            let rings = reminders::for_others(ctx, call.principal(), action, args).await;
            match rings {
                Some(_) => CallConfirmation::Always,
                None => CallConfirmation::AsTool,
            }
        })
    }
    fn migrations(&self) -> &'static [Migration] {
        &[
            Migration {
                version: 1,
                name: "events",
                sql: include_str!("../migrations/0001_events.sql"),
            },
            Migration {
                version: 2,
                name: "ranges",
                sql: include_str!("../migrations/0002_ranges.sql"),
            },
            Migration {
                version: 3,
                name: "calendars",
                sql: include_str!("../migrations/0003_calendars.sql"),
            },
            Migration {
                version: 4,
                name: "private_calendars",
                sql: include_str!("../migrations/0004_private_calendars.sql"),
            },
            Migration {
                version: 5,
                name: "left_calendars",
                sql: include_str!("../migrations/0005_left_calendars.sql"),
            },
            Migration {
                version: 6,
                name: "added_calendars",
                sql: include_str!("../migrations/0006_added_calendars.sql"),
            },
            Migration {
                version: 7,
                name: "display",
                sql: include_str!("../migrations/0007_display.sql"),
            },
            Migration {
                version: 8,
                name: "search",
                sql: include_str!("../migrations/0008_search.sql"),
            },
            Migration {
                version: 9,
                name: "hidden",
                sql: include_str!("../migrations/0009_hidden.sql"),
            },
            Migration {
                version: 10,
                name: "birthdays",
                sql: include_str!("../migrations/0010_birthdays.sql"),
            },
            Migration {
                version: 11,
                name: "subscriptions",
                sql: include_str!("../migrations/0011_subscriptions.sql"),
            },
            Migration {
                version: 12,
                name: "kept events",
                sql: include_str!("../migrations/0012_kept_events.sql"),
            },
        ]
    }
}

/// A request transaction with household membership and token scopes checked, and the
/// calendars that the caller may use. Every query names one of them, or all of them.
#[derive(Debug)]
pub struct Store {
    ctx: ModuleCtx,
    tx: HouseholdTx,
    /// Missing for a guest.
    shared: Option<Place>,
    private: Option<Place>,
    /// The private calendar, on which hangs what this person chose for themselves. It stays
    /// when a request is only about deleted calendars.
    own: Option<Uuid>,
    /// Those that a person added, the oldest first.
    added: Vec<Row>,
    /// The added calendars that follow an address and cannot be written to.
    subscribed: HashSet<Uuid>,
    caller: Uuid,
    read: bool,
    write: bool,
}

/// An event that the caller may use.
#[derive(sqlx::FromRow)]
struct Event {
    calendar_id: Option<Uuid>,
    etag: Uuid,
    payload: String,
}

/// The event as it was when this transaction deleted it, with the next revision.
#[derive(sqlx::FromRow)]
struct DeletedRow {
    id: Uuid,
    href: String,
    uid: String,
    payload: String,
    revision: i64,
}

/// The event as it was when a write without a condition locked it.
#[derive(sqlx::FromRow)]
pub(crate) struct CurrentEvent {
    pub(crate) id: Uuid,
    pub(crate) href: String,
    pub(crate) etag: Uuid,
    pub(crate) uid: String,
    pub(crate) payload: String,
    pub(crate) revision: i64,
}

/// What a `PUT` without a condition did.
pub(crate) enum PutWithoutCondition {
    Created(Uuid),
    Replaced(Uuid),
    /// `Some` carries the existing `ETag` when the stored text is also the sent bytes.
    Unchanged(Option<Uuid>),
    /// The address of the event whose UID conflicts with the sent one.
    UidConflict(String),
}

// A database diagnostic can contain the submitted event.
fn database_error(_: sqlx::Error) -> Problem {
    Problem::core(CoreProblem::Internal)
}

/// Reads searchable words off the threads that answer requests.
async fn words_of(source: &str) -> Result<Option<search::Words>, Problem> {
    let source = source.to_owned();
    tokio::task::spawn_blocking(move || search::Words::of(&source))
        .await
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// Serializes writers that add or replace events in one calendar.
pub(crate) async fn lock_events(tx: &mut HouseholdTx, place: Place) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("calendar:events:{household}:{}", place.id()))
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
    Ok(())
}

/// The range columns, as seconds for `to_timestamp`. An event without a first start is
/// always read.
fn range(span: Option<Span>) -> (Option<f64>, Option<f64>) {
    (
        span.map(|span| postgres_seconds(span.first)),
        span.and_then(|span| span.last).map(postgres_seconds),
    )
}

/// Seconds since 1970 within the years 1 to 9999, which `PostgreSQL` can hold exactly.
fn postgres_seconds(seconds: i64) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "the clamped seconds need fewer than 53 bits"
    )]
    let seconds = seconds.clamp(-62_135_596_800, 253_402_300_799) as f64;
    seconds
}

impl Store {
    /// Check the current household audience before looking up any event.
    ///
    /// # Errors
    /// Denies guests without a private calendar, unbound callers and missing scopes.
    pub async fn open(ctx: &ModuleCtx, p: &Principal, write: bool) -> Result<Self, Problem> {
        Self::holding(ctx, p, write, false).await
    }

    /// [`Self::open`] for a write that changes who has access, or that must not overlap such a
    /// change. One of these runs at a time in a household.
    pub(crate) async fn alone(ctx: &ModuleCtx, p: &Principal) -> Result<Self, Problem> {
        Self::holding(ctx, p, true, true).await
    }

    async fn holding(
        ctx: &ModuleCtx,
        p: &Principal,
        write: bool,
        alone: bool,
    ) -> Result<Self, Problem> {
        let read = p.scopes().has("calendar:read");
        let caller = p.account_id().map(|account| account.uuid());
        let caller = caller.ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        if !matches!(p.kind(), PrincipalKind::User | PrincipalKind::Agent)
            || (write && !p.scopes().has("calendar:write"))
            || (!write && !read)
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let scope = TxScope::from_principal(p)?;
        let mut tx = ctx.begin(&scope).await?;
        let permission = if write { "edit" } else { "view" };
        let opened = COLLECTIONS.open(ctx, &mut tx, p, permission).await?;
        if opened.shared.is_none() && opened.private.is_none() {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        if alone {
            ctx.authz()?.write(&mut tx, p, &[], &[]).await?;
        }
        if write {
            hold_access(ctx, &mut tx, p).await?;
        }
        // Who sees these two can change them too.
        let edits = p.scopes().has("calendar:write");
        let place = |kind| move |id| Place::new(id, kind, edits);
        let mut added = ADDED.open(ctx, &mut tx, p, (read, edits)).await?;
        let subscribed: HashSet<Uuid> =
            sqlx::query_scalar("SELECT calendar_id FROM subscriptions WHERE household_id=$1")
                .bind(tx.household().uuid())
                .fetch_all(tx.conn())
                .await
                .map_err(database_error)?
                .into_iter()
                .collect();
        if !read {
            added.retain(|row| row.edits && !subscribed.contains(&row.id));
        }
        Ok(Self {
            ctx: ctx.clone(),
            tx,
            shared: opened.shared.map(place(CalendarKind::Shared)),
            own: opened.private,
            private: opened.private.map(place(CalendarKind::Private)),
            added,
            subscribed,
            caller,
            read,
            write,
        })
    }

    /// Read the exact uploaded event and its revision.
    ///
    /// # Errors
    /// Fails without read scope or on database failure.
    pub async fn get(&mut self, id: Uuid) -> Result<Option<(Uuid, String)>, Problem> {
        self.readable()?;
        let event = self.stored(id).await?;
        Ok(event.map(|event| (event.etag, event.payload)))
    }

    /// Refuses a caller who may change the calendar and not see it.
    pub(crate) fn readable(&self) -> Result<(), Problem> {
        if self.read {
            Ok(())
        } else {
            Err(Problem::core(CoreProblem::Forbidden))
        }
    }

    /// Why nothing was changed. A caller who may not read learns only that the event is not
    /// there in the revision that they named.
    fn refusal(&self, problem: Problem) -> Problem {
        if self.read {
            problem
        } else {
            Problem::core(CoreProblem::PreconditionFailed)
        }
    }

    /// The same for work that shows none of it to the caller. Somebody else's event is
    /// missing here.
    async fn stored(&mut self, id: Uuid) -> Result<Option<Event>, Problem> {
        let (ids, shared) = self.columns();
        sqlx::query_as(
            "SELECT calendar_id,etag,payload FROM events
             WHERE household_id=$1 AND id=$2
               AND (calendar_id = ANY($3) OR ($4 AND calendar_id IS NULL))",
        )
        .bind(self.tx.household().uuid())
        .bind(id)
        .bind(ids)
        .bind(shared)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)
    }

    /// The household's calendar, which guests have no part in.
    fn shared(&self) -> Result<Place, Problem> {
        self.shared
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
    }

    /// Create once or replace exactly the revision seen by the client.
    ///
    /// # Errors
    /// Rejects missing permissions, unreadable events, duplicate or changed UIDs and stale writes.
    pub(crate) async fn put(
        &mut self,
        place: Place,
        id: Uuid,
        expected: Option<Uuid>,
        source: &str,
    ) -> Result<Uuid, Problem> {
        self.put_named(place, id, &format!("{id}.ics"), expected, source)
            .await
    }

    async fn put_named(
        &mut self,
        place: Place,
        id: Uuid,
        href: &str,
        expected: Option<Uuid>,
        source: &str,
    ) -> Result<Uuid, Problem> {
        if !self.write {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        place.editable()?;
        let event = Resource::parse(source)
            .filter(|_| id.get_version_num() == 7 && id.get_variant() == uuid::Variant::RFC4122)
            .ok_or_else(|| Problem::core(CoreProblem::Validation))?;
        let (first, last) = range(event.span());
        let tag = if let Some(previous) = expected {
            self.update_event(place, id, previous, event.uid(), source, (first, last))
                .await?
        } else {
            self.lock(place).await?;
            self.create_row(place, id, href, event.uid(), source, (first, last))
                .await?
        };
        if let Some(tag) = tag {
            return Ok(tag);
        }
        Err(Problem::core(
            self.collision(place, id, href, event.uid(), expected)
                .await?,
        ))
    }

    /// Updates a matching event row and lets search follow the new words. Returns the new
    /// `ETag`, or `None` when the row revision or UID did not match.
    async fn update_event(
        &mut self,
        place: Place,
        id: Uuid,
        expected: Uuid,
        uid: &str,
        source: &str,
        range: (Option<f64>, Option<f64>),
    ) -> Result<Option<Uuid>, Problem> {
        let tag = Uuid::now_v7();
        let (first, last) = range;
        let revision: Option<i64> = sqlx::query_scalar(
            "UPDATE events SET etag=$1,payload=$2,indexed=true,
                    revision=core.next_version(revision),unsearched=false,
                    first_start=to_timestamp($7),last_end=to_timestamp($8)
             WHERE household_id=$3 AND id=$4 AND etag=$5 AND uid=$6
               AND calendar_id IS NOT DISTINCT FROM $9
             RETURNING revision",
        )
        .bind(tag)
        .bind(source)
        .bind(self.tx.household().uuid())
        .bind(id)
        .bind(expected)
        .bind(uid)
        .bind(first)
        .bind(last)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        let Some(revision) = revision else {
            return Ok(None);
        };
        let words = words_of(source).await?;
        self.searched(place.global_id()?, (id, revision, tag), words)
            .await?;
        Ok(Some(tag))
    }

    /// Inserts a new event into a calendar whose lock the caller holds. Returns the new
    /// `ETag`, or `None` when nothing was inserted.
    async fn create_row(
        &mut self,
        place: Place,
        id: Uuid,
        href: &str,
        uid: &str,
        source: &str,
        range: (Option<f64>, Option<f64>),
    ) -> Result<Option<Uuid>, Problem> {
        let household = self.tx.household().uuid();
        let (first, last) = range;
        let full: bool = sqlx::query_scalar(
            "SELECT count(*) >= $7 AND NOT ($5 AND bool_or(id=$2 OR href=$3 OR uid=$4))
             FROM events WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $6",
        )
        .bind(household)
        .bind(id)
        .bind(href)
        .bind(uid)
        // Without this, a full calendar would tell anyone which events it has.
        .bind(self.read)
        .bind(place.column())
        .bind(import::MAX_EVENTS)
        .fetch_one(self.tx.conn())
        .await
        .map_err(database_error)?;
        if full {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        let tag = Uuid::now_v7();
        let revision: Option<i64> = sqlx::query_scalar(
            "INSERT INTO events(household_id,id,href,uid,etag,payload,indexed,first_start,last_end,calendar_id,revision)
             VALUES ($1,$2,$3,$4,$5,$6,true,to_timestamp($7),to_timestamp($8),$9,core.next_version(0))
             ON CONFLICT DO NOTHING RETURNING revision",
        )
        .bind(household)
        .bind(id)
        .bind(href)
        .bind(uid)
        .bind(tag)
        .bind(source)
        .bind(first)
        .bind(last)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        let Some(revision) = revision else {
            return Ok(None);
        };
        let words = words_of(source).await?;
        self.searched(place.global_id()?, (id, revision, tag), words)
            .await?;
        Ok(Some(tag))
    }

    /// Lets one request at a time add events to a calendar, so that it stays within what a
    /// newly connected phone can list.
    async fn lock(&mut self, place: Place) -> Result<(), Problem> {
        lock_events(&mut self.tx, place).await
    }

    /// Why a write found no room. An ID that somebody else's calendar has taken gets the
    /// answer of any event that the caller cannot read.
    async fn collision(
        &mut self,
        place: Place,
        id: Uuid,
        href: &str,
        uid: &str,
        expected: Option<Uuid>,
    ) -> Result<CoreProblem, Problem> {
        if let Some(event) = self.stored(id).await? {
            return Ok(if Some(event.etag) == expected {
                CoreProblem::Conflict
            } else {
                CoreProblem::PreconditionFailed
            });
        }
        if expected.is_some() {
            return Ok(CoreProblem::PreconditionFailed);
        }
        let (name, same): (Option<bool>, Option<bool>) = sqlx::query_as(
            "SELECT bool_or(href=$3),bool_or(uid=$4) FROM events
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
               AND (href=$3 OR uid=$4)",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .bind(href)
        .bind(uid)
        .fetch_one(self.tx.conn())
        .await
        .map_err(database_error)?;
        Ok(match (name, same) {
            (Some(true), _) => CoreProblem::PreconditionFailed,
            (_, Some(true)) => CoreProblem::Conflict,
            _ => CoreProblem::NotFound,
        })
    }

    /// Locks the calendar and the event at `href` for a write without a condition.
    async fn lock_event(
        &mut self,
        place: Place,
        href: &str,
    ) -> Result<Option<CurrentEvent>, Problem> {
        self.lock(place).await?;
        sqlx::query_as(
            "SELECT id,href,etag,uid,payload,revision FROM events
             WHERE household_id=$1 AND href=$2 AND calendar_id IS NOT DISTINCT FROM $3
             FOR UPDATE",
        )
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)
    }

    /// The address of the event with this UID in the calendar, if one is there.
    async fn href_of_uid(&mut self, place: Place, uid: &str) -> Result<Option<String>, Problem> {
        sqlx::query_scalar(
            "SELECT href FROM events
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND uid=$3",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .bind(uid)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)
    }

    /// Replaces the locked event with `source`, keeping the version before as replaced.
    /// Returns the new `ETag`, or `None` when both say the same and nothing changed.
    ///
    /// # Errors
    /// Fails on a database, keeping or search error.
    pub(crate) async fn replace_over_current(
        &mut self,
        place: Place,
        current: &CurrentEvent,
        source: &str,
        range: (Option<f64>, Option<f64>),
    ) -> Result<Option<Uuid>, Problem> {
        let same = {
            let stored = current.payload.clone();
            let sent = source.to_owned();
            tokio::task::spawn_blocking(move || {
                stube_ical::digest(&stored) == stube_ical::digest(&sent)
            })
            .await
            .map_err(|_| Problem::core(CoreProblem::Internal))?
        };
        if same {
            return Ok(None);
        }
        kept::keep(
            &self.ctx,
            &mut self.tx,
            place,
            Reason::Replaced,
            DeletedEvent {
                event_id: Some(current.id),
                href: current.href.clone(),
                uid: current.uid.clone(),
                payload: current.payload.clone(),
                revision: current.revision,
            },
        )
        .await?;
        let Some(tag) = self
            .update_event(place, current.id, current.etag, &current.uid, source, range)
            .await?
        else {
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        };
        Ok(Some(tag))
    }

    /// Creates, replaces or leaves an event unchanged for a `PUT` without a condition.
    ///
    /// # Errors
    /// Rejects missing permissions, missing read scope and unreadable events.
    pub(crate) async fn put_without_condition(
        &mut self,
        place: Place,
        href: &str,
        source: &str,
    ) -> Result<PutWithoutCondition, Problem> {
        if !self.write {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        self.readable()?;
        place.editable()?;
        let parsed = {
            let text = source.to_owned();
            tokio::task::spawn_blocking(move || {
                Resource::parse(&text).map(|event| (event.uid().to_owned(), range(event.span())))
            })
            .await
            .map_err(|_| Problem::core(CoreProblem::Internal))?
        }
        .ok_or_else(|| Problem::core(CoreProblem::Validation))?;
        let (uid, range) = parsed;
        if let Some(current) = self.lock_event(place, href).await? {
            if current.uid != uid {
                let target = self
                    .href_of_uid(place, &uid)
                    .await?
                    .unwrap_or_else(|| href.to_owned());
                return Ok(PutWithoutCondition::UidConflict(target));
            }
            let same_bytes = current.payload.as_bytes() == source.as_bytes();
            return match self
                .replace_over_current(place, &current, source, range)
                .await?
            {
                Some(tag) => Ok(PutWithoutCondition::Replaced(tag)),
                None => Ok(PutWithoutCondition::Unchanged(
                    same_bytes.then_some(current.etag),
                )),
            };
        }
        if let Some(target) = self.href_of_uid(place, &uid).await? {
            return Ok(PutWithoutCondition::UidConflict(target));
        }
        let id = Uuid::now_v7();
        let Some(tag) = self
            .create_row(place, id, href, &uid, source, range)
            .await?
        else {
            return Err(Problem::core(CoreProblem::Conflict));
        };
        Ok(PutWithoutCondition::Created(tag))
    }

    /// Deletes what is at `href` without a condition, keeping it as deleted. Returns `false`
    /// when nothing was there.
    ///
    /// # Errors
    /// Rejects missing permissions, missing read scope and database failures.
    pub(crate) async fn delete_without_condition(
        &mut self,
        place: Place,
        href: &str,
    ) -> Result<bool, Problem> {
        if !self.write {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        self.readable()?;
        place.editable()?;
        self.lock(place).await?;
        let found: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT id,etag FROM events
             WHERE household_id=$1 AND href=$2 AND calendar_id IS NOT DISTINCT FROM $3
             FOR UPDATE",
        )
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        let Some((id, tag)) = found else {
            return Ok(false);
        };
        self.remove_event(id, tag, true).await?;
        Ok(true)
    }

    /// Delete exactly the revision seen by the client, with all its days. The event is kept
    /// for 30 days so that a person can bring it back.
    ///
    /// # Errors
    /// Rejects missing permissions, unknown events and stale revisions.
    pub async fn delete(&mut self, id: Uuid, expected: Uuid) -> Result<(), Problem> {
        self.remove_event(id, expected, true).await
    }

    /// Removes the old calendar's copy of an event that a move just created in another
    /// calendar. Nothing is kept, because the event is still there.
    ///
    /// # Errors
    /// Rejects missing permissions, unknown events and stale revisions.
    pub(crate) async fn delete_moved(&mut self, id: Uuid, expected: Uuid) -> Result<(), Problem> {
        self.remove_event(id, expected, false).await
    }

    async fn remove_event(&mut self, id: Uuid, expected: Uuid, keep: bool) -> Result<(), Problem> {
        if !self.write {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let Some(event) = self.stored(id).await? else {
            return Err(self.refusal(Problem::core(CoreProblem::NotFound)));
        };
        let place = self.place(event.calendar_id)?.editable()?;
        let deleted: Option<DeletedRow> = sqlx::query_as(
            "DELETE FROM events WHERE household_id=$1 AND id=$2 AND etag=$3
               AND calendar_id IS NOT DISTINCT FROM $4
             RETURNING id,href,uid,payload,core.next_version(revision) AS revision",
        )
        .bind(self.tx.household().uuid())
        .bind(id)
        .bind(expected)
        .bind(event.calendar_id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        if let Some(deleted) = deleted {
            let revision = deleted.revision;
            if keep {
                kept::keep(
                    &self.ctx,
                    &mut self.tx,
                    place,
                    Reason::Deleted,
                    DeletedEvent {
                        event_id: Some(deleted.id),
                        href: deleted.href,
                        uid: deleted.uid,
                        payload: deleted.payload,
                        revision,
                    },
                )
                .await?;
            }
            return self.unfound(id, revision).await;
        }
        Err(Problem::core(CoreProblem::PreconditionFailed))
    }

    /// Complete the transaction.
    ///
    /// # Errors
    /// Propagates a failed commit.
    pub async fn commit(self) -> Result<(), Problem> {
        self.tx.commit().await
    }
}
