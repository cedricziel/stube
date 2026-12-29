//! Joins the stored events of a calendar into the one file that other programs import.
use crate::{
    file::{push_lines, zone_digest, zones_of},
    zone_text,
    zones::Clock,
};
use jiff::{Timestamp, civil::date, tz::TimeZone};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
};
use stube_content_lines::{Line, fold, lines};

type Digest = [u8; 32];

/// The time zones of one file, while it is written. The caller first shows it every event
/// with [`Self::note`], then writes [`Self::head`], each [`Self::event`] and [`Self::END`].
///
/// The lines of an event stay as they are. A zone that every program knows is defined once,
/// for all the years in which the events use it. One that a program made up stays as it is.
/// When another event uses its name for other clocks, one of the two gets a new name.
pub struct JoinedFile {
    now: Timestamp,
    /// The first year in which an event uses each known zone.
    known: BTreeMap<String, i16>,
    /// The name in the file of each other zone, by its name and definition in the event.
    names: HashMap<(String, Option<Digest>), String>,
    taken: HashSet<String>,
    /// The last number that was added to a name.
    numbers: HashMap<String, usize>,
}

impl std::fmt::Debug for JoinedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinedFile").finish_non_exhaustive()
    }
}

impl JoinedFile {
    /// What stands after the last event.
    pub const END: &'static str = "END:VCALENDAR\r\n";

    /// Starts a file. The rules of `now` hold for the years to come.
    #[must_use]
    pub fn new(now: Timestamp) -> Self {
        Self {
            now,
            known: BTreeMap::new(),
            names: HashMap::new(),
            taken: HashSet::new(),
            numbers: HashMap::new(),
        }
    }

    /// Finds since when this event uses each zone.
    pub fn note(&mut self, source: &str) {
        for (zone, year) in Parts::of(source).used {
            if known(&zone).is_some() {
                let first = self.known.entry(zone).or_insert(year);
                *first = year.min(*first);
            }
        }
    }

    /// The first lines of the file, with the zones that every program knows.
    #[must_use]
    pub fn head(&self) -> String {
        let mut text =
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Calendar//EN\r\n".to_owned();
        for (name, year) in &self.known {
            text.extend(self.definition(name, *year));
        }
        text
    }

    /// The lines of one stored event, after those of the zones that it is the first to use.
    #[must_use]
    pub fn event(&mut self, source: &str) -> String {
        let parts = Parts::of(source);
        let mut text = String::with_capacity(source.len());
        let mut renamed = HashMap::new();
        for (zone, year) in parts.used {
            if known(&zone).is_some() {
                // It was saved after the others were noted.
                if !self.known.contains_key(&zone) {
                    text.extend(self.definition(&zone, year));
                    self.known.insert(zone, year);
                }
                continue;
            }
            let defined = parts.zones.get(&zone);
            let (name, first) = self.name(&zone, defined.map(|(digest, _)| *digest));
            if name != zone {
                renamed.insert(zone.clone(), name);
            }
            if let Some((_, range)) = defined.filter(|_| first) {
                rename(&mut text, &source[range.clone()], &renamed);
            }
        }
        for event in parts.events {
            rename(&mut text, &source[event], &renamed);
        }
        text
    }

    fn definition(&self, name: &str, year: i16) -> Option<String> {
        let zone = known(name)?;
        let first = date(year, 1, 1).at(0, 0, 0, 0);
        let first = TimeZone::UTC.to_timestamp(first).ok()?;
        zone_text::since(name, &zone, first, self.now.max(first))
    }

    /// What a zone is called in the file, and whether this is its first event. No other
    /// zone has that name.
    fn name(&mut self, zone: &str, defined: Option<Digest>) -> (String, bool) {
        let key = (zone.to_owned(), defined);
        if let Some(name) = self.names.get(&key) {
            return (name.clone(), false);
        }
        let mut name = zone.to_owned();
        let number = self.numbers.entry(name.clone()).or_insert(1);
        while self.taken.contains(&name) || known(&name).is_some() {
            *number += 1;
            name = format!("{zone}-{number}");
        }
        self.taken.insert(name.clone());
        self.names.insert(key, name.clone());
        (name, true)
    }
}

fn known(name: &str) -> Option<TimeZone> {
    match Clock::named(name)? {
        Clock::Known(zone) => Some(zone),
        Clock::File(_) => None,
    }
}

/// What the file takes from a stored event.
#[derive(Default)]
struct Parts {
    events: Vec<Range<usize>>,
    /// The definition of each zone.
    zones: HashMap<String, (Digest, Range<usize>)>,
    /// The first year in which the events use each zone.
    used: BTreeMap<String, i16>,
}

impl Parts {
    fn of(source: &str) -> Self {
        let mut parts = Self::default();
        let (mut depth, mut start, mut open) = (0_usize, 0, String::new());
        let mut zone = None;
        for line in lines(source) {
            let name = line.name().to_ascii_uppercase();
            if name == "BEGIN" {
                depth += 1;
                if depth == 2 {
                    start = line.range.start;
                    open = line.value().unwrap_or_default().to_ascii_uppercase();
                    zone = None;
                }
            }
            match open.as_str() {
                "VEVENT" if depth >= 2 => {
                    for zone in zones_of(std::iter::once(line.clone())) {
                        let year = first_year(line.value().unwrap_or_default());
                        let first = parts.used.entry(zone).or_insert(year);
                        *first = year.min(*first);
                    }
                }
                "VTIMEZONE" if depth == 2 && name == "TZID" => {
                    zone = line.value().map(str::to_owned);
                }
                _ => {}
            }
            if name != "END" {
                continue;
            }
            if depth == 2 {
                let range = start..line.range.end;
                match (open.as_str(), zone.take()) {
                    ("VEVENT", _) => parts.events.push(range),
                    ("VTIMEZONE", Some(zone)) => {
                        let digest = zone_digest(&source[range.clone()]);
                        parts.zones.entry(zone).or_insert((digest, range));
                    }
                    _ => {}
                }
                open.clear();
            }
            depth = depth.saturating_sub(1);
        }
        parts
    }
}

/// The first year among the times of a line.
fn first_year(value: &str) -> i16 {
    let years = value.split([',', '/']);
    let years = years.filter_map(|time| time.get(..4)?.parse::<i16>().ok());
    // Before 1900, clocks showed the time of each place.
    years.min().unwrap_or(1970).clamp(1900, 2200)
}

/// Copies whole lines, with other names for these zones.
fn rename(text: &mut String, source: &str, names: &HashMap<String, String>) {
    if names.is_empty() {
        push_lines(text, source);
        return;
    }
    for line in lines(source) {
        match renamed(&line, names) {
            Some(line) => text.push_str(&fold(&line)),
            None => push_lines(text, &source[line.range]),
        }
    }
}

fn renamed(line: &Line<'_>, names: &HashMap<String, String>) -> Option<String> {
    let old = if line.name().eq_ignore_ascii_case("TZID") {
        line.value()?
    } else {
        let mut params = line.params();
        params
            .find(|(name, _)| name.eq_ignore_ascii_case("TZID"))?
            .1
    };
    let new = names.get(old)?;
    // `old` is a part of the line, and its quotes stay around the new name.
    let at = old.as_ptr().addr() - line.text.as_ptr().addr();
    let (before, after) = (&line.text[..at], &line.text[at + old.len()..]);
    Some(format!("{before}{new}{after}"))
}
