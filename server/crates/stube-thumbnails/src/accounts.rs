//! A deleted account leaves no trace on the previews it asked for.

use std::sync::Arc;

use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BoxFuture, GlobalId};
use uuid::Uuid;

const ACCOUNT_DELETED: &str = "dev.stube.core.account.deleted";

pub(crate) fn subscriber() -> EventSubscriber {
    EventSubscriber::new(
        "core.thumbnails-accounts",
        [ACCOUNT_DELETED],
        Arc::new(Forget),
    )
}

/// Removes `account` as the asker of every preview of the household.
pub(crate) async fn forget(tx: &mut HouseholdTx, account: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE core.thumbnails SET requested_by = NULL \
         WHERE household_id = $1 AND requested_by = $2",
    )
    .bind(tx.household())
    .bind(account)
    .execute(tx.conn())
    .await
    .map(|_| ())
}

#[derive(Debug)]
struct Forget;

impl EventHandler for Forget {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let account = event
                .data
                .get("account")
                .and_then(serde_json::Value::as_str)
                .and_then(|id| id.parse::<GlobalId>().ok())
                .ok_or_else(|| code("account-missing"))?
                .uuid();
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            forget(tx, account).await.map_err(|_| code("database"))
        })
    }
}
