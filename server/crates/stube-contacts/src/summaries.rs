//! What a list and a search need of each card, so that neither reads the photos.
use crate::{Book, Card, storage::database_error};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use stube_sdk::{
    ModuleCtx, Principal, Problem,
    db::sqlx::{self, types::Json},
};
use unicode_normalization::{UnicodeNormalization as _, char::is_combining_mark};
use uuid::Uuid;

/// Each card can be 1 MiB.
const BATCH: i64 = 15;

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
}

/// A contact in a list.
#[derive(Debug)]
pub(crate) struct Row {
    pub(crate) href: String,
    pub(crate) revision: Uuid,
    pub(crate) summary: Summary,
    /// Where it is in the list.
    pub(crate) order: String,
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
    })
}

/// Text as a person looks for it: `jose` finds `José`, and `STRASSE` finds `Straße`.
fn folded(text: &str) -> String {
    let plain: String = text.nfkd().filter(|c| !is_combining_mark(*c)).collect();
    caseless::default_case_fold_str(&plain)
}

fn digits(text: &str) -> String {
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
fn unreadable() -> Json<Summary> {
    Json(Summary {
        name: "Unreadable contact".into(),
        sort_name: "Unreadable contact".into(),
        phones: Vec::new(),
        emails: Vec::new(),
        company: None,
        has_photo: false,
        is_group: false,
    })
}

/// Reads the cards that were stored before the column existed, a few in each transaction.
/// What is left after `patience` waits for the next list.
async fn fill(ctx: &ModuleCtx, principal: &Principal, patience: Duration) -> Result<(), Problem> {
    let started = Instant::now();
    loop {
        let mut book = Book::open(ctx, principal, false).await?;
        let household = book.tx.household().uuid();
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT href,payload FROM cards WHERE household_id=$1 AND summary IS NULL
             ORDER BY href LIMIT $2 FOR UPDATE",
        )
        .bind(household)
        .bind(BATCH)
        .fetch_all(book.tx.conn())
        .await
        .map_err(database_error)?;
        if rows.is_empty() {
            return book.commit().await;
        }
        for (href, source) in rows {
            let summary = Card::parse(&source).map_or_else(unreadable, |card| of(&card));
            sqlx::query("UPDATE cards SET summary=$3 WHERE household_id=$1 AND href=$2")
                .bind(household)
                .bind(href)
                .bind(summary)
                .execute(book.tx.conn())
                .await
                .map_err(database_error)?;
        }
        book.commit().await?;
        if started.elapsed() >= patience {
            return Ok(());
        }
    }
}

/// The contacts that `q` finds, by name without the title. Cards that describe a group are not contacts.
pub(crate) async fn find(
    ctx: &ModuleCtx,
    principal: &Principal,
    q: &str,
) -> Result<Vec<Row>, Problem> {
    find_within(ctx, principal, q, PATIENCE).await
}

pub(crate) async fn find_within(
    ctx: &ModuleCtx,
    principal: &Principal,
    q: &str,
    patience: Duration,
) -> Result<Vec<Row>, Problem> {
    fill(ctx, principal, patience).await?;
    let mut book = Book::open(ctx, principal, false).await?;
    let rows: Vec<(String, Uuid, Json<Summary>)> = sqlx::query_as(
        "SELECT href,etag,summary FROM cards WHERE household_id=$1 AND summary IS NOT NULL",
    )
    .bind(book.tx.household().uuid())
    .fetch_all(book.tx.conn())
    .await
    .map_err(database_error)?;
    book.commit().await?;
    let wanted = Wanted::new(q);
    let mut found: Vec<_> = rows
        .into_iter()
        .filter(|(_, _, Json(summary))| !summary.is_group && wanted.finds(summary))
        .map(|(href, revision, Json(summary))| Row {
            href,
            revision,
            order: folded(&summary.sort_name),
            summary,
        })
        .collect();
    found.sort_by(|a, b| (&a.order, &a.href).cmp(&(&b.order, &b.href)));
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
