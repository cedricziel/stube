//! How a person sees a calendar: whether it is hidden, and in which colour. The choice is
//! theirs alone, so nothing here writes an event, an audit entry or a log line.
use crate::{
    Place, Store,
    api::{components, inline, json_body, operation, respond},
    birthdays,
    calendars::{ADDED, CalendarColour, CalendarInfo, CalendarKind, schemas},
    database_error,
    deleted::{Named, calendar_id},
    edit::input,
    fields::{invalid, present},
    manage::{answer, colour, describe},
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::patch,
};
use http::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_sdk::{
    AccountId, BoxFuture, Contributions, CoreProblem, GlobalId, HouseholdTx, IdempotencyCompletion,
    ModuleCtx, Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    authz::MAX_BATCH,
    db::sqlx,
    events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber},
    http::HouseholdPrincipal,
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::PartialSchema as _,
    route::IdempotencyMode,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars/{id}/display";

/// How the caller sees a calendar.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Display {
    pub(crate) hidden: bool,
    /// Their own, else the calendar's.
    pub(crate) colour: CalendarColour,
    /// The calendar's, when they chose their own.
    pub(crate) calendar_colour: Option<CalendarColour>,
}

/// What changes for the caller only. What is left out stays as it is.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::option_option,
    reason = "null, a value and nothing at all mean three things"
)]
struct CalendarDisplay {
    /// Whether the screens leave its events out. A phone and an assistant still get them.
    #[serde(default)]
    hidden: Option<bool>,
    /// Null for the calendar's own colour.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, required = false)]
    colour: Option<Option<String>>,
}

impl Store {
    /// How this person sees the calendars that they may use.
    pub(crate) async fn displays(&mut self) -> Result<HashMap<Uuid, Display>, Problem> {
        let places: Vec<_> = self.places().map(Place::id).collect();
        let rows: Vec<(Uuid, Option<String>, Option<String>, bool)> = sqlx::query_as(
            "SELECT c.id,c.colour,d.colour,coalesce(d.hidden,false) FROM calendars c
                 LEFT JOIN calendar_display d ON d.household_id=c.household_id
                   AND d.calendar_id=c.id AND d.private_id=$3
                 WHERE c.household_id=$1 AND c.id=ANY($2)",
        )
        .bind(self.tx.household().uuid())
        .bind(places)
        .bind(self.own)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let displays = rows.into_iter().map(|(id, colour, own, hidden)| {
            let colour = match (colour, self.shared) {
                (Some(colour), _) => CalendarColour::named(&colour),
                (None, Some(shared)) if shared.id() == id => CalendarColour::Blue,
                (None, _) => CalendarColour::Teal,
            };
            let own = own.as_deref().map(CalendarColour::named);
            let display = Display {
                hidden,
                colour: own.unwrap_or(colour),
                calendar_colour: own.map(|_| colour),
            };
            (id, display)
        });
        Ok(displays.collect())
    }

    /// Keeps what this person chose for a calendar. `None` leaves it as it is, and
    /// `Some(None)` gives the calendar its own colour again. The choice hangs on their
    /// private calendar, which goes when they do.
    #[expect(
        clippy::option_option,
        reason = "null, a value and nothing at all mean three things"
    )]
    pub(crate) async fn choose(
        &mut self,
        place: Place,
        hidden: Option<bool>,
        colour: Option<Option<CalendarColour>>,
    ) -> Result<(), Problem> {
        let private = self
            .own
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let household = self.tx.household().uuid();
        sqlx::query(
            "INSERT INTO calendar_display AS d (household_id,private_id,calendar_id,hidden,colour)
             VALUES ($1,$2,$3,coalesce($4,false),$5)
             ON CONFLICT (household_id,private_id,calendar_id) DO UPDATE SET
               hidden=coalesce($4,d.hidden), colour=CASE WHEN $6 THEN $5 ELSE d.colour END",
        )
        .bind(household)
        .bind(private)
        .bind(place.id())
        .bind(hidden)
        .bind(colour.flatten().map(CalendarColour::name))
        .bind(colour.is_some())
        .execute(self.tx.conn())
        .await
        .map_err(database_error)?;
        // Without a row, a calendar is shown in its own colour.
        sqlx::query(
            "DELETE FROM calendar_display WHERE household_id=$1 AND private_id=$2
               AND calendar_id=$3 AND NOT hidden AND colour IS NULL",
        )
        .bind(household)
        .bind(private)
        .bind(place.id())
        .execute(self.tx.conn())
        .await
        .map_err(database_error)?;
        Ok(())
    }
}

/// Forgets the choices of people for calendars that they do not see any more, so that one
/// they get again appears as new. What they chose for their own calendars waits with those.
/// `calendar` is the only one to look at.
pub(crate) async fn forget_lost(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    calendar: Option<Uuid>,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    let rows: Vec<(Uuid, Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT p.account_id,d.private_id,c.id,c.added FROM calendar_display d
             JOIN calendars p ON p.household_id=d.household_id AND p.id=d.private_id
             JOIN calendars c ON c.household_id=d.household_id AND c.id=d.calendar_id
             WHERE d.household_id=$1 AND ($2::uuid IS NULL OR c.id=$2)
               AND p.account_id IS NOT NULL AND c.account_id IS DISTINCT FROM p.account_id",
    )
    .bind(household)
    .bind(calendar)
    .fetch_all(tx.conn())
    .await
    .map_err(database_error)?;
    let mut people = BTreeMap::<_, Vec<_>>::new();
    for (account, private, id, added) in rows {
        let kind = if added {
            CalendarKind::Added
        } else {
            CalendarKind::Shared
        };
        let place = Place::new(id, kind, false);
        people.entry((account, private)).or_default().push(place);
    }
    for ((account, private), places) in people {
        let account = AccountId::from_uuid(account).map_err(|e| Problem::internal(&e))?;
        let mut lost = Vec::new();
        for places in places.chunks(MAX_BATCH) {
            let objects: Vec<_> = places.iter().map(|place| place.object()).collect();
            let sees = ctx.authz()?.check_batch_as(tx, account, "view", &objects);
            let sees = places.iter().zip(sees.await?);
            lost.extend(sees.filter(|(_, sees)| !sees).map(|(place, _)| place.id()));
        }
        sqlx::query(
            "DELETE FROM calendar_display
             WHERE household_id=$1 AND private_id=$2 AND calendar_id=ANY($3)",
        )
        .bind(household)
        .bind(private)
        .bind(lost)
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

/// What a choice is for.
enum Target {
    Calendar(Place),
    /// The entry with the birthdays, and how many it counts.
    Birthdays(i64),
}

/// What someone sees changes nobody's access, so this does not hold access alone.
async fn open(ctx: &ModuleCtx, caller: &Principal) -> Result<Store, Problem> {
    let store = Store::open(ctx, caller, true).await?;
    // The answer names a calendar and counts its events.
    store.readable()?;
    Ok(store)
}

/// Opens the calendars of the caller and finds the one that a request means.
async fn find(
    ctx: &ModuleCtx,
    caller: &Principal,
    calendar: Named<'_>,
) -> Result<(Store, Target), Problem> {
    let mut store = open(ctx, caller).await?;
    let refused = match calendar.find(&store) {
        Ok(place) => return Ok((store, Target::Calendar(place))),
        Err(refused) => refused,
    };
    let entry = store.birthdays().await?;
    if !entry.is_some_and(|entry| calendar.is(entry)) {
        return Err(refused);
    }
    // Contacts begins its own transaction, so that this one ends first.
    store.commit().await?;
    let events = birthdays::count(ctx, caller).await?.ok_or(refused)?;
    Ok((open(ctx, caller).await?, Target::Birthdays(events)))
}

async fn change(
    ctx: &ModuleCtx,
    store: &mut Store,
    target: Target,
    choice: &CalendarDisplay,
) -> Result<CalendarInfo, Problem> {
    if choice.hidden.is_none() && choice.colour.is_none() {
        return Err(invalid("", "Say whether it is hidden, or give a colour."));
    }
    let own = choice.colour.as_ref().map(|name| name.as_deref());
    let own = own.map(|name| name.map(colour).transpose()).transpose()?;
    match target {
        Target::Calendar(place) => {
            store.choose(place, choice.hidden, own).await?;
            describe(ctx, store, place).await
        }
        Target::Birthdays(events) => {
            let entry = store.choose_birthdays(choice.hidden, own).await?;
            Ok(CalendarInfo::birthdays(entry, events))
        }
    }
}

async fn update(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let (mut store, target) = find(&ctx, &p, Named::Path(id)).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let choice = input(serde_json::from_slice(&body))?;
        let response = answer(200, &change(&ctx, &mut store, target, &choice).await?)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let (mut store, target) = find(ctx, call.principal(), Named::Tool(&args)).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        if let Some(args) = args.as_object_mut() {
            args.remove("calendar");
        }
        let choice = input(serde_json::from_value(args))?;
        let value = json!(change(ctx, &mut store, target, &choice).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(crate) fn route() -> RouteSpec {
    let chosen = operation(
        "setCalendarDisplay",
        "CalendarInfo",
        "The calendar as the caller sees it now",
        false,
    )
    .description(Some(
        "Hides a calendar or gives it another colour, for the caller only. Nobody else learns of it",
    ))
    .parameter(calendar_id())
    .request_body(Some(json_body("CalendarDisplay")));
    let schema = [("CalendarDisplay", CalendarDisplay::schema())];
    RouteSpec::new(1, Method::PATCH, PATH, patch(update), chosen.build())
        .with_components(components(schema.into_iter().chain(schemas())))
        .with_meta(
            RouteMeta::rest(&Method::PATCH)
                .with_idempotency(IdempotencyMode::ReplayAuthorized)
                // The answer counts the events.
                .with_extra_scope("calendar:read"),
        )
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut colours: Vec<Value> = CalendarColour::ALL.map(|c| c.name().into()).to_vec();
    colours.push(Value::Null);
    ToolSpec::builder(
        "set_display",
        "Hide or show a calendar",
        "Hide a calendar on the person's screens, show it again, or give it a colour that only they see. It works for every calendar in calendar_list_calendars, changes nothing for others and deletes nothing. A connected phone still shows a hidden calendar, and calendar_list_occurrences still lists its events unless shown is true.",
    ).title_in("de", "Kalender ein- oder ausblenden")
    .input_schema(json!({"type":"object","properties":{
        "calendar":{"type":"string","description":"The ID of the calendar from calendar_list_calendars"},
        "hidden":{"type":"boolean","description":"True to hide it"},
        "colour":{"type":["string","null"],"enum":colours,"description":"Null for the calendar's own colour"}},
        "required":["calendar"],"additionalProperties":false}))
    .output_schema(inline("CalendarInfo", &schemas()))
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(false, false, true, false))
    .transactional_replay()
    .rest_counterpart("PATCH", PATH)
    .build()
}

/// Forgets choices when access ends. An expired share says nothing and waits for the job.
pub(crate) fn contribute(c: &mut Contributions, ctx: Arc<OnceLock<ModuleCtx>>) {
    const NAME: &str = "calendar.display";
    let lost = Arc::new(Lost(ctx));
    let types = [
        "dev.stube.core.share.updated",
        "dev.stube.core.share.deleted",
        "dev.stube.core.share.left",
        // Someone who becomes a guest.
        "dev.stube.core.membership.updated",
        "dev.stube.core.membership.removed",
    ];
    c.add(EventSubscriber::new(NAME, types, lost.clone()));
    c.add(JobKind::new(NAME, lost).lease(Duration::from_secs(300)));
    c.add(RecurringJob::new(NAME, NAME, "53 3 * * *").per_household());
}

struct Lost(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Lost {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            let object = event.data["object"].as_str();
            let object = object.and_then(|id| id.parse::<GlobalId>().ok());
            let calendar = match object {
                Some(id) if id.module() == "calendar" && id.type_name() == ADDED.name() => {
                    Some(id.uuid())
                }
                // A share of something else.
                Some(_) => return Ok(()),
                None => None,
            };
            let done = forget_lost(ctx, tx, calendar).await;
            done.map_err(|_| code("display"))
        })
    }
}

impl JobHandler for Lost {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let ctx = self.0.clone();
        Box::pin(async move {
            let done = async {
                let (ctx, scope) = (ctx.get()?, job.scope()?);
                let mut tx = ctx.begin(&scope).await.ok()?;
                forget_lost(ctx, &mut tx, None).await.ok()?;
                tx.commit().await.ok()
            };
            match done.await {
                Some(()) => JobOutcome::Done,
                None => JobOutcome::Retry {
                    after: None,
                    code: code("display"),
                },
            }
        })
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}
