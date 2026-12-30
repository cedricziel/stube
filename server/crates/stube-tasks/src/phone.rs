//! What a phone wrote about a task. The web shows its name, its date and whether it is done.
//! All the rest, such as notes and alarms, is only in this text and stays as it is.

use http::StatusCode;
use stube_ical::{Refusal, TaskChange, Timestamp};
use stube_sdk::{FieldError, Problem, db::sqlx};
use uuid::Uuid;

use crate::{
    deletions::Kind,
    store::{Store, failed},
};

/// The name of a task whose phone gave it none.
const NO_NAME: &str = "(No name)";

/// A name from the web can hold a line break or a sign that no calendar file may have.
pub(crate) fn on_one_line(name: &str) -> String {
    let allowed = |c: char| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}');
    name.chars()
        .map(|c| if allowed(c) { c } else { ' ' })
        .collect()
}

/// A phone's name of a task as a list shows it, which holds 1 to 200 characters.
pub(crate) fn shown(title: Option<&str>) -> String {
    let title = on_one_line(title.unwrap_or_default());
    match title.trim() {
        "" => NO_NAME.to_owned(),
        title if title.chars().count() <= 200 => title.to_owned(),
        title => crate::moves::short(title, 199),
    }
}

fn refused(refusal: &Refusal) -> Problem {
    let why = match refusal {
        Refusal::TooLarge => "The notes from the phone leave no room for this change.",
        _ => "What the phone wrote about this task does not allow this change.",
    };
    Problem::validation([FieldError::new("", why)])
}

impl Store {
    /// The phone's text, and whether only a phone can go on with its repeat.
    async fn written(&mut self, id: Uuid) -> Result<Option<(String, bool)>, Problem> {
        sqlx::query_as("SELECT ical,repeats FROM phone_tasks WHERE item_id=$1 OR chore_id=$1")
            .bind(id)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(failed)
    }

    /// Carries a change from the web over to the phone's text of a locked task.
    pub(crate) async fn follow(&mut self, id: Uuid, change: &TaskChange) -> Result<(), Problem> {
        let Some((old, repeats)) = self.written(id).await? else {
            return Ok(());
        };
        if change.done.is_some() && repeats {
            // A tick would end the whole series there.
            let (slug, title) = ("only-on-phone", "Tick it off on your phone.");
            return Err(Problem::module("tasks", slug, StatusCode::CONFLICT, title));
        }
        let new = stube_ical::change_task(&old, Timestamp::now(), change)
            .map_err(|refusal| refused(&refusal))?;
        if new != old {
            sqlx::query("UPDATE phone_tasks SET ical=$2 WHERE item_id=$1 OR chore_id=$1")
                .bind(id)
                .bind(new)
                .execute(self.tx.conn())
                .await
                .map_err(failed)?;
        }
        Ok(())
    }

    /// Names the phone's text after the new ID of its task. Links to other tasks go, because
    /// they could name one that only somebody else may see.
    pub(crate) async fn renamed(&mut self, id: Uuid, list: Uuid) -> Result<(), Problem> {
        let Some((old, _)) = self.written(id).await? else {
            return Ok(());
        };
        let uid = id.to_string();
        let new =
            stube_ical::separate_task(&old, &uid).ok_or_else(|| refused(&Refusal::Unreadable))?;
        sqlx::query(
            "UPDATE phone_tasks SET list_id=$2,href=$3 || '.ics',uid=$3,ical=$4
             WHERE item_id=$1 OR chore_id=$1",
        )
        .bind(id)
        .bind(list)
        .bind(uid)
        .bind(new)
        .execute(self.tx.conn())
        .await
        .map_err(failed)?;
        Ok(())
    }

    /// Lets a new task have a name or UID that deleted ones had. They get another ID, so that
    /// an undo brings them back beside the new one.
    pub(crate) async fn release(
        &mut self,
        list: Uuid,
        legacy: Option<&str>,
        (href, uid): (&str, &str),
    ) -> Result<(), Problem> {
        for (kind, find, renew) in [
            (
                Kind::Item,
                "SELECT t.id FROM shopping_items t LEFT JOIN phone_tasks p
                   ON p.household_id=t.household_id AND p.item_id=t.id
                 WHERE t.deleted_at IS NOT NULL
                   AND (t.list_id=$1 OR ($2='shopping' AND t.list_id IS NULL))
                   AND (coalesce(p.href,t.id || '.ics')=$3 OR coalesce(p.uid,t.id::text)=$4)
                 FOR UPDATE OF t",
                "UPDATE shopping_items SET id=$2 WHERE id=$1",
            ),
            (
                Kind::Chore,
                "SELECT t.id FROM chores t LEFT JOIN phone_tasks p
                   ON p.household_id=t.household_id AND p.chore_id=t.id
                 WHERE t.deleted_at IS NOT NULL
                   AND (t.list_id=$1 OR ($2='chores' AND t.list_id IS NULL))
                   AND (coalesce(p.href,t.id || '.ics')=$3 OR coalesce(p.uid,t.id::text)=$4)
                 FOR UPDATE OF t",
                "UPDATE chores SET id=$2 WHERE id=$1",
            ),
        ] {
            let legacy = legacy.filter(|legacy| *legacy == kind.original());
            let old: Vec<Uuid> = sqlx::query_scalar(find)
                .bind(list)
                .bind(legacy)
                .bind(href)
                .bind(uid)
                .fetch_all(self.tx.conn())
                .await
                .map_err(failed)?;
            for id in old {
                let new = Uuid::now_v7();
                sqlx::query(renew)
                    .bind(id)
                    .bind(new)
                    .execute(self.tx.conn())
                    .await
                    .map_err(failed)?;
                self.renamed(new, list).await?;
            }
        }
        Ok(())
    }
}
