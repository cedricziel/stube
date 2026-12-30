//! The birthdays of the caller's contacts between the events (change `calendar-birthdays`).
//! Contacts answers for each request what the caller may see now, and nothing of it is kept.
use crate::{Store, calendars::CalendarColour, database_error, display::Display};
use serde::Serialize;
use std::{collections::HashSet, ops::Range};
use stube_sdk::{
    CoreProblem, DatedObject, DatedObjects, ModuleCtx, Principal, Problem, TxScope,
    db::sqlx,
    time::{Date, Month, OffsetDateTime, format_description::well_known::Iso8601},
};
use utoipa::ToSchema;
use uuid::Uuid;

const KIND: &str = "contacts/birthday";

/// The entry "Birthdays" of a person. It is none of [`Store::places`], so that no request can
/// write there, share it or find it on a phone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entry {
    pub(crate) id: Uuid,
    pub(crate) display: Display,
}

impl Entry {
    pub(crate) fn global(self) -> String {
        format!("stube:calendar:birthdays:{}", self.id)
    }
}

/// What a birthday says beside its name and day.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct CalendarBirthday {
    /// How old the person gets on this day. Null when the year is not known, and on the day of
    /// birth.
    #[schema(required)]
    age: Option<i32>,
}

impl CalendarBirthday {
    pub(crate) fn of(day: &DatedObject) -> Self {
        let age = day.since.map(|born| day.date.year() - born.year());
        Self {
            age: age.filter(|age| *age > 0),
        }
    }
}

impl Store {
    /// The entry of this person, made when they first ask. None for one without a private
    /// calendar.
    pub(crate) async fn birthdays(&mut self) -> Result<Option<Entry>, Problem> {
        let Some(private) = self.own else {
            return Ok(None);
        };
        let household = self.tx.household().uuid();
        let mut stored = None;
        for _ in 0..2 {
            stored = sqlx::query_as::<_, (Uuid, bool, Option<String>)>(
                "SELECT id,hidden,colour FROM birthdays WHERE household_id=$1 AND private_id=$2",
            )
            .bind(household)
            .bind(private)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(database_error)?;
            if stored.is_some() {
                break;
            }
            sqlx::query(
                "INSERT INTO birthdays (household_id,private_id,id) VALUES ($1,$2,$3)
                 ON CONFLICT DO NOTHING",
            )
            .bind(household)
            .bind(private)
            .bind(Uuid::now_v7())
            .execute(self.tx.conn())
            .await
            .map_err(database_error)?;
        }
        Ok(stored.map(|(id, hidden, own)| {
            let own = own.as_deref().map(CalendarColour::named);
            let display = Display {
                hidden,
                colour: own.unwrap_or(CalendarColour::Pink),
                calendar_colour: own.map(|_| CalendarColour::Pink),
            };
            Entry { id, display }
        }))
    }

    /// Keeps what this person chose for the entry, as [`Store::choose`] does for a calendar.
    #[expect(
        clippy::option_option,
        reason = "null, a value and nothing at all mean three things"
    )]
    pub(crate) async fn choose_birthdays(
        &mut self,
        hidden: Option<bool>,
        colour: Option<Option<CalendarColour>>,
    ) -> Result<Entry, Problem> {
        sqlx::query(
            "UPDATE birthdays SET hidden=coalesce($3,hidden),
                 colour=CASE WHEN $5 THEN $4 ELSE colour END
             WHERE household_id=$1 AND private_id=$2",
        )
        .bind(self.tx.household().uuid())
        .bind(self.own)
        .bind(hidden)
        .bind(colour.flatten().map(CalendarColour::name))
        .bind(colour.is_some())
        .execute(self.tx.conn())
        .await
        .map_err(database_error)?;
        let entry = self.birthdays().await?;
        entry.ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }
}

/// The birthdays in these days that the caller may see. None when Contacts is off or they may
/// not read contacts. When Contacts fails, some are missing. No transaction may be open: Contacts
/// begins its own.
pub(crate) async fn read(
    ctx: &ModuleCtx,
    caller: &Principal,
    days: Range<Date>,
    limit: usize,
) -> Result<Option<DatedObjects>, Problem> {
    let scope = TxScope::from_principal(caller)?;
    let dates = ctx.dates().map_err(|e| Problem::internal(&e))?;
    let found = dates.read(&scope, KIND, days, limit).await;
    Ok(found.unwrap_or_else(|_| Some(DatedObjects::new(Vec::new(), true))))
}

/// The day that a request names as `2027-03-01`.
pub(crate) fn day(text: &str) -> Option<Date> {
    Date::parse(text, &Iso8601::DATE).ok()
}

/// How many contacts have their birthday in the next 12 months.
pub(crate) async fn count(ctx: &ModuleCtx, caller: &Principal) -> Result<Option<i64>, Problem> {
    let today = OffsetDateTime::now_utc().date();
    // After 29 February comes 1 March, so that nobody is left out.
    let next = today.year() + 1;
    let end = today
        .replace_year(next)
        .or_else(|_| Date::from_calendar_date(next, Month::March, 1));
    let end = end.map_err(|e| Problem::internal(&e))?;
    let found = read(ctx, caller, today..end, usize::MAX).await?;
    Ok(found.map(|found| {
        let people: HashSet<_> = found.items.iter().map(|day| &day.object).collect();
        i64::try_from(people.len()).unwrap_or(i64::MAX)
    }))
}
