//! The calendars that a person can read.
use crate::{
    Store,
    api::parameter,
    birthdays::{self, Entry},
    database_error,
    fields::invalid,
    subscriptions::{self, SubscriptionInfo},
};
use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, GlobalId, ModuleCtx, Principal, Problem, RouteSpec,
    authz::ObjectRef,
    collections::{
        Collections,
        added::{Added, Row},
    },
    db::sqlx,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            RefOr, Required,
            path::ParameterIn,
            schema::{ObjectBuilder, Schema, Type},
        },
    },
    time::format_description::well_known::Rfc3339,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars";
const DELETED: &str = "True for only the calendars that the caller deleted in the last 30 days";

/// The shared calendar and one private one for each member. The view leaves out the others.
pub(crate) const COLLECTIONS: Collections =
    Collections::new("calendar", "calendar", "default_calendars");
/// The calendars that people add.
pub(crate) const ADDED: Added = Added::new("calendar", "added", "calendars");

/// A calendar that the caller may use. [`Store::open`] checked it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    id: Uuid,
    kind: CalendarKind,
    edits: bool,
    subscribed: bool,
}

impl Place {
    pub(crate) const fn new(id: Uuid, kind: CalendarKind, edits: bool) -> Self {
        Self {
            id,
            kind,
            edits,
            subscribed: false,
        }
    }

    /// A subscribed calendar, which nobody can write to.
    pub(crate) const fn subscribed(id: Uuid, kind: CalendarKind, edits: bool) -> Self {
        Self {
            id,
            kind,
            edits,
            subscribed: true,
        }
    }

    /// Whether the caller can change what is in it, with this token.
    pub(crate) const fn edits(self) -> bool {
        self.edits && !self.subscribed
    }

    /// Refuses who can only see it.
    pub(crate) fn editable(self) -> Result<Self, Problem> {
        if self.edits() {
            Ok(self)
        } else {
            Err(Problem::core(CoreProblem::Forbidden))
        }
    }

    pub(crate) const fn is_subscribed(self) -> bool {
        self.subscribed
    }

    pub(crate) const fn id(self) -> Uuid {
        self.id
    }

    pub(crate) const fn kind(self) -> CalendarKind {
        self.kind
    }

    /// How `events.calendar_id` names it. An event of the shared calendar names none, so a
    /// query that forgets the other calendars finds too little and never too much.
    pub(crate) fn column(self) -> Option<Uuid> {
        (self.kind != CalendarKind::Shared).then_some(self.id)
    }

    pub(crate) fn object(self) -> ObjectRef {
        match self.kind {
            CalendarKind::Added => ADDED.object(self.id),
            _ => ObjectRef::new("calendar/calendar", self.id),
        }
    }

    pub(crate) fn global(self) -> String {
        format!("stube:calendar:{}:{}", self.type_name(), self.id)
    }

    pub(crate) fn global_id(self) -> Result<GlobalId, Problem> {
        GlobalId::from_parts("calendar", self.type_name(), self.id)
            .map_err(|error| Problem::internal(&error))
    }

    fn type_name(self) -> &'static str {
        match self.kind {
            CalendarKind::Added => ADDED.name(),
            _ => "calendar",
        }
    }
}

/// Who a calendar is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarKind {
    /// Every member of the household except guests reads and changes it.
    Shared,
    /// Only the person whose calendar it is reads and changes it.
    Private,
    /// A person added it. `seen_by` says who sees it.
    Added,
}

/// Who sees a calendar now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarSeenBy {
    /// Only the caller.
    You,
    /// Everyone in the household except guests, also who joins later.
    Household,
    /// The caller and other people that its owner chose.
    People,
}

/// Who sees a calendar, and with `People` the others.
type Seen = (CalendarSeenBy, Vec<Uuid>);

/// The colour of a calendar, by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarColour {
    Teal,
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Green,
    Grey,
}

impl CalendarColour {
    pub(crate) const ALL: [Self; 8] = [
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Grey,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Green => "green",
            Self::Grey => "grey",
        }
    }

    /// The mark of this colour on a light screen, as in `design/tokens`.
    pub(crate) const fn edge(self) -> u32 {
        match self {
            Self::Teal => 0x1b_6b62,
            Self::Blue => 0x37_67b5,
            Self::Purple => 0x7a_4fa3,
            Self::Pink => 0xa8_3f73,
            Self::Red => 0xb0_361c,
            Self::Orange => 0x9c_5800,
            Self::Green => 0x3f_7029,
            Self::Grey => 0x5e_564c,
        }
    }

    /// The colour with this name. Grey for one that this version does not know.
    pub(crate) fn named(name: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|colour| colour.name() == name)
            .unwrap_or(Self::Grey)
    }
}

/// A calendar that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct CalendarInfo {
    /// The calendar's global ID, to name it when creating an event.
    pub(crate) id: String,
    kind: CalendarKind,
    name: String,
    /// The one that the caller chose for themselves, else the calendar's.
    colour: CalendarColour,
    /// The calendar's own colour, only when the caller chose one for themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    calendar_colour: Option<CalendarColour>,
    /// Whether the caller hides it on their screens. Nobody else sees that.
    hidden: bool,
    /// How many events are in it. A series counts once. For birthdays, those in the next 12
    /// months.
    pub(crate) events: i64,
    /// Whether the caller can change its events, with the scopes that they have here.
    can_change: bool,
    pub(crate) seen_by: CalendarSeenBy,
    /// Only for one that a person added: the account whose it is. Missing once that is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    /// Only for one without an owner, and only when true: the caller can become its owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    can_take_over: Option<bool>,
    /// The other accounts that see it. Only when `seen_by` is `people`, and only for a caller
    /// who can change it or owns a subscription, because they choose who sees it.
    #[serde(skip_serializing_if = "Option::is_none")]
    people: Option<Vec<String>>,
    /// Only for a deleted calendar: until when it can be restored (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    restorable_until: Option<String>,
    /// Only when true: this entry shows the birthdays of the contacts that the caller sees. It
    /// takes no events, and a birthday changes in its contact.
    #[serde(skip_serializing_if = "Option::is_none")]
    birthdays: Option<bool>,
    /// Only for a subscribed calendar: its state, and for its owner the servers and reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) subscription: Option<SubscriptionInfo>,
}

impl CalendarInfo {
    /// The entry "Birthdays" with this many in it. Its `kind` is one that clients know: they can
    /// hold on to an older list of kinds and would refuse the whole answer for a new one.
    pub(crate) fn birthdays(entry: Entry, events: i64) -> Self {
        Self {
            id: entry.global(),
            kind: CalendarKind::Private,
            name: "Birthdays".to_owned(),
            colour: entry.display.colour,
            calendar_colour: entry.display.calendar_colour,
            hidden: entry.display.hidden,
            events,
            can_change: false,
            seen_by: CalendarSeenBy::You,
            owner: None,
            can_take_over: None,
            people: None,
            restorable_until: None,
            birthdays: Some(true),
            subscription: None,
        }
    }
}

/// The calendars that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarCollections {
    items: Vec<CalendarInfo>,
}

/// A name as a question may show it. The host cuts a long question, and what comes after the
/// name counts more than its end.
pub(crate) fn short(name: &str) -> String {
    const MAX: usize = 30;
    let mut text: String = name.chars().take(MAX).collect();
    if text.len() < name.len() {
        text.push('…');
    }
    text
}

fn person(account: Uuid) -> String {
    format!("stube:core:account:{account}")
}

impl Store {
    pub(crate) fn places(&self) -> impl Iterator<Item = Place> {
        let added = self.added.iter();
        self.shared
            .into_iter()
            .chain(self.private)
            .chain(added.map(|row| {
                if self.subscribed.contains(&row.id) {
                    Place::subscribed(row.id, CalendarKind::Added, row.edits)
                } else {
                    Place::new(row.id, CalendarKind::Added, row.edits)
                }
            }))
    }

    /// The calendar with this global ID. An unknown one and somebody else's get the same
    /// answer.
    pub(crate) fn named(&self, calendar: &str) -> Result<Place, Problem> {
        self.found(|place| place.global() == calendar)
    }

    /// The calendar with this ID in a path.
    pub(crate) fn numbered(&self, id: Uuid) -> Result<Place, Problem> {
        self.found(|place| place.id == id)
    }

    /// The calendar that a row of `events` names.
    pub(crate) fn place(&self, calendar: Option<Uuid>) -> Result<Place, Problem> {
        self.found(|place| place.column() == calendar)
    }

    fn found(&self, is: impl Fn(&Place) -> bool) -> Result<Place, Problem> {
        self.places()
            .find(is)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// Who sees a calendar now.
    pub(crate) async fn seen_by(&mut self, ctx: &ModuleCtx, place: Place) -> Result<Seen, Problem> {
        let deleted = self.row(place).is_some_and(|row| row.deleted_at.is_some());
        match place.kind {
            CalendarKind::Shared => return Ok((CalendarSeenBy::Household, Vec::new())),
            CalendarKind::Private => return Ok((CalendarSeenBy::You, Vec::new())),
            // Nobody finds a deleted one but who can bring it back.
            CalendarKind::Added if deleted => return Ok((CalendarSeenBy::You, Vec::new())),
            CalendarKind::Added => {}
        }
        let mut audience = ADDED.audience(ctx, &mut self.tx, place.id).await?;
        if audience.household {
            return Ok((CalendarSeenBy::Household, Vec::new()));
        }
        audience.accounts.retain(|id| *id != self.caller);
        audience.accounts.sort_unstable();
        Ok(match audience.accounts {
            others if others.is_empty() => (CalendarSeenBy::You, others),
            others => (CalendarSeenBy::People, others),
        })
    }

    /// The calendars as a query over `events` names them: the IDs, and whether the shared one
    /// is among them.
    pub(crate) fn columns(&self) -> (Vec<Uuid>, bool) {
        let ids = self.places().filter_map(Place::column).collect();
        (ids, self.shared.is_some())
    }

    fn row(&self, place: Place) -> Option<&Row> {
        self.added.iter().find(|row| row.id == place.id)
    }

    /// Whether the caller is the owner of an added calendar.
    pub(crate) fn owns(&self, place: Place) -> bool {
        self.row(place)
            .is_some_and(|row| row.owner == Some(self.caller))
    }

    /// Whether the caller learns who else sees it. A subscription's owner chooses them too,
    /// although its events stay read-only.
    fn sees_people(&self, place: Place) -> bool {
        place.edits() || (place.is_subscribed() && self.owns(place))
    }

    /// Its name on every surface.
    pub(crate) fn name(&self, place: Place) -> &str {
        match place.kind {
            CalendarKind::Shared => "Household",
            CalendarKind::Private => "Private",
            CalendarKind::Added => self.row(place).map_or("", |row| &row.name),
        }
    }

    /// The first colour that none of the caller's calendars has.
    pub(crate) async fn free_colour(&mut self) -> Result<CalendarColour, Problem> {
        let mut used: Vec<_> = self.displays().await?.into_values().collect();
        used.extend(self.birthdays().await?.map(|entry| entry.display));
        let mut all = CalendarColour::ALL.into_iter();
        let free = all.find(|colour| used.iter().all(|used| used.colour != *colour));
        Ok(free.unwrap_or(CalendarColour::Teal))
    }

    /// The same request with only the calendars that the caller deleted and can restore.
    pub(crate) async fn deleted(
        mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
    ) -> Result<Self, Problem> {
        self.added = ADDED.deleted(ctx, &mut self.tx, principal).await?;
        (self.shared, self.private) = (None, None);
        Ok(self)
    }

    /// Its name, and who sees what is in it. A name that somebody chose comes last, so that it
    /// cannot say something else about who sees it.
    pub(crate) async fn words(&mut self, ctx: &ModuleCtx, place: Place) -> Result<String, Problem> {
        let (seen_by, others) = self.seen_by(ctx, place).await?;
        let sees_people = self.sees_people(place);
        let seen = match (seen_by, others.len()) {
            (CalendarSeenBy::You, _) => "seen only by you".to_owned(),
            (CalendarSeenBy::Household, _) => "seen by all but guests".to_owned(),
            // As in the list, only who can change it or owns it learns how many there are.
            (CalendarSeenBy::People, _) if !sees_people => "seen by other people too".to_owned(),
            (CalendarSeenBy::People, 1) => "seen by you and 1 other person".to_owned(),
            (CalendarSeenBy::People, n) => format!("seen by you and {n} other people"),
        };
        Ok(match place.kind {
            CalendarKind::Shared => format!("Household, {seen}"),
            CalendarKind::Private => format!("Private, {seen}"),
            CalendarKind::Added => {
                format!("Added calendar, {seen} ({})", short(self.name(place)))
            }
        })
    }

    /// The calendars as the list shows them, with the owner's server names.
    pub(crate) async fn described(
        &mut self,
        ctx: &ModuleCtx,
        places: &[Place],
    ) -> Result<Vec<CalendarInfo>, Problem> {
        self.describe(ctx, places, true).await
    }

    /// The calendars as a change answers with them, without server names.
    pub(crate) async fn changed(
        &mut self,
        ctx: &ModuleCtx,
        places: &[Place],
    ) -> Result<Vec<CalendarInfo>, Problem> {
        self.describe(ctx, places, false).await
    }

    async fn describe(
        &mut self,
        ctx: &ModuleCtx,
        places: &[Place],
        hosts: bool,
    ) -> Result<Vec<CalendarInfo>, Problem> {
        let (ids, shared) = self.columns();
        let counts: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
            "SELECT calendar_id,count(*) FROM events
             WHERE household_id=$1 AND (calendar_id = ANY($2) OR ($3 AND calendar_id IS NULL))
             GROUP BY calendar_id",
        )
        .bind(self.tx.household().uuid())
        .bind(ids)
        .bind(shared)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let displays = self.displays().await?;
        let mut described = Vec::with_capacity(places.len());
        for &place in places {
            let (seen_by, others) = self.seen_by(ctx, place).await?;
            let display = displays.get(&place.id);
            let named = self.sees_people(place) && seen_by == CalendarSeenBy::People;
            let count = counts.iter().find(|(id, _)| *id == place.column());
            let until = self.row(place).and_then(Row::kept_until);
            let until = until.map(|until| until.format(&Rfc3339)).transpose();
            let subscription = subscriptions::info(ctx, self, place)
                .await?
                .map(|info| if hosts { info } else { info.without_hosts() });
            let abandoned = self.row(place).is_some_and(|row| row.owner.is_none());
            let takes = abandoned && {
                let refusal = ADDED.take_over_refusal(ctx, &mut self.tx, place.id, self.caller);
                refusal.await?.is_none()
            };
            described.push(CalendarInfo {
                id: place.global(),
                kind: place.kind,
                name: self.name(place).to_owned(),
                colour: display.map_or(CalendarColour::Grey, |display| display.colour),
                calendar_colour: display.and_then(|display| display.calendar_colour),
                hidden: display.is_some_and(|display| display.hidden),
                events: count.map_or(0, |(_, count)| *count),
                can_change: place.edits(),
                seen_by,
                owner: self.row(place).and_then(|row| row.owner).map(person),
                can_take_over: takes.then_some(true),
                people: named.then(|| others.into_iter().map(person).collect()),
                restorable_until: until.map_err(|error| Problem::internal(&error))?,
                birthdays: None,
                subscription,
            });
        }
        Ok(described)
    }

    /// Asks again what the caller may do with a calendar now. The role in a principal is from
    /// the start of the request, which can be minutes ago when a file travels. The answer to
    /// someone who has lost the calendar is the one for an unknown calendar, and who can still
    /// see it learns that they may not do that.
    pub(crate) async fn still(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
        place: Place,
        permission: &str,
    ) -> Result<(), Problem> {
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let (authz, object) = (ctx.authz()?, [place.object()]);
        let mut held = async |permission| {
            let held = authz.check_batch_as(&mut self.tx, account, permission, &object);
            Ok::<_, Problem>(held.await? == [true])
        };
        if held(permission).await? {
            return Ok(());
        }
        let sees = held("view").await?;
        Err(Problem::core(if sees {
            CoreProblem::Forbidden
        } else {
            CoreProblem::NotFound
        }))
    }
}

/// Which calendars to list.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    #[serde(default)]
    deleted: bool,
}

async fn collections(
    ctx: &ModuleCtx,
    principal: &Principal,
    which: Result<Which, String>,
) -> Result<CalendarCollections, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    // Access comes before the question.
    let mut entry = None;
    if which.map_err(|error| invalid("", &error))?.deleted {
        store = store.deleted(ctx, principal).await?;
    } else {
        entry = store.birthdays().await?;
    }
    let places: Vec<_> = store.places().collect();
    let mut items = store.described(ctx, &places).await?;
    store.commit().await?;
    if let Some(entry) = entry
        && let Some(events) = birthdays::count(ctx, principal).await?
    {
        items.push(CalendarInfo::birthdays(entry, events));
    }
    Ok(CalendarCollections { items })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    which: Result<Query<Which>, QueryRejection>,
) -> Result<Json<CalendarCollections>, Problem> {
    let which = which.map(|Query(which)| which);
    let which = which.map_err(|error| error.to_string());
    collections(&ctx, &p, which).await.map(Json)
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: Value,
) -> Result<Value, Problem> {
    let which = serde_json::from_value(args).map_err(|error| error.to_string());
    Ok(json!(collections(ctx, principal, which).await?))
}

pub(super) fn route() -> RouteSpec {
    let operation = crate::api::operation(
        "listCalendars",
        "CalendarCollections",
        "The calendars that the caller can read",
        false,
    );
    let mut deleted = parameter("deleted", ParameterIn::Query, Required::False);
    deleted.description = Some(DELETED.into());
    deleted.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::Boolean).build()).into());
    let operation = operation.parameter(deleted);
    RouteSpec::new(1, Method::GET, PATH, get(list), operation.build()).with_components(
        crate::api::components(
            [("CalendarCollections", CalendarCollections::schema())]
                .into_iter()
                .chain(schemas()),
        ),
    )
}

/// What a calendar in an answer needs, by name.
pub(crate) fn schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    vec![
        ("CalendarInfo", CalendarInfo::schema()),
        ("CalendarKind", CalendarKind::schema()),
        ("CalendarColour", CalendarColour::schema()),
        ("CalendarSeenBy", CalendarSeenBy::schema()),
    ]
    .into_iter()
    .chain(subscriptions::schemas())
    .collect()
}

pub(super) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut schemas = schemas();
    schemas.push(("CalendarCollections", CalendarCollections::schema()));
    ToolSpec::builder(
        "list_calendars",
        "List calendars",
        "List the calendars that the person can read, with the ID that calendar_create_event needs. The shared calendar belongs to the household: every member except guests reads and changes its events. Nobody else sees the events of the private one. For each, seen_by says who sees it now and can_change whether the person can add, change and delete events there. One that a person added and that has no owner any more can be taken over when can_take_over is true. The person hides those with hidden true on their screens, and calendar_set_display changes that. With calendar_colour, the person chose the colour for themselves. The one with birthdays true shows the birthdays of the contacts that the person can see. It takes no events, and is missing when Contacts is off or you may not read contacts. With deleted it lists what calendar_restore_calendar can bring back. To subscribe to a calendar, send the person to /app/calendar/subscribe on their own Stube server with no name, address or query, and do not ask for the address. For a new address, send them to the menu of the subscribed calendar in Calendar.",
    ).title_in("de", "Kalender auflisten")
    .input_schema(json!({"type":"object","properties":{"deleted":{"type":"boolean","description":DELETED}},"additionalProperties":false}))
    .output_schema(crate::api::inline(
        "CalendarCollections",
        &schemas,
    ))
    // People choose the names.
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
