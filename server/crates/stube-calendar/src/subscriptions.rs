//! Subscribed calendars: the sealed feed address and the view of a subscription in the
//! calendar lists.
use crate::{Place, Store, calendars::CalendarKind, database_error};
use serde::Serialize;
use stube_sdk::{
    CoreProblem, ModuleCtx, Problem,
    db::sqlx,
    openapi::{
        PartialSchema as _,
        openapi::{RefOr, schema::Schema},
    },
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
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "used by the subscription route in the next commit"
    )
)]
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

fn host_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    url.host_str().map(str::to_owned)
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
    /// The address cannot be opened.
    Sealed,
}

impl SubscriptionProblem {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "address" => Self::Address,
            "unreachable" => Self::Unreachable,
            "answer" => Self::Answer,
            "not_calendar" => Self::NotCalendar,
            "too_large" => Self::TooLarge,
            "no_uid" => Self::NoUid,
            "private" => Self::Private,
            "empty" => Self::Empty,
            "sealed" => Self::Sealed,
            _ => return None,
        })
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

#[derive(sqlx::FromRow)]
struct Stored {
    address: Option<Vec<u8>>,
    answered_by: Option<Vec<u8>>,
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
    if place.kind() != CalendarKind::Added {
        return Ok(None);
    }
    let household = store.tx.household().uuid();
    let row: Option<Stored> = sqlx::query_as(
        "SELECT address,answered_by,refreshed_at,problem,
                skipped::bigint AS skipped,withheld::bigint AS withheld
         FROM subscriptions WHERE household_id=$1 AND calendar_id=$2",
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
    let mut problem = row.problem.as_deref().and_then(SubscriptionProblem::parse);
    let address_open = row
        .address
        .as_deref()
        .map(|sealed| open_address(ctx, household, place.id(), sealed));
    if address_open.as_ref().is_some_and(Result::is_err) {
        problem = Some(SubscriptionProblem::Sealed);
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
    let state = if row.address.is_none() {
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
