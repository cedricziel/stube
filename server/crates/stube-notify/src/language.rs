//! The language a notice and a switch are read in (change `interface-language`, D8).

use axum::http::{HeaderMap, header};
use stube_db::Db;
use stube_db::households::account_language;
use stube_sdk::{Principal, Problem};

/// The languages a client can ask for; English is what modules store.
const OFFERED: [&str; 2] = ["en", "de"];

/// The account's own choice, else the one that `asked` wants most, else English.
pub(crate) async fn of(
    db: &Db,
    principal: &Principal,
    asked: &HeaderMap,
) -> Result<String, Problem> {
    let chosen = match principal.account_id() {
        Some(account) => account_language(db, account.uuid())
            .await
            .map_err(|error| Problem::internal(&error))?,
        None => None,
    };
    Ok(chosen.unwrap_or_else(|| asked_for(asked).to_owned()))
}

/// RFC 4647 lookup in `Accept-Language`: the most wanted range whose language there is.
fn asked_for(headers: &HeaderMap) -> &'static str {
    let mut ranges: Vec<(f32, &str)> = headers
        .get_all(header::ACCEPT_LANGUAGE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|range| {
            let (tag, weight) = match range.split_once(';') {
                None => (range, 1.0),
                Some((tag, weight)) => (tag, weight.trim().strip_prefix("q=")?.parse().ok()?),
            };
            (weight > 0.0).then_some((weight, tag.trim()))
        })
        .collect();
    // Stable, so that equal weights keep the order of the header.
    ranges.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranges
        .iter()
        .find_map(|(_, tag)| {
            let language = tag.split('-').next()?;
            OFFERED
                .into_iter()
                .find(|offered| offered.eq_ignore_ascii_case(language))
        })
        .unwrap_or(OFFERED[0])
}
