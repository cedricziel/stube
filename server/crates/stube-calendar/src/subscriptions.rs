//! Subscribed calendars: the sealed feed address, the route that stores one and the
//! view of a subscription in the calendar lists.
//!
//! `ParityExemption` for POST subscriptions and PUT a calendar's address. No tool takes an
//! address: it is a secret, and an assistant that chooses one makes Stube send requests
//! there. The person enters it in the form of Calendar on the web or in Hub.
use crate::{
    Place, Store,
    api::{components, json_body, operation, parameter, respond},
    calendars::{CalendarInfo, CalendarKind},
    database_error,
    fields::invalid,
    manage::{self, answer, open, replayed},
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::{post, put},
};
use http::{HeaderValue, Method, header::RETRY_AFTER};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, Principal, PrincipalKind, Problem,
    RouteMeta, RouteSpec, StoredResponse,
    db::sqlx,
    http::HouseholdPrincipal,
    openapi::{
        PartialSchema as _,
        openapi::{RefOr, schema::Schema},
    },
    route::IdempotencyMode,
    sealer::SealError,
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
};
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

/// Sealing purpose of the feed address.
pub(crate) const ADDRESS_PURPOSE: &str = "stube/calendar/feed-address/v1";
/// Sealing purpose of the server that answered last.
pub(crate) const SERVER_PURPOSE: &str = "stube/calendar/feed-server/v1";
const PATH: &str = "/subscriptions";
const ADDRESS_PATH: &str = "/calendars/{id}/address";
const ADDRESS_DETAIL: &str = "Give the HTTPS address of a public calendar. It must not need a user name or password, and it must not be in the home network.";
const REQUESTS_PER_HOUR: i64 = 10;
const BODY_DETAIL: &str = "Send a JSON object with an address, a name and an optional colour.";
const NEW_ADDRESS_BODY_DETAIL: &str = "Send a JSON object with an address.";

/// The household and calendar that an address belongs to. A copy in another calendar
/// or another household does not open.
fn context(household: Uuid, calendar: Uuid) -> [u8; 32] {
    let mut context = [0; 32];
    context[..16].copy_from_slice(household.as_bytes());
    context[16..].copy_from_slice(calendar.as_bytes());
    context
}

/// Seals a feed address for its own calendar.
///
/// # Errors
/// [`Problem`] internal when the instance cannot seal.
pub(crate) fn seal_address(
    ctx: &ModuleCtx,
    household: Uuid,
    calendar: Uuid,
    address: &str,
) -> Result<Vec<u8>, Problem> {
    ctx.sealer()
        .seal(
            ADDRESS_PURPOSE,
            &context(household, calendar),
            address.as_bytes(),
        )
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// Opens the address sealed for this household and calendar.
///
/// # Errors
/// [`SealError`] when the value belongs elsewhere, was changed or cannot be opened.
pub(crate) fn open_address(
    ctx: &ModuleCtx,
    household: Uuid,
    calendar: Uuid,
    sealed: &[u8],
) -> Result<String, SealError> {
    let plain = ctx
        .sealer()
        .open(ADDRESS_PURPOSE, &context(household, calendar), sealed)?;
    String::from_utf8(plain).map_err(|_| SealError::Invalid)
}

/// Seals the name of a server that answered, for its own calendar.
///
/// # Errors
/// [`Problem`] internal when the instance cannot seal.
pub(crate) fn seal_server(
    ctx: &ModuleCtx,
    household: Uuid,
    calendar: Uuid,
    server: &str,
) -> Result<Vec<u8>, Problem> {
    ctx.sealer()
        .seal(
            SERVER_PURPOSE,
            &context(household, calendar),
            server.as_bytes(),
        )
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// The sealed name to keep for a complete answer from `host`: `None` when it came from the
/// server of `address`.
///
/// # Errors
/// [`Problem`] internal when the instance cannot seal.
pub(crate) fn answered_by(
    ctx: &ModuleCtx,
    household: Uuid,
    calendar: Uuid,
    address: &str,
    host: &str,
) -> Result<Option<Vec<u8>>, Problem> {
    if host_of(address).is_some_and(|server| server.eq_ignore_ascii_case(host)) {
        Ok(None)
    } else {
        seal_server(ctx, household, calendar, host).map(Some)
    }
}

/// Opens the sealed name of the last answering server.
///
/// # Errors
/// [`SealError`] when the value belongs elsewhere, was changed or cannot be opened.
pub(crate) fn open_server(
    ctx: &ModuleCtx,
    household: Uuid,
    calendar: Uuid,
    sealed: &[u8],
) -> Result<String, SealError> {
    let plain = ctx
        .sealer()
        .open(SERVER_PURPOSE, &context(household, calendar), sealed)?;
    String::from_utf8(plain).map_err(|_| SealError::Invalid)
}

/// Deletes the stored address, the server that answered and the problem, and ends a read
/// under way. The events stay; the calendar is stopped until an address is entered again.
///
/// # Errors
/// Propagates database failures.
pub(crate) async fn forget_address(
    tx: &mut stube_sdk::HouseholdTx,
    calendar: Uuid,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "UPDATE subscriptions
         SET address=NULL,attempt=NULL,answered_by=NULL,problem=NULL,skipped=0,withheld=0
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(calendar)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Ends a read under way, after the calendar row is already locked.
///
/// # Errors
/// Propagates database failures.
pub(crate) async fn end_read(
    tx: &mut stube_sdk::HouseholdTx,
    calendar: Uuid,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "UPDATE subscriptions SET attempt=NULL
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(calendar)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Says whether a calendar follows an address now. One that somebody took over has none
/// until they enter one.
///
/// # Errors
/// Propagates database failures.
pub(crate) async fn has_address(
    tx: &mut stube_sdk::HouseholdTx,
    calendar: Uuid,
) -> Result<bool, Problem> {
    let household = tx.household().uuid();
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM subscriptions
         WHERE household_id=$1 AND calendar_id=$2 AND address IS NOT NULL)",
    )
    .bind(household)
    .bind(calendar)
    .fetch_one(tx.conn())
    .await
    .map_err(database_error)
}

/// Clears the read under way and marks the address asked again for a restore.
///
/// # Errors
/// Propagates database failures.
pub(crate) async fn restore_read(
    tx: &mut stube_sdk::HouseholdTx,
    calendar: Uuid,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "UPDATE subscriptions SET attempt=NULL,asked_at=now()
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(calendar)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

fn host_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    url.host_str().map(str::to_owned)
}

/// Checks an address and returns it as `https:`. The answer never repeats the address.
fn readable_address(ctx: &ModuleCtx, raw: &str) -> Result<String, Problem> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().count() > 2048 {
        return Err(invalid("address", ADDRESS_DETAIL));
    }
    let normalized = if raw
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("webcal:"))
    {
        format!("https:{}", &raw[7..])
    } else {
        raw.to_owned()
    };
    let outbound = ctx
        .http_outbound()
        .map_err(|_| Problem::core(CoreProblem::Internal))?;
    outbound
        .check(&normalized)
        .map_err(|_| invalid("address", ADDRESS_DETAIL))?;
    if host_of(&normalized).is_none() {
        return Err(invalid("address", ADDRESS_DETAIL));
    }
    Ok(normalized)
}

/// A calendar to subscribe to. Only its owner sees it.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SubscriptionDraft {
    /// The HTTPS address of a public calendar, at most 2048 characters.
    address: String,
    /// 1 to 60 characters. Not Private or Household.
    name: String,
    /// One of the eight colours. The first that the person does not see yet when left out.
    #[serde(default)]
    colour: Option<String>,
}

/// A new address for a subscription. Only its owner sees it, and nobody sees it again.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct AddressDraft {
    /// The HTTPS address of a public calendar, at most 2048 characters.
    address: String,
}

/// How a subscription is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SubscriptionState {
    /// Nobody read the address yet.
    Waiting,
    /// The last read succeeded.
    Current,
    /// The last read failed, or the address cannot be opened.
    Failing,
    /// Nobody's address is in use.
    Stopped,
}

/// Why the last read failed, for the owner only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SubscriptionProblem {
    /// The address is refused.
    Address,
    /// The server could not be reached.
    Unreachable,
    /// The server answered with an error.
    Answer,
    /// The answer is not a calendar.
    NotCalendar,
    /// The answer is above the size limit.
    TooLarge,
    /// An event has no usable UID.
    NoUid,
    /// A private mark could not be assigned to one event.
    Private,
    /// The calendar is empty.
    Empty,
    /// The calendar cannot be read fully.
    Damaged,
    /// Stube could not read this calendar for some time. It tries again every hour.
    Delayed,
    /// The address cannot be opened.
    Sealed,
}

impl SubscriptionProblem {
    const ALL: [(Self, &'static str); 11] = [
        (Self::Address, "address"),
        (Self::Unreachable, "unreachable"),
        (Self::Answer, "answer"),
        (Self::NotCalendar, "not_calendar"),
        (Self::TooLarge, "too_large"),
        (Self::NoUid, "no_uid"),
        (Self::Private, "private"),
        (Self::Empty, "empty"),
        (Self::Damaged, "damaged"),
        (Self::Delayed, "delayed"),
        (Self::Sealed, "sealed"),
    ];

    pub(crate) fn as_str(self) -> &'static str {
        Self::ALL
            .into_iter()
            .find_map(|(problem, text)| (problem == self).then_some(text))
            .unwrap_or("")
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find_map(|(problem, name)| (name == text).then_some(problem))
    }
}

/// What the calendar lists say about a subscription.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct SubscriptionInfo {
    state: SubscriptionState,
    /// The last success, RFC 3339, or null.
    #[schema(required)]
    refreshed_at: Option<String>,
    /// The host of the address, ASCII, for the owner only.
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    /// The host that answered last when it is another one, for the owner only.
    #[serde(skip_serializing_if = "Option::is_none")]
    answered_by: Option<String>,
    /// Why the last read failed, for the owner only.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<SubscriptionProblem>,
    /// Events that could not be read, for the owner only.
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<i64>,
    /// Private events that are not stored, for the owner only.
    #[serde(rename = "private", skip_serializing_if = "Option::is_none")]
    withheld: Option<i64>,
}

impl SubscriptionInfo {
    /// A change answer names no server; only the lists do.
    pub(crate) fn without_hosts(mut self) -> Self {
        self.server = None;
        self.answered_by = None;
        self
    }
}

#[derive(sqlx::FromRow)]
struct Stored {
    address: Option<Vec<u8>>,
    answered_by: Option<Vec<u8>>,
    account_id: Option<Uuid>,
    asked_at: OffsetDateTime,
    refreshed_at: Option<OffsetDateTime>,
    problem: Option<String>,
    skipped: i64,
    withheld: i64,
}

/// The subscription of a calendar, when it is one.
pub(crate) async fn info(
    ctx: &ModuleCtx,
    store: &mut Store,
    place: Place,
) -> Result<Option<SubscriptionInfo>, Problem> {
    if place.kind() != CalendarKind::Added || !place.is_subscribed() {
        return Ok(None);
    }
    let household = store.tx.household().uuid();
    let row: Option<Stored> = sqlx::query_as(
        "SELECT s.address,s.answered_by,c.account_id,s.asked_at,s.refreshed_at,s.problem,
                s.skipped::bigint AS skipped,s.withheld::bigint AS withheld
         FROM subscriptions s
         JOIN calendars c ON c.household_id=s.household_id AND c.id=s.calendar_id
         WHERE s.household_id=$1 AND s.calendar_id=$2",
    )
    .bind(household)
    .bind(place.id())
    .fetch_optional(store.tx.conn())
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let owner = store.owns(place);
    let owner_may_read = match row
        .account_id
        .and_then(|id| stube_sdk::AccountId::from_uuid(id).ok())
    {
        Some(account) => {
            let held = ctx
                .authz()?
                .check_batch_as(&mut store.tx, account, "view", &[place.object()])
                .await?;
            held == [true]
        }
        None => false,
    };
    let address_open = row
        .address
        .as_deref()
        .map(|sealed| open_address(ctx, household, place.id(), sealed));
    let mut problem = if owner_may_read {
        row.problem.as_deref().and_then(SubscriptionProblem::parse)
    } else {
        None
    };
    if owner_may_read && address_open.as_ref().is_some_and(Result::is_err) {
        problem = Some(SubscriptionProblem::Sealed);
    }
    // A read that keeps failing inside Stube stores no problem. Derive it while reading,
    // because with a full disk nothing can be written.
    let latest = row
        .refreshed_at
        .map_or(row.asked_at, |refreshed| refreshed.max(row.asked_at));
    if owner_may_read
        && row.address.is_some()
        && problem.is_none()
        && latest < OffsetDateTime::now_utc() - stube_sdk::time::Duration::hours(3)
    {
        problem = Some(SubscriptionProblem::Delayed);
    }
    let server = if owner {
        address_open
            .as_ref()
            .and_then(|opened| opened.as_deref().ok())
            .and_then(host_of)
    } else {
        None
    };
    let answered_by = if owner && server.is_some() {
        row.answered_by
            .as_deref()
            .and_then(|sealed| open_server(ctx, household, place.id(), sealed).ok())
            .filter(|answered| Some(answered) != server.as_ref())
    } else {
        None
    };
    let state = if row.address.is_none() || !owner_may_read {
        SubscriptionState::Stopped
    } else if problem.is_some() {
        SubscriptionState::Failing
    } else if row.refreshed_at.is_none() {
        SubscriptionState::Waiting
    } else {
        SubscriptionState::Current
    };
    let refreshed_at = row
        .refreshed_at
        .map(|time| time.format(&Rfc3339))
        .transpose()
        .map_err(|error| Problem::internal(&error))?;
    Ok(Some(SubscriptionInfo {
        state,
        refreshed_at,
        problem: owner.then_some(problem).flatten(),
        server,
        answered_by,
        skipped: owner.then_some(row.skipped),
        withheld: owner.then_some(row.withheld),
    }))
}

pub(crate) fn schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    vec![
        ("SubscriptionInfo", SubscriptionInfo::schema()),
        ("SubscriptionState", SubscriptionState::schema()),
        ("SubscriptionProblem", SubscriptionProblem::schema()),
    ]
}

/// Reads a body with one fixed answer that repeats no field or value.
fn read_body<T: DeserializeOwned>(body: &[u8], detail: &str) -> Result<T, Problem> {
    serde_json::from_slice(body).map_err(|_| Problem::validation([FieldError::new("", detail)]))
}

/// Reads a subscription body with one fixed answer that repeats no field or value.
fn read_draft(body: &[u8]) -> Result<SubscriptionDraft, Problem> {
    read_body(body, BODY_DETAIL)
}

async fn create(
    ctx: &ModuleCtx,
    principal: &Principal,
    store: &mut Store,
    draft: &SubscriptionDraft,
) -> Result<CalendarInfo, Problem> {
    let address = readable_address(ctx, &draft.address)?;
    let new = manage::check_new(store, &draft.name, draft.colour.as_deref()).await?;
    charge_request(store).await?;
    let row = manage::create_row(ctx, principal, store, new).await?;
    let household = store.tx.household().uuid();
    let sealed = seal_address(ctx, household, row.id, &address)?;
    sqlx::query("INSERT INTO subscriptions(household_id,calendar_id,address) VALUES ($1,$2,$3)")
        .bind(household)
        .bind(row.id)
        .bind(sealed)
        .execute(store.tx.conn())
        .await
        .map_err(database_error)?;
    let id = row.id;
    let edits = row.edits;
    crate::feed::ask(ctx, &mut store.tx, id).await?;
    store.added.push(row);
    store.subscribed.insert(id);
    let place = Place::subscribed(id, CalendarKind::Added, edits);
    manage::describe(ctx, store, place).await
}

/// Only the signed-in web session of a person, on the web or in Hub, enters an address.
pub(crate) fn only_web_session(principal: &Principal) -> Result<(), Problem> {
    let web = principal.kind() == PrincipalKind::User
        && principal
            .client_id()
            .is_some_and(|client| client.as_str() == "stube-web");
    if web {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden).not_replayable())
    }
}

async fn add(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    only_web_session(&p)?;
    let mut store = open(&ctx, &p).await?;
    store.shared()?;
    let stored = if let Some(Extension(stored)) = replay {
        replayed(&store, stored)?
    } else {
        let draft: SubscriptionDraft = read_draft(&body)?;
        let response = answer(201, &create(&ctx, &p, &mut store, &draft).await?)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

/// Counts one request that makes Stube read a feed, for the person in this household.
/// Called after access and input are checked and before the caller changes or queues
/// anything. The transaction already holds the household lock.
///
/// # Errors
/// [`Problem::core`] `rate-limited` with `Retry-After` when the person made 10 requests in
/// the last 60 minutes.
pub(crate) async fn charge_request(store: &mut Store) -> Result<(), Problem> {
    let household = store.tx.household().uuid();
    let private = store
        .own
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    sqlx::query(
        "DELETE FROM subscription_requests
         WHERE household_id=$1 AND private_id=$2
           AND asked_at <= clock_timestamp() - interval '60 minutes'",
    )
    .bind(household)
    .bind(private)
    .execute(store.tx.conn())
    .await
    .map_err(database_error)?;
    let (count, oldest): (i64, Option<OffsetDateTime>) = sqlx::query_as(
        "SELECT count(*)::bigint,min(asked_at) FROM subscription_requests
         WHERE household_id=$1 AND private_id=$2",
    )
    .bind(household)
    .bind(private)
    .fetch_one(store.tx.conn())
    .await
    .map_err(database_error)?;
    if count >= REQUESTS_PER_HOUR {
        let oldest = oldest.ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        let wait: i64 = sqlx::query_scalar(
            "SELECT ceil(extract(epoch from ($1::timestamptz + interval '60 minutes'
                                            - clock_timestamp())))::bigint",
        )
        .bind(oldest)
        .fetch_one(store.tx.conn())
        .await
        .map_err(database_error)?;
        let seconds = wait.max(1);
        let retry = HeaderValue::from_str(&seconds.to_string())
            .map_err(|error| Problem::internal(&error))?;
        return Err(Problem::core(CoreProblem::RateLimited)
            .with_detail(format!(
                "Stube already asked for {REQUESTS_PER_HOUR} calendar reads for this person in the last hour. Try again in {seconds} seconds."
            ))
            .with_header(RETRY_AFTER, retry)
            .not_replayable());
    }
    sqlx::query(
        "INSERT INTO subscription_requests(household_id,id,private_id,asked_at)
         VALUES ($1,$2,$3,clock_timestamp())",
    )
    .bind(household)
    .bind(Uuid::now_v7())
    .bind(private)
    .execute(store.tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Replaces the address after the calendar row is locked, and asks for a read.
async fn change_address(
    ctx: &ModuleCtx,
    store: &mut Store,
    place: Place,
    address: &str,
) -> Result<CalendarInfo, Problem> {
    let household = store.tx.household().uuid();
    let locked: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM calendars WHERE household_id=$1 AND id=$2 FOR UPDATE")
            .bind(household)
            .bind(place.id())
            .fetch_optional(store.tx.conn())
            .await
            .map_err(database_error)?;
    if locked.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let sealed = seal_address(ctx, household, place.id(), address)?;
    let changed = sqlx::query(
        "UPDATE subscriptions
         SET address=$3,asked_at=now(),attempt=NULL,problem=NULL,answered_by=NULL
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(place.id())
    .bind(sealed)
    .execute(store.tx.conn())
    .await
    .map_err(database_error)?;
    if changed.rows_affected() == 0 {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    crate::feed::ask(ctx, &mut store.tx, place.id()).await?;
    manage::describe(ctx, store, place).await
}

async fn set_address(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    only_web_session(&p)?;
    let mut store = open(&ctx, &p).await?;
    store.shared()?;
    let stored = if let Some(Extension(stored)) = replay {
        replayed(&store, stored)?
    } else {
        let place = store.numbered(id)?;
        if !place.is_subscribed() {
            return Err(invalid("", "This calendar does not follow an address."));
        }
        if !store.owns(place) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let draft: AddressDraft = read_body(&body, NEW_ADDRESS_BODY_DETAIL)?;
        let address = readable_address(&ctx, &draft.address)?;
        charge_request(&mut store).await?;
        let response = answer(
            200,
            &change_address(&ctx, &mut store, place, &address).await?,
        )?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

fn address_route() -> RouteSpec {
    let mut id = parameter(
        "id",
        stube_sdk::openapi::openapi::path::ParameterIn::Path,
        stube_sdk::openapi::openapi::Required::True,
    );
    id.description = Some("The calendar's UUIDv7, the last part of its global ID".into());
    let changed = operation(
        "setCalendarAddress",
        "CalendarInfo",
        "The calendar after the new address",
        false,
    )
    .description(Some(
        "Replaces the address of a subscribed calendar and asks Stube to read it. The address is sealed and never returned. Only its owner can, in the form of Calendar on the web or in Hub",
    ))
    .parameter(id)
    .request_body(Some(json_body("AddressDraft")));
    RouteSpec::new(
        1,
        Method::PUT,
        ADDRESS_PATH,
        put(set_address),
        changed.build(),
    )
    .with_components(components(
        [("AddressDraft", AddressDraft::schema())]
            .into_iter()
            .chain(crate::calendars::schemas()),
    ))
    .with_meta(
        RouteMeta::rest(&Method::PUT)
            .with_idempotency(IdempotencyMode::ReplayAuthorized)
            .with_extra_scope("calendar:read"),
    )
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let mut created = operation(
        "createSubscription",
        "CalendarInfo",
        "The new subscribed calendar, which only the caller sees",
        false,
    )
    .description(Some("Subscribes to a calendar at an HTTPS address. The address is sealed and never returned. Each person can add 20 calendars"))
    .request_body(Some(json_body("SubscriptionDraft")))
    .build();
    if let Some(answer) = created.responses.responses.remove("200") {
        created.responses.responses.insert("201".into(), answer);
    }
    let with = |name, schema| {
        components(
            [(name, schema)]
                .into_iter()
                .chain(crate::calendars::schemas()),
        )
    };
    [
        RouteSpec::new(1, Method::POST, PATH, post(add), created)
            .with_components(with("SubscriptionDraft", SubscriptionDraft::schema()))
            .with_meta(
                RouteMeta::rest(&Method::POST)
                    .with_idempotency(IdempotencyMode::ReplayAuthorized)
                    .with_extra_scope("calendar:read"),
            ),
        address_route(),
    ]
}
