//! `PgIdempotency`: the [`Idempotency`] service on `core.idempotency_keys` (design §8).

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use stube_db::{Db, DbError, ModuleTxSource};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{BoxFuture, CORE_ID, IdemBegin, IdemKey, IdemTicket, Idempotency, StoredResponse};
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

/// A record's primary key.
#[derive(Debug, Clone)]
struct RecordKey {
    principal_id: Uuid,
    client_id: String,
    key_hash: [u8; 32],
}

/// What a ticket holds: the record and the lock token that may complete it.
struct Lock {
    scope: TxScope,
    record: RecordKey,
    token: Uuid,
    sealed: bool,
}

/// The existing record `begin` found.
#[derive(sqlx::FromRow)]
struct Existing {
    fingerprint: Vec<u8>,
    state: String,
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
            let principal_id = match (key.principal.account_id(), key.principal.link_id()) {
                (Some(account), _) => account.uuid(),
                (None, Some(link)) => link.uuid(),
                (None, None) => return Err(Problem::core(CoreProblem::Unauthenticated)),
            };
            let record = RecordKey {
                principal_id,
                client_id: key
                    .principal
                    .client_id()
                    .map(|c| c.as_str().to_owned())
                    .unwrap_or_default(),
                key_hash: Sha256::digest(key.key.as_bytes()).into(),
            };

            let mut tx = self.source.begin(&scope).await?;
            let household = scope.household();
            for _ in 0..ROUNDS {
                let conn = tx.conn();
                // A request holds its key for 60 s, above the 30 s request timeout, so a
                // live request never loses its lock to a retry.
                let inserted: Option<Uuid> = sqlx::query_scalar(
                    "INSERT INTO core.idempotency_keys (household_id, principal_id, client_id, \
                       key_hash, fingerprint, state, lock_token, locked_until, sealed) \
                     VALUES ($1, $2, $3, $4, $5, 'in_flight', $6, now() + interval '60 seconds', $7) \
                     ON CONFLICT DO NOTHING RETURNING lock_token",
                )
                .bind(household)
                .bind(record.principal_id)
                .bind(&record.client_id)
                .bind(&record.key_hash[..])
                .bind(&key.fingerprint[..])
                .bind(Uuid::now_v7())
                .bind(key.sealed)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|e| Problem::internal(&e))?;
                if let Some(token) = inserted {
                    tx.commit().await?;
                    return Ok(execute(scope, record, token, key.sealed));
                }

                let existing: Option<Existing> = sqlx::query_as(
                    "SELECT fingerprint, state, coalesce(locked_until > now(), false) AS locked, \
                       expires_at < now() AS expired, status, headers::text AS headers, body \
                     FROM core.idempotency_keys \
                     WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
                       AND key_hash = $4 \
                     FOR UPDATE",
                )
                .bind(household)
                .bind(record.principal_id)
                .bind(&record.client_id)
                .bind(&record.key_hash[..])
                .fetch_optional(&mut *conn)
                .await
                .map_err(|e| Problem::internal(&e))?;
                let Some(existing) = existing else {
                    // Deleted since the insert conflicted: try the insert again.
                    continue;
                };
                if existing.expired {
                    delete(conn, household, &record, None).await?;
                    continue;
                }
                // Before any takeover: another request never runs under this key.
                if existing.fingerprint[..] != key.fingerprint[..] {
                    return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
                }
                if existing.state == "completed" {
                    let response = stored(existing)?;
                    tx.commit().await?;
                    return Ok(IdemBegin::Replay(response));
                }
                if existing.locked {
                    return Err(Problem::core(CoreProblem::Conflict));
                }
                // The request that held the lock is gone: take the key over.
                let token = Uuid::now_v7();
                sqlx::query(
                    "UPDATE core.idempotency_keys \
                     SET lock_token = $5, locked_until = now() + interval '60 seconds' \
                     WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
                       AND key_hash = $4",
                )
                .bind(household)
                .bind(record.principal_id)
                .bind(&record.client_id)
                .bind(&record.key_hash[..])
                .bind(token)
                .execute(&mut *conn)
                .await
                .map_err(|e| Problem::internal(&e))?;
                tx.commit().await?;
                return Ok(execute(scope, record, token, key.sealed));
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
            sqlx::query(
                "UPDATE core.idempotency_keys \
                 SET state = 'completed', status = $6, headers = $7::jsonb, body = $8, \
                   sealed = $9, lock_token = NULL, locked_until = NULL \
                 WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
                   AND key_hash = $4 AND lock_token = $5",
            )
            .bind(lock.scope.household())
            .bind(lock.record.principal_id)
            .bind(&lock.record.client_id)
            .bind(&lock.record.key_hash[..])
            .bind(lock.token)
            .bind(status)
            .bind(headers)
            .bind(&response.body[..])
            .bind(lock.sealed)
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
                delete(
                    tx.conn(),
                    lock.scope.household(),
                    &lock.record,
                    Some(lock.token),
                )
                .await?;
                tx.commit().await
            };
            // The record then expires with its lock: a retry takes it over.
            if let Err(problem) = result.await {
                tracing::warn!(?problem, "could not drop an abandoned idempotency record");
            }
        })
    }
}

fn execute(scope: TxScope, record: RecordKey, token: Uuid, sealed: bool) -> IdemBegin {
    IdemBegin::Execute(IdemTicket::new(Lock {
        scope,
        record,
        token,
        sealed,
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
    household: stube_sdk::HouseholdId,
    record: &RecordKey,
    token: Option<Uuid>,
) -> Result<(), Problem> {
    sqlx::query(
        "DELETE FROM core.idempotency_keys \
         WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 AND key_hash = $4 \
           AND ($5::uuid IS NULL OR lock_token = $5)",
    )
    .bind(household)
    .bind(record.principal_id)
    .bind(&record.client_id)
    .bind(&record.key_hash[..])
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
