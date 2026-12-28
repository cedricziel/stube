//! What a person is asked before an assistant changes, moves or deletes an event.
use crate::{Store, api::named};
use serde_json::Value;
use stube_ical::{Repeat, details, first_day};
use stube_sdk::{ModuleCtx, Principal};

/// How much of which event the call changes, and where it moves. The title comes last, so
/// that it can neither imitate the rest nor push it out. A caller who may not read the
/// event, or names none, gets back only what their arguments say.
pub(crate) async fn target(
    ctx: &ModuleCtx,
    principal: &Principal,
    action: &str,
    args: &Value,
) -> Option<String> {
    if !matches!(
        action,
        "update_event" | "delete_event" | "put_event" | "move_event"
    ) {
        return None;
    }
    let day = args["recurrence_id"].as_str();
    let said = match day {
        Some(_) => "Only one day",
        None => "The whole event",
    };
    let known = known(ctx, principal, args, day.map(str::to_owned)).await;
    let event = known.unwrap_or_else(|| said.to_owned());
    if action != "move_event" {
        return Some(event);
    }
    let to = calendar(ctx, principal, args).await;
    Some(format!("To {}: {event}", to.unwrap_or("another calendar")))
}

/// The calendar that a move names, if the caller has it.
async fn calendar(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> Option<&'static str> {
    let store = Store::open(ctx, principal, false).await.ok()?;
    let place = store.named(args["calendar"].as_str()?).ok()?;
    store.commit().await.ok()?;
    Some(place.words())
}

async fn known(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: &Value,
    day: Option<String>,
) -> Option<String> {
    let id = named(args).ok()?;
    let mut store = Store::open(ctx, principal, false).await.ok()?;
    let (_, source) = store.get(id).await.ok()??;
    store.commit().await.ok()?;
    // The text comes from outside, so it is not read on a thread that answers requests.
    tokio::task::spawn_blocking(move || describe(&source, day.as_deref()))
        .await
        .ok()?
}

fn describe(source: &str, day: Option<&str>) -> Option<String> {
    let whole = details(source, None).map(|found| found.fields);
    let (days, title) = match (day, whole) {
        (Some(day), whole) => match details(source, Some(day)) {
            Ok(found) => (
                format!("Only {}", found.fields.start.words()),
                found.fields.title,
            ),
            Err(_) => ("Only one day".to_owned(), whole.ok()?.title),
        },
        (None, Ok(event)) if event.repeat == Repeat::Never => (event.start.words(), event.title),
        (None, Ok(event)) => (
            format!("The whole series, first on {}", event.start.words()),
            event.title,
        ),
        (None, Err(_)) => {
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
    Some(format!("{days}: {title}"))
}
