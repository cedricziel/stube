//! Moving a task to another list, which can change who sees it.

use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    AccountId, CoreProblem, FieldError, ModuleCtx, Principal, Problem, db::sqlx, time::Date,
};
use uuid::Uuid;

use crate::{
    chores::Chore,
    deletions::Kind,
    lists::SeenBy,
    search::{self, Indexed},
    shopping::Item,
    store::{Store, failed},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Move {
    pub(super) list_id: Uuid,
    revision: i64,
}

/// Gives the task a new ID in the other list, so that nobody can follow the old one there.
/// It also forgets a deletion that was undone: someone else may hold its ID.
pub(super) async fn apply(
    ctx: &ModuleCtx,
    store: &mut Store,
    (kind, id): (Kind, Uuid),
    input: &Move,
) -> Result<Value, Problem> {
    let found = store.task(kind, id).await;
    let from = found.as_ref().ok().and_then(|task| task.list);
    store.people(ctx, from).await?;
    let task = found?;
    let to = store.list_to_change(Some(input.list_id), kind).await?;
    if task.revision != input.revision {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    if task.list == to {
        let why = "The task is already in this list.";
        return Err(Problem::validation([FieldError::new("/list_id", why)]));
    }
    let people = store.people(ctx, to).await?;
    let new = Uuid::now_v7();
    let (indexed, moved, revision) = match kind {
        Kind::Item => {
            let (label, checked, revision): (String, bool, i64) = sqlx::query_as(
                "UPDATE shopping_items SET id=$2,list_id=$3,deletion_id=NULL,
                 revision=core.next_version(revision),updated_at=now()
                 WHERE id=$1 RETURNING label,checked,revision",
            )
            .bind(id)
            .bind(new)
            .bind(to)
            .fetch_one(store.tx.conn())
            .await
            .map_err(failed)?;
            let phone = store.renamed(new, input.list_id).await?;
            let item = Item {
                id: new,
                label,
                checked,
                revision,
                phone,
            };
            (Indexed::Item, json!(item), revision)
        }
        Kind::Chore => {
            let (title, due_on, assignee, revision): (String, Date, Uuid, i64) = sqlx::query_as(
                "UPDATE chores SET id=$2,list_id=$3,deletion_id=NULL,
                 assignee=CASE WHEN assignee=ANY($4) THEN assignee ELSE $5 END,
                 revision=core.next_version(revision),updated_at=now()
                 WHERE id=$1 RETURNING title,due_on,assignee,revision",
            )
            .bind(id)
            .bind(new)
            .bind(to)
            .bind(people.into_iter().collect::<Vec<_>>())
            .bind(store.caller)
            .fetch_one(store.tx.conn())
            .await
            .map_err(failed)?;
            let phone = store.renamed(new, input.list_id).await?;
            let chore = Chore {
                id: new,
                title,
                due_on: due_on.to_string(),
                assignee: Some(
                    AccountId::from_uuid(assignee).map_err(|error| Problem::internal(&error))?,
                ),
                revision,
                phone,
            };
            (Indexed::Chore, json!(chore), revision)
        }
    };
    if !from.is_some_and(|list| store.is_own(list)) {
        search::remove(ctx, &mut store.tx, indexed, id, revision).await?;
    }
    search::sync(ctx, &mut store.tx, indexed, new).await?;
    Ok(moved)
}

/// Where a task goes and who sees it there, for the question before an assistant moves it.
/// Texts that somebody wrote come last, so that they cannot say something else about that.
pub(super) async fn question(
    ctx: &ModuleCtx,
    principal: &Principal,
    action: &str,
    args: &Value,
) -> Option<String> {
    let kind = match action {
        "move_item" => Kind::Item,
        "move_chore" => Kind::Chore,
        _ => return None,
    };
    let words = words(ctx, principal, kind, args).await;
    Some(words.unwrap_or_else(|| "A task to another list".to_owned()))
}

/// `None` when the caller may not use the task or the list, whether or not it exists.
async fn words(ctx: &ModuleCtx, principal: &Principal, kind: Kind, args: &Value) -> Option<String> {
    let named = |key: &str| Uuid::parse_str(args[key].as_str()?).ok();
    let (id, list) = (named("id")?, named("list_id")?);
    let mut store = Store::open(ctx, principal).await.ok()?;
    let from = store.task(kind, id).await.ok()?.list;
    let to = store.list_to_change(Some(list), kind).await.ok()?;
    let (text, assignee, more): (String, Option<Uuid>, bool) = sqlx::query_as(match kind {
        Kind::Item => {
            "SELECT label,NULL::uuid,coalesce(has_more,false) FROM shopping_items
             LEFT JOIN phone_tasks ON item_id=id WHERE id=$1"
        }
        Kind::Chore => {
            "SELECT title,assignee,coalesce(has_more,false) FROM chores
             LEFT JOIN phone_tasks ON chore_id=id WHERE id=$1"
        }
    })
    .bind(id)
    .fetch_one(store.tx.conn())
    .await
    .ok()?;
    let people = store.people(ctx, to).await.ok()?;
    let yours = match assignee {
        Some(person) if !people.contains(&person) => ", and it becomes yours",
        _ => "",
    };
    let text = short(&text, 40);
    let words = if store.is_private(list) {
        format!("To Private, seen only by you{yours}: {text}")
    } else {
        let name: String = sqlx::query_scalar("SELECT name FROM lists WHERE id=$1")
            .bind(list)
            .fetch_one(store.tx.conn())
            .await
            .ok()?;
        let name = short(&name, 20);
        let seen = if store.is_added(list) {
            match store.seen(ctx, list).await.ok()? {
                (SeenBy::You, _) => "To a list of yours, seen only by you".to_owned(),
                (_, words) => format!("To an added list, {words}"),
            }
        } else {
            "To the household, seen by all but guests".to_owned()
        };
        // People see on their phones what they did not see before.
        let before = store.audience(ctx, from).await.ok()?;
        let wider = !store.audience(ctx, to).await.ok()?.is_subset(&before);
        let notes = if more && wider {
            ", with what a phone added, such as notes"
        } else {
            ""
        };
        format!("{seen}{notes}{yours}: {text}, list {name}")
    };
    store.into_transaction().commit().await.ok()?;
    Some(words)
}

pub(super) fn short(text: &str, most: usize) -> String {
    let mut shown: String = text.chars().take(most).collect();
    if shown.len() < text.len() {
        shown.push('…');
    }
    shown
}
