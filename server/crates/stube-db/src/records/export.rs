//! Portable schema and bounded row reads from one read-only snapshot.
use super::RecordStore;
use crate::{Db, ModuleTxSource};
use stube_sdk::exports::ExportSink;
use stube_sdk::records::{Collection, Role, Snapshot};
use stube_sdk::{AccountId, BoxFuture, HouseholdTx, Principal, Problem, TxScope};
use uuid::Uuid;

struct Export {
    schema: Vec<u8>,
    tx: Option<HouseholdTx>,
}

fn schema(table: &Collection) -> Result<Vec<u8>, Problem> {
    serde_json::to_vec(&serde_json::json!({
        "version":1,
        "id":table.id,
        "title":table.title,
        "revision":table.revision,
        "fields":table.fields,
    }))
    .map_err(|e| Problem::internal(&e))
}

/// Opens the cursor that [`lines`] reads.
async fn open_rows(tx: &mut HouseholdTx, module: &str, id: Uuid) -> Result<(), Problem> {
    sqlx::query(
        "DECLARE inventory_rows NO SCROLL CURSOR FOR
         SELECT jsonb_build_object('id',id,'revision',revision,'cells',cells)::text
         FROM core.record_rows WHERE module = $1 AND collection_id = $2 ORDER BY id",
    )
    .bind(module)
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// The next eight rows, one on each line. Fewer are the last.
async fn lines(tx: &mut HouseholdTx) -> Result<(usize, Vec<u8>), Problem> {
    let lines: Vec<String> = sqlx::query_scalar("FETCH FORWARD 8 FROM inventory_rows")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    let mut chunk = Vec::new();
    for line in &lines {
        chunk.extend_from_slice(line.as_bytes());
        chunk.push(b'\n');
    }
    Ok((lines.len(), chunk))
}

/// Writes every collection that `account` owns in `module` into `out`, as
/// `<module>/<collection>/schema.json` and `rows.jsonl`. Collections of others stay out, also
/// those shared with the account, and so does everything once the account is no member.
///
/// # Errors
/// `internal` when the database or the archive fails.
pub async fn export_owned(
    db: Db,
    module: &'static str,
    scope: &TxScope,
    account: AccountId,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    let source = ModuleTxSource::new(db, module).map_err(|e| Problem::internal(&e))?;
    let mut tx = source.read_snapshot(scope).await?;
    for table in RecordStore::visible(module, &mut tx, account, None).await? {
        if table.role != Role::Owner {
            continue;
        }
        let folder = format!("{module}/{}", table.id);
        out.file(&format!("{folder}/schema.json"))
            .await?
            .write_all(&schema(&table)?)?;
        let path = format!("{folder}/rows.jsonl");
        let mut file = out.file(&path).await?;
        open_rows(&mut tx, module, table.id).await?;
        loop {
            let (count, chunk) = lines(&mut tx).await?;
            file.write_all(&chunk)?;
            if count < 8 {
                break;
            }
        }
        sqlx::query("CLOSE inventory_rows")
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
    }
    tx.rollback().await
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
        let schema = schema(&table)?;
        sqlx::query("SET LOCAL idle_in_transaction_session_timeout = '60s'")
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        open_rows(&mut tx, self.module, id).await?;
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
            let (count, chunk) = lines(&mut tx).await?;
            if count < 8 {
                tx.rollback().await?;
            } else {
                self.tx = Some(tx);
            }
            Ok((count > 0).then_some(chunk))
        })
    }
}
