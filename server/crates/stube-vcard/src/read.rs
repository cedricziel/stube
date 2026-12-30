//! The fields of a card as people see them.
use crate::{Card, key};
use serde::Serialize;
use stube_content_lines::{Line, unescape};
use utoipa::ToSchema;

/// A phone number or an email address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ContactEntry {
    /// Names this entry in a change of this revision.
    pub id: u32,
    /// The number or address.
    pub value: String,
    /// `mobile`, `home`, `work`, `main`, `home fax`, `work fax`, `fax`, `pager`, `other` or
    /// the person's own words.
    pub label: Option<String>,
    /// False when another app saved it in a form that Stube cannot read. The value is empty
    /// then, and can only be kept or removed.
    pub readable: bool,
}

/// A postal address. A part that is not there is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
pub struct ContactAddress {
    /// Names this address in a change of this revision.
    pub id: u32,
    /// `home`, `work`, `other` or the person's own words.
    pub label: Option<String>,
    /// The number of a post office box.
    pub po_box: String,
    /// The apartment, floor or building.
    pub extended: String,
    /// The street and number, in one or more lines.
    pub street: String,
    /// The town or city.
    pub city: String,
    /// The state, province or region.
    pub region: String,
    /// The postal code.
    pub postal_code: String,
    /// The country.
    pub country: String,
    /// False when another app saved it in a form that Stube cannot read. The parts are empty
    /// then, and it can only be kept or removed.
    pub readable: bool,
}

/// Something that another app saved and Stube shows but does not change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ContactExtra {
    /// What it is, such as `website` or `nickname`.
    pub kind: String,
    /// What the person called it, or `home`, `work` or `other`.
    pub label: Option<String>,
    /// The text that the app saved.
    pub value: String,
}

/// A contact as people see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ContactFields {
    /// The name that lists show.
    pub name: String,
    /// Such as `Dr.`.
    pub prefix: String,
    /// The given name.
    pub first_name: String,
    /// Further given names.
    pub middle_name: String,
    /// The family name.
    pub last_name: String,
    /// Such as `Jr.`.
    pub suffix: String,
    /// Phone numbers in the order of the card.
    pub phones: Vec<ContactEntry>,
    /// Email addresses in the order of the card.
    pub emails: Vec<ContactEntry>,
    /// Postal addresses in the order of the card.
    pub addresses: Vec<ContactAddress>,
    /// `1985-04-12`, or `--04-12` without a year.
    #[schema(required)]
    pub birthday: Option<String>,
    /// The company or organization.
    #[schema(required)]
    pub company: Option<String>,
    /// The job title.
    #[schema(required)]
    pub job_title: Option<String>,
    /// Notes, in one or more lines.
    #[schema(required)]
    pub notes: Option<String>,
    /// Whether the card holds a picture that can be shown.
    pub has_photo: bool,
    /// What else another app saved. Changing the contact keeps it.
    pub extras: Vec<ContactExtra>,
    /// The fields above that another app saved in a form that Stube cannot read. They look
    /// empty here and cannot be changed.
    pub unreadable: Vec<String>,
}

/// What a list and a search need of a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The name that lists show.
    pub name: String,
    /// The same without the title in front, such as `Dr.`: lists are in this order.
    pub sort_name: String,
    /// Every phone number that can be read.
    pub phones: Vec<String>,
    /// Every email address that can be read.
    pub emails: Vec<String>,
    /// The company or organization.
    pub company: Option<String>,
    /// Whether the card holds a picture that can be shown.
    pub has_photo: bool,
    /// Whether the card describes a group of contacts.
    pub is_group: bool,
}

/// What other apps save besides the fields of the form, and what to call it.
const EXTRAS: &[(&str, &str)] = &[
    ("NICKNAME", "nickname"),
    ("URL", "website"),
    ("IMPP", "instant message"),
    ("X-SOCIALPROFILE", "social profile"),
    ("ANNIVERSARY", "anniversary"),
    ("X-ANNIVERSARY", "anniversary"),
    ("X-ABDATE", "date"),
    ("X-ABRELATEDNAMES", "related person"),
    ("ROLE", "role"),
    // A card has at most one of these in the form. Others may have saved more.
    ("BDAY", "birthday"),
    ("ORG", "company"),
    ("TITLE", "job title"),
    ("NOTE", "notes"),
];
const MOST_EXTRAS: usize = 50;
const LONGEST_EXTRA: usize = 1000;

/// The pieces between separators that are not escaped.
pub(crate) fn split(value: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut escaped) = (0, false);
    for (at, c) in value.char_indices() {
        if c == separator && !escaped {
            parts.push(&value[start..at]);
            start = at + c.len_utf8();
        }
        escaped = c == '\\' && !escaped;
    }
    parts.push(&value[start..]);
    parts
}

/// One part of a name or address. It may be a list itself.
pub(crate) fn part(value: &str, joined: &str) -> String {
    split(value, ',')
        .into_iter()
        .map(|item| unescape(item).trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>()
        .join(joined)
}

/// Whether the value is written as itself, in none of the encodings of older formats.
pub(crate) fn is_plain(line: &Line<'_>) -> bool {
    line.params().all(|(name, value)| {
        let is = |wanted: &[&str]| wanted.iter().any(|w| w.eq_ignore_ascii_case(value));
        if name.eq_ignore_ascii_case("ENCODING") {
            is(&["8BIT", "7BIT"])
        } else if name.eq_ignore_ascii_case("VALUE") {
            is(&["text", "phone-number", "date"])
        } else {
            // vCard 2.1 writes some encodings without their name.
            !["QUOTED-PRINTABLE", "BASE64"].contains(&name.to_ascii_uppercase().as_str())
        }
    })
}

/// A phone number, also as a `tel:` address without parameters.
pub(crate) fn number(line: &Line<'_>) -> Option<String> {
    let value = line.value()?;
    if is_plain(line) {
        return Some(unescape(value).trim().to_owned());
    }
    let uri = line
        .params()
        .any(|(n, v)| n.eq_ignore_ascii_case("VALUE") && v.eq_ignore_ascii_case("uri"));
    let number = value.get(4..).filter(|_| uri)?;
    (value[..4].eq_ignore_ascii_case("tel:")
        && number.bytes().any(|b| b.is_ascii_digit())
        && number
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+-.()*#".contains(&b)))
    .then(|| number.to_owned())
}

/// A calendar day as `YYYY-MM-DD`, or `--MM-DD` when the card leaves out the year.
fn birthday(line: &Line<'_>) -> Option<String> {
    let timed = line
        .params()
        .any(|(n, v)| n.eq_ignore_ascii_case("VALUE") && v.eq_ignore_ascii_case("date-time"));
    if !timed && !is_plain(line) {
        return None;
    }
    let value = line.value()?.trim();
    let date = value.split_once('T').map_or(value, |(date, _)| date);
    // With and without hyphens, as `1985-04-12` and `19850412`.
    let (year, rest) = if let Some(rest) = date.strip_prefix("--") {
        (None, rest)
    } else {
        let rest = date.get(4..)?;
        (Some(date.get(..4)?), rest.strip_prefix('-').unwrap_or(rest))
    };
    let (month, day) = (rest.get(..2)?, rest.get(2..)?);
    let day = day.strip_prefix('-').unwrap_or(day);
    // A phone that has no year names one that it leaves out.
    let year = year.filter(|year| {
        !line
            .params()
            .any(|(n, v)| n.eq_ignore_ascii_case("X-APPLE-OMIT-YEAR") && v == *year)
    });
    let day = format!("{}-{month}-{day}", year.unwrap_or("-"));
    is_day(&day).then_some(day)
}

/// Whether this is a day of some year, written as `YYYY-MM-DD` or `--MM-DD`.
pub(crate) fn is_day(text: &str) -> bool {
    let (year, rest) = match text.strip_prefix("--") {
        // Without a year, February has 29 days.
        Some(rest) => ("0004", rest),
        None => match text.split_once('-') {
            Some(parts) => parts,
            None => return false,
        },
    };
    let number = |text: &str, length: usize| {
        let digits = text.len() == length && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse::<u32>().ok()).flatten()
    };
    let (month, day) = rest.split_once('-').unwrap_or_default();
    let (Some(year), Some(month), Some(day)) = (number(year, 4), number(month, 2), number(day, 2))
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=last).contains(&day)
}

pub(crate) fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

impl Card<'_> {
    /// The entries of one kind by their position among the lines of that kind.
    pub(crate) fn numbered(&self, name: &'static [&'static str]) -> Vec<(u32, &Line<'_>)> {
        (0..).zip(self.named(name)).collect()
    }

    fn entries(&self, name: &'static [&'static str]) -> Vec<ContactEntry> {
        self.numbered(name)
            .into_iter()
            .map(|(id, line)| {
                let value = value_of(line);
                ContactEntry {
                    id,
                    label: self.label_of(line),
                    readable: value.is_some(),
                    value: value.unwrap_or_default(),
                }
            })
            .collect()
    }

    fn addresses(&self) -> Vec<ContactAddress> {
        self.numbered(&["ADR"])
            .into_iter()
            .map(|(id, line)| self.address(id, line))
            .collect()
    }

    pub(crate) fn address(&self, id: u32, line: &Line<'_>) -> ContactAddress {
        let label = self.label_of(line);
        let Some(value) = line.value().filter(|_| is_plain(line)) else {
            return ContactAddress {
                id,
                label,
                ..ContactAddress::default()
            };
        };
        let mut parts = split(value, ';').into_iter().map(|p| part(p, ", "));
        let mut next = || parts.next().unwrap_or_default();
        ContactAddress {
            id,
            label,
            po_box: next(),
            extended: next(),
            street: next(),
            city: next(),
            region: next(),
            postal_code: next(),
            country: next(),
            readable: true,
        }
    }

    /// The first line of a kind that a card should have once.
    pub(crate) fn single(&self, name: &'static [&'static str]) -> Option<&Line<'_>> {
        self.named(name).next()
    }

    /// The name parts in the order of the card: last, first, middle, prefix and suffix.
    pub(crate) fn name_parts(&self) -> [String; 5] {
        let value = self
            .single(&["N"])
            .filter(|line| is_plain(line))
            .and_then(Line::value)
            .unwrap_or_default();
        let mut parts = split(value, ';').into_iter().map(|p| part(p, " "));
        std::array::from_fn(|_| parts.next().unwrap_or_default())
    }

    pub(crate) fn display_name(&self) -> String {
        self.single(&["FN"])
            .and_then(Line::value)
            .map(|name| unescape(name).trim().to_owned())
            .unwrap_or_default()
    }

    /// Everything that a person can see of this contact.
    #[must_use]
    pub fn fields(&self) -> ContactFields {
        let mut unreadable = Vec::new();
        for (field, name) in [("name", &["FN"]), ("name_parts", &["N"])] {
            if self.single(name).is_some_and(|line| !is_plain(line)) {
                unreadable.push(field.to_owned());
            }
        }
        let mut once = |field: &str, name, read: fn(&Line<'_>) -> Option<String>| {
            let line = self.single(name)?;
            let value = read(line);
            if value.is_none() {
                unreadable.push(field.to_owned());
            }
            value.filter(|value| !value.is_empty())
        };
        let birthday = once("birthday", &["BDAY"], birthday);
        let company = once("company", &["ORG"], company);
        let job_title = once("job_title", &["TITLE"], text);
        let notes = once("notes", &["NOTE"], text);
        let [last_name, first_name, middle_name, prefix, suffix] = self.name_parts();
        ContactFields {
            name: self.display_name(),
            prefix,
            first_name,
            middle_name,
            last_name,
            suffix,
            phones: self.entries(&["TEL"]),
            emails: self.entries(&["EMAIL"]),
            addresses: self.addresses(),
            birthday,
            company,
            job_title,
            notes,
            has_photo: self.has_photo(),
            extras: self.extras(),
            unreadable,
        }
    }

    fn extras(&self) -> Vec<ContactExtra> {
        let mut seen = Vec::new();
        let mut extras = Vec::new();
        for line in &self.lines {
            let name = key(line).to_ascii_uppercase();
            let Some((_, kind)) = EXTRAS.iter().find(|(known, _)| *known == name) else {
                continue;
            };
            let first =
                ["BDAY", "ORG", "TITLE", "NOTE"].contains(&name.as_str()) && !seen.contains(&name);
            let mut value = line.value().map(unescape).unwrap_or_default();
            if first {
                seen.push(name.clone());
                if name == "ORG" {
                    // The form has the company. The rest is where the person works in it.
                    let parts = split(line.value().unwrap_or_default(), ';');
                    let rest: Vec<_> = parts[1..].iter().map(|p| part(p, ", ")).collect();
                    push(&mut extras, "department", None, &rest.join(", "));
                    continue;
                }
                if name != "BDAY" || birthday(line).is_some() {
                    continue;
                }
            } else if name == "ORG" {
                value = split(line.value().unwrap_or_default(), ';')
                    .iter()
                    .map(|p| part(p, ", "))
                    .collect::<Vec<_>>()
                    .join(", ");
            }
            let encoded = line.params().any(|(n, v)| {
                n.eq_ignore_ascii_case("ENCODING") && !v.eq_ignore_ascii_case("8BIT")
            });
            if !encoded {
                push(&mut extras, kind, self.label_of(line), &value);
            }
            if extras.len() == MOST_EXTRAS {
                break;
            }
        }
        extras
    }

    /// The birthday as `YYYY-MM-DD`, or `--MM-DD` when the card leaves out the year.
    #[must_use]
    pub fn birthday(&self) -> Option<String> {
        self.single(&["BDAY"]).and_then(birthday)
    }

    /// What a list and a search need, without the cost of the rest.
    #[must_use]
    pub fn summary(&self) -> Summary {
        const MOST: usize = 100;
        let all = |name| {
            self.named(name)
                .filter_map(value_of)
                .filter(|value| !value.is_empty())
                .take(MOST)
                .map(|value| cut(&value, 256))
                .collect()
        };
        let name = self.display_name();
        let [_, _, _, title, _] = self.name_parts();
        let rest = name
            .strip_prefix(title.trim())
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .map_or(name.as_str(), str::trim_start);
        Summary {
            name: cut(&name, 256),
            sort_name: cut(rest, 256),
            phones: all(&["TEL"]),
            emails: all(&["EMAIL"]),
            company: self
                .single(&["ORG"])
                .and_then(company)
                .filter(|company| !company.is_empty())
                .map(|company| cut(&company, 256)),
            has_photo: self.has_photo(),
            is_group: self.is_group(),
        }
    }
}

fn push(extras: &mut Vec<ContactExtra>, kind: &str, label: Option<String>, value: &str) {
    if !value.trim().is_empty() {
        extras.push(ContactExtra {
            kind: kind.to_owned(),
            label,
            value: cut(value.trim(), LONGEST_EXTRA),
        });
    }
}

/// The text of a phone number or an email address.
pub(crate) fn value_of(line: &Line<'_>) -> Option<String> {
    if key(line).eq_ignore_ascii_case("TEL") {
        number(line)
    } else {
        text(line)
    }
}

pub(crate) fn text(line: &Line<'_>) -> Option<String> {
    let value = line.value().filter(|_| is_plain(line))?;
    Some(unescape(value).trim().to_owned())
}

pub(crate) fn company(line: &Line<'_>) -> Option<String> {
    let value = line.value().filter(|_| is_plain(line))?;
    split(value, ';').first().map(|name| part(name, ", "))
}
