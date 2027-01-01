//! What a list and a search need of each card, so that neither reads the photos.
use crate::{Books, Card, Place, storage::database_error};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use stube_sdk::{
    Language, ModuleCtx, Principal, Problem,
    db::sqlx::{self, types::Json},
};
use unicode_normalization::{UnicodeNormalization as _, char::is_combining_mark};
use uuid::Uuid;

/// Each card can be 1 MiB.
pub(crate) const BATCH: i64 = 15;

/// How long one list reads older cards. A request ends after 30 seconds.
const PATIENCE: Duration = Duration::from_secs(10);

/// The `summary` column.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Summary {
    pub(crate) name: String,
    pub(crate) sort_name: String,
    pub(crate) phones: Vec<String>,
    pub(crate) emails: Vec<String>,
    pub(crate) company: Option<String>,
    pub(crate) has_photo: bool,
    is_group: bool,
    /// The card could not be read, and `name` is a stand-in; [`Summary::said_in`] replaces it.
    /// Summaries from before this field lack it.
    #[serde(default)]
    pub(crate) unreadable: bool,
}

impl Summary {
    /// With the stand-in for an unreadable card in this language. The names of people stay.
    pub(crate) fn said_in(mut self, language: Language) -> Self {
        if self.unreadable {
            let name = if language.is_german() {
                "Nicht lesbarer Kontakt"
            } else {
                UNREADABLE
            };
            name.clone_into(&mut self.name);
            name.clone_into(&mut self.sort_name);
        }
        self
    }
}

/// The stand-in for the name in a card that cannot be read, as it is stored.
const UNREADABLE: &str = "Unreadable contact";

/// A contact in a list.
#[derive(Debug)]
pub(crate) struct Row {
    pub(crate) href: String,
    pub(crate) revision: Uuid,
    pub(crate) summary: Summary,
    pub(crate) place: Place,
    order: String,
}

impl Row {
    /// Where it is in the list. Two books can hold the same name and address.
    pub(crate) fn key(&self) -> (&String, &String, Uuid) {
        (&self.order, &self.href, self.place.id())
    }
}

pub(crate) fn of(card: &Card<'_>) -> Json<Summary> {
    let summary = card.summary();
    Json(Summary {
        name: summary.name,
        sort_name: summary.sort_name,
        phones: summary.phones,
        emails: summary.emails,
        company: summary.company,
        has_photo: summary.has_photo,
        is_group: summary.is_group,
        unreadable: false,
    })
}

/// Text as a person looks for it: `jose` finds `José`, and `STRASSE` finds `Straße`.
fn folded(text: &str) -> String {
    let plain: String = text.nfkd().filter(|c| !is_combining_mark(*c)).collect();
    caseless::default_case_fold_str(&plain)
}

pub(crate) fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// What a person typed to find a contact.
struct Wanted {
    words: Vec<String>,
    /// The digits, when nothing but a number was typed.
    number: Option<String>,
}

impl Wanted {
    fn new(q: &str) -> Self {
        let number = digits(q);
        let only = q
            .chars()
            .all(|c| c.is_ascii_digit() || " +()-./".contains(c));
        Self {
            words: folded(q).split_whitespace().map(str::to_owned).collect(),
            number: Some(number).filter(|number| only && !number.is_empty()),
        }
    }

    fn finds(&self, summary: &Summary) -> bool {
        if let Some(number) = &self.number
            && summary.phones.iter().any(|p| digits(p).contains(number))
        {
            return true;
        }
        let texts = std::iter::once(&summary.name)
            .chain(&summary.company)
            .chain(&summary.phones)
            .chain(&summary.emails)
            .map(|text| folded(text))
            .collect::<Vec<_>>();
        self.words
            .iter()
            .all(|word| texts.iter().any(|text| text.contains(word)))
    }
}

/// A card that this version cannot read still counts as a contact, and never stops a list.
pub(crate) fn unreadable() -> Json<Summary> {
    Json(Summary {
        name: UNREADABLE.into(),
        sort_name: UNREADABLE.into(),
        phones: Vec::new(),
        emails: Vec::new(),
        company: None,
        has_photo: false,
        is_group: false,
        unreadable: true,
    })
}

/// Reads the cards that were stored before the column existed, a few in each transaction. A
/// summary with the stand-in for a name that does not say whether it is one is read again.
/// What is left after `patience` waits for the next list.
async fn fill(
    ctx: &ModuleCtx,
    principal: &Principal,
    book: Option<&str>,
    patience: Duration,
) -> Result<(), Problem> {
    let started = Instant::now();
    loop {
        let mut books = Books::open(ctx, principal, false).await?;
        let (own, shared) = columns(&books.listed(book)?);
        let household = books.tx.household().uuid();
        let rows: Vec<(Option<Uuid>, String, String)> = sqlx::query_as(
            "SELECT book_id,href,payload FROM cards
             WHERE household_id=$1
               AND (summary IS NULL OR summary->>'name'=$5 AND NOT summary?'unreadable')
               AND (book_id=ANY($3) OR ($4 AND book_id IS NULL))
             ORDER BY href LIMIT $2 FOR UPDATE",
        )
        .bind(household)
        .bind(BATCH)
        .bind(own)
        .bind(shared)
        .bind(UNREADABLE)
        .fetch_all(books.tx.conn())
        .await
        .map_err(database_error)?;
        if rows.is_empty() {
            return books.commit().await;
        }
        for (book, href, source) in rows {
            let summary = Card::parse(&source).map_or_else(unreadable, |card| of(&card));
            sqlx::query(
                "UPDATE cards SET summary=$3
                 WHERE household_id=$1 AND href=$2 AND book_id IS NOT DISTINCT FROM $4",
            )
            .bind(household)
            .bind(href)
            .bind(summary)
            .bind(book)
            .execute(books.tx.conn())
            .await
            .map_err(database_error)?;
        }
        books.commit().await?;
        if started.elapsed() >= patience {
            return Ok(());
        }
    }
}

/// How a query names these books: the caller's own, and whether the shared one is among them.
pub(crate) fn columns(places: &[Place]) -> (Vec<Uuid>, bool) {
    (
        places.iter().filter_map(|place| place.column()).collect(),
        places.iter().any(|place| place.column().is_none()),
    )
}

/// The contacts of one book, or of all books of the caller, that `q` finds, by name without the title. Cards that describe a
/// group are not contacts.
pub(crate) async fn find(
    ctx: &ModuleCtx,
    principal: &Principal,
    book: Option<&str>,
    q: &str,
    language: Language,
) -> Result<Vec<Row>, Problem> {
    find_within(ctx, principal, book, q, language, PATIENCE).await
}

pub(crate) async fn find_within(
    ctx: &ModuleCtx,
    principal: &Principal,
    book: Option<&str>,
    q: &str,
    language: Language,
    patience: Duration,
) -> Result<Vec<Row>, Problem> {
    fill(ctx, principal, book, patience).await?;
    let mut books = Books::open(ctx, principal, false).await?;
    let places = books.listed(book)?;
    let (own, shared) = columns(&places);
    let rows: Vec<(Option<Uuid>, String, Uuid, Json<Summary>)> = sqlx::query_as(
        "SELECT book_id,href,etag,summary FROM cards
         WHERE household_id=$1 AND summary IS NOT NULL
           AND (book_id=ANY($2) OR ($3 AND book_id IS NULL))",
    )
    .bind(books.tx.household().uuid())
    .bind(own)
    .bind(shared)
    .fetch_all(books.tx.conn())
    .await
    .map_err(database_error)?;
    books.commit().await?;
    let wanted = Wanted::new(q);
    let mut found: Vec<_> = rows
        .into_iter()
        .map(|(book, href, revision, Json(summary))| {
            (book, href, revision, summary.said_in(language))
        })
        .filter(|(_, _, _, summary)| !summary.is_group && wanted.finds(summary))
        .filter_map(|(book, href, revision, summary)| {
            Some(Row {
                place: *places.iter().find(|place| place.column() == book)?,
                href,
                revision,
                order: folded(&summary.sort_name),
                summary,
            })
        })
        .collect();
    found.sort_by(|a, b| a.key().cmp(&b.key()));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_text_and_numbers_as_people_type_them() {
        let summary = Summary {
            name: "José Straße".into(),
            sort_name: "José Straße".into(),
            phones: vec!["+1 202 555 0100".into(), "030/555-0104".into()],
            emails: vec!["jose@example.test".into()],
            company: Some("Example Works".into()),
            has_photo: false,
            is_group: false,
            unreadable: false,
        };
        for q in [
            "",
            " ",
            "jose",
            "STRASSE jos",
            "works",
            "@example",
            "5550104",
            "(030) 555 01",
            "555",
        ] {
            assert!(Wanted::new(q).finds(&summary), "{q}");
        }
        for q in ["maria", "jose maria", "5550199", "jose 0199", "+"] {
            assert_eq!(Wanted::new(q).finds(&summary), q == "+", "{q}");
        }
    }
}
