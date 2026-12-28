//! Splits the file that another calendar program exported into one resource for each event,
//! as [`Resource`] stores them. The lines of an event stay as they are in the file.
use crate::{Budget, MAX_BYTES, MAX_CHANGED_DAYS, MAX_LINES, Resource, Span, zones::Clock};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
};
use stube_content_lines::{Line, lines, unescape};

/// The largest file that is read.
pub const MAX_FILE_BYTES: usize = 32 << 20;
pub(crate) const MAX_COMPONENTS: usize = 50_000;
/// The most characters of a title in a report.
const MAX_TITLE: usize = 100;
/// The parts that stand directly in a calendar. One of them ends any other that was left open.
const PARTS: [&str; 5] = ["VEVENT", "VTODO", "VJOURNAL", "VFREEBUSY", "VTIMEZONE"];

/// Why nothing of a file can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadFile {
    /// It is no iCalendar file.
    NotCalendar,
    /// Its end is missing, and with it perhaps more events.
    CutShort,
    /// It is above [`MAX_FILE_BYTES`], or has more than 50,000 parts.
    TooLarge,
    /// Its events are too large together, or reading them takes too long.
    TooMuchWork,
}

/// Why a part of a file is not an event that can be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A task.
    Task,
    /// A journal entry.
    Journal,
    /// Neither an event, nor a task, nor a journal entry.
    Other,
    /// It is damaged.
    Unreadable,
    /// It is above the limits of one event.
    TooLarge,
    /// The file has the same event, or the same day of it, before.
    Repeated,
}

/// A part of a file that cannot be stored.
#[derive(Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// The line in the file where it begins, from 1.
    pub line: usize,
    /// What it is called, as short plain text.
    pub title: Option<String>,
    /// Why it is left out.
    pub reason: Reason,
}

impl std::fmt::Debug for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeftOut").finish_non_exhaustive()
    }
}

/// One event of a file, with all its days.
pub struct FileEvent {
    uid: String,
    digest: [u8; 32],
    span: Option<Span>,
    private: bool,
    line: usize,
    title: Option<String>,
    parts: Vec<Range<usize>>,
    zones: Vec<Range<usize>>,
    /// Who wrote the calendar that it stands in.
    program: Option<Range<usize>>,
    /// The file gives it no UID, so its text needs the one that was made up.
    unnamed: bool,
}

impl std::fmt::Debug for FileEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileEvent").finish_non_exhaustive()
    }
}

impl FileEvent {
    /// The UID in the file, or one that is always the same for the same event.
    #[must_use]
    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// What it says, to compare with [`digest`] of a stored event.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// Between which times it can happen, as [`Resource::span`].
    #[must_use]
    pub fn span(&self) -> Option<Span> {
        self.span
    }

    /// Whether it is marked as anything but public (RFC 5545, section 3.8.1.3).
    #[must_use]
    pub fn is_private(&self) -> bool {
        self.private
    }

    /// The line in the file where it begins, from 1.
    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// What it is called, as short plain text.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

/// A calendar file, split into its events. Diagnostics hold none of its text.
pub struct CalendarFile {
    text: String,
    events: Vec<FileEvent>,
    left_out: Vec<LeftOut>,
}

impl std::fmt::Debug for CalendarFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarFile").finish_non_exhaustive()
    }
}

impl CalendarFile {
    /// Reads a file with any line ends. `budget` bounds the time, and how many bytes the
    /// events take together once each has its time zones.
    ///
    /// # Errors
    /// Says why nothing of it can be used.
    pub fn read(bytes: Vec<u8>, budget: &mut Budget) -> Result<Self, BadFile> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(BadFile::TooLarge);
        }
        let (text, damaged) = match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(error) => (String::from_utf8_lossy(error.as_bytes()).into_owned(), true),
        };
        let mut outline = Outline::read(&text, budget)?;
        let mut file = Self {
            events: Vec::new(),
            left_out: std::mem::take(&mut outline.left_out),
            text,
        };
        for group in outline.groups {
            match file.event(&outline.calendars, &group, damaged, budget)? {
                Ok(event) => file.events.push(event),
                Err(reason) => file.left_out.push(group.left_out(reason)),
            }
        }
        file.left_out.sort_by_key(|part| part.line);
        Ok(file)
    }

    /// The events that can be stored, in the order of the file.
    #[must_use]
    pub fn events(&self) -> &[FileEvent] {
        &self.events
    }

    /// The rest, in the order of the file.
    #[must_use]
    pub fn left_out(&self) -> &[LeftOut] {
        &self.left_out
    }

    /// The text to store for one of [`Self::events`].
    #[must_use]
    pub fn resource(&self, event: &FileEvent) -> String {
        let mut text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n".to_owned();
        match &event.program {
            Some(program) => push_lines(&mut text, &self.text[program.clone()]),
            None => text.push_str("PRODID:-//Stube//Calendar//EN\r\n"),
        }
        for zone in &event.zones {
            push_lines(&mut text, &self.text[zone.clone()]);
        }
        for part in &event.parts {
            let part = &self.text[part.clone()];
            match part.split_once('\n').filter(|_| event.unnamed) {
                Some((_, rest)) => {
                    text.push_str("BEGIN:VEVENT\r\nUID:");
                    text.push_str(&event.uid);
                    text.push_str("\r\n");
                    push_lines(&mut text, rest);
                }
                None => push_lines(&mut text, part),
            }
        }
        text.push_str("END:VCALENDAR\r\n");
        text
    }

    fn event(
        &self,
        calendars: &[Calendar],
        group: &Group,
        damaged: bool,
        budget: &mut Budget,
    ) -> Result<Result<FileEvent, Reason>, BadFile> {
        let program = calendars[group.parts[0].0].program.clone();
        let parts: Vec<_> = group.parts.iter().map(|(_, part)| part.clone()).collect();
        let mut bytes: usize = parts.iter().chain(&program).map(Range::len).sum();
        // The lines of a larger event are not looked at.
        if bytes > MAX_BYTES || group.lines > MAX_LINES || parts.len() > MAX_CHANGED_DAYS {
            return Ok(Err(Reason::TooLarge));
        }
        let mut zones: BTreeMap<String, Range<usize>> = BTreeMap::new();
        for (calendar, part) in &group.parts {
            if budget.is_late() {
                return Err(BadFile::TooMuchWork);
            }
            let used: BTreeSet<_> = zones_of(lines(&self.text[part.clone()]))
                .into_iter()
                .collect();
            for name in used {
                let Some(zone) = calendars[*calendar].zones.get(&name) else {
                    continue;
                };
                match zones.get(&name) {
                    None => {
                        bytes += zone.len();
                        zones.insert(name, zone.clone());
                    }
                    // Another calendar of the file gives the same name to other clocks.
                    Some(first) if first != zone && Clock::named(&name).is_none() => {
                        return Ok(Err(Reason::Unreadable));
                    }
                    Some(_) => {}
                }
            }
        }
        if bytes > MAX_BYTES {
            return Ok(Err(Reason::TooLarge));
        }
        let zones = zones.into_values().collect();
        let mut event = FileEvent {
            uid: group.uid.clone(),
            digest: [0; 32],
            span: None,
            private: group.private,
            line: group.line,
            title: group.title.clone(),
            program,
            parts,
            zones,
            unnamed: group.unnamed,
        };
        let text = self.resource(&event);
        if !budget.take(&text) {
            return Err(BadFile::TooMuchWork);
        }
        // A character that was not UTF-8 became this one.
        let lost = damaged && text.contains(char::REPLACEMENT_CHARACTER);
        let Some(resource) = Resource::parse(&text).filter(|_| !lost) else {
            return Ok(Err(Reason::Unreadable));
        };
        event.span = resource.span();
        event.digest = digest(&text);
        Ok(Ok(event))
    }
}

/// Copies whole lines, each with the line end that RFC 5545 asks for.
pub(crate) fn push_lines(text: &mut String, source: &str) {
    for line in source.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !line.is_empty() {
            text.push_str(line);
            text.push_str("\r\n");
        }
    }
}

/// The names of the time zones that these lines use.
pub(crate) fn zones_of<'a>(lines: impl Iterator<Item = Line<'a>>) -> Vec<String> {
    lines
        .filter_map(|line| {
            line.params()
                .find(|(name, _)| name.eq_ignore_ascii_case("TZID"))
                .map(|(_, zone)| zone.to_owned())
        })
        .collect()
}

/// What an event says. Two texts are the same when they differ only in how they are folded,
/// which program wrote them and when it did.
#[must_use]
pub fn digest(source: &str) -> [u8; 32] {
    let mut said = blake3::Hasher::new();
    let mut used = HashSet::new();
    let mut zones = Vec::new();
    let mut depth = 0_usize;
    let mut open = String::new();
    // The zone that is open, and its name.
    let mut zone: (blake3::Hasher, String) = Default::default();
    for line in lines(source) {
        let name = line.name().to_ascii_uppercase();
        if name == "BEGIN" {
            depth += 1;
            if depth == 2 {
                open = line.value().unwrap_or_default().to_ascii_uppercase();
                zone = Default::default();
            }
        }
        match open.as_str() {
            "VEVENT" if depth >= 2 && name != "DTSTAMP" => {
                hash_line(&mut said, &line);
                used.extend(zones_of(std::iter::once(line.clone())));
            }
            "VTIMEZONE" if depth >= 2 => {
                hash_line(&mut zone.0, &line);
                if name == "TZID" {
                    line.value().unwrap_or_default().clone_into(&mut zone.1);
                }
            }
            _ => {}
        }
        if name == "END" {
            depth = depth.saturating_sub(1);
            if depth == 1 && open == "VTIMEZONE" {
                zones.push((zone.1.clone(), *zone.0.finalize().as_bytes()));
            }
        }
    }
    // Every program defines a known zone in its own words.
    zones.retain(|(name, _)| used.contains(name) && Clock::named(name).is_none());
    zones.sort_unstable();
    for (_, zone) in zones {
        said.update(&zone);
    }
    *said.finalize().as_bytes()
}

/// What the definition of a time zone says.
pub(crate) fn zone_digest(zone: &str) -> [u8; 32] {
    let mut said = blake3::Hasher::new();
    for line in lines(zone) {
        hash_line(&mut said, &line);
    }
    *said.finalize().as_bytes()
}

fn hash_line(hasher: &mut blake3::Hasher, line: &Line<'_>) {
    hasher.update(&(line.text.len() as u64).to_be_bytes());
    hasher.update(line.text.as_bytes());
}

/// One `VCALENDAR` of the file.
#[derive(Default)]
struct Calendar {
    program: Option<Range<usize>>,
    /// Two with the same text have the same range.
    zones: HashMap<String, Range<usize>>,
}

/// The parts of an event, which can stand anywhere in the file.
struct Group {
    uid: String,
    unnamed: bool,
    private: bool,
    line: usize,
    title: Option<String>,
    /// Each with the calendar that defines its time zones.
    parts: Vec<(usize, Range<usize>)>,
    lines: usize,
}

impl Group {
    fn left_out(&self, reason: Reason) -> LeftOut {
        LeftOut {
            line: self.line,
            title: self.title.clone(),
            reason,
        }
    }
}

/// A part that is not closed yet.
struct Open {
    name: String,
    start: usize,
    line: usize,
    lines: usize,
    /// How many parts are open within it.
    depth: usize,
    /// Its `UID`, or the name of a time zone.
    id: Option<String>,
    day: Option<String>,
    title: Option<String>,
    private: bool,
}

impl Open {
    fn read(&mut self, name: &str, line: &Line<'_>) {
        let value = line.value().unwrap_or_default();
        match name {
            "BEGIN" => self.depth += 1,
            "END" => self.depth = self.depth.saturating_sub(1),
            _ if self.depth > 0 => {}
            "UID" | "TZID" if self.id.is_none() => self.id = Some(value.to_owned()),
            "RECURRENCE-ID" => self.day = Some(value.to_owned()),
            "SUMMARY" if self.title.is_none() => self.title = title(value),
            "CLASS" => self.private = !value.trim().eq_ignore_ascii_case("PUBLIC"),
            _ => {}
        }
    }

    fn left_out(self, reason: Reason) -> LeftOut {
        LeftOut {
            line: self.line,
            title: self.title,
            reason,
        }
    }
}

/// Where everything is in a file.
#[derive(Default)]
struct Outline {
    calendars: Vec<Calendar>,
    groups: Vec<Group>,
    /// The group of each UID.
    named: HashMap<String, usize>,
    /// Which days of which group are there.
    days: HashSet<(usize, Option<String>)>,
    left_out: Vec<LeftOut>,
    /// Where each text of a time zone first is, so that nothing compares a long one again.
    zones: HashMap<blake3::Hash, Range<usize>>,
    components: usize,
}

impl Outline {
    fn read(text: &str, budget: &Budget) -> Result<Self, BadFile> {
        let mut outline = Self::default();
        let mut inside = false;
        let mut open: Option<Open> = None;
        let (mut line_number, mut counted) = (1, 0);
        // Some programs begin with a byte order mark.
        let mark = text.len() - text.trim_start_matches('\u{feff}').len();
        for (count, line) in lines(&text[mark..]).enumerate() {
            if count % 1_024 == 0 && budget.is_late() {
                return Err(BadFile::TooMuchWork);
            }
            let range = line.range.start + mark..line.range.end + mark;
            line_number += text[counted..range.start].matches('\n').count();
            counted = range.start;
            let name = line.name().to_ascii_uppercase();
            let value = line.value().unwrap_or_default().trim().to_ascii_uppercase();
            match (name.as_str(), value.as_str()) {
                ("BEGIN", "VCALENDAR") if !inside => {
                    if outline.calendars.len() == MAX_COMPONENTS {
                        return Err(BadFile::TooLarge);
                    }
                    outline.calendars.push(Calendar::default());
                    inside = true;
                }
                _ if outline.calendars.is_empty() => return Err(BadFile::NotCalendar),
                ("BEGIN", "VCALENDAR") => return Err(BadFile::CutShort),
                _ if !inside => {}
                ("END", "VCALENDAR") => {
                    outline.left_open(open.take());
                    inside = false;
                }
                ("BEGIN", part) if open.is_none() || PARTS.contains(&part) => {
                    outline.left_open(open.take());
                    outline.components += 1;
                    if outline.components > MAX_COMPONENTS {
                        return Err(BadFile::TooLarge);
                    }
                    open = Some(Open {
                        name: value,
                        start: range.start,
                        line: line_number,
                        lines: 1,
                        depth: 0,
                        id: None,
                        day: None,
                        title: None,
                        private: false,
                    });
                }
                _ => match &mut open {
                    Some(part) => {
                        part.lines += 1;
                        let ends = name == "END"
                            && value == part.name
                            && (part.depth == 0 || PARTS.contains(&&*value));
                        if !ends {
                            part.read(&name, &line);
                        } else if let Some(part) = open.take() {
                            outline.close(part, text, range.end);
                        }
                    }
                    None => outline.about(&name, &value, range)?,
                },
            }
        }
        if outline.calendars.is_empty() {
            Err(BadFile::NotCalendar)
        } else if inside {
            Err(BadFile::CutShort)
        } else {
            Ok(outline)
        }
    }

    /// A line about the calendar itself.
    fn about(&mut self, name: &str, value: &str, range: Range<usize>) -> Result<(), BadFile> {
        match (name, self.calendars.last_mut()) {
            // An older format, which only looks the same.
            ("VERSION", _) if value != "2.0" => Err(BadFile::NotCalendar),
            ("PRODID", Some(calendar)) => {
                calendar.program.get_or_insert(range);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// A part without an end.
    fn left_open(&mut self, part: Option<Open>) {
        let part = part.map(|part| part.left_out(Reason::Unreadable));
        self.left_out.extend(part);
    }

    fn close(&mut self, part: Open, text: &str, end: usize) {
        let calendar = self.calendars.len() - 1;
        let range = part.start..end;
        let reason = match part.name.as_str() {
            "VEVENT" => {
                self.close_event(part, calendar, text, range);
                return;
            }
            "VTIMEZONE" => {
                if let (Some(name), Some(calendar)) = (part.id, self.calendars.last_mut()) {
                    let same = blake3::hash(&text.as_bytes()[range.clone()]);
                    let first = self.zones.entry(same).or_insert(range);
                    calendar.zones.entry(name).or_insert_with(|| first.clone());
                }
                return;
            }
            "VTODO" => Reason::Task,
            "VJOURNAL" => Reason::Journal,
            _ => Reason::Other,
        };
        self.left_out.push(part.left_out(reason));
    }

    fn close_event(&mut self, part: Open, calendar: usize, text: &str, range: Range<usize>) {
        let unnamed = part.id.is_none();
        let uid = part
            .id
            .clone()
            .unwrap_or_else(|| made_up(&text[range.clone()]));
        let next = self.groups.len();
        let group = *self.named.entry(uid.clone()).or_insert(next);
        if !self.days.insert((group, part.day.clone())) {
            self.left_out.push(part.left_out(Reason::Repeated));
            return;
        }
        if group == next {
            self.groups.push(Group {
                uid,
                unnamed,
                private: part.private,
                line: part.line,
                title: part.title,
                parts: vec![(calendar, range)],
                lines: part.lines,
            });
            return;
        }
        let group = &mut self.groups[group];
        group.private |= part.private;
        group.lines += part.lines;
        group.parts.push((calendar, range));
        if part.day.is_none() || group.title.is_none() {
            group.title = part.title.or(group.title.take());
        }
    }
}

/// A UID for an event without one. Another export of the same event gets it too, although
/// it carries the time of that export.
fn made_up(event: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    for line in lines(event).filter(|line| !line.name().eq_ignore_ascii_case("DTSTAMP")) {
        hash_line(&mut hasher, &line);
    }
    format!("import-{}@stube", hasher.finalize().to_hex())
}

/// A title for a report: one line of plain text that cannot reorder what stands around it.
fn title(value: &str) -> Option<String> {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    // More is never shown, and unescaping a megabyte for it is a waste.
    let start: String = value.chars().take(4 * MAX_TITLE).collect();
    let plain: String = unescape(&start)
        .chars()
        .filter(|c| c.is_whitespace() || !hidden(*c))
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut title: String = words.chars().take(MAX_TITLE).collect();
    if title.len() < words.len() {
        title.push('…');
    }
    (!title.is_empty()).then_some(title)
}
