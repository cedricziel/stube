//! `PgIdempotency`: the [`Idempotency`] service on the household and instance replay tables (design §8).

use std::fmt;
use std::sync::Arc;

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::{Query, QueryAs};
use sqlx::{PgConnection, query, query_as};
use stube_db::{Db, DbError, ModuleTxSource};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::sealer::{DerivedKey, Sealer};
use stube_sdk::{BoxFuture, CORE_ID, IdemBegin, IdemKey, IdemTicket, Idempotency, StoredResponse};
use uuid::Uuid;

/// The purpose sealed response bodies are derived for (design §8).
const SEAL_PURPOSE: &str = "stube/idempotency/v1";

/// Rounds of "insert, else read" in one `begin`: an expired record is deleted and
/// the insert retried; a record deleted by another transaction meanwhile costs one
/// more round.
const ROUNDS: usize = 3;

/// The idempotency records of every household, in Postgres.
#[derive(Clone)]
pub struct PgIdempotency {
    source: ModuleTxSource,
    db: Db,
    sealer: Arc<dyn Sealer>,
}

impl fmt::Debug for PgIdempotency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgIdempotency")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl PgIdempotency {
    /// The service on `db`, whose schema has the `core/gateway` migrations; responses
    /// of sealed routes are sealed with `sealer`.
    ///
    /// # Errors
    ///
    /// Never in practice: the core id is a valid schema name.
    pub fn new(db: Db, sealer: Arc<dyn Sealer>) -> Result<Self, DbError> {
        Ok(Self {
            source: ModuleTxSource::new(db.clone(), CORE_ID)?,
            db,
            sealer,
        })
    }

    fn sealing_key(&self, record: &RecordKey, key: &str) -> DerivedKey {
        sealing_key(&*self.sealer, record, key)
    }
}

/// The key that seals the record's body: derived from the master key and the client's
/// key value, which is never stored, so a database dump plus the master key still
/// cannot open it.
fn sealing_key(sealer: &dyn Sealer, record: &RecordKey, key: &str) -> DerivedKey {
    let mut context = record.owner();
    context.extend_from_slice(key.as_bytes());
    sealer.derive(SEAL_PURPOSE, &context)
}

/// A record's primary key, bound as `$1` to `$4` by [`RecordKey::bind`].
#[derive(Debug, Clone)]
struct RecordKey {
    /// Household UUID, or UUID nil for the isolated instance-admin keyspace.
    household: Uuid,
    principal_id: Uuid,
    client_id: String,
    key_hash: [u8; 32],
}

impl RecordKey {
    /// `sql` with this key bound as `$1` to `$4`; further parameters follow from `$5`.
    fn bind(&self, sql: impl sqlx::SqlSafeStr) -> Query<'_, Postgres, PgArguments> {
        query(sql)
            .bind(self.household)
            .bind(self.principal_id)
            .bind(&self.client_id)
            .bind(&self.key_hash[..])
    }

    /// Household, principal and length-prefixed client id: the record's owner, as
    /// bytes that cannot run into what follows them.
    fn owner(&self) -> Vec<u8> {
        let client = self.client_id.as_bytes();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(self.household.as_bytes());
        bytes.extend_from_slice(self.principal_id.as_bytes());
        bytes.extend_from_slice(
            &u32::try_from(client.len())
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        );
        bytes.extend_from_slice(client);
        bytes
    }

    /// The primary key as bytes: what a sealed body is bound to.
    fn aad(&self) -> Vec<u8> {
        let mut aad = self.owner();
        aad.extend_from_slice(&self.key_hash);
        aad
    }

    /// [`RecordKey::bind`] for a query that returns rows of `O`.
    fn bind_as<O>(&self, sql: impl sqlx::SqlSafeStr) -> QueryAs<'_, Postgres, O, PgArguments>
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

/// What a ticket holds: the record, the lock token that may complete it and, for a
/// sealed route, the key that seals its body.
struct Lock {
    scope: StoreScope,
    record: RecordKey,
    token: Uuid,
    seal: Option<DerivedKey>,
}

#[derive(Debug, Clone)]
enum StoreScope {
    Household(TxScope),
    Instance,
}

enum StoreTx {
    Household(HouseholdTx),
    Instance(stube_db::InstanceTx),
}

impl StoreTx {
    fn conn(&mut self) -> &mut PgConnection {
        match self {
            Self::Household(tx) => tx.conn(),
            Self::Instance(tx) => tx.conn(),
        }
    }

    async fn commit(self) -> Result<(), Problem> {
        match self {
            Self::Household(tx) => tx.commit().await,
            Self::Instance(tx) => tx.commit().await.map_err(|error| Problem::internal(&error)),
        }
    }
}

impl StoreScope {
    // Both names are fixed here; no request or database value can influence SQL identifiers.
    fn table(&self) -> &'static str {
        match self {
            Self::Household(_) => "core.idempotency_keys",
            Self::Instance => "core.instance_idempotency_keys",
        }
    }

    fn insert_sql(&self) -> String {
        format!(
            "INSERT INTO {} (household_id, principal_id, \
               client_id, key_hash, fingerprint, state, lock_token, locked_until) \
             VALUES ($1, $2, $3, $4, $5, 'in_flight', $6, \
               now() + interval '60 seconds') \
             ON CONFLICT DO NOTHING",
            self.table()
        )
    }

    fn select_sql(&self) -> String {
        format!(
            "SELECT fingerprint, state = 'completed' AS completed, \
               coalesce(locked_until > now(), false) AS locked, \
               expires_at < now() AS expired, sealed, status, headers::text AS headers, body \
             FROM {} \
             WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
               AND key_hash = $4 \
             FOR UPDATE",
            self.table()
        )
    }

    fn takeover_sql(&self) -> String {
        format!(
            "UPDATE {} \
             SET lock_token = $5, locked_until = now() + interval '60 seconds', \
               expires_at = greatest(expires_at, now() + interval '60 seconds') \
             WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
               AND key_hash = $4",
            self.table()
        )
    }

    fn complete_sql(&self) -> String {
        format!(
            "UPDATE {} \
             SET state = 'completed', status = $6, headers = $7::jsonb, body = $8, \
               sealed = $9, lock_token = NULL, locked_until = NULL \
             WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
               AND key_hash = $4 AND lock_token = $5",
            self.table()
        )
    }

    fn delete_sql(&self) -> String {
        format!(
            "DELETE FROM {} \
             WHERE household_id = $1 AND principal_id = $2 AND client_id = $3 \
               AND key_hash = $4 AND ($5::uuid IS NULL OR lock_token = $5)",
            self.table()
        )
    }

    async fn begin(&self, source: &ModuleTxSource, db: &Db) -> Result<StoreTx, Problem> {
        match self {
            Self::Household(scope) => Ok(StoreTx::Household(source.begin(scope).await?)),
            Self::Instance => db
                .instance_tx()
                .await
                .map(StoreTx::Instance)
                .map_err(|error| Problem::internal(&error)),
        }
    }

    fn household_uuid(&self) -> Uuid {
        match self {
            Self::Household(scope) => scope.household().uuid(),
            Self::Instance => Uuid::nil(),
        }
    }
}

/// The existing record `begin` found.
#[derive(sqlx::FromRow)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one field per column of the row `begin` reads"
)]
struct Existing {
    fingerprint: Vec<u8>,
    completed: bool,
    locked: bool,
    expired: bool,
    sealed: bool,
    status: Option<i16>,
    headers: Option<String>,
    body: Option<Vec<u8>>,
}

impl Idempotency for PgIdempotency {
    fn begin<'a>(&'a self, key: IdemKey<'a>) -> BoxFuture<'a, Result<IdemBegin, Problem>> {
        Box::pin(async move {
            let scope = if key.principal.household_id().is_some() {
                StoreScope::Household(TxScope::from_principal(key.principal)?)
            } else if key.principal.is_instance_admin() {
                StoreScope::Instance
            } else {
                return Err(Problem::core(CoreProblem::HouseholdRequired));
            };
            let principal = key.principal;
            let principal_id = principal
                .account_id()
                .map(|account| account.uuid())
                .or_else(|| principal.link_id().map(stube_sdk::GlobalId::uuid))
                .ok_or_else(|| Problem::core(CoreProblem::Unauthenticated))?;
            let record = RecordKey {
                household: scope.household_uuid(),
                principal_id,
                client_id: principal
                    .client_id()
                    .map(|c| c.as_str().to_owned())
                    .unwrap_or_default(),
                key_hash: Sha256::digest(key.key.as_bytes()).into(),
            };
            let seal = key.sealed.then(|| self.sealing_key(&record, key.key));

            let mut tx = scope.begin(&self.source, &self.db).await?;
            for _ in 0..ROUNDS {
                let conn = tx.conn();
                let token = Uuid::now_v7();
                // A request holds its key for 60 s, above the 30 s request timeout, so a
                // live request never loses its lock to a retry.
                let inserted = record
                    .bind(sqlx::AssertSqlSafe(scope.insert_sql()))
                    .bind(&key.fingerprint[..])
                    .bind(token)
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| Problem::internal(&e))?;
                if inserted.rows_affected() == 1 {
                    tx.commit().await?;
                    return Ok(execute(scope, record, token, seal));
                }

                let existing: Option<Existing> = record
                    .bind_as(sqlx::AssertSqlSafe(scope.select_sql()))
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(|e| Problem::internal(&e))?;
                let Some(existing) = existing else {
                    // Deleted since the insert conflicted: try the insert again.
                    continue;
                };
                if existing.expired {
                    delete(&scope, conn, &record, None).await?;
                    continue;
                }
                // Before any takeover: another request never runs under this key.
                if existing.fingerprint[..] != key.fingerprint[..] {
                    return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
                }
                if existing.completed {
                    // A record keeps the sealing it was stored with, whatever the
                    // route says now.
                    let unseal = existing
                        .sealed
                        .then(|| seal.unwrap_or_else(|| self.sealing_key(&record, key.key)));
                    let response = stored(existing, unseal.as_ref(), &record)?;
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
                    .bind(sqlx::AssertSqlSafe(scope.takeover_sql()))
                    .bind(token)
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| Problem::internal(&e))?;
                tx.commit().await?;
                return Ok(execute(scope, record, token, seal));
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
            let mut tx = lock.scope.begin(&self.source, &self.db).await?;
            // A takeover may have superseded this ticket; in that case the update is
            // intentionally a no-op and the newer request owns the record.
            store_response(&lock, tx.conn(), response).await?;
            tx.commit().await
        })
    }

    fn complete_in_transaction<'a>(
        &'a self,
        ticket: &'a IdemTicket,
        conn: &'a mut PgConnection,
        response: &'a StoredResponse,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let lock = ticket.downcast_ref::<Lock>().ok_or_else(|| {
                tracing::error!("an idempotency ticket from another service reached PgIdempotency");
                Problem::core(CoreProblem::Internal)
            })?;
            if store_response(lock, conn, response).await? {
                Ok(())
            } else {
                // A stale ticket must not let the route commit its associated mutation.
                Err(Problem::core(CoreProblem::Conflict))
            }
        })
    }

    fn abandon(&self, ticket: IdemTicket) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Ok(lock) = foreign_ticket(ticket) else {
                return;
            };
            let result = async {
                let mut tx = lock.scope.begin(&self.source, &self.db).await?;
                delete(&lock.scope, tx.conn(), &lock.record, Some(lock.token)).await?;
                tx.commit().await
            };
            // The record then expires with its lock: a retry takes it over.
            if let Err(problem) = result.await {
                tracing::warn!(?problem, "could not drop an abandoned idempotency record");
            }
        })
    }
}

async fn store_response(
    lock: &Lock,
    conn: &mut PgConnection,
    response: &StoredResponse,
) -> Result<bool, Problem> {
    let status = i16::try_from(response.status).map_err(|error| Problem::internal(&error))?;
    let headers =
        serde_json::to_string(&response.headers).map_err(|error| Problem::internal(&error))?;
    let body = match &lock.seal {
        Some(seal) => seal
            .seal(&lock.record.aad(), &response.body)
            .map_err(|error| Problem::internal(&error))?,
        None => response.body.to_vec(),
    };
    let result = lock
        .record
        .bind(sqlx::AssertSqlSafe(lock.scope.complete_sql()))
        .bind(lock.token)
        .bind(status)
        .bind(headers)
        .bind(body)
        .bind(lock.seal.is_some())
        .execute(&mut *conn)
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(result.rows_affected() == 1)
}

fn execute(
    scope: StoreScope,
    record: RecordKey,
    token: Uuid,
    seal: Option<DerivedKey>,
) -> IdemBegin {
    IdemBegin::Execute(IdemTicket::new(Lock {
        scope,
        record,
        token,
        seal,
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
    scope: &StoreScope,
    conn: &mut PgConnection,
    record: &RecordKey,
    token: Option<Uuid>,
) -> Result<(), Problem> {
    record
        .bind(sqlx::AssertSqlSafe(scope.delete_sql()))
        .bind(token)
        .execute(conn)
        .await
        .map(drop)
        .map_err(|e| Problem::internal(&e))
}

/// The completed record's response, its body opened with `unseal` when sealed.
fn stored(
    existing: Existing,
    unseal: Option<&DerivedKey>,
    record: &RecordKey,
) -> Result<StoredResponse, Problem> {
    let (Some(status), Some(headers)) = (existing.status, existing.headers) else {
        tracing::error!("a completed idempotency record has no response");
        return Err(Problem::core(CoreProblem::Internal));
    };
    let mut body = existing.body.unwrap_or_default();
    // A record that does not open (its master key version retired, or tampered with)
    // answers 500 until it expires: running the request again could mint a second
    // secret, which is worse than failing closed.
    if let Some(key) = unseal {
        body = key.open(&record.aad(), &body).map_err(|error| {
            tracing::error!(%error, "a sealed idempotency record does not open");
            Problem::core(CoreProblem::Internal)
        })?;
    }
    Ok(StoredResponse {
        status: u16::try_from(status).map_err(|e| Problem::internal(&e))?,
        headers: serde_json::from_str(&headers).map_err(|e| Problem::internal(&e))?,
        body: Bytes::from(body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_body_cannot_be_opened_with_other_key() {
        let sealer = crate::testing::sealer();
        let record = RecordKey {
            household: Uuid::now_v7(),
            principal_id: Uuid::now_v7(),
            client_id: "phone".to_owned(),
            key_hash: [7; 32],
        };
        let derived = |value| sealing_key(&*sealer, &record, value);
        let ciphertext = derived("k1").seal(&record.aad(), b"token").unwrap();

        // Same record, same AAD: only the key value differs.
        assert_eq!(
            derived("k1").open(&record.aad(), &ciphertext).unwrap(),
            b"token"
        );
        assert!(derived("k2").open(&record.aad(), &ciphertext).is_err());
    }
}
