//! What a person is asked before an assistant saves, changes, moves or deletes an event.
use crate::{
    Store, api::named, calendars::short, deleted, edit::Days, fields::CalendarEventFields, manage,
    reminders,
};
use serde::Deserialize as _;
use serde_json::Value;
use stube_ical::{Repeat, Resource, Timestamp, create, details, first_day};
use stube_sdk::{ModuleCtx, Principal, Problem};

/// Where a new event goes or an old one moves, then how much of which event the call
/// changes and where it is. The title comes last, so that it can neither imitate the rest
/// nor push it out. A caller who may not read the event, or names none, gets back only what
/// their arguments say.
pub(crate) async fn target(
    ctx: &ModuleCtx,
    principal: &Principal,
    action: &str,
    args: &Value,
) -> Option<String> {
    if let Some(rings) = reminders::for_others(ctx, principal, action, args).await {
        let event = match action {
            "create_event" => added(args).await,
            "put_event" if args["if_match"].as_str().is_none() => new_event(args).await,
            _ => existing(ctx, principal, args, false, false).await,
        };
        return Some(format!("{rings}: {event}"));
    }
    match action {
        "put_event" if args["if_match"].as_str().is_none() => {
            let to = calendar(ctx, principal, args).await;
            let event = new_event(args).await;
            Some(format!(
                "{}: {event}",
                to.as_deref().unwrap_or("Unknown calendar")
            ))
        }
        "delete_event" => Some(existing(ctx, principal, args, true, true).await),
        "put_event" | "update_event" => Some(existing(ctx, principal, args, true, false).await),
        "move_event" => {
            let to = calendar(ctx, principal, args).await;
            let event = existing(ctx, principal, args, false, false).await;
            let to = to.as_deref().unwrap_or("another calendar");
            Some(format!("To {to}: {event}"))
        }
        "delete_calendar" => Some(deleted::question(ctx, principal, args).await),
        "take_over_calendar" => Some(crate::take_over::question(ctx, principal, args).await),
        "update_calendar" => Some(manage::changed_calendar(ctx, principal, args).await),
        "restore_event" => crate::deletions::question(ctx, principal, args).await,
        "core_share" | "core_update_share" => Some(gained(ctx, principal, args).await),
        _ => None,
    }
}

/// What someone can see or change after a share, without the calendar's name: it stands
/// before everything else in the question.
async fn gained(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> String {
    let known = async {
        let mut store = Store::open(ctx, principal, false).await?;
        let place = store.named(args["object"].as_str().unwrap_or_default())?;
        let subscribed = place.is_subscribed();
        let known = manage::describe(ctx, &mut store, place).await?;
        store.commit().await?;
        Ok::<_, Problem>((known.events, subscribed))
    };
    let (events, subscribed) = known.await.unwrap_or_default();
    let events = match events {
        1 => "Its 1 event".to_owned(),
        events if events > 1 => format!("All {events} events"),
        // An empty one gets events later, and a number that cannot be read is not hidden.
        _ => "All its events".to_owned(),
    };
    let role = args["new_role"].as_str().or(args["role"].as_str());
    let can = match role {
        Some("viewer") => "seen",
        _ if subscribed => "seen",
        _ => "seen and changed",
    };
    let household = args["subject"]
        .as_str()
        .is_some_and(|subject| subject.starts_with("stube:core:household:"));
    let later = if household {
        ", and by people who join later"
    } else {
        ""
    };
    let more = if subscribed {
        ", and events which the feed adds later are included"
    } else {
        ", also those marked private"
    };
    format!("{events} can be {can}{more}{later}")
}

/// The calendar that a call names, if the caller may change it.
async fn calendar(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> Option<String> {
    let mut store = Store::open(ctx, principal, true).await.ok()?;
    let place = store.named(args["calendar"].as_str()?).ok()?;
    let words = store.words(ctx, place.editable().ok()?).await.ok()?;
    store.commit().await.ok()?;
    Some(words)
}

/// The event that the fields in the arguments make.
async fn added(args: &Value) -> String {
    let fields = CalendarEventFields::deserialize(args).and_then(|input| {
        let read = input.read();
        read.map_err(|problem| serde::de::Error::custom(problem.type_uri()))
    });
    let found = read(move || {
        let source = create("new", Timestamp::now(), &fields.ok()?, &[]).ok()?;
        describe(&source, &Days::All, "Repeats from", "", false)
    });
    found.await.unwrap_or_else(|| "A new event".to_owned())
}

/// The event in the arguments, which nobody has checked yet.
async fn new_event(args: &Value) -> String {
    let source = args["ical"].as_str().unwrap_or_default().to_owned();
    let found = read(move || {
        // The limits that every stored event has passed.
        Resource::parse(&source)?;
        describe(&source, &Days::All, "Repeats from", "", false)
    });
    found.await.unwrap_or_else(|| "A new event".to_owned())
}

/// The event that the arguments name, and with `placed` the calendar that it is in.
async fn existing(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: &Value,
    placed: bool,
    restorable: bool,
) -> String {
    // A call that names no day for the following ones is refused.
    let days = Days::of(args).unwrap_or(Days::All);
    let said = unread(&days, restorable);
    let found = known(ctx, principal, args, days, placed, restorable).await;
    found.unwrap_or_else(|| said.to_owned())
}

/// Which days, when nobody may say more.
fn unread(days: &Days, restorable: bool) -> &'static str {
    match days {
        Days::All if restorable => "The whole event, restorable for 30 days",
        Days::All => "The whole event",
        Days::Only(_) => "Only one day",
        Days::From(_) => "One day and all following ones",
    }
}

async fn known(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: &Value,
    days: Days,
    placed: bool,
    restorable: bool,
) -> Option<String> {
    let id = named(args).ok()?;
    let mut store = Store::open(ctx, principal, false).await.ok()?;
    let event = store.stored(id).await.ok()??;
    let place = store.place(event.calendar_id).ok()?;
    let place = if placed {
        format!(", in {}", short(store.name(place)))
    } else {
        String::new()
    };
    store.commit().await.ok()?;
    read(move || {
        describe(
            &event.payload,
            &days,
            "The whole series, first on",
            &place,
            restorable,
        )
    })
    .await
}

/// The text comes from outside, so it is not read on a thread that answers requests.
async fn read(work: impl FnOnce() -> Option<String> + Send + 'static) -> Option<String> {
    tokio::task::spawn_blocking(work).await.ok()?
}

/// The days, with `series` before the first of several, then `place` and the title.
fn describe(
    source: &str,
    days: &Days,
    series: &str,
    place: &str,
    restorable: bool,
) -> Option<String> {
    let place = if restorable && matches!(days, Days::All) {
        format!("{place}, restorable for 30 days")
    } else {
        place.to_owned()
    };
    let whole = details(source, None).map(|found| found.fields);
    let (days, title) = match (days, whole) {
        (Days::Only(_) | Days::From(_), whole) => match days.details(source) {
            Ok(found) => {
                let start = found.fields.start.words();
                let said = match days {
                    Days::From(_) => format!("All days from {start} on"),
                    _ => format!("Only {start}"),
                };
                (said, found.fields.title)
            }
            Err(_) => (unread(days, false).to_owned(), whole.ok()?.title),
        },
        (Days::All, Ok(event)) if event.repeat == Repeat::Never => {
            (event.start.words(), event.title)
        }
        (Days::All, Ok(event)) => (format!("{series} {}", event.start.words()), event.title),
        (Days::All, Err(_)) => {
            let (title, start) = first_day(source)?;
            (
                format!("The whole event, first on {}", start.words()),
                title,
            )
        }
    };
    let title = match title.trim() {
        "" => "Untitled",
        title => title,
    };
    Some(format!("{days}{place}: {title}"))
}
