//! Whether an assistant's call sets a reminder that rings for other people. The person is then
//! asked, whatever they allowed the assistant to do without asking.
use crate::{
    Store,
    api::named,
    calendars::CalendarSeenBy,
    edit::{Days, input},
    fields::{CalendarEventChange, CalendarEventFields, CalendarReminder},
};
use serde_json::Value;
use stube_ical::{
    NewReminder, Point, Resource, Timestamp, change_following, new_reminders, reminder_words,
};
use stube_sdk::{ModuleCtx, Principal, Problem};
use uuid::Uuid;

/// What the consent page says after "Stube always asks".
pub(crate) const ALWAYS_ASKS: &str = "when it sets a reminder that rings for other people";
pub(crate) const ALWAYS_ASKS_DE: &str = "wenn es eine Erinnerung setzt, die bei anderen klingelt";

/// Who has the calendar that a reminder goes to.
enum Audience {
    /// Only the caller.
    Caller,
    /// Others too: the calendar and who sees it, in words.
    Others(String),
    /// Nobody can say. An unknown calendar and somebody else's are the same here.
    Unknown,
}

/// The start of the question, when this call sets a reminder that rings for others or can.
/// Every `Some` says so to the person, because their yes is a yes to that.
pub(crate) async fn for_others(
    ctx: &ModuleCtx,
    principal: &Principal,
    action: &str,
    args: &Value,
) -> Option<String> {
    let (audience, new) = match action {
        "create_event" => {
            let new = added(args);
            if new.is_empty() {
                return None;
            }
            (named_calendar(ctx, principal, args).await, new)
        }
        "update_event" => changed(ctx, principal, args).await?,
        "put_event" => sent(ctx, principal, args).await?,
        "move_event" => return moved(ctx, principal, args).await,
        _ => return None,
    };
    let reminder = words(&new);
    match audience {
        _ if new.is_empty() => None,
        Audience::Caller => None,
        Audience::Others(calendar) => Some(format!("{calendar}: {reminder}, for them too")),
        Audience::Unknown => Some(format!(
            "Unknown calendar: {reminder}, perhaps for others too"
        )),
    }
}

/// The first of them, and how many more there are.
fn words(new: &[NewReminder]) -> String {
    let when = new.first().and_then(|first| {
        let start = first.start.as_ref()?;
        reminder_words(first.minutes_before_start, start)
    });
    let first = when.map_or_else(|| "Reminder".to_owned(), |when| format!("Reminder {when}"));
    match new.len() {
        0 | 1 => first,
        n => format!("{first} and {} more", n - 1),
    }
}

/// A call that cannot be read sets nothing: it is refused.
fn added(args: &Value) -> Vec<NewReminder> {
    let Ok(event) = input::<CalendarEventFields>(serde_json::from_value(args.clone())) else {
        return Vec::new();
    };
    let start = event.start.read("start").ok();
    event
        .reminders
        .iter()
        .map(|one| new(*one, start.as_ref()))
        .collect()
}

fn new(reminder: CalendarReminder, start: Option<&Point>) -> NewReminder {
    NewReminder {
        start: start.cloned(),
        minutes_before_start: reminder.minutes_before_start,
    }
}

type Found = (Audience, Vec<NewReminder>);

async fn changed(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> Option<Found> {
    let mut args = args.clone();
    let id = named(&args);
    if let Some(args) = args.as_object_mut() {
        args.retain(|name, _| name != "id" && name != "if_match");
    }
    let wanted: CalendarEventChange = input(serde_json::from_value(args)).ok()?;
    if wanted.and_following
        && let Ok(id) = &id
        && let Some(found) = goes_on(ctx, principal, *id, &wanted).await
    {
        return Some(found);
    }
    let mut timed = wanted.reminders.unwrap_or_default();
    // Without a time, one stays as it is.
    timed.retain(|one| one.minutes_before_start.is_some());
    if timed.is_empty() {
        return None;
    }
    let start = wanted.start.and_then(|start| start.read("start").ok());
    let days = Days::named(wanted.recurrence_id, wanted.and_following).ok()?;
    let read = async {
        let (audience, source) = stored(ctx, principal, id?).await?;
        let found = work(move || days.details(&source).ok()).await;
        Ok::<_, Problem>((audience, found))
    };
    let Ok((audience, Some(found))) = read.await else {
        let new = timed.into_iter().map(|one| new(one, start.as_ref()));
        return Some((Audience::Unknown, new.collect()));
    };
    let start = start.unwrap_or(found.fields.start);
    let present: Vec<CalendarReminder> = found.reminders.iter().map(Into::into).collect();
    timed.retain(|one| !present.contains(one));
    let new = timed.into_iter().map(|one| new(one, Some(&start)));
    Some((audience, new.collect()))
}

/// The reminders of the event that begins when a series is changed from a day on. All of them
/// are new. `None` when no event begins, or the change is refused.
async fn goes_on(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    wanted: &CalendarEventChange,
) -> Option<Found> {
    let (edit, day) = (wanted.read().ok()?, wanted.recurrence_id.clone()?);
    let (audience, source) = stored(ctx, principal, id).await.ok()?;
    let reminders = work(move || {
        let split = change_following(&source, &day, "new", Timestamp::now(), &edit).ok()?;
        split.ended?;
        new_reminders(&split.event, None).ok()
    });
    Some((audience, reminders.await?))
}

/// The alarms of an event that is sent as text.
async fn sent(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> Option<Found> {
    let source = args["ical"].as_str()?.to_owned();
    let find = |stored: Option<String>| {
        let source = source.clone();
        work(move || {
            // Text that is refused sets nothing.
            Resource::parse(&source)?;
            // A reminder that cannot be told apart counts as a new one.
            let unknown = NewReminder {
                start: None,
                minutes_before_start: None,
            };
            Some(new_reminders(&source, stored.as_deref()).unwrap_or_else(|_| vec![unknown]))
        })
    };
    let all = find(None).await?;
    if all.is_empty() {
        return None;
    }
    if args["if_match"].as_str().is_none() {
        return Some((named_calendar(ctx, principal, args).await, all));
    }
    let read = async { stored(ctx, principal, named(args)?).await };
    let Ok((audience, before)) = read.await else {
        return Some((Audience::Unknown, all));
    };
    Some((audience, find(Some(before)).await?))
}

/// A move always asks. Its question says when others get a reminder with the event.
async fn moved(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> Option<String> {
    let (_, source) = stored(ctx, principal, named(args).ok()?).await.ok()?;
    let found = work(move || new_reminders(&source, None).ok()).await;
    if found.is_some_and(|found| found.is_empty()) {
        return None;
    }
    match named_calendar(ctx, principal, args).await {
        Audience::Caller => None,
        Audience::Others(calendar) => {
            Some(format!("To {calendar}: Its reminder rings for them too"))
        }
        Audience::Unknown => {
            Some("To another calendar: Its reminder rings there, perhaps for others too".to_owned())
        }
    }
}

/// The calendar in the arguments, for a caller who may change it.
async fn named_calendar(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> Audience {
    let calendar = args["calendar"].as_str().unwrap_or_default();
    let read = async {
        let mut store = Store::open(ctx, principal, true).await?;
        let place = store.named(calendar)?.editable()?;
        let audience = audience(ctx, &mut store, place).await?;
        store.commit().await?;
        Ok::<_, Problem>(audience)
    };
    read.await.unwrap_or(Audience::Unknown)
}

/// Who has an event that the caller can read, and its text.
async fn stored(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<(Audience, String), Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    let event = store.stored(id).await?.ok_or_else(crate::api::missing)?;
    let place = store.place(event.calendar_id)?;
    let audience = audience(ctx, &mut store, place).await?;
    store.commit().await?;
    Ok((audience, event.payload))
}

async fn audience(
    ctx: &ModuleCtx,
    store: &mut Store,
    place: crate::Place,
) -> Result<Audience, Problem> {
    let (seen_by, _) = store.seen_by(ctx, place).await?;
    Ok(match seen_by {
        CalendarSeenBy::You => Audience::Caller,
        _ => Audience::Others(store.words(ctx, place).await?),
    })
}

/// The text comes from outside, so it is not read on a thread that answers requests.
async fn work<T: Send + 'static>(work: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()?
}
