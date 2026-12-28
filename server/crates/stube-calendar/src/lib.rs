//! A single shared calendar in each participating household.
mod api;
mod calendars;
mod dav;
mod edit;
mod export;
mod fields;
mod index;
mod occurrences;
mod target;
use std::sync::{Arc, OnceLock};
use stube_ical::{Resource, Span};
use stube_sdk::{
    Capability, CoreProblem, HouseholdTx, Manifest, Migration, Module, ModuleCtx, Principal,
    PrincipalKind, Problem, TxScope, authz::ObjectRef, db::sqlx,
};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// The household Calendar module.
#[derive(Debug, Default)]
pub struct Calendar(Arc<OnceLock<ModuleCtx>>);

impl Module for Calendar {
    fn manifest(&self) -> Manifest {
        Manifest::new("calendar", env!("CARGO_PKG_VERSION"))
            .contract("^1.26")
            .default_enabled(false)
            .protocols(&["caldav"])
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Mcp,
                Capability::Jobs,
            ])
    }
    fn contribute(&self, c: &mut stube_sdk::Contributions) -> Result<(), stube_sdk::ModuleError> {
        c.add::<Box<dyn stube_sdk::exports::Exporter>>(Box::new(Self::default()));
        c.add(stube_web_embed::bundle!("web/dist"));
        c.add(
            stube_sdk::surface::ClientSurface::new()
                .nav("Calendar", "calendar")
                .route("/calendar/agenda"),
        );
        c.add(stube_sdk::WellKnownClaim::new("caldav", "/dav/calendar/"));
        for route in dav::routes() {
            c.add(route);
        }
        for r in api::routes() {
            c.add(r);
        }
        c.add(calendars::authz_type());
        index::contribute(c, self.0.clone());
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
        Box::pin(async move { target::target(self.0.get()?, call.principal(), action, args).await })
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
        ]
    }
}

/// A request transaction with household membership and token scopes checked.
#[derive(Debug)]
pub struct Store {
    tx: HouseholdTx,
    read: bool,
    write: bool,
}

// A database diagnostic can contain the submitted event.
fn database_error(_: sqlx::Error) -> Problem {
    Problem::core(CoreProblem::Internal)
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
    /// Denies guests, unbound callers and missing scopes.
    pub async fn open(ctx: &ModuleCtx, p: &Principal, write: bool) -> Result<Self, Problem> {
        let read = p.scopes().has("calendar:read");
        if !matches!(p.kind(), PrincipalKind::User | PrincipalKind::Agent)
            || p.account_id().is_none()
            || (write && !p.scopes().has("calendar:write"))
            || (!write && !read)
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let scope = TxScope::from_principal(p)?;
        let mut tx = ctx.begin(&scope).await?;
        let home = ObjectRef::new("core/household", scope.household().uuid());
        if !ctx.authz()?.check(&mut tx, p, "edit", &home).await? {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        Ok(Self { tx, read, write })
    }

    /// Read the exact uploaded event and its revision.
    ///
    /// # Errors
    /// Fails without read scope or on database failure.
    pub async fn get(&mut self, id: Uuid) -> Result<Option<(Uuid, String)>, Problem> {
        self.readable()?;
        self.stored(id).await
    }

    /// Refuses a caller who may change the calendar and not see it.
    fn readable(&self) -> Result<(), Problem> {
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

    /// The same for work that shows none of it to the caller.
    async fn stored(&mut self, id: Uuid) -> Result<Option<(Uuid, String)>, Problem> {
        sqlx::query_as("SELECT etag,payload FROM events WHERE household_id=$1 AND id=$2")
            .bind(self.tx.household().uuid())
            .bind(id)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(database_error)
    }

    /// Create once or replace exactly the revision seen by the client.
    ///
    /// # Errors
    /// Rejects missing permissions, unreadable events, duplicate or changed UIDs and stale writes.
    pub async fn put(
        &mut self,
        id: Uuid,
        expected: Option<Uuid>,
        source: &str,
    ) -> Result<Uuid, Problem> {
        self.put_named(id, &format!("{id}.ics"), expected, source)
            .await
    }

    async fn put_named(
        &mut self,
        id: Uuid,
        href: &str,
        expected: Option<Uuid>,
        source: &str,
    ) -> Result<Uuid, Problem> {
        if !self.write {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let event = Resource::parse(source)
            .filter(|_| id.get_version_num() == 7 && id.get_variant() == uuid::Variant::RFC4122)
            .ok_or_else(|| Problem::core(CoreProblem::Validation))?;
        let household = self.tx.household().uuid();
        let tag = Uuid::now_v7();
        let (first, last) = range(event.span());
        let result = if let Some(previous) = expected {
            sqlx::query(
                "UPDATE events SET etag=$1,payload=$2,indexed=true,
                        first_start=to_timestamp($7),last_end=to_timestamp($8)
                 WHERE household_id=$3 AND id=$4 AND etag=$5 AND uid=$6",
            )
            .bind(tag)
            .bind(source)
            .bind(household)
            .bind(id)
            .bind(previous)
            .bind(event.uid())
            .bind(first)
            .bind(last)
            .execute(self.tx.conn())
            .await
        } else {
            // Keep the entire collection enumerable by a newly connected phone.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!("calendar:events:{household}"))
                .execute(self.tx.conn())
                .await
                .map_err(database_error)?;
            let full: bool = sqlx::query_scalar(
                "SELECT count(*) >= 2000 AND NOT ($5 AND bool_or(id=$2 OR href=$3 OR uid=$4))
                 FROM events WHERE household_id=$1",
            )
            .bind(household)
            .bind(id)
            .bind(href)
            .bind(event.uid())
            // Without this, a full calendar would tell anyone which events it has.
            .bind(self.read)
            .fetch_one(self.tx.conn())
            .await
            .map_err(database_error)?;
            if full {
                return Err(Problem::core(CoreProblem::InsufficientStorage));
            }
            sqlx::query(
                "INSERT INTO events(household_id,id,href,uid,etag,payload,indexed,first_start,last_end)
                 VALUES ($1,$2,$3,$4,$5,$6,true,to_timestamp($7),to_timestamp($8))
                 ON CONFLICT DO NOTHING",
            )
            .bind(household)
            .bind(id)
            .bind(href)
            .bind(event.uid())
            .bind(tag)
            .bind(source)
            .bind(first)
            .bind(last)
            .execute(self.tx.conn())
            .await
        }
        .map_err(database_error)?;
        if result.rows_affected() == 1 {
            return Ok(tag);
        }
        let current: Option<Uuid> = sqlx::query_scalar(
            "SELECT etag FROM events WHERE household_id=$1 AND (id=$2 OR ($3 AND href=$4))",
        )
        .bind(household)
        .bind(id)
        .bind(expected.is_none())
        .bind(href)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        Err(Problem::core(if current == expected {
            CoreProblem::Conflict
        } else {
            CoreProblem::PreconditionFailed
        }))
    }

    /// Delete exactly the revision seen by the client, with all its days.
    ///
    /// # Errors
    /// Rejects missing permissions, unknown events and stale revisions.
    pub async fn delete(&mut self, id: Uuid, expected: Uuid) -> Result<(), Problem> {
        if !self.write {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let household = self.tx.household().uuid();
        let deleted = sqlx::query("DELETE FROM events WHERE household_id=$1 AND id=$2 AND etag=$3")
            .bind(household)
            .bind(id)
            .bind(expected)
            .execute(self.tx.conn())
            .await
            .map_err(database_error)?;
        if deleted.rows_affected() == 1 {
            return Ok(());
        }
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM events WHERE household_id=$1 AND id=$2)",
        )
        .bind(household)
        .bind(id)
        .fetch_one(self.tx.conn())
        .await
        .map_err(database_error)?;
        Err(self.refusal(Problem::core(if exists {
            CoreProblem::PreconditionFailed
        } else {
            CoreProblem::NotFound
        })))
    }

    /// Complete the transaction.
    ///
    /// # Errors
    /// Propagates a failed commit.
    pub async fn commit(self) -> Result<(), Problem> {
        self.tx.commit().await
    }
}
