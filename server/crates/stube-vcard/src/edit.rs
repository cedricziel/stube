//! Changing a card line by line. Every line that a change does not name keeps its bytes, its
//! folding and its place.
use crate::{
    Card, ContactAddress, ContactAddressChange, ContactChange, ContactEntry, ContactEntryChange,
    ContactFields, Fault, MAX_CARD_BYTES, Refused, group, key,
    label::{known, spelled},
    photo::{Photo, Unusable},
    read::{is_day, split},
};
use std::collections::{HashMap, HashSet};
use stube_content_lines::{Line, escape, fold};

const MOST_ENTRIES: usize = 100;
const LONGEST_NAME: usize = 256;
const LONGEST_NUMBER: usize = 64;
const LONGEST_LABEL: usize = 64;
const LONGEST_PART: usize = 500;
const LONGEST_NOTES: usize = 20_000;

/// The types that a label stands for. Others, such as `VOICE`, say something else.
const LABEL_TYPES: &[&str] = &[
    "CELL", "IPHONE", "HOME", "WORK", "FAX", "MAIN", "PAGER", "OTHER",
];

/// One line to write, in the raw text of its parts.
pub(crate) struct Written {
    /// With the group before it.
    pub(crate) name: String,
    pub(crate) params: Vec<String>,
    pub(crate) value: String,
}

impl Written {
    pub(crate) fn new(name: &str, value: &str) -> Self {
        Self {
            name: name.to_owned(),
            params: Vec::new(),
            value: escape(value),
        }
    }

    pub(crate) fn of(line: &Line<'_>) -> Self {
        let value = line.value().unwrap_or_default();
        let header = &line.text[..line.text.len() - value.len() - 1];
        let (mut quoted, mut parts) = (false, vec![String::new()]);
        for c in header.chars() {
            quoted ^= c == '"';
            match parts.last_mut() {
                Some(part) if c != ';' || quoted => part.push(c),
                _ => parts.push(String::new()),
            }
        }
        let name = parts.remove(0);
        Self {
            name,
            params: parts,
            value: value.to_owned(),
        }
    }

    /// Leaves out a parameter that described the old value.
    pub(crate) fn without(&mut self, name: &str, value: Option<&str>) {
        self.params.retain(|param| {
            let (n, v) = param.split_once('=').unwrap_or((param, ""));
            !n.eq_ignore_ascii_case(name)
                || value.is_some_and(|value| !v.trim_matches('"').eq_ignore_ascii_case(value))
        });
    }

    /// Leaves out what an older label said.
    fn without_label_types(&mut self) {
        let labels = |kind: &str| {
            LABEL_TYPES
                .iter()
                .any(|t| t.eq_ignore_ascii_case(kind.trim()))
        };
        self.params = std::mem::take(&mut self.params)
            .into_iter()
            .filter_map(|param| {
                let Some((name, list)) = param.split_once('=') else {
                    return (!labels(&param)).then_some(param);
                };
                if !name.eq_ignore_ascii_case("TYPE") {
                    return Some(param);
                }
                let all: Vec<_> = list.trim_matches('"').split(',').collect();
                let kept: Vec<_> = all.iter().copied().filter(|kind| !labels(kind)).collect();
                if kept.len() == all.len() {
                    return Some(param);
                }
                (!kept.is_empty()).then(|| format!("{name}={}", kept.join(",")))
            })
            .collect();
    }

    pub(crate) fn key(&self) -> &str {
        self.name
            .rsplit_once('.')
            .map_or(&self.name, |(_, key)| key)
    }

    /// The whole line before it is folded.
    pub(crate) fn text(&self) -> String {
        let mut text = self.name.clone();
        for param in &self.params {
            text.push(';');
            text.push_str(param);
        }
        text.push(':');
        text.push_str(&self.value);
        text
    }

    pub(crate) fn line(&self) -> String {
        fold(&self.text())
    }
}

/// Lines that only describe the entry of their group.
const COMPANIONS: &[&str] = &["X-ABLabel", "X-ABADR", "LABEL"];

/// The lines that one group ties together.
#[derive(Default)]
struct Group {
    /// The label and what else describes the entry: its country and its text for an envelope.
    companions: Vec<usize>,
    /// The entries. A program can tie more than one to the same label.
    entries: usize,
}

struct Editor<'c, 'a> {
    card: &'c Card<'a>,
    groups: HashMap<String, Group>,
    items: u32,
    /// New text for a line, or nothing to remove it.
    lines: HashMap<usize, Option<Written>>,
    /// Lines to add behind one of the card.
    after: HashMap<usize, String>,
    faults: Vec<Fault>,
}

fn is_label(line: &Line<'_>) -> bool {
    key(line).eq_ignore_ascii_case("X-ABLabel")
}

impl<'c, 'a> Editor<'c, 'a> {
    fn new(card: &'c Card<'a>) -> Self {
        let mut groups: HashMap<String, Group> = HashMap::new();
        for (at, line) in card.lines.iter().enumerate() {
            if let Some(name) = group(line) {
                let group = groups.entry(name.to_ascii_uppercase()).or_default();
                if COMPANIONS.iter().any(|c| key(line).eq_ignore_ascii_case(c)) {
                    group.companions.push(at);
                } else {
                    group.entries += 1;
                }
            }
        }
        Self {
            card,
            groups,
            items: 0,
            lines: HashMap::new(),
            after: HashMap::new(),
            faults: Vec::new(),
        }
    }

    fn fault(&mut self, pointer: impl Into<String>, detail: &'static str) {
        self.faults.push(Fault {
            pointer: pointer.into(),
            detail,
        });
    }

    /// Text as it is saved, or nothing and a fault.
    fn text(&mut self, pointer: &str, text: &str, longest: usize, lines: bool) -> Option<String> {
        let text = text.replace("\r\n", "\n");
        let text = text.trim();
        let hidden = |c: char| {
            (c.is_control() && c != '\t' && !(lines && c == '\n'))
                || matches!(c, '\u{fffe}' | '\u{ffff}')
        };
        if text.chars().count() > longest {
            self.fault(pointer, "This is too long. Shorten it.");
        } else if text.contains(hidden) {
            self.fault(pointer, "Remove the line breaks and hidden characters.");
        } else {
            return Some(text.to_owned());
        }
        None
    }

    /// The place of every line with this name.
    fn places(&self, name: &str) -> Vec<usize> {
        let lines = self.card.lines.iter().enumerate();
        lines
            .filter(|(_, line)| key(line).eq_ignore_ascii_case(name))
            .map(|(at, _)| at)
            .collect()
    }

    fn group(&self, at: usize) -> Option<&Group> {
        self.groups
            .get(&group(&self.card.lines[at])?.to_ascii_uppercase())
    }

    /// Removes a line. The last entry of a group takes the label with it.
    fn remove(&mut self, at: usize) {
        self.leave(at);
        self.lines.insert(at, None);
    }

    /// Counts an entry out of its group.
    fn leave(&mut self, at: usize) {
        let Some(name) = group(&self.card.lines[at]).map(str::to_ascii_uppercase) else {
            return;
        };
        let Some(group) = self.groups.get_mut(&name) else {
            return;
        };
        group.entries = group.entries.saturating_sub(1);
        if group.entries == 0 {
            for at in &group.companions {
                self.lines.insert(*at, None);
            }
        }
    }

    /// Removes what described an address before it changed.
    fn outdated(&mut self, at: usize, country: bool) {
        let lines = &self.card.lines;
        let is = |at: &usize, name: &str| key(&lines[*at]).eq_ignore_ascii_case(name);
        let mut old: Vec<_> = self
            .group(at)
            .filter(|group| group.entries == 1)
            .into_iter()
            .flat_map(|group| &group.companions)
            .copied()
            .filter(|at| is(at, "LABEL") || (country && is(at, "X-ABADR")))
            .collect();
        // Without a group, only a single one is surely about this address.
        if let ([_], [label]) = (&*self.places("ADR"), &*self.places("LABEL")) {
            old.push(*label);
        }
        for at in old {
            self.lines.insert(at, None);
        }
    }

    /// Adds a line behind the last one of its kind.
    fn add(&mut self, last: Option<usize>, text: &str) {
        let lines = &self.card.lines;
        let mut at = last.unwrap_or(lines.len() - 2);
        if let Some(name) = last.and_then(|at| group(&lines[at])) {
            while lines
                .get(at + 1)
                .and_then(group)
                .is_some_and(|next| next.eq_ignore_ascii_case(name))
            {
                at += 1;
            }
        }
        self.after.entry(at).or_default().push_str(text);
    }

    /// Gives a line its label. Returns the line with new own words, if there is one.
    fn relabel(&mut self, line: &mut Written, at: Option<usize>, label: &str) -> Option<String> {
        line.without_label_types();
        let labels = known(line.key());
        let types = labels.iter().find(|(known, _)| *known == label);
        let mut own: Vec<_> = Vec::new();
        let mut alone = false;
        if let Some(group) = at.and_then(|at| self.group(at)) {
            let lines = &self.card.lines;
            own.extend(group.companions.iter().filter(|at| is_label(&lines[**at])));
            alone = group.entries == 1;
        }
        if label.is_empty() || types.is_some() {
            for kind in types.into_iter().flat_map(|(_, types)| *types) {
                line.params.push(format!("TYPE={kind}"));
            }
            if alone {
                for at in own {
                    self.lines.insert(at, None);
                }
            } else if !own.is_empty() {
                line.name = line.key().to_owned();
                if let Some(at) = at {
                    self.leave(at);
                }
            }
            return None;
        }
        if let Some(at) = own.first().filter(|_| alone) {
            let mut words = Written::of(&self.card.lines[*at]);
            words.value = escape(label);
            self.lines.insert(*at, Some(words));
            return None;
        }
        if !alone {
            let item = loop {
                self.items += 1;
                let item = format!("item{}", self.items);
                if !self.groups.contains_key(&item.to_ascii_uppercase()) {
                    break item;
                }
            };
            line.name = format!("{item}.{}", line.key());
            if let Some(at) = at {
                self.leave(at);
            }
        }
        let group = line.name.rsplit_once('.').map_or("", |(group, _)| group);
        Some(Written::new(&format!("{group}.X-ABLabel"), label).line())
    }

    /// The label to save when it is not the one that is there.
    fn label(&mut self, at: &str, new: Option<&str>, old: Option<&str>) -> Option<String> {
        let label = self.text(&format!("{at}/label"), new?, LONGEST_LABEL, false)?;
        let label = spelled(&label).unwrap_or_default();
        (label != old.unwrap_or_default()).then_some(label)
    }

    /// Takes one entry of a list that keeps its line. Returns its place in the card.
    fn kept(&mut self, at: &str, id: u32, places: &mut [Option<usize>]) -> Option<usize> {
        let place = usize::try_from(id).ok().and_then(|id| places.get_mut(id));
        let place = place.and_then(Option::take);
        if place.is_none() {
            self.fault(
                format!("{at}/id"),
                "Name an entry of this revision, and each one once.",
            );
        }
        place
    }

    /// Writes one list. `write` makes the new line of an entry, or nothing to keep the old.
    fn list<T>(
        &mut self,
        name: &str,
        field: &str,
        new: &[T],
        id: impl Fn(&T) -> Option<u32>,
        mut write: impl FnMut(&mut Self, &str, &T, Option<usize>),
    ) {
        let all = self.places(name);
        let mut places: Vec<_> = all.iter().copied().map(Some).collect();
        let added = new.iter().filter(|entry| id(entry).is_none()).count();
        if added > MOST_ENTRIES || new.len() > MOST_ENTRIES.max(all.len()) {
            self.fault(format!("/{field}"), "These are too many. Remove some.");
            return;
        }
        for (n, entry) in new.iter().enumerate() {
            let at = format!("/{field}/{n}");
            match id(entry) {
                Some(id) => {
                    if let Some(place) = self.kept(&at, id, &mut places) {
                        write(self, &at, entry, Some(place));
                    }
                }
                None => write(self, &at, entry, None),
            }
        }
        for place in places.into_iter().flatten() {
            if name == "ADR" {
                self.outdated(place, true);
            }
            self.remove(place);
        }
    }

    /// Saves a line that is new, or that was changed in its place.
    fn write(&mut self, mut line: Written, place: Option<usize>, label: Option<&str>) {
        let words = label.and_then(|label| self.relabel(&mut line, place, label));
        let words = words.unwrap_or_default();
        if let Some(at) = place {
            self.lines.insert(at, Some(line));
            self.after.entry(at).or_default().push_str(&words);
        } else {
            let last = self.places(line.key()).last().copied();
            self.add(last, &format!("{}{words}", line.line()));
        }
    }

    fn entries(
        &mut self,
        name: &str,
        field: &str,
        new: &[ContactEntryChange],
        old: &[ContactEntry],
    ) {
        let phone = name == "TEL";
        self.list(
            name,
            field,
            new,
            |entry| entry.id,
            |to, at, entry, place| {
                let old = place.and(entry.id).and_then(|id| old.get(id as usize));
                let label = old.and_then(|old| old.label.as_deref());
                let label = to.label(at, entry.label.as_deref(), label);
                let pointer = format!("{at}/value");
                let shown = old.map(|old| old.value.as_str());
                let value = entry.value.as_deref().map(str::trim);
                let value = match value.or(shown) {
                    Some(value) if Some(value) == shown => None,
                    Some(value) if !value.is_empty() => {
                        let longest = if phone { LONGEST_NUMBER } else { LONGEST_NAME };
                        let Some(value) = to.text(&pointer, value, longest, false) else {
                            return;
                        };
                        let (person, host) = value.split_once('@').unwrap_or_default();
                        let mail = !person.is_empty()
                            && !host.is_empty()
                            && !host.contains('@')
                            && !value.contains(char::is_whitespace);
                        if phone && !value.contains(|c: char| c.is_numeric()) {
                            to.fault(pointer, "Enter a phone number with digits.");
                            return;
                        }
                        if !phone && !mail {
                            to.fault(pointer, "Enter an address such as name@example.com.");
                            return;
                        }
                        Some(value)
                    }
                    _ => {
                        to.fault(pointer, "Enter a value, or remove this entry.");
                        return;
                    }
                };
                if value.is_some() && old.is_some_and(|old| !old.readable) {
                    to.fault(
                        pointer,
                        "Another app saved this in its own form. Keep or remove it.",
                    );
                    return;
                }
                let mut line = match place {
                    Some(_) if value.is_none() && label.is_none() => return,
                    Some(at) => Written::of(&to.card.lines[at]),
                    None => Written::new(name, ""),
                };
                if place.is_none() && !phone {
                    line.params.push("TYPE=INTERNET".into());
                }
                if let Some(value) = value {
                    line.value = escape(&value);
                    // Another way to write the old number, and an account that has it.
                    line.without("VALUE", Some("uri"));
                    line.without("WAID", None);
                }
                to.write(line, place, label.as_deref());
            },
        );
    }

    fn addresses(&mut self, new: &[ContactAddressChange], old: &[ContactAddress]) {
        self.list(
            "ADR",
            "addresses",
            new,
            |address| address.id,
            |to, at, new, place| {
                let none = ContactAddress::default();
                let old = place.and(new.id).and_then(|id| old.get(id as usize));
                let shown = old.unwrap_or(&none);
                let label = to.label(at, new.label.as_deref(), shown.label.as_deref());
                let mut line = match place {
                    Some(at) => Written::of(&to.card.lines[at]),
                    None => Written::new("ADR", ""),
                };
                let mut parts = [
                    ("po_box", &new.po_box, &shown.po_box),
                    ("extended", &new.extended, &shown.extended),
                    ("street", &new.street, &shown.street),
                    ("city", &new.city, &shown.city),
                    ("region", &new.region, &shown.region),
                    ("postal_code", &new.postal_code, &shown.postal_code),
                    ("country", &new.country, &shown.country),
                ]
                .map(|(name, new, old)| (name, new.as_deref().map(str::trim), old.as_str()));
                for (name, new, old) in &mut parts {
                    let changed = new.filter(|new| new != old);
                    *new = None;
                    if let Some(text) = changed {
                        let pointer = format!("{at}/{name}");
                        if place.is_some() && !shown.readable {
                            to.fault(
                                pointer,
                                "Another app saved this in its own form. Keep or remove it.",
                            );
                            return;
                        }
                        if to
                            .text(&pointer, text, LONGEST_PART, *name == "street")
                            .is_none()
                        {
                            return;
                        }
                        *new = Some(text);
                    }
                }
                let empty = |(_, new, old): &(_, Option<&str>, &str)| new.unwrap_or(old).is_empty();
                let changed = parts.iter().any(|(_, new, _)| new.is_some());
                if (place.is_none() || changed) && parts.iter().all(empty) {
                    to.fault(at, "Enter an address, or remove this entry.");
                    return;
                }
                if changed {
                    line.value = replaced(&line.value, &parts.map(|(_, new, _)| new));
                    if let Some(at) = place {
                        to.outdated(at, parts[6].1.is_some());
                    }
                } else if label.is_none() {
                    return;
                }
                to.write(line, place, label.as_deref());
            },
        );
    }

    /// Writes the first line of a kind that a card has once. An empty value removes it.
    fn single(&mut self, name: &str, value: &str, edit: impl FnOnce(&mut Written)) {
        match self.places(name).first() {
            Some(at) if value.is_empty() => self.remove(*at),
            Some(at) => {
                let mut line = Written::of(&self.card.lines[*at]);
                edit(&mut line);
                self.lines.insert(*at, Some(line));
            }
            None if value.is_empty() => {}
            None => {
                let mut line = Written::new(name, "");
                edit(&mut line);
                self.add(None, &line.line());
            }
        }
    }

    /// Puts a picture in the place of the one that is there. A card has one.
    fn photo(&mut self, text: &str) -> Result<(), Refused> {
        let new = match text {
            "" => None,
            text => match Photo::read(text) {
                Ok(photo) => Some(photo),
                Err(Unusable::TooLarge) => return Err(Refused::TooLarge),
                Err(Unusable::Unknown) => {
                    self.fault("/photo", "Choose a JPEG, PNG, GIF or WebP picture.");
                    return Ok(());
                }
            },
        };
        if new.is_some() && new == self.card.photo() {
            return Ok(());
        }
        let places = self.places("PHOTO");
        for at in places.iter().skip(usize::from(new.is_some())) {
            self.remove(*at);
        }
        if let Some(new) = new {
            self.single("PHOTO", "kept when empty", |line| {
                // What the old line said was about the old picture, such as its crop.
                let (kind, data) = new.written();
                line.params = vec!["ENCODING=b".into(), kind];
                line.value = data;
            });
        }
        Ok(())
    }

    /// A single field when it differs from what is there.
    fn changed(
        &mut self,
        (field, longest): (&str, usize),
        new: Option<&str>,
        old: &str,
        unreadable: &[String],
    ) -> Option<String> {
        let pointer = format!("/{field}");
        let text = self.text(&pointer, new?, longest, field == "notes")?;
        if text == old {
            return None;
        }
        if unreadable.iter().any(|name| name == field) {
            self.fault(pointer, "Another app saved this in its own form.");
            return None;
        }
        Some(text)
    }

    fn singles(&mut self, change: &ContactChange, now: &ContactFields) -> String {
        let field = |to: &mut Self, name, longest, new: &Option<String>, old: &str| {
            to.changed((name, longest), new.as_deref(), old, &now.unreadable)
        };
        let old = |text: &Option<String>| text.clone().unwrap_or_default();
        let title = field(
            self,
            "job_title",
            LONGEST_NAME,
            &change.job_title,
            &old(&now.job_title),
        );
        if let Some(title) = title {
            self.single("TITLE", &title, |line| line.value = escape(&title));
        }
        let notes = field(
            self,
            "notes",
            LONGEST_NOTES,
            &change.notes,
            &old(&now.notes),
        );
        if let Some(notes) = notes {
            self.single("NOTE", &notes, |line| line.value = escape(&notes));
        }
        if let Some(day) = field(self, "birthday", 10, &change.birthday, &old(&now.birthday)) {
            if !day.is_empty() && !is_day(&day) {
                self.fault("/birthday", "Enter a day such as 1985-04-12, or --04-12.");
            }
            self.single("BDAY", &day, |line| {
                line.without("X-APPLE-OMIT-YEAR", None);
                line.without("VALUE", None);
                line.value.clone_from(&day);
                if let Some(day) = day.strip_prefix("--") {
                    // vCard 3.0 has no day without a year. Phones write it like this.
                    line.params.push("X-APPLE-OMIT-YEAR=1604".into());
                    line.value = format!("1604-{day}");
                }
                line.params.push("VALUE=date".into());
            });
        }
        let company = field(
            self,
            "company",
            LONGEST_NAME,
            &change.company,
            &old(&now.company),
        );
        if let Some(company) = &company {
            let at = self.places("ORG").first().copied();
            let units = at.and_then(|at| self.card.lines[at].value()).unwrap_or("");
            let written = replaced(units, &[Some(company)]);
            // The department stays when only the company goes.
            let rest = written.trim_matches(';').trim();
            self.single("ORG", rest, |line| line.value.clone_from(&written));
        }
        company.unwrap_or_else(|| old(&now.company))
    }

    /// Writes the parts of the name and the name that lists show.
    fn names(&mut self, change: &ContactChange, now: &ContactFields, fresh: bool, other: &[&str]) {
        let old = [
            &now.last_name,
            &now.first_name,
            &now.middle_name,
            &now.prefix,
            &now.suffix,
        ]
        .map(String::as_str);
        let new = [
            ("last_name", &change.last_name),
            ("first_name", &change.first_name),
            ("middle_name", &change.middle_name),
            ("prefix", &change.prefix),
            ("suffix", &change.suffix),
        ];
        let mut parts = old.map(str::to_owned);
        let mut edits = [const { None }; 5];
        for (n, (field, text)) in new.into_iter().enumerate() {
            let new = self.changed((field, LONGEST_NAME), text.as_deref(), old[n], &[]);
            if let Some(new) = new {
                if now.unreadable.iter().any(|name| name == "name_parts") {
                    self.fault(
                        format!("/{field}"),
                        "Another app saved this in its own form.",
                    );
                }
                parts[n].clone_from(&new);
                edits[n] = Some(new);
            }
        }
        let given = change.name.as_deref().map(str::trim);
        if fresh && parts.iter().all(String::is_empty) {
            // A name without parts, as assistants and the older form send it.
            edits[0] = given.filter(|name| !name.is_empty()).map(str::to_owned);
        }
        if edits.iter().any(Option::is_some) {
            let value = self.card.name_value();
            let value = replaced(value, &edits.each_ref().map(Option::as_deref));
            self.single("N", "kept when empty", |line| line.value = value);
        }
        let new = parts.each_ref().map(String::as_str);
        let made = |parts: [&str; 5]| {
            let full = arranged(parts, 0);
            let mut names = std::iter::once(full.as_str()).chain(other.iter().copied());
            names.find(|name| !name.is_empty()).map(str::to_owned)
        };
        let name = match given {
            Some("") => made(new),
            Some(name) => self.changed(
                ("name", LONGEST_NAME),
                Some(name),
                &now.name,
                &now.unreadable,
            ),
            None if fresh => made(new),
            // The name follows its parts for as long as it is made of them.
            None if new != old => (0..ARRANGEMENTS)
                .find(|way| arranged(old, *way) == now.name)
                .and_then(|way| Some(arranged(new, way)).filter(|name| !name.is_empty()))
                .or_else(|| {
                    (now.name.is_empty() || arranged(old, 0) == now.name).then(|| made(new))?
                }),
            None if new.iter().all(|part| part.is_empty())
                && now.company.as_deref() == Some(now.name.as_str()) =>
            {
                made(new)
            }
            None => None,
        };
        match name {
            Some(name) if name != now.name => {
                self.single("FN", &name, |line| line.value = escape(&name));
            }
            None if fresh || given == Some("") => {
                self.fault(
                    "/name",
                    "Enter a name, a company, an email address or a number.",
                );
            }
            _ => {}
        }
    }

    fn finished(&self) -> String {
        let source = self.card.source;
        let mut text = String::with_capacity(source.len() + 1024);
        let mut done = 0;
        // Added lines end like the others of the card.
        let ends = |new: String| {
            if source.contains("\r\n") {
                new
            } else {
                new.replace("\r\n", "\n")
            }
        };
        for (at, line) in self.card.lines.iter().enumerate() {
            text.push_str(&source[done..line.range.start]);
            match self.lines.get(&at) {
                None => text.push_str(&source[line.range.clone()]),
                Some(Some(new)) => text.push_str(&ends(new.line())),
                Some(None) => {}
            }
            if let Some(new) = self.after.get(&at) {
                text.push_str(&ends(new.clone()));
            }
            done = line.range.end;
        }
        text.push_str(&source[done..]);
        text
    }
}

/// A value of several parts with some of them replaced. The others keep their bytes.
fn replaced(value: &str, new: &[Option<&str>]) -> String {
    let old = split(value, ';');
    (0..old.len().max(new.len()))
        .map(|n| match new.get(n).copied().flatten() {
            Some(text) => escape(text),
            None => old.get(n).copied().unwrap_or_default().to_owned(),
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// The ways in which programs make a name of its parts.
const ARRANGEMENTS: usize = 24;

/// The first way has every part. The others leave some out or begin with the last name.
pub(crate) fn arranged([last, first, middle, prefix, suffix]: [&str; 5], way: usize) -> String {
    let with = |bit: usize, part| if way & bit == 0 { part } else { "" };
    let (prefix, middle, suffix) = (with(1, prefix), with(2, middle), with(4, suffix));
    let family = format!("{last},");
    let order = match way / 8 {
        0 => [prefix, first, middle, last, suffix],
        1 => [prefix, last, first, middle, suffix],
        _ if last.is_empty() => [prefix, first, middle, suffix, ""],
        _ => [&family, prefix, first, middle, suffix],
    };
    let parts: Vec<_> = order.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join(" ")
}

/// The first value that a list has after the change.
fn first<'t>(new: Option<&'t [ContactEntryChange]>, old: &'t [ContactEntry]) -> &'t str {
    let kept = |id: u32| old.get(id as usize).map(|entry| entry.value.as_str());
    match new {
        Some(new) => new
            .first()
            .and_then(|entry| entry.value.as_deref().or_else(|| kept(entry.id?)))
            .unwrap_or_default()
            .trim(),
        None => old.first().map_or("", |entry| &entry.value),
    }
}

fn changed(
    card: &Card<'_>,
    change: &ContactChange,
    fresh: bool,
    time: &str,
) -> Result<String, Refused> {
    let now = card.fields();
    let mut to = Editor::new(card);
    let company = to.singles(change, &now);
    let (phones, emails) = (change.phones.as_deref(), change.emails.as_deref());
    let other = [
        &company,
        first(emails, &now.emails),
        first(phones, &now.phones),
    ];
    to.names(change, &now, fresh, &other);
    if let Some(phones) = phones {
        to.entries("TEL", "phones", phones, &now.phones);
    }
    if let Some(emails) = emails {
        to.entries("EMAIL", "emails", emails, &now.emails);
    }
    if let Some(addresses) = &change.addresses {
        to.addresses(addresses, &now.addresses);
    }
    if let Some(photo) = &change.photo {
        to.photo(photo)?;
    }
    if !to.faults.is_empty() {
        let mut seen = HashSet::new();
        to.faults.retain(|fault| seen.insert(fault.pointer.clone()));
        return Err(Refused::Fields(to.faults));
    }
    let mut text = to.finished();
    // Programs that compare the time of two versions must see that this one is newer.
    if text != card.source && !to.places("REV").is_empty() {
        to.single("REV", time, |line| {
            line.without("VALUE", None);
            time.clone_into(&mut line.value);
        });
        text = to.finished();
    }
    if text.len() > MAX_CARD_BYTES {
        return Err(Refused::TooLarge);
    }
    // A card that cannot be read again would be lost to every program.
    if Card::parse(&text).is_none() {
        return Err(Refused::Fields(vec![Fault {
            pointer: String::new(),
            detail: "This contact cannot be saved like this.",
        }]));
    }
    Ok(text)
}

impl Card<'_> {
    /// The card with these fields changed and every other line as it is. Only `REV`, when the
    /// card has one, becomes `time`, such as `2027-01-31T10:00:00Z`.
    ///
    /// # Errors
    /// Names each field that cannot be saved, or says that the card would be too large.
    pub fn changed(&self, change: &ContactChange, time: &str) -> Result<String, Refused> {
        changed(self, change, false, time)
    }

    fn name_value(&self) -> &str {
        self.single(&["N"]).and_then(Line::value).unwrap_or("")
    }
}

/// A new card with these fields.
///
/// # Errors
/// Names each field that cannot be saved. Something must give the contact a name.
pub fn create(uid: &str, change: &ContactChange) -> Result<String, Refused> {
    let uid = escape(uid);
    let empty =
        format!("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{uid}\r\nFN:{uid}\r\nN:;;;;\r\nEND:VCARD\r\n");
    let card = Card::parse(&empty).ok_or_else(|| Refused::Fields(Vec::new()))?;
    changed(&card, change, true, "")
}
