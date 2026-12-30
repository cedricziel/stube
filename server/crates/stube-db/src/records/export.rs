//! Portable schema and bounded row reads from one read-only snapshot.
use super::RecordStore;
use stube_sdk::records::Snapshot;
use stube_sdk::{BoxFuture, HouseholdTx, Principal, Problem};
use uuid::Uuid;

struct Export {
    schema: Vec<u8>,
    tx: Option<HouseholdTx>,
}

impl RecordStore {
    pub(super) async fn snapshot(
        &self,
        actor: &Principal,
        id: Uuid,
    ) -> Result<Box<dyn Snapshot>, Problem> {
        let (scope, account) = Self::scope(actor)?;
        let mut tx = self.source.read_snapshot(&scope).await?;
        let table = self.authorized(&mut tx, account, id, false).await?;
        let schema = serde_json::to_vec(&serde_json::json!({
            "version":1,
            "id":table.id,
            "title":table.title,
            "revision":table.revision,
            "fields":table.fields,
        }))
        .map_err(|e| Problem::internal(&e))?;
        sqlx::query("SET LOCAL idle_in_transaction_session_timeout = '60s'")
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        sqlx::query(
            "DECLARE inventory_rows NO SCROLL CURSOR FOR
             SELECT jsonb_build_object('id',id,'revision',revision,'cells',cells)::text
             FROM core.record_rows WHERE module = $1 AND collection_id = $2 ORDER BY id",
        )
        .bind(self.module)
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Box::new(Export {
            schema,
            tx: Some(tx),
        }))
    }
}

impl Snapshot for Export {
    fn schema(&self) -> &[u8] {
        &self.schema
    }

    fn next(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, Problem>> {
        Box::pin(async move {
            let Some(mut tx) = self.tx.take() else {
                return Ok(None);
            };
            let lines: Vec<String> = sqlx::query_scalar("FETCH FORWARD 8 FROM inventory_rows")
                .fetch_all(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            if lines.len() < 8 {
                tx.rollback().await?;
            } else {
                self.tx = Some(tx);
            }
            if lines.is_empty() {
                return Ok(None);
            }
            let mut chunk = Vec::new();
            for line in lines {
                chunk.extend_from_slice(line.as_bytes());
                chunk.push(b'\n');
            }
            Ok(Some(chunk))
        })
    }
}
