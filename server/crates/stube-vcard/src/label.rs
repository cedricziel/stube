//! What a phone number, an email address or an address is for, as one word or as the
//! person's own words.
use crate::{Card, group, key};
use stube_content_lines::{Line, unescape};

/// Labels that vCard 3.0 has types for, with those types. Others are written as text.
const PHONES: &[(&str, &[&str])] = &[
    ("mobile", &["CELL"]),
    ("home fax", &["HOME", "FAX"]),
    ("work fax", &["WORK", "FAX"]),
    ("fax", &["FAX"]),
    ("main", &["MAIN"]),
    ("pager", &["PAGER"]),
    ("home", &["HOME"]),
    ("work", &["WORK"]),
    ("other", &["OTHER"]),
];
const PLACES: &[(&str, &[&str])] = &[
    ("home", &["HOME"]),
    ("work", &["WORK"]),
    ("other", &["OTHER"]),
];

/// The labels with types of their own for a property, the most specific first.
pub(crate) fn known(property: &str) -> &'static [(&'static str, &'static [&'static str])] {
    if property.eq_ignore_ascii_case("TEL") {
        PHONES
    } else {
        PLACES
    }
}

/// The values of every `TYPE`, also written as `TYPE=a,b` or, as in vCard 2.1, alone.
pub(crate) fn types<'l>(line: &'l Line<'_>) -> impl Iterator<Item = &'l str> {
    line.params().flat_map(|(name, value)| {
        let list = if name.eq_ignore_ascii_case("TYPE") {
            value
        } else if value.is_empty() {
            name
        } else {
            ""
        };
        list.split(',').map(str::trim).filter(|t| !t.is_empty())
    })
}

/// One spelling for a label that is known, and the person's own words otherwise.
pub(crate) fn spelled(text: &str) -> Option<String> {
    let text = text.trim();
    // Phones write their built-in labels as `_$!<Mobile>!$_`.
    let text = text
        .strip_prefix("_$!<")
        .and_then(|text| text.strip_suffix(">!$_"))
        .unwrap_or(text);
    let lower = match text.to_lowercase().as_str() {
        "" => return None,
        "cell" => "mobile".to_owned(),
        "homepage" => return Some("Home page".to_owned()),
        "homefax" => "home fax".to_owned(),
        "workfax" => "work fax".to_owned(),
        other => other.to_owned(),
    };
    let known = PHONES.iter().any(|(label, _)| *label == lower);
    Some(if known { lower } else { text.to_owned() })
}

impl Card<'_> {
    pub(crate) fn label_of(&self, line: &Line<'_>) -> Option<String> {
        self.own_label(line)
            .and_then(|label| spelled(&unescape(label.value()?)))
            .or_else(|| {
                let types: Vec<_> = types(line).collect();
                let has = |wanted: &&str| types.iter().any(|t| t.eq_ignore_ascii_case(wanted));
                known(key(line))
                    .iter()
                    .find(|(_, wanted)| wanted.iter().all(has))
                    .map(|(label, _)| (*label).to_owned())
            })
    }

    /// The line that holds the person's own words for this one.
    pub(crate) fn own_label(&self, line: &Line<'_>) -> Option<&Line<'_>> {
        let at = self.labels.get(&group(line)?.to_ascii_uppercase())?;
        self.lines.get(*at)
    }
}
