//! A narrow RFC 5545 import boundary for a timed weekly household event.
//! Unrecognized properties are refused, never dropped from an export.

use chrono::NaiveDateTime;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// Maximum size of one calendar resource, before unfolding.
pub const MAX_BYTES: usize = 1 << 20;

/// One master and at most one moved occurrence, with their original bytes.
pub struct Series<'a> {
    uid: String,
    source: &'a [u8],
}

impl std::fmt::Debug for Series<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Series").finish_non_exhaustive()
    }
}

impl<'a> Series<'a> {
    /// Accept a single weekly series in the supported import profile.
    /// No calendar contents are included in diagnostics.
    #[must_use]
    pub fn parse(source: &'a [u8]) -> Option<Self> {
        (source.len() <= MAX_BYTES).then_some(())?;
        let text = std::str::from_utf8(source).ok()?;
        let mut physical = text.strip_suffix("\r\n")?.split("\r\n");
        let first = physical.next()?;
        if first.contains(['\r', '\n']) {
            return None;
        }
        let mut unfolded = first.to_owned();
        for line in physical {
            if line.contains(['\r', '\n']) {
                return None;
            }
            if let Some(rest) = line.strip_prefix([' ', '\t']) {
                unfolded.push_str(rest);
            } else {
                unfolded.push_str("\r\n");
                unfolded.push_str(line);
            }
        }
        let mut lines = unfolded.split("\r\n").peekable();
        require(&mut lines, "BEGIN:VCALENDAR")?;
        let mut calendar = properties(&mut lines)?;
        (calendar.remove("VERSION")? == "2.0").then_some(())?;
        calendar.remove("PRODID")?;
        if calendar
            .remove("CALSCALE")
            .is_some_and(|v| v != "GREGORIAN")
            || !calendar.is_empty()
        {
            return None;
        }

        let mut zone = None;
        let mut events = Vec::new();
        while let Some(line) = lines.next() {
            match line {
                "BEGIN:VTIMEZONE" if zone.is_none() => zone = Some(timezone(&mut lines)?),
                "BEGIN:VEVENT" if events.len() < 2 => {
                    events.push(properties(&mut lines)?);
                    require(&mut lines, "END:VEVENT")?;
                }
                "END:VCALENDAR" if lines.peek().is_none() => {
                    let uid = validate_events(events, zone?)?;
                    return Some(Self { uid, source });
                }
                _ => return None,
            }
        }
        None
    }

    /// The unfolded resource identifier, local to the destination collection.
    #[must_use]
    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// Export the complete resource, including original line folds.
    #[must_use]
    pub fn bytes(&self) -> &'a [u8] {
        self.source
    }
}

type Lines<'a> = std::iter::Peekable<std::str::Split<'a, &'static str>>;
type Fields<'a> = BTreeMap<&'a str, &'a str>;

fn require(lines: &mut Lines<'_>, expected: &str) -> Option<()> {
    (lines.next()? == expected).then_some(())
}

fn properties<'a>(lines: &mut Lines<'a>) -> Option<Fields<'a>> {
    let mut fields = Fields::new();
    while let Some(line) = lines.next_if(|s| !s.starts_with("BEGIN:") && !s.starts_with("END:")) {
        let (key, value) = line.split_once(':')?;
        if matches!(key, "SUMMARY" | "PRODID" | "TZNAME") {
            validate_text(value)?;
        }
        if fields.len() >= 16
            || value.trim().is_empty()
            || line.chars().any(char::is_control)
            || fields.insert(key, value).is_some()
        {
            return None;
        }
    }
    Some(fields)
}

fn validate_text(value: &str) -> Option<()> {
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            ',' | ';' => return None,
            '\\' if !matches!(chars.next()?, '\\' | ',' | ';' | 'N' | 'n') => return None,
            _ => {}
        }
    }
    Some(())
}

fn timestamp(value: &str) -> Option<NaiveDateTime> {
    let format = "%Y%m%dT%H%M%S";
    let time = NaiveDateTime::parse_from_str(value, format).ok()?;
    (time.format(format).to_string() == value).then_some(time)
}

fn short_digits(value: &str) -> Option<()> {
    ((1..=2).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())).then_some(())
}

fn timezone<'a>(lines: &mut Lines<'a>) -> Option<&'a str> {
    let mut zone = properties(lines)?;
    let name = zone.remove("TZID")?;
    if !zone.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-+".contains(&b))
    {
        return None;
    }
    let mut standard = false;
    let mut daylight = false;
    while let Some(line) = lines.next() {
        let end = match line {
            "BEGIN:STANDARD" if !standard => {
                standard = true;
                "END:STANDARD"
            }
            "BEGIN:DAYLIGHT" if !daylight => {
                daylight = true;
                "END:DAYLIGHT"
            }
            "END:VTIMEZONE" if standard => return Some(name),
            _ => return None,
        };
        let mut fields = properties(lines)?;
        timestamp(fields.remove("DTSTART")?)?;
        for key in ["TZOFFSETFROM", "TZOFFSETTO"] {
            let offset = fields.remove(key)?;
            if offset == "-0000"
                || offset.len() != 5
                || !offset.starts_with(['+', '-'])
                || !offset[1..].bytes().all(|b| b.is_ascii_digit())
                || &offset[1..3] > "23"
                || &offset[3..] > "59"
            {
                return None;
            }
        }
        fields.remove("TZNAME");
        if let Some(rule) = fields.remove("RRULE") {
            let (month, day) = rule
                .strip_prefix("FREQ=YEARLY;BYMONTH=")?
                .split_once(";BYDAY=")?;
            short_digits(month)?;
            (1..=12)
                .contains(&month.parse::<u8>().ok()?)
                .then_some(())?;
            let (index, weekday) = day.split_at_checked(day.len().checked_sub(2)?)?;
            short_digits(index.strip_prefix(['+', '-']).unwrap_or(index))?;
            let index = index.parse::<i8>().ok()?;
            if !matches!(index, -5..=-1 | 1..=5)
                || !matches!(weekday, "MO" | "TU" | "WE" | "TH" | "FR" | "SA" | "SU")
            {
                return None;
            }
        }
        fields.is_empty().then_some(())?;
        require(lines, end)?;
    }
    None
}

fn validate_events(events: Vec<Fields<'_>>, zone: &str) -> Option<String> {
    let start_key = format!("DTSTART;TZID={zone}");
    let end_key = format!("DTEND;TZID={zone}");
    let recurrence_key = format!("RECURRENCE-ID;TZID={zone}");
    let mut master = None;
    let mut exception = None;
    let uid = *events.first()?.get("UID")?;
    if uid.len() > 255
        || !uid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._+-".contains(&b))
    {
        return None;
    }
    for mut fields in events {
        (fields.remove("UID")? == uid).then_some(())?;
        timestamp(fields.remove("DTSTAMP")?.strip_suffix('Z')?)?;
        let start = timestamp(fields.remove(start_key.as_str())?)?;
        let end = timestamp(fields.remove(end_key.as_str())?)?;
        (end > start).then_some(())?;
        fields.remove("SUMMARY")?;
        if let Some(sequence) = fields.remove("SEQUENCE") {
            i32::try_from(sequence.parse::<u32>().ok()?).ok()?;
        }
        if let Some(original) = fields.remove(recurrence_key.as_str()) {
            exception
                .replace(timestamp(original)?)
                .is_none()
                .then_some(())?;
        } else {
            let rule = fields.remove("RRULE")?;
            let value = rule.strip_prefix("FREQ=WEEKLY;COUNT=")?;
            let count = value.parse::<u32>().ok()?;
            if !value.bytes().all(|b| b.is_ascii_digit()) || count > 520 {
                return None;
            }
            if count == 0 || master.replace((start, count)).is_some() {
                return None;
            }
        }
        fields.is_empty().then_some(())?;
    }
    let (start, count) = master?;
    if let Some(original) = exception {
        let days = (original.date() - start.date()).num_days();
        if original.time() != start.time()
            || days < 0
            || days % 7 != 0
            || days / 7 >= i64::from(count)
        {
            return None;
        }
    }
    Some(uid.to_owned())
}
