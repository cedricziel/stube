//! Splits the file that another calendar program exported into one resource for each event,
//! as [`Resource`] stores them. The lines of an event stay as they are in the file.
use crate::{Budget, MAX_BYTES, MAX_CHANGED_DAYS, MAX_LINES, Resource, Span, zones::Clock};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
};
use stube_content_lines::{Line, lines, unescape};

/// The largest file that is read.
pub const MAX_FILE_BYTES: usize = 32 << 20;
pub(crate) const MAX_COMPONENTS: usize = 50_000;
/// The most `UID` lines in parts within other parts, such as alarms. More count as damage.
pub(crate) const MAX_INNER_UIDS: usize = 200_000;
/// The most components that can be open at once, including the calendar itself.
const MAX_OPEN_PARTS: usize = 100;
/// What a part names at most once, besides the names that [`Open::read`] keeps.
const ONCE: [&str; 15] = [
    "COMPLETED",
    "CREATED",
    "DTEND",
    "DTSTAMP",
    "DTSTART",
    "DUE",
    "DURATION",
    "GEO",
    "LAST-MODIFIED",
    "LOCATION",
    "ORGANIZER",
    "PRIORITY",
    "SEQUENCE",
    "STATUS",
    "TRANSP",
];
/// The most characters of a title in a report.
const MAX_TITLE: usize = 100;
/// The parts that stand directly in a calendar. One of them ends any other that was left open.
const PARTS: [&str; 5] = ["VEVENT", "VTODO", "VJOURNAL", "VFREEBUSY", "VTIMEZONE"];

/// Why nothing of a file can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadFile {
    /// It is no iCalendar file.
    NotCalendar,
    /// Its end is missing, and with it perhaps more events. `private` tells whether the text
    /// has a mark that is not `PUBLIC`, counted like [`CalendarFile::private_is_unclear`].
    CutShort {
        /// The file has a private mark, so a feed must treat the cut as `private`.
        private: bool,
    },
    /// It is above [`MAX_FILE_BYTES`], has more than 50,000 parts, or has more than 100
    /// parts open at once.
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
    /// Its one usable UID, when it had one.
    pub uid: Option<String>,
    /// Whether the file's privacy decision counts this part as private.
    pub private: bool,
    /// Whether this part was a `VEVENT`.
    pub event: bool,
}

impl std::fmt::Debug for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeftOut").finish_non_exhaustive()
    }
}

/// One event of a file, with all its days.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the flags describe independent facts about one parsed event"
)]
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
    /// Every part had the same one usable UID.
    has_uid: bool,
    /// A line in its parts or in a time zone it uses is malformed.
    line_fault: bool,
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

    /// The one usable UID in the file, or none when it is missing, empty, has a control
    /// character or U+FFFD, or there are two different ones. An import still names it with
    /// [`Self::uid`], which may be made up.
    #[must_use]
    pub fn usable_uid(&self) -> Option<&str> {
        (self.has_uid && feed_uid(&self.uid)).then_some(self.uid.as_str())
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

    /// Whether a line in one of its parts or in a time zone it uses has no colon, an invalid
    /// name, a bare CR, a byte order mark at its start, or is an indented line after a blank
    /// one. A feed treats such an event as unusable; the import ignores this.
    #[must_use]
    pub fn has_line_fault(&self) -> bool {
        self.line_fault
    }
}

/// A calendar file, split into its events. Diagnostics hold none of its text.
pub struct CalendarFile {
    text: String,
    events: Vec<FileEvent>,
    left_out: Vec<LeftOut>,
    private_unclear: bool,
    damaged: bool,
    structure_damaged: bool,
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
        let outline = match Outline::read(&text, budget) {
            Ok(outline) => outline,
            Err(BadFile::CutShort { .. }) => {
                return Err(BadFile::CutShort {
                    private: count_private_class_marks(&text) > 0,
                });
            }
            Err(error) => return Err(error),
        };
        let Outline {
            calendars,
            groups,
            left_out,
            left_out_raw_uids,
            private_uids,
            assigned_marks,
            damaged: damaged_structure,
            unknown_owner,
            ..
        } = outline;
        let mut pending: Vec<(LeftOut, Option<String>)> =
            left_out.into_iter().zip(left_out_raw_uids).collect();
        let mut file = Self {
            events: Vec::new(),
            left_out: Vec::new(),
            text,
            private_unclear: false,
            damaged: false,
            structure_damaged: unknown_owner,
        };
        for group in groups {
            match file.event(&calendars, &group, damaged, budget)? {
                Ok(event) => file.events.push(event),
                Err(reason) => {
                    let raw_uid = group.raw_uid();
                    pending.push((group.left_out(reason), raw_uid));
                }
            }
        }
        pending.sort_by_key(|(part, _)| part.line);
        let (left_out, raw_uids): (Vec<_>, Vec<_>) = pending.into_iter().unzip();
        file.left_out = left_out;
        let found_marks = count_private_class_marks(&file.text);
        file.damaged = damaged
            || damaged_structure
            || file
                .left_out
                .iter()
                .any(|part| part.reason == Reason::Unreadable);
        let precise = !file.damaged && assigned_marks == found_marks;
        if !precise && found_marks > 0 {
            file.private_unclear = true;
            for event in &mut file.events {
                event.private = true;
            }
            for part in &mut file.left_out {
                part.private = true;
            }
        } else {
            for event in &mut file.events {
                if private_uids.contains(&event.uid) {
                    event.private = true;
                }
            }
            for (part, raw_uid) in file.left_out.iter_mut().zip(raw_uids) {
                part.private = raw_uid
                    .as_ref()
                    .is_some_and(|uid| private_uids.contains(uid));
            }
        }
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

    /// Whether a line cannot be assigned to one event: a wrong or unexpected `END`, a part
    /// left open, a part inside another, a `BEGIN` without a value, a non-blank line outside
    /// every calendar, a `BEGIN` or `END` line the readers read differently, an event
    /// property directly in the calendar, or a faulty closed `VTIMEZONE` without a readable
    /// `TZID`.
    #[must_use]
    pub fn structure_is_damaged(&self) -> bool {
        self.structure_damaged
    }

    /// Whether the file has a private mark, but cannot be read fully or has a mark that
    /// belongs to no event. Every event of it may be private then and needs consent.
    #[must_use]
    pub fn private_is_unclear(&self) -> bool {
        self.private_unclear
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
        let mut zones: BTreeMap<String, Zone> = BTreeMap::new();
        let mut line_fault = group.line_fault;
        for (calendar, part) in &group.parts {
            if budget.is_late() {
                return Err(BadFile::TooMuchWork);
            }
            let used: BTreeSet<_> = zones_of(lines(&self.text[part.clone()]))
                .into_iter()
                .collect();
            for name in used {
                let Some(zone) = calendars[*calendar].zones.get(&name) else {
                    line_fault |= calendars[*calendar].faulty_zone && Clock::named(&name).is_none();
                    continue;
                };
                match zones.get(&name) {
                    None => {
                        bytes += zone.range.len();
                        zones.insert(name, zone.clone());
                    }
                    // Another calendar of the file gives the same name to other clocks.
                    Some(first) if first.range != zone.range && Clock::named(&name).is_none() => {
                        return Ok(Err(Reason::Unreadable));
                    }
                    Some(_) => {}
                }
            }
        }
        if bytes > MAX_BYTES {
            return Ok(Err(Reason::TooLarge));
        }
        let mut ranges = Vec::with_capacity(zones.len());
        for zone in zones.into_values() {
            line_fault |= zone.line_fault;
            ranges.push(zone.range);
        }
        let zones = ranges;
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
            has_uid: group.has_uid && !group.uid_cut,
            line_fault,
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
        event.has_uid = event.has_uid && resource.uid() == event.uid;
        event.span = resource.span();
        event.digest = digest(&text);
        Ok(Ok(event))
    }
}

/// The calendar text without its `VALARM` parts (RFC 5545, section 3.6.6), and with every
/// other byte as it was. Returns `None` when `Resource::parse` refuses the text, or when a
/// line left behind would be `BEGIN:VALARM` or `END:VALARM` once byte order marks and leading
/// spaces are ignored. An alarm without an end stops before the end or start of its event or
/// another calendar part, so it hides no following text. Read and classify the original text
/// first, as a feed does before it strips accepted events.
#[must_use]
pub fn without_alarms(source: &str) -> Option<String> {
    const BOUNDARIES: [&str; 6] = [
        "VCALENDAR",
        "VEVENT",
        "VTODO",
        "VJOURNAL",
        "VFREEBUSY",
        "VTIMEZONE",
    ];
    if lines(source).any(|line| line.text.starts_with('\u{feff}')) {
        return None;
    }
    let mut kept = String::with_capacity(source.len());
    let mut copied = 0;
    let mut alarm_depth = 0_usize;
    for line in lines(source) {
        let name = line.name();
        let value = line.value().map(str::trim);
        let begin = name.eq_ignore_ascii_case("BEGIN");
        let end = name.eq_ignore_ascii_case("END");
        let says = |wanted: &str| value.is_some_and(|value| value.eq_ignore_ascii_case(wanted));
        if alarm_depth > 0 {
            if begin && says("VALARM") {
                alarm_depth += 1;
            } else if end && says("VALARM") {
                alarm_depth -= 1;
                if alarm_depth == 0 {
                    copied = line.range.end;
                }
            } else if (begin || end) && BOUNDARIES.iter().any(|part| says(part)) {
                alarm_depth = 0;
                copied = line.range.start;
            }
            continue;
        }
        if begin && says("VALARM") {
            kept.push_str(&source[copied..line.range.start]);
            alarm_depth = 1;
        }
    }
    if alarm_depth == 0 {
        kept.push_str(&source[copied..]);
    }
    if kept.split('\n').any(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = line.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
        let Some(colon) = colon_outside_quotes(line) else {
            return false;
        };
        let name = &line[..colon];
        (name.eq_ignore_ascii_case("BEGIN") || name.eq_ignore_ascii_case("END"))
            && line[colon + 1..].trim().eq_ignore_ascii_case("VALARM")
    }) {
        return None;
    }
    Resource::parse(&kept)?;
    Some(kept)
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
    /// Two with the same text have the same range and fault state.
    zones: HashMap<String, Zone>,
    /// The name of one of its time zones may be cut.
    faulty_zone: bool,
}

#[derive(Clone)]
struct Zone {
    range: Range<usize>,
    line_fault: bool,
}

/// The parts of an event, which can stand anywhere in the file.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the flags collect independent facts while grouping event parts"
)]
struct Group {
    uid: String,
    unnamed: bool,
    /// Every part had the same one usable UID.
    has_uid: bool,
    private: bool,
    line: usize,
    title: Option<String>,
    /// Each with the calendar that defines its time zones.
    parts: Vec<(usize, Range<usize>)>,
    lines: usize,
    line_fault: bool,
    uid_cut: bool,
}

impl Group {
    fn raw_uid(&self) -> Option<String> {
        self.has_uid.then(|| self.uid.clone())
    }

    fn left_out(&self, reason: Reason) -> LeftOut {
        LeftOut {
            line: self.line,
            title: self.title.clone(),
            reason,
            uid: if self.uid_cut {
                None
            } else {
                reportable_uid(self.raw_uid())
            },
            private: false,
            event: true,
        }
    }
}

/// A part that is not closed yet.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the flags track separate parse facts while one part is open"
)]
struct Open {
    name: String,
    start: usize,
    line: usize,
    lines: usize,
    /// The one `UID` line.
    uid: Option<String>,
    /// Whether the part had a `UID` line at all.
    uid_seen: bool,
    /// Whether the part had exactly one usable `UID`.
    uid_ok: bool,
    /// The `TZID` of a `VTIMEZONE`, which is not an event UID.
    zone: Option<String>,
    day: Option<String>,
    title: Option<String>,
    /// Non-public `CLASS` lines read inside this part, including nested components.
    private_marks: usize,
    /// Usable `UID` values read inside nested components.
    nested_uids: HashSet<String>,
    /// One bit for each of [`ONCE`] that the part has.
    once: u32,
    /// A line in this part is malformed, recorded once.
    line_fault: bool,
    /// The line directly after the UID is malformed, so the UID may be cut.
    uid_cut: bool,
}

impl Open {
    fn new(name: String, start: usize, line: usize) -> Self {
        Self {
            name,
            start,
            line,
            lines: 1,
            uid: None,
            uid_seen: false,
            uid_ok: false,
            zone: None,
            day: None,
            title: None,
            private_marks: 0,
            nested_uids: HashSet::new(),
            once: 0,
            line_fault: false,
            uid_cut: false,
        }
    }

    fn read(&mut self, name: &str, line: &Line<'_>) -> bool {
        let value = line.value().unwrap_or_default();
        let mut damaged = false;
        match name {
            "CLASS" => {
                if !value.trim().eq_ignore_ascii_case("PUBLIC") {
                    self.private_marks += 1;
                }
            }
            "UID" => {
                if self.uid_seen {
                    damaged = true;
                    self.uid_ok &= self.uid.as_deref() == Some(value);
                } else {
                    self.uid_seen = true;
                    self.uid = Some(value.to_owned());
                    self.uid_ok = usable_uid(value);
                }
            }
            "TZID" if self.name == "VTIMEZONE" => {
                if self.zone.is_some() {
                    damaged = true;
                } else {
                    self.zone = Some(value.to_owned());
                }
            }
            "RECURRENCE-ID" => {
                if self.day.is_some() {
                    damaged = true;
                }
                self.day = Some(value.to_owned());
            }
            "SUMMARY" => {
                if self.title.is_some() {
                    damaged = true;
                } else {
                    self.title = title(value);
                }
            }
            _ => {
                if let Some(at) = ONCE.iter().position(|once| *once == name) {
                    damaged = self.once & (1 << at) != 0;
                    self.once |= 1 << at;
                }
            }
        }
        damaged
    }

    fn read_nested(&mut self, name: &str, line: &Line<'_>) {
        let value = line.value().unwrap_or_default();
        match name {
            "UID" if usable_uid(value) => {
                self.nested_uids.insert(value.to_owned());
            }
            "CLASS" if !value.trim().eq_ignore_ascii_case("PUBLIC") => {
                self.private_marks += 1;
            }
            _ => {}
        }
    }

    fn raw_uid(&self) -> Option<String> {
        if self.uid_ok { self.uid.clone() } else { None }
    }

    fn left_out(self, reason: Reason) -> LeftOut {
        let event = self.name == "VEVENT";
        let raw_uid = if self.uid_ok { self.uid } else { None };
        LeftOut {
            line: self.line,
            title: self.title,
            reason,
            uid: if self.uid_cut {
                None
            } else {
                reportable_uid(raw_uid)
            },
            private: false,
            event,
        }
    }
}

/// Whether a `UID` line holds one value that a feed can use.
fn usable_uid(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= crate::MAX_UID_BYTES
}

/// A UID that a feed can use: no control character and no replacement character.
fn feed_uid(uid: &str) -> bool {
    !uid.chars().any(|c| c.is_control() || c == '\u{fffd}')
}

/// A UID that a report can name.
fn reportable_uid(uid: Option<String>) -> Option<String> {
    uid.filter(|uid| feed_uid(uid))
}

/// A property name that iCalendar allows, before parameters or the colon.
fn valid_property_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// A line without a byte order mark before it.
fn line_without_bom<'a>(line: &'a Line<'_>) -> Line<'a> {
    let text = line.text.trim_start_matches('\u{feff}');
    let skipped = line.text.len() - text.len();
    Line {
        range: line.range.start + skipped..line.range.end,
        text: Cow::Borrowed(text),
    }
}

fn colon_outside_quotes(text: &str) -> Option<usize> {
    let mut quoted = false;
    text.char_indices().find_map(|(at, c)| {
        quoted ^= c == '"';
        (c == ':' && !quoted).then_some(at)
    })
}

fn mark_in_piece(piece: &str) -> bool {
    let Some(start) = piece
        .char_indices()
        .find(|(_, c)| c.is_ascii_alphanumeric())
        .map(|(at, _)| at)
    else {
        return false;
    };
    let rest = &piece[start..];
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(rest.len());
    if !rest[..end].eq_ignore_ascii_case("CLASS") {
        return false;
    }
    let after = &rest[end..];
    colon_outside_quotes(after)
        .is_none_or(|at| !after[at + 1..].trim().eq_ignore_ascii_case("PUBLIC"))
}

/// Counts all non-public `CLASS` marks on unfolded lines and after bare CR.
fn count_private_class_marks(source: &str) -> usize {
    let mut marks = 0;
    for line in lines(source) {
        for piece in line.text.split('\r') {
            marks += usize::from(mark_in_piece(piece));
        }
    }
    marks
}

fn known_top_level(value: &str) -> bool {
    PARTS.contains(&value) || value == "VAVAILABILITY" || value.starts_with("X-")
}

fn known_component(value: &str) -> bool {
    value == "VCALENDAR"
        || PARTS.contains(&value)
        || matches!(value, "VALARM" | "STANDARD" | "DAYLIGHT")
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
    /// The raw UID of each left-out part, before filtering for reports.
    left_out_raw_uids: Vec<Option<String>>,
    /// Where each text of a time zone first is, so that nothing compares a long one again.
    zones: HashMap<blake3::Hash, Zone>,
    components: usize,
    /// Every UID of a part with one usable UID and at least one non-public CLASS.
    private_uids: HashSet<String>,
    /// How many non-public CLASS marks were assigned to one part with one usable UID.
    assigned_marks: usize,
    /// The structure was not read exactly as written.
    damaged: bool,
    /// A line cannot be assigned to one event with certainty.
    unknown_owner: bool,
}

impl Outline {
    #[expect(
        clippy::too_many_lines,
        reason = "one state machine over the lines of a calendar file"
    )]
    fn read(text: &str, budget: &Budget) -> Result<Self, BadFile> {
        let mut outline = Self::default();
        let mut stack: Vec<String> = Vec::new();
        let mut open: Option<Open> = None;
        let (mut line_number, mut counted, mut inner_uids) = (1, 0, 0);
        let mut after_uid = false;
        for (count, raw) in lines(text).enumerate() {
            let follows_uid = after_uid;
            after_uid = false;
            if count % 1_024 == 0 && budget.is_late() {
                return Err(BadFile::TooMuchWork);
            }
            let raw_range = raw.range.clone();
            line_number += text[counted..raw_range.start].matches('\n').count();
            counted = raw_range.start;
            let line = line_without_bom(&raw);
            let raw_bytes = &text[raw_range.clone()];
            let starts_bom = raw.text.starts_with('\u{feff}');
            let blank_started = raw_bytes.starts_with("\r\n") || raw_bytes.starts_with('\n');
            let has_bare_cr = line.text.contains('\r');
            let raw_name = line.name();
            let raw_value = line.value();
            let invalid_line = raw_value.is_none() || !valid_property_name(raw_name);
            let trimmed_value = raw_value.unwrap_or_default().trim().to_ascii_uppercase();
            let is_begin = raw_name.eq_ignore_ascii_case("BEGIN");
            let is_end_component = raw_name.eq_ignore_ascii_case("END")
                && (stack.len() < 2
                    || known_component(&trimmed_value)
                    || stack
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(trimmed_value.as_str())));
            if (is_begin || is_end_component)
                && ((starts_bom && raw_range.start != 0)
                    || blank_started
                    || raw_value.is_some_and(|value| value != value.trim()))
            {
                outline.unknown_owner = true;
            }
            if line.text.is_empty() && outline.calendars.is_empty() {
                continue;
            }
            if has_bare_cr {
                outline.damaged = true;
                if stack.len() == 1 {
                    outline.unknown_owner = true;
                }
            }
            let range = line.range.clone();
            if stack.len() >= 2
                && let Some(part) = &mut open
            {
                part.lines += 1;
                if starts_bom || blank_started || has_bare_cr || invalid_line {
                    part.line_fault = true;
                    if follows_uid {
                        part.uid_cut = true;
                    }
                }
            }
            if invalid_line {
                if stack.is_empty() && outline.calendars.is_empty() {
                    return Err(BadFile::NotCalendar);
                }
                outline.damaged = true;
                continue;
            }
            let name = raw_name.to_ascii_uppercase();
            let value = line.value().unwrap_or_default().trim().to_ascii_uppercase();
            if name == "BEGIN" && stack.len() >= MAX_OPEN_PARTS {
                return Err(BadFile::TooLarge);
            }
            if !stack.is_empty() && name == "BEGIN" && value == "VCALENDAR" {
                return Err(BadFile::CutShort { private: false });
            }

            if stack.is_empty() {
                if name == "BEGIN" && value == "VCALENDAR" {
                    if outline.calendars.len() == MAX_COMPONENTS {
                        return Err(BadFile::TooLarge);
                    }
                    outline.calendars.push(Calendar::default());
                    stack.push("VCALENDAR".to_owned());
                } else if outline.calendars.is_empty() {
                    return Err(BadFile::NotCalendar);
                } else {
                    outline.damaged = true;
                    outline.unknown_owner = true;
                }
                continue;
            }

            if stack.len() == 1 && stack[0] == "VCALENDAR" {
                if name == "END" && value == "VCALENDAR" {
                    if let Some(part) = open.take() {
                        outline.left_open(part);
                    }
                    stack.pop();
                } else if name == "BEGIN" {
                    if value.is_empty() {
                        outline.unknown_owner = true;
                    }
                    if !known_top_level(&value) {
                        outline.damaged = true;
                    }
                    outline.components += 1;
                    if outline.components > MAX_COMPONENTS {
                        return Err(BadFile::TooLarge);
                    }
                    open = Some(Open::new(value.clone(), range.start, line_number));
                    stack.push(value);
                } else if name == "END" {
                    outline.damaged = true;
                    outline.unknown_owner = true;
                } else {
                    if matches!(
                        name.as_str(),
                        "DTSTART"
                            | "DTEND"
                            | "DURATION"
                            | "RRULE"
                            | "RDATE"
                            | "EXDATE"
                            | "RECURRENCE-ID"
                    ) {
                        outline.unknown_owner = true;
                    }
                    outline.about(&name, &value, range)?;
                }
                continue;
            }

            if name == "BEGIN" {
                if PARTS.contains(&value.as_str()) {
                    outline.damaged = true;
                    outline.unknown_owner = true;
                    if let Some(part) = open.take() {
                        outline.left_open(part);
                    }
                    stack.truncate(1);
                    outline.components += 1;
                    if outline.components > MAX_COMPONENTS {
                        return Err(BadFile::TooLarge);
                    }
                    open = Some(Open::new(value.clone(), range.start, line_number));
                    stack.push(value);
                    continue;
                }
                if value.is_empty() {
                    outline.damaged = true;
                    outline.unknown_owner = true;
                }
                stack.push(value);
                continue;
            }

            if name == "END" {
                if stack
                    .last()
                    .is_some_and(|expected| expected.as_str() == value.as_str())
                {
                    stack.pop();
                    if stack.len() == 1
                        && let Some(part) = open.take()
                    {
                        outline.close(part, text, range.end);
                    }
                    continue;
                }
                outline.damaged = true;
                let matches_open = stack.iter().any(|name| name.eq_ignore_ascii_case(&value));
                let known = known_component(&value) || matches_open;
                if known {
                    outline.unknown_owner = true;
                } else if let Some(part) = &mut open {
                    part.line_fault = true;
                    if follows_uid {
                        part.uid_cut = true;
                    }
                }
                if value == "VCALENDAR" {
                    if let Some(part) = open.take() {
                        outline.left_open(part);
                    }
                    stack.clear();
                    continue;
                }
                if stack.len() > 2 {
                    let ends_part = stack.get(1).is_some_and(|part_name| {
                        value.as_str() == part_name.as_str() && PARTS.contains(&part_name.as_str())
                    });
                    if ends_part {
                        if let Some(part) = open.take() {
                            outline.close(part, text, range.end);
                        }
                        stack.truncate(1);
                    } else if known {
                        stack.pop();
                    }
                }
                continue;
            }

            let Some(part) = &mut open else {
                continue;
            };
            if stack.len() == 2 {
                if name == "UID" {
                    after_uid = true;
                }
                if part.read(&name, &line) {
                    outline.damaged = true;
                }
            } else if name == "UID" && inner_uids == MAX_INNER_UIDS {
                outline.damaged = true;
            } else {
                inner_uids += usize::from(name == "UID");
                part.read_nested(&name, &line);
            }
        }
        if outline.calendars.is_empty() {
            Err(BadFile::NotCalendar)
        } else if !stack.is_empty() {
            Err(BadFile::CutShort { private: false })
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
                if calendar.program.is_some() {
                    self.damaged = true;
                } else {
                    calendar.program = Some(range);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn assign_marks(&mut self, part: &mut Open) {
        // The text of a time zone is stored with every event that names it.
        if part.private_marks == 0 || !part.uid_ok || part.name == "VTIMEZONE" {
            return;
        }
        self.assigned_marks += part.private_marks;
        if let Some(uid) = &part.uid {
            self.private_uids.insert(uid.clone());
        }
        self.private_uids.extend(part.nested_uids.drain());
    }

    /// A part without an end.
    fn left_open(&mut self, part: Open) {
        self.damaged = true;
        self.unknown_owner = true;
        let raw_uid = part.raw_uid();
        self.left_out.push(part.left_out(Reason::Unreadable));
        self.left_out_raw_uids.push(raw_uid);
    }

    fn close(&mut self, mut part: Open, text: &str, end: usize) {
        self.assign_marks(&mut part);
        let calendar = self.calendars.len() - 1;
        let range = part.start..end;
        let reason = match part.name.as_str() {
            "VEVENT" => {
                self.close_event(part, calendar, text, range);
                return;
            }
            "VTIMEZONE" => {
                let readable_tzid = part
                    .zone
                    .as_deref()
                    .is_some_and(|name| !name.trim().is_empty());
                if part.line_fault && !readable_tzid {
                    self.unknown_owner = true;
                }
                if let (Some(name), Some(calendar)) = (part.zone.clone(), self.calendars.last_mut())
                {
                    calendar.faulty_zone |= part.line_fault;
                    let same = blake3::hash(&text.as_bytes()[range.clone()]);
                    let first = self.zones.entry(same).or_insert_with(|| Zone {
                        range,
                        line_fault: part.line_fault,
                    });
                    calendar.zones.entry(name).or_insert_with(|| first.clone());
                }
                return;
            }
            "VTODO" => Reason::Task,
            "VJOURNAL" => Reason::Journal,
            _ => Reason::Other,
        };
        let raw_uid = part.raw_uid();
        self.left_out.push(part.left_out(reason));
        self.left_out_raw_uids.push(raw_uid);
    }

    fn close_event(&mut self, part: Open, calendar: usize, text: &str, range: Range<usize>) {
        let unnamed = !part.uid_seen;
        let uid = match &part.uid {
            Some(uid) => uid.clone(),
            None => made_up(&text[range.clone()]),
        };
        let private = part.private_marks > 0;
        let next = self.groups.len();
        let group = *self.named.entry(uid.clone()).or_insert(next);
        if !self.days.insert((group, part.day.clone())) {
            self.groups[group].private |= private;
            self.groups[group].has_uid &= part.uid_ok;
            self.groups[group].line_fault |= part.line_fault;
            self.groups[group].uid_cut |= part.uid_cut;
            let raw_uid = self.groups[group].has_uid.then(|| uid.clone());
            let mut left = part.left_out(Reason::Repeated);
            left.uid = if self.groups[group].uid_cut {
                None
            } else {
                reportable_uid(raw_uid.clone())
            };
            self.left_out.push(left);
            self.left_out_raw_uids.push(raw_uid);
            return;
        }
        if group == next {
            self.groups.push(Group {
                uid,
                unnamed,
                has_uid: part.uid_ok,
                private,
                line: part.line,
                title: part.title,
                parts: vec![(calendar, range)],
                lines: part.lines,
                line_fault: part.line_fault,
                uid_cut: part.uid_cut,
            });
            return;
        }
        let group = &mut self.groups[group];
        group.private |= private;
        group.has_uid &= part.uid_ok;
        group.lines += part.lines;
        group.line_fault |= part.line_fault;
        group.uid_cut |= part.uid_cut;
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
