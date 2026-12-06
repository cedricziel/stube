//! `PgIdempotency`: the [`Idempotency`] service on `core.idempotency_keys` (design §8).

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::{Query, QueryAs};
use sqlx::{PgConnection, query, query_as};
use stube_db::{Db, DbError, ModuleTxSource};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{
    BoxFuture, CORE_ID, HouseholdId, IdemBegin, IdemKey, IdemTicket, Idempotency, StoredResponse,
};
use uuid::Uuid;

/// Rounds of "insert, else read" in one `begin`: an expired record is deleted and
/// the insert retried; a record deleted by another transaction meanwhile costs one
/// more round.
const ROUNDS: usize = 3;

/// The idempotency records of every household, in Postgres.
#[derive(Debug, Clone)]
pub struct PgIdempotency {
    source: ModuleTxSource,
}

impl PgIdempotency {
    /// The service on `db`, whose schema has the `core/gateway` migrations.
    ///
    /// # Errors
    ///
    /// Never in practice: the core id is a valid schema name.
    pub fn new(db: Db) -> Result<Self, DbError> {
        Ok(Self {
            source: ModuleTxSource::new(db, CORE_ID)?,
        })
    }
}

/// A record's primary key, bound as `$1` to `$4` by [`RecordKey::bind`].
#[derive(Debug, Clone)]
struct RecordKey {
    household: HouseholdId,
    principal_id: Uuid,
    client_id: String,
    key_hash: [u8; 32],
}

impl RecordKey {
    /// `sql` with this key bound as `$1` to `$4`; further parameters follow from `$5`.
    fn bind(&self, sql: &'static str) -> Query<'_, Postgres, PgArguments> {
        query(sql)
            .bind(self.household)
            .bind(self.principal_id)
            .bind(&self.client_id)
            .bind(&self.key_hash[..])
    }

    /// [`RecordKey::bind`] for a query that returns rows of `O`.
    fn bind_as<O>(&self, sql: &'static str) -> QueryAs<'_, Postgres, O, PgArguments>
    where
        O: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow>,
    {
        query_as(sql)
            .bind(self.household)
            .bind(self.principal_id)
            .bind(&self.client_id)
            .bind(&self.key_hash[..])
    }
}

/// What a ticket holds: the record and the lock token that may complete it.
struct Lock {
    scope: TxScope,
    record: RecordKey,
    token: Uuid,
}

/// The existing record `begin` found.
#[derive(sqlx::FromRow)]
struct Existing {
    fingerprint: Vec<u8>,
    completed: bool,
    locked: bool,
    expired: bool,
    status: Option<i16>,
    headers: Option<String>,
    body: Option<Vec<u8>>,
}

impl Idempotency for PgIdempotency {
    fn begin<'a>(&'a self, key: IdemKey<'a>) -> BoxFuture<'a, Result<IdemBegin, Problem>> {
        Box::pin(async move {
            let scope = TxScope::from_principal(key.principal)?;
            if key.sealed {
                // Sealing needs the instance's `Sealer`, which this store does not
                // hold yet (task 10.2); a secret must never be stored in plain text.
                tracing::error!("an idempotency key on a sealed route reached the store");
                return Err(Problem::core(CoreProblem::Internal));
            }
            let principal = key.principal;
            let principal_id = principal
                .account_id()
                .map(|account| account.uuid())
                .or_else(|| principal.link_id().map(stube_sdk::GlobalId::uuid))
                .ok_or_else(|| Problem::core(CoreProblem::Unauthenticated))?;
            let record = RecordKey {
                household: scope.household(),
                principal_id,
                client_id: principal
                    .client_id()
                    .map(|c| c.as_str().to_owned())
                    .unwrap_or_default(),
                key_hash: Sha256::digest(key.key.as_bytes()).into(),
            };

            let mut tx = self.source.begin(&scope).await?;
            for _ in 0..ROUNDS {
                let conn = tx.conn();
                let token = Uuid::now_v7();
                // A request holds its key for 60 s, above the 30 s request timeout, so a
                // live request never loses its lock to a retry.
                let inserted = record
                    .bind(
                        "INSERT INTO core.idempotency_keys (household_id, principal_id, \
                           client_id, key_hash, fingerprint, state, lock_token, locked_until) \
                         VALUES ($1, $2, $3, $4, $5, 'in_flight', $6, \
                           now() + interval '60 seconds') \
                         ON CONFLICT DO NOTHING",
                    )
                    .bind(&key.fingerprint[..])
                    .bind(token)
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| Problem::internal(&e))?;
                if inserted.rows_affected() == 1 {
                    tx.commit().await?;
                    return Ok(execute(scope, record, token));
                }

                let existing: Option<Existing> = record
                    .bind_as(
                        "SELECT fingerprint, state = 'completed' AS completed, \
                       coalesce(locked_until > now(), false) AS locked, \
                       expires_at < now() AS expired, status, headers::text AS headers, body \
                     FROM core.idempotency_keys \
                     WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
                       AND key_hash = $4 \
                     FOR UPDATE",
                    )
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(|e| Problem::internal(&e))?;
                let Some(existing) = existing else {
                    // Deleted since the insert conflicted: try the insert again.
                    continue;
                };
                if existing.expired {
                    delete(conn, &record, None).await?;
                    continue;
                }
                // Before any takeover: another request never runs under this key.
                if existing.fingerprint[..] != key.fingerprint[..] {
                    return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
                }
                if existing.completed {
                    let response = stored(existing)?;
                    tx.commit().await?;
                    return Ok(IdemBegin::Replay(response));
                }
                if existing.locked {
                    return Err(Problem::core(CoreProblem::Conflict));
                }
                // The request that held the lock is gone: take the key over. The record
                // must outlive the new lock, or a retry would find it expired and run
                // the request a second time while this one still runs.
                record
                    .bind(
                        "UPDATE core.idempotency_keys \
                         SET lock_token = $5, locked_until = now() + interval '60 seconds', \
                           expires_at = greatest(expires_at, now() + interval '60 seconds') \
                         WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
                           AND key_hash = $4",
                    )
                    .bind(token)
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| Problem::internal(&e))?;
                tx.commit().await?;
                return Ok(execute(scope, record, token));
            }
            tracing::error!("an idempotency record kept changing under begin");
            Err(Problem::core(CoreProblem::Internal))
        })
    }

    fn complete<'a>(
        &'a self,
        ticket: IdemTicket,
        response: &'a StoredResponse,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let lock = foreign_ticket(ticket)?;
            let status = i16::try_from(response.status).map_err(|e| Problem::internal(&e))?;
            let headers =
                serde_json::to_string(&response.headers).map_err(|e| Problem::internal(&e))?;
            let mut tx = self.source.begin(&lock.scope).await?;
            // Zero rows: a takeover superseded this ticket, and the record is the
            // newer request's.
            lock.record
                .bind(
                    "UPDATE core.idempotency_keys \
                     SET state = 'completed', status = $6, headers = $7::jsonb, body = $8, \
                       lock_token = NULL, locked_until = NULL \
                     WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
                       AND key_hash = $4 AND lock_token = $5",
                )
                .bind(lock.token)
                .bind(status)
                .bind(headers)
                .bind(&response.body[..])
                .execute(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            tx.commit().await
        })
    }

    fn abandon(&self, ticket: IdemTicket) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Ok(lock) = foreign_ticket(ticket) else {
                return;
            };
            let result = async {
                let mut tx = self.source.begin(&lock.scope).await?;
                delete(tx.conn(), &lock.record, Some(lock.token)).await?;
                tx.commit().await
            };
            // The record then expires with its lock: a retry takes it over.
            if let Err(problem) = result.await {
                tracing::warn!(?problem, "could not drop an abandoned idempotency record");
            }
        })
    }
}

fn execute(scope: TxScope, record: RecordKey, token: Uuid) -> IdemBegin {
    IdemBegin::Execute(IdemTicket::new(Lock {
        scope,
        record,
        token,
    }))
}

/// The ticket's lock, or `internal` for a ticket another implementation issued.
fn foreign_ticket(ticket: IdemTicket) -> Result<Lock, Problem> {
    ticket.downcast::<Lock>().map_err(|_| {
        tracing::error!("an idempotency ticket from another service reached PgIdempotency");
        Problem::core(CoreProblem::Internal)
    })
}

/// Deletes the record, only while `token` still holds it when given.
async fn delete(
    conn: &mut PgConnection,
    record: &RecordKey,
    token: Option<Uuid>,
) -> Result<(), Problem> {
    record
        .bind(
            "DELETE FROM core.idempotency_keys \
             WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
               AND key_hash = $4 AND ($5::uuid IS NULL OR lock_token = $5)",
        )
        .bind(token)
        .execute(conn)
        .await
        .map(drop)
        .map_err(|e| Problem::internal(&e))
}

/// The completed record's response.
fn stored(existing: Existing) -> Result<StoredResponse, Problem> {
    let (Some(status), Some(headers)) = (existing.status, existing.headers) else {
        tracing::error!("a completed idempotency record has no response");
        return Err(Problem::core(CoreProblem::Internal));
    };
    Ok(StoredResponse {
        status: u16::try_from(status).map_err(|e| Problem::internal(&e))?,
        headers: serde_json::from_str(&headers).map_err(|e| Problem::internal(&e))?,
        body: Bytes::from(existing.body.unwrap_or_default()),
    })
}
