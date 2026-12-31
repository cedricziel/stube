//! The birthdays of the caller's contacts, for other modules (change `calendar-birthdays`).
use crate::{
    Books, Card,
    search::global,
    storage::database_error,
    summaries::{self, BATCH, Summary, columns},
};
use std::{
    ops::Range,
    time::{Duration, Instant},
};
use stube_sdk::{
    Actor, BoxFuture, CoreProblem, DateSource, DatedObject, DatedObjects, ModuleCtx, Principal,
    Problem, TxScope,
    db::sqlx::{self, types::Json},
    time::{Date, Month, util::is_leap_year},
};
use uuid::Uuid;

/// How long one request reads older cards. A calendar waits for it.
const PATIENCE: Duration = Duration::from_secs(2);

/// The `birthday` column: empty without one, and for a card that describes a group.
pub(crate) fn of(card: &Card<'_>) -> String {
    let day = if card.is_group() {
        None
    } else {
        card.birthday()
    };
    day.unwrap_or_default()
}

/// The kind `contacts/birthday`.
pub(crate) struct Birthdays;

impl DateSource for Birthdays {
    fn kind(&self) -> &'static str {
        "contacts/birthday"
    }

    fn dates<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        range: Range<Date>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>> {
        Box::pin(async move {
            let Actor::Principal(caller) = scope.actor() else {
                return Err(Problem::core(CoreProblem::Forbidden));
            };
            within(ctx, caller, range, limit, PATIENCE).await
        })
    }
}

/// A contact with a birthday.
#[derive(sqlx::FromRow)]
struct Stored {
    id: Uuid,
    etag: Uuid,
    name: String,
    birthday: String,
}

pub(crate) async fn within(
    ctx: &ModuleCtx,
    caller: &Principal,
    range: Range<Date>,
    limit: usize,
    patience: Duration,
) -> Result<Option<DatedObjects>, Problem> {
    let started = Instant::now();
    loop {
        // Each round asks again what the caller may see.
        let mut books = match Books::open(ctx, caller, false).await {
            Ok(books) => books,
            Err(refused) if refused.type_uri() == CoreProblem::Forbidden.type_uri() => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let read_all = books.note_birthdays().await?;
        if !read_all && started.elapsed() < patience {
            books.commit().await?;
            continue;
        }
        let stored = books.birthdays().await?;
        books.commit().await?;
        let (items, left_out) = listed(&stored, &range, limit)?;
        return Ok(Some(DatedObjects::new(items, left_out || !read_all)));
    }
}

impl Books {
    /// Notes the birthday of a few cards that were stored before the column existed. Returns
    /// whether none is left.
    async fn note_birthdays(&mut self) -> Result<bool, Problem> {
        let (own, shared) = columns(&self.places().collect::<Vec<_>>());
        let household = self.tx.household().uuid();
        let rows: Vec<(Option<Uuid>, String, String)> = sqlx::query_as(
            "SELECT book_id,href,payload FROM cards
             WHERE household_id=$1 AND birthday IS NULL
               AND (book_id=ANY($3) OR ($4 AND book_id IS NULL))
             ORDER BY href LIMIT $2 FOR UPDATE",
        )
        .bind(household)
        .bind(BATCH)
        .bind(own)
        .bind(shared)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let read_all = rows.is_empty();
        for (book, href, source) in rows {
            let card = Card::parse(&source);
            let birthday = card.as_ref().map(of).unwrap_or_default();
            // Such a card can lack a summary and an ID as well.
            let summary: Json<Summary> =
                card.map_or_else(summaries::unreadable, |card| summaries::of(&card));
            sqlx::query(
                "UPDATE cards SET birthday=$4,summary=coalesce(summary,$5),id=coalesce(id,$6)
                 WHERE household_id=$1 AND href=$2 AND book_id IS NOT DISTINCT FROM $3",
            )
            .bind(household)
            .bind(href)
            .bind(book)
            .bind(birthday)
            .bind(summary)
            .bind(Uuid::now_v7())
            .execute(self.tx.conn())
            .await
            .map_err(database_error)?;
        }
        Ok(read_all)
    }

    /// The contacts with a birthday in the books of the caller.
    async fn birthdays(&mut self) -> Result<Vec<Stored>, Problem> {
        let (own, shared) = columns(&self.places().collect::<Vec<_>>());
        sqlx::query_as(
            "SELECT id,etag,summary->>'name' AS name,birthday FROM cards
             WHERE household_id=$1 AND birthday<>''
               AND (book_id=ANY($2) OR ($3 AND book_id IS NULL))
             ORDER BY id",
        )
        .bind(self.tx.household().uuid())
        .bind(own)
        .bind(shared)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)
    }
}

/// The days in `range` on which these birthdays are, at most `limit`, and whether that left
/// some out.
fn listed(
    stored: &[Stored],
    range: &Range<Date>,
    limit: usize,
) -> Result<(Vec<DatedObject>, bool), Problem> {
    let mut items = Vec::new();
    if stored.is_empty() || range.is_empty() {
        return Ok((items, false));
    }
    for year in range.start.year()..=range.end.year() {
        let mut days: Vec<_> = stored
            .iter()
            .filter_map(|card| {
                let (day, since) = in_year(&card.birthday, year)?;
                range.contains(&day).then_some((day, since, card))
            })
            .collect();
        days.sort_by_key(|(day, _, card)| (*day, card.id));
        for (day, since, card) in days {
            if items.len() == limit {
                return Ok((items, true));
            }
            let id = global("card", card.id)?;
            let item = DatedObject::new(id, card.etag.to_string(), card.name.clone(), day);
            items.push(match since {
                Some(since) => item.with_since(since),
                None => item,
            });
        }
    }
    Ok((items, false))
}

/// The day of a birthday in this year, and the day of birth when its year is known. None before
/// that. Without a 29 February, the day is the 28th.
fn in_year(birthday: &str, year: i32) -> Option<(Date, Option<Date>)> {
    let (born, day) = birthday.rsplit_once('-')?;
    let (born, month) = born.rsplit_once('-')?;
    let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
    let day = day.parse().ok()?;
    let since = match born {
        "-" => None,
        born => Some(Date::from_calendar_date(born.parse().ok()?, month, day).ok()?),
    };
    let day = if month == Month::February && day == 29 && !is_leap_year(year) {
        28
    } else {
        day
    };
    let day = Date::from_calendar_date(year, month, day).ok()?;
    since
        .is_none_or(|since| day >= since)
        .then_some((day, since))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn date(year: i32, month: u8, day: u8) -> Date {
        Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
    }

    fn card(birthday: &str) -> Stored {
        Stored {
            id: Uuid::now_v7(),
            etag: Uuid::now_v7(),
            name: "Robin".into(),
            birthday: birthday.into(),
        }
    }

    fn days(birthday: &str, range: Range<Date>) -> Vec<(Date, Option<Date>)> {
        let (items, left_out) = listed(&[card(birthday)], &range, 100).unwrap();
        assert!(!left_out);
        items.iter().map(|item| (item.date, item.since)).collect()
    }

    #[test]
    fn birthdays_fall_on_the_right_day() {
        let years = date(2027, 1, 1)..date(2029, 1, 1);
        let leap = Some(date(2000, 2, 29));
        assert_eq!(
            days("2000-02-29", years.clone()),
            [(date(2027, 2, 28), leap), (date(2028, 2, 29), leap)]
        );
        assert_eq!(
            days("--02-29", years.clone()),
            [(date(2027, 2, 28), None), (date(2028, 2, 29), None)]
        );

        // The first one is the day of birth.
        let born = date(2027, 4, 12);
        assert_eq!(
            days("2027-04-12", date(2025, 1, 1)..date(2029, 1, 1)),
            [(born, Some(born)), (date(2028, 4, 12), Some(born))]
        );

        // Over the turn of a year, from the first day to before the last.
        let turn = date(2027, 12, 31)..date(2028, 1, 2);
        assert_eq!(days("--12-31", turn.clone()), [(date(2027, 12, 31), None)]);
        assert_eq!(days("--01-01", turn.clone()), [(date(2028, 1, 1), None)]);
        assert_eq!(days("--01-02", turn).len(), 0);
        for odd in ["", "2001-02-29", "--13-01", "soon", "-"] {
            assert!(days(odd, years.clone()).is_empty(), "{odd}");
        }
    }

    #[test]
    fn birthdays_come_by_day_up_to_the_limit() {
        let cards = [card("--05-02"), card("1987-05-01"), card("--05-02")];
        let range = date(2027, 1, 1)..date(2029, 1, 1);
        let list = |limit| {
            let (items, left_out) = listed(&cards, &range, limit).unwrap();
            let ids: Vec<_> = items.iter().map(|item| item.object.uuid()).collect();
            (ids, left_out)
        };
        let [a, b, c] = [cards[0].id, cards[1].id, cards[2].id];

        assert_eq!(list(6), (vec![b, a, c, b, a, c], false));
        assert_eq!(list(4), (vec![b, a, c, b], true));
        assert_eq!(list(0), (vec![], true));
    }
}
