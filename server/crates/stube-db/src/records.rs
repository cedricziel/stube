//! Household transactions for the Records service, bound at registration.
use crate::{Db, DbError, ModuleTxSource};
use stube_sdk::records::{Collection, Records, Role};
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, HouseholdTx, IdempotencyCompletion, Principal, Problem,
    StoredResponse, TxScope, TxSource,
};
use uuid::Uuid;

/// One module's Records provider. Never accepts a namespace from the caller.
#[derive(Debug)]
pub struct RecordStore {
    module: &'static str,
    source: ModuleTxSource,
}

impl RecordStore {
    /// Bind the manifest ID to the transaction source and every SQL operation.
    ///
    /// # Errors
    /// Returns an error for an invalid module ID.
    pub fn new(db: Db, module: &'static str) -> Result<Self, DbError> {
        Ok(Self {
            module,
            source: ModuleTxSource::new(db, module)?,
        })
    }

    async fn begin(&self, actor: &Principal) -> Result<(HouseholdTx, AccountId), Problem> {
        let scope = TxScope::from_principal(actor)?;
        let account = actor
            .account_id()
            .filter(|_| actor.membership_role().is_some())
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        Ok((self.source.begin(&scope).await?, account))
    }

    async fn visible(
        &self,
        actor: &Principal,
        id: Option<Uuid>,
    ) -> Result<Vec<Collection>, Problem> {
        let (mut tx, account) = self.begin(actor).await?;
        let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
            "SELECT id, title, revision FROM core.record_collections
             WHERE module = $1 AND owner_id = $2 AND ($3::uuid IS NULL OR id = $3)
             ORDER BY id",
        )
        .bind(self.module)
        .bind(account)
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|(id, title, revision)| Collection {
                id,
                title,
                revision,
                role: Role::Owner,
            })
            .collect())
    }
}

impl Records for RecordStore {
    fn create<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        title: &'a str,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async move {
            let (mut tx, owner) = self.begin(actor).await?;
            let title = title.trim();
            if title.is_empty() || title.len() > 256 || title.contains('\0') {
                return Err(Problem::core(CoreProblem::Validation));
            }
            let created = Collection {
                id: Uuid::now_v7(),
                title: title.into(),
                revision: 1,
                role: Role::Owner,
            };
            sqlx::query(
                "INSERT INTO core.record_collections (household_id, module, id, owner_id, title)
                         VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(tx.household())
            .bind(self.module)
            .bind(created.id)
            .bind(owner)
            .bind(title)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if let Some(ticket) = completion {
                let response = StoredResponse {
                    status: 200,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body: serde_json::to_vec(&created)
                        .map_err(|e| Problem::internal(&e))?
                        .into(),
                };
                ticket.complete(tx.conn(), &response).await?;
            }
            tx.commit().await?;
            Ok(created)
        })
    }

    fn open<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async move {
            self.visible(actor, Some(id))
                .await?
                .pop()
                .ok_or_else(|| Problem::core(CoreProblem::NotFound))
        })
    }

    fn list<'a>(&'a self, actor: &'a Principal) -> BoxFuture<'a, Result<Vec<Collection>, Problem>> {
        Box::pin(self.visible(actor, None))
    }
}
