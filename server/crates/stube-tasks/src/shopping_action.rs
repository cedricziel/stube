//! Host-dispatched shopping action: one unchecked item per household execution key.

use http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx, Principal,
    Problem,
    actions::{ActionCall, ActionDescriptor, ActionError, ActionHandler},
    db::sqlx,
};
use uuid::Uuid;

use crate::{
    Store,
    deletions::Kind,
    search::{self, Indexed},
    shopping::valid_text,
    store::{Hold, failed},
};

const ACTION: &str = "tasks.add-shopping-item";
const SCHEMA: &str = r#"{"type":"object","additionalProperties":false,"required":["list_id","label"],"properties":{"list_id":{"type":"string","pattern":"^stube:tasks:list:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"},"label":{"type":"string","minLength":1,"maxLength":200}}}"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    list_id: GlobalId,
    label: String,
}

/// Runs the shopping action in one transaction for the verified actor and execution key.
///
/// # Errors
/// Invalid input is validation; a missing scope, membership or household destination is
/// forbidden; an unknown or deleted list is not found; a key reused for another actor or
/// list conflicts; database failures are internal.
pub(crate) async fn execute(
    ctx: &ModuleCtx,
    actor: &Principal,
    execution_key: &str,
    input: &Value,
) -> Result<Uuid, Problem> {
    run(ctx, actor, execution_key, input, None).await
}

async fn run(
    ctx: &ModuleCtx,
    actor: &Principal,
    execution_key: &str,
    input: &Value,
    supplied: Option<HouseholdTx>,
) -> Result<Uuid, Problem> {
    if !actor.scopes().has("tasks:write") {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let input: Input = serde_json::from_value(input.clone())
        .map_err(|_| Problem::validation([FieldError::new("", "Send list_id and label only.")]))?;
    if input.list_id.module() != "tasks" || input.list_id.type_name() != "list" {
        return Err(Problem::validation([FieldError::new(
            "/list_id",
            "Choose a household shopping list.",
        )]));
    }
    let label = valid_text(&input.label)
        .map_err(|why| Problem::validation([FieldError::new("/label", why)]))?;

    // Holds back membership and access changes until this transaction commits.
    let held = match supplied {
        Some(tx) => Store::holding_in(ctx, actor, Hold::Together, tx).await,
        None => Store::holding(ctx, actor, Hold::Together).await,
    };
    let mut store = held.map_err(|problem| {
        // Nobody signs in for an action, so someone who left is only not allowed.
        if problem.status() == StatusCode::UNAUTHORIZED {
            return Problem::core(CoreProblem::Forbidden);
        }
        problem
    })?;
    let account = store.caller.uuid();
    store.household()?;

    let list_id = input.list_id.uuid();
    if store.is_own(list_id) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let _ = store.list(Some(list_id), Kind::Item).await?;
    store.people(ctx, Some(list_id)).await?;

    sqlx::query(
        "SELECT pg_advisory_xact_lock(
             hashtextextended('tasks/action/' || $1::text || ':' || $2, 0))",
    )
    .bind(store.tx.household())
    .bind(execution_key)
    .execute(store.tx.conn())
    .await
    .map_err(failed)?;
    let existing: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT account_id, list_id, item_id FROM action_receipts
         WHERE household_id=$1 AND execution_key=$2",
    )
    .bind(store.tx.household())
    .bind(execution_key)
    .fetch_optional(store.tx.conn())
    .await
    .map_err(failed)?;
    if let Some((saved_account, saved_list, item_id)) = existing {
        if saved_account != account || saved_list != list_id {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        store.into_transaction().commit().await?;
        return Ok(item_id);
    }

    let item = store.add_item_to(label, Some(list_id)).await?;
    search::sync(ctx, &mut store.tx, Indexed::Item, item.id).await?;
    sqlx::query(
        "INSERT INTO action_receipts
             (household_id, execution_key, account_id, list_id, item_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(store.tx.household())
    .bind(execution_key)
    .bind(account)
    .bind(list_id)
    .bind(item.id)
    .execute(store.tx.conn())
    .await
    .map_err(failed)?;
    store.into_transaction().commit().await?;
    Ok(item.id)
}

struct ShoppingAction(ActionDescriptor);

fn action_error(problem: &Problem) -> ActionError {
    match problem.status().as_u16() {
        400 => ActionError::InvalidInput,
        403 => ActionError::Forbidden,
        404 => ActionError::NotFound,
        409 => ActionError::Stopped,
        503 => ActionError::Unavailable,
        _ => ActionError::Internal,
    }
}

impl ActionHandler for ShoppingAction {
    fn descriptor(&self) -> &ActionDescriptor {
        &self.0
    }

    fn invoke<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        call: &'a ActionCall,
    ) -> BoxFuture<'a, Result<String, ActionError>> {
        Box::pin(async move {
            let tx = call.take_transaction()?;
            let answer = match tx {
                Some(tx) => {
                    run(
                        ctx,
                        call.actor(),
                        call.execution_key(),
                        call.input(),
                        Some(tx),
                    )
                    .await
                }
                None => execute(ctx, call.actor(), call.execution_key(), call.input()).await,
            };
            let item = answer.map_err(|problem| action_error(&problem))?;
            let id =
                GlobalId::from_parts("tasks", "item", item).map_err(|_| ActionError::Internal)?;
            Ok(json!({"item_id": id}).to_string())
        })
    }
}

pub(crate) fn contribute(contributions: &mut Contributions) {
    let descriptor = ActionDescriptor::new(
        ACTION,
        "Add shopping item",
        "Adds one unchecked item to a household shopping list.",
        SCHEMA,
    );
    contributions.add::<Box<dyn ActionHandler>>(Box::new(ShoppingAction(descriptor)));
}
