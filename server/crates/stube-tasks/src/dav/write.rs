//! What a phone writes. Its text is kept byte for byte, except when it ticks off a weekly
//! task: that moves on by a week, as **Complete** does on the web. Some programs keep the task
//! open and add that this one week is done, which means the same.

use axum::response::{IntoResponse, Response};
use http::{
    HeaderMap, StatusCode as Status,
    header::{CONTENT_TYPE, IF_MATCH, IF_NONE_MATCH},
};
use stube_ical::{Date, Task as Text, TaskChange, TaskRepeat, Timestamp, Week, this_week};
use stube_sdk::{CoreProblem, ETag, ModuleCtx, Problem, db::sqlx};
use uuid::Uuid;

use super::{File, Folder, MAX_TASKS, Request, found, tag, task_error};
use crate::{
    deletions::{self, Kind},
    phone::shown,
    search::{self, Indexed},
    store::{Store, failed},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Done,
    /// The phone ticked off a weekly task, which is open again a week later.
    MovedOn,
}

/// What a phone's text means for the lists of the web.
struct Entry {
    title: String,
    state: State,
    /// The date of a weekly task, also of one whose single weeks only the phone goes on with.
    /// Any other one is to tick off.
    due: Option<Date>,
    text: String,
    more: bool,
    repeats: bool,
}

impl Entry {
    /// `None` when the date is out of reach.
    fn new(task: &Text, source: &str, now: Timestamp, before: Option<&File>) -> Option<Self> {
        let seen = before.and_then(|file| Text::parse(file.text.as_deref()?));
        let title = match (before, seen) {
            // A name that the phone left alone stays as the web wrote it.
            (Some(file), Some(seen)) if seen.title == task.title => file.title.clone(),
            _ => shown(task.title.as_deref()),
        };
        let long = task.title.as_ref();
        let long = long.is_some_and(|title| title.chars().count() > 200);
        let week = this_week(source);
        let mut entry = Self {
            title,
            state: if task.done { State::Done } else { State::Open },
            due: week.map(|week| week.due),
            text: source.to_owned(),
            more: task.more || long,
            repeats: matches!(task.repeat, TaskRepeat::Differs | TaskRepeat::Other),
        };
        if let Some(week) = week.filter(|week| task.done || week.state != Week::Open) {
            let change = TaskChange {
                done: Some(false),
                due: Some(week.next?),
                ..TaskChange::default()
            };
            entry.text = stube_ical::change_task(source, now, &change).ok()?;
            let now = Text::parse(&entry.text)?;
            entry.due = Some(this_week(&entry.text)?.due);
            entry.more = long || now.more;
            entry.repeats = now.repeat == TaskRepeat::Differs;
            // Leaving a week out is not doing it.
            entry.state = if task.done || week.state == Week::Done {
                State::MovedOn
            } else {
                State::Open
            };
        }
        entry.due.is_none_or(|day| day.year() > 0).then_some(entry)
    }

    const fn kind(&self) -> Kind {
        match self.due {
            Some(_) => Kind::Chore,
            None => Kind::Item,
        }
    }
}

const fn indexed(kind: Kind) -> Indexed {
    match kind {
        Kind::Item => Indexed::Item,
        Kind::Chore => Indexed::Chore,
    }
}

fn is_calendar(headers: &HeaderMap) -> bool {
    let media = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let mut parts = media.split(';').map(str::trim);
    parts
        .next()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("text/calendar"))
        && parts.all(|part| {
            ["charset=utf-8", "charset=\"utf-8\""]
                .iter()
                .any(|charset| part.eq_ignore_ascii_case(charset))
        })
}

/// Whether the phone names the one version that it changes.
fn names_version(headers: &HeaderMap) -> bool {
    let mut tags = headers.get_all(IF_MATCH).iter();
    tags.next().and_then(ETag::parse).is_some() && tags.next().is_none()
}

#[expect(clippy::needless_pass_by_value, reason = "passed to map_err")]
fn status(problem: Problem) -> Status {
    // The phone read the task before somebody else changed it.
    if problem.status() == Status::CONFLICT {
        return Status::PRECONDITION_FAILED;
    }
    problem.status()
}

fn uid_taken(folder: &Folder, href: &str) -> Response {
    let path = &folder.path;
    task_error(&format!(
        "<C:no-uid-conflict><D:href>{path}{href}</D:href></C:no-uid-conflict>"
    ))
}

pub(super) async fn upload(
    ctx: &ModuleCtx,
    store: &mut Store,
    folder: &Folder,
    request: &Request,
    body: &[u8],
) -> Result<Response, Status> {
    let path = request.uri.path();
    let href = folder.name(path).ok_or(Status::NOT_FOUND)?;
    if !is_calendar(&request.headers) {
        return Err(Status::UNSUPPORTED_MEDIA_TYPE);
    }
    let headers = &request.headers;
    let new = headers.get_all(IF_NONE_MATCH).iter().eq(["*"]);
    let creates = new && !headers.contains_key(IF_MATCH);
    if !creates && (headers.contains_key(IF_NONE_MATCH) || !names_version(headers)) {
        return Err(Status::PRECONDITION_REQUIRED);
    }
    let source = std::str::from_utf8(body).map_err(|_| Status::BAD_REQUEST)?;
    let invalid = || task_error("<C:valid-calendar-object-resource/>");
    let Some(task) = Text::parse(source) else {
        return Ok(invalid());
    };
    let uid = task.uid.clone();
    let before = if creates {
        // Nobody else adds or deletes here meanwhile.
        store.hold(folder).await.map_err(status)?;
        let names = (href, uid.as_str());
        let legacy = folder.legacy.as_deref();
        store
            .release(folder.id, legacy, names)
            .await
            .map_err(status)?;
        let listed = store.listing(folder).await?;
        if listed.iter().any(|(name, _)| name == href) {
            return Err(Status::PRECONDITION_FAILED);
        }
        if listed.len() >= MAX_TASKS {
            return Err(Status::INSUFFICIENT_STORAGE);
        }
        if let Some(other) = store.named(folder, &uid).await.map_err(status)? {
            return Ok(uid_taken(folder, &other));
        }
        None
    } else {
        let file = found(store, folder, path).await;
        let file = file.map_err(|error| match error {
            Status::NOT_FOUND => Status::PRECONDITION_FAILED,
            error => error,
        })?;
        store.unchanged(&file, request).await?;
        if file.uid != uid {
            return Ok(uid_taken(folder, href));
        }
        Some(file)
    };
    let Some(entry) = Entry::new(&task, source, Timestamp::now(), before.as_ref()) else {
        return Ok(invalid());
    };
    let (id, revision) = store
        .keep(ctx, folder, &entry, before.as_ref(), (href, &uid))
        .await
        .map_err(status)?;
    let status = if creates {
        Status::CREATED
    } else {
        Status::NO_CONTENT
    };
    if entry.text != source {
        // Without a version the phone reads what was stored instead.
        return Ok(status.into_response());
    }
    let tag = ETag::new(tag(id, revision)).ok_or(Status::INTERNAL_SERVER_ERROR)?;
    Ok((status, tag, ()).into_response())
}

/// Deletes as the web does, so that the task stays for 30 days.
pub(super) async fn remove(
    ctx: &ModuleCtx,
    store: &mut Store,
    folder: &Folder,
    request: &Request,
) -> Result<Response, Status> {
    if folder.path == request.uri.path() {
        return Err(Status::FORBIDDEN);
    }
    if !names_version(&request.headers) {
        return Err(Status::PRECONDITION_REQUIRED);
    }
    let file = found(store, folder, request.uri.path()).await?;
    store.unchanged(&file, request).await?;
    let people = store.people(ctx, Some(folder.id)).await;
    people.map_err(status)?;
    deletions::delete(ctx, store, (file.kind, file.id), file.revision)
        .await
        .map_err(status)?;
    search::sync(ctx, &mut store.tx, indexed(file.kind), file.id)
        .await
        .map_err(status)?;
    Ok(Status::NO_CONTENT.into_response())
}

impl Store {
    /// Locks a list, so that a name is given once and the last free place too.
    async fn hold(&mut self, folder: &Folder) -> Result<(), Problem> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM lists WHERE id=$1 AND deleted_at IS NULL FOR NO KEY UPDATE",
        )
        .bind(folder.id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(failed)?
        .map(|_| ())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// Locks a task that the phone names, and refuses when it read an older version.
    async fn unchanged(&mut self, file: &File, request: &Request) -> Result<(), Status> {
        let task = self.task(file.kind, file.id).await;
        let current = task.map_err(|_| Status::PRECONDITION_FAILED)?.revision;
        let tag = ETag::new(tag(file.id, current)).ok_or(Status::INTERNAL_SERVER_ERROR)?;
        request.matching.check(&tag).map_err(status)?;
        // What was read before the lock is then this version too.
        (current == file.revision)
            .then_some(())
            .ok_or(Status::PRECONDITION_FAILED)
    }

    /// The file of the task that has this UID in the list.
    async fn named(&mut self, folder: &Folder, uid: &str) -> Result<Option<String>, Problem> {
        sqlx::query_scalar(
            "SELECT href FROM phone_tasks WHERE list_id=$1 AND uid=$2
             UNION ALL SELECT id || '.ics' FROM shopping_items t
             WHERE id::text=$2 AND deleted_at IS NULL
               AND (list_id=$1 OR ($3='shopping' AND list_id IS NULL))
               AND NOT EXISTS (SELECT 1 FROM phone_tasks WHERE item_id=t.id)
             UNION ALL SELECT id || '.ics' FROM chores t
             WHERE id::text=$2 AND deleted_at IS NULL
               AND (list_id=$1 OR ($3='chores' AND list_id IS NULL))
               AND NOT EXISTS (SELECT 1 FROM phone_tasks WHERE chore_id=t.id)
             LIMIT 1",
        )
        .bind(folder.id)
        .bind(uid)
        .bind(folder.legacy.as_deref())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(failed)
    }

    /// Writes what the phone sent. A task that becomes a weekly one, or is none any more,
    /// keeps its ID in the other table.
    async fn keep(
        &mut self,
        ctx: &ModuleCtx,
        folder: &Folder,
        entry: &Entry,
        before: Option<&File>,
        (href, uid): (&str, &str),
    ) -> Result<(Uuid, i64), Problem> {
        let kind = entry.kind();
        let people = self.people(ctx, Some(folder.id)).await?;
        let list = self.list_to_change(Some(folder.id), kind).await?;
        let id = before.map_or_else(Uuid::now_v7, |file| file.id);
        let mut assignee = self.caller.uuid();
        if let Some(file) = before
            && matches!(file.kind, Kind::Chore)
        {
            let account: Uuid = sqlx::query_scalar("SELECT assignee FROM chores WHERE id=$1")
                .bind(id)
                .fetch_one(self.tx.conn())
                .await
                .map_err(failed)?;
            // One that belongs to nobody goes to whoever does it.
            if people.contains(&account) || entry.state != State::MovedOn {
                assignee = account;
            }
        }
        // The row of a task that stays in its table is changed in place. A change from the web
        // that waits for it then finds the new version, and not a task that is gone.
        let leaves = |file: &&File| indexed(file.kind).name() != indexed(kind).name();
        if let Some(file) = before.filter(leaves) {
            let old = match file.kind {
                Kind::Item => "DELETE FROM shopping_items WHERE id=$1",
                Kind::Chore => "DELETE FROM chores WHERE id=$1",
            };
            sqlx::query(old)
                .bind(id)
                .execute(self.tx.conn())
                .await
                .map_err(failed)?;
        }
        let revision = before.map_or(-1, |file| file.revision);
        let row = match entry.due {
            None => sqlx::query_scalar(
                "INSERT INTO shopping_items (household_id,id,list_id,label,revision,checked)
                 VALUES ($1,$2,$3,$4,core.next_version($5),$6)
                 ON CONFLICT (household_id,id) DO UPDATE SET label=excluded.label,
                   revision=excluded.revision,checked=excluded.checked,updated_at=now()
                 RETURNING revision",
            ),
            Some(_) => sqlx::query_scalar(
                "INSERT INTO chores (household_id,id,list_id,title,revision,due_on,assignee)
                 VALUES ($1,$2,$3,$4,core.next_version($5),$6::text::date,$7)
                 ON CONFLICT (household_id,id) DO UPDATE SET title=excluded.title,
                   revision=excluded.revision,due_on=excluded.due_on,assignee=excluded.assignee,
                   updated_at=now()
                 RETURNING revision",
            ),
        }
        .bind(self.tx.household())
        .bind(id)
        .bind(list)
        .bind(&entry.title)
        .bind(revision);
        let row = match entry.due {
            None => row.bind(entry.state == State::Done),
            Some(due) => row.bind(due.to_string()).bind(assignee),
        };
        let revision: i64 = row.fetch_one(self.tx.conn()).await.map_err(failed)?;
        let (item, chore) = match kind {
            Kind::Item => (Some(id), None),
            Kind::Chore => (None, Some(id)),
        };
        sqlx::query(
            "INSERT INTO phone_tasks
               (household_id,list_id,href,uid,ical,item_id,chore_id,has_more,repeats)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
             ON CONFLICT (household_id,list_id,href) DO UPDATE SET ical=excluded.ical,
               has_more=excluded.has_more,repeats=excluded.repeats",
        )
        .bind(self.tx.household())
        .bind(folder.id)
        .bind(href)
        .bind(uid)
        .bind(&entry.text)
        .bind(item)
        .bind(chore)
        .bind(entry.more)
        .bind(entry.repeats)
        .execute(self.tx.conn())
        .await
        .map_err(failed)?;
        // Search has one entry for each ID, so this also takes the place of the other kind's.
        search::sync(ctx, &mut self.tx, indexed(kind), id).await?;
        Ok((id, revision))
    }
}
