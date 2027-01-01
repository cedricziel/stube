//! One stored vCard 3.0 (RFC 2426): its envelope, its fields as a form shows them and
//! changes them, and its photo. The stored text is always the truth: reading never changes it,
//! and a change writes only the lines that it names. The cards of a file from elsewhere become
//! such cards with [`cards`].

mod change;
mod convert;
mod edit;
#[cfg(test)]
mod edit_tests;
mod file;
#[cfg(test)]
mod file_tests;
mod label;
mod photo;
mod read;
#[cfg(test)]
mod tests;

pub use change::{ContactAddressChange, ContactChange, ContactEntryChange, Fault, Refused};
pub use edit::create;
pub use file::{Cards, Filled, Found, LeftOut, MAX_CARD_LINES, Ready, cards, one_4_0, same_lines};
pub use photo::Photo;
pub use read::{ContactAddress, ContactEntry, ContactExtra, ContactFields, Summary};

use std::collections::HashMap;
use stube_content_lines::{Line, lines};

/// Maximum accepted size of one card in bytes, including any inline photo.
pub const MAX_CARD_BYTES: usize = 1024 * 1024;

/// Maximum size of a picture that a change puts into a card, so that the card stays below its
/// own limit.
pub const MAX_PHOTO_BYTES: usize = 512 * 1024;

/// A single vCard with its original physical lines intact.
pub struct Card<'a> {
    source: &'a str,
    lines: Vec<Line<'a>>,
    /// The `X-ABLabel` line of each group, by the group in capitals.
    labels: HashMap<String, usize>,
    uid: String,
}

impl std::fmt::Debug for Card<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Card").finish_non_exhaustive()
    }
}

impl<'a> Card<'a> {
    /// Check the vCard 3.0 envelope and fields needed for safe storage.
    #[must_use]
    pub fn parse(source: &'a str) -> Option<Self> {
        if source.len() > MAX_CARD_BYTES || source.contains(['\0', '\u{fffe}', '\u{ffff}']) {
            return None;
        }
        let lines: Vec<_> = lines(source).collect();
        let [first, inner @ .., last] = lines.as_slice() else {
            return None;
        };
        if !first.text.eq_ignore_ascii_case("BEGIN:VCARD")
            || !last.text.eq_ignore_ascii_case("END:VCARD")
        {
            return None;
        }
        let [mut version, mut uid, mut formatted, mut name] = [None; 4];
        for line in inner {
            if line.text.chars().any(|c| c.is_control() && c != '\t') {
                return None;
            }
            let value = line.value()?;
            let key = key(line);
            if key.is_empty() || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
                return None;
            }
            let slot = match key.to_ascii_uppercase().as_str() {
                "BEGIN" | "END" => return None,
                "VERSION" => &mut version,
                "UID" if value.len() > 1024 => return None,
                "UID" => &mut uid,
                "FN" => &mut formatted,
                "N" => &mut name,
                _ => continue,
            };
            if value.trim().is_empty() || slot.replace(value).is_some() {
                return None;
            }
        }
        if version? != "3.0" || formatted.is_none() || name.is_none() {
            return None;
        }
        let uid = uid?.to_owned();
        let mut labels = HashMap::new();
        for (at, line) in lines.iter().enumerate() {
            if let Some(group) = group(line).filter(|_| key(line).eq_ignore_ascii_case("X-ABLabel"))
            {
                labels.entry(group.to_ascii_uppercase()).or_insert(at);
            }
        }
        Some(Self {
            source,
            lines,
            labels,
            uid,
        })
    }

    /// The unfolded identifier, unique within this household's book.
    #[must_use]
    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// The exact payload supplied by the importing client.
    #[must_use]
    pub fn source(&self) -> &'a str {
        self.source
    }

    /// Whether this card describes a group of contacts and not a person or a company.
    #[must_use]
    pub fn is_group(&self) -> bool {
        self.named(&["KIND", "X-ADDRESSBOOKSERVER-KIND"])
            .any(|line| {
                line.value()
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("group"))
            })
    }

    fn named(&self, names: &'static [&'static str]) -> impl Iterator<Item = &Line<'a>> {
        self.lines.iter().filter(|line| {
            names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(key(line)))
        })
    }
}

/// The property name without the group before it.
fn key<'l>(line: &'l Line<'_>) -> &'l str {
    let name = line.name();
    name.rsplit_once('.').map_or(name, |(_, key)| key)
}

/// The name that ties a line to its label, such as `item1`.
fn group<'l>(line: &'l Line<'_>) -> Option<&'l str> {
    line.name().rsplit_once('.').map(|(group, _)| group)
}
