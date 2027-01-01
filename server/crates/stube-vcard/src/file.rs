//! The cards of a file that another address book wrote, each as a vCard 3.0 to store.
use crate::{
    Card, MAX_CARD_BYTES, convert,
    edit::arranged,
    key,
    read::{cut, is_plain, number, part, split},
};
use sha2::{Digest as _, Sha256};
use std::{borrow::Cow, fmt::Write as _, iter::Peekable};
use stube_content_lines::{Line, escape, fold, lines, unescape};

/// The most content lines of one card, as vCard 3.0 with everything that was added. A folded
/// line, such as a photo, is one.
pub const MAX_CARD_LINES: usize = 5_000;
const LONGEST_NAME: usize = 100;
/// How much of a line is read for its name or version, in bytes.
const LONGEST_LINE: usize = 4096;

/// Why a card of a file cannot be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// Above [`MAX_CARD_BYTES`], in the file or as vCard 3.0.
    TooLarge,
    /// Above [`MAX_CARD_LINES`].
    TooManyLines,
    /// It has no end.
    Unfinished,
    /// It holds another card.
    Nested,
    /// Not vCard 2.1, 3.0 or 4.0.
    Version,
    /// Its character set is not known, or the text does not fit it.
    Characters,
    /// Nothing in it can serve as a name.
    NoName,
    /// A line of it cannot be read.
    Unreadable,
}

/// Where a missing name came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filled {
    /// The name parts from the display name, or the other way round.
    Name,
    /// The company.
    Company,
    /// An email address.
    Email,
    /// A phone number.
    Phone,
}

/// A card that can be stored.
#[derive(Clone, PartialEq, Eq)]
pub struct Ready<'a> {
    /// The whole vCard 3.0. [`Card::parse`] accepts it.
    pub source: Cow<'a, str>,
    /// Whether the file had it in another version.
    pub converted: bool,
    /// Where its name came from, when the file had none.
    pub filled: Option<Filled>,
}

impl std::fmt::Debug for Ready<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ready").finish_non_exhaustive()
    }
}

/// One card of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<'a> {
    /// The line of the file on which it begins, from 1.
    pub line: usize,
    /// The card to store, or why there is none.
    pub card: Result<Ready<'a>, LeftOut>,
    raw: &'a [u8],
    /// 2.1 breaks a line before a space that belongs to the text.
    spaced: bool,
    version: Option<&'static str>,
}

impl Found<'_> {
    /// What to call the card in a report, if that can be read. At most 100 characters on one
    /// line.
    #[must_use]
    pub fn name(&self) -> Option<String> {
        let mut parts = None;
        let (text, spaced) = match &self.card {
            Ok(ready) => (ready.source.as_bytes(), false),
            // A card that is left out can be as large as the file.
            Err(_) => (
                self.raw.get(..MAX_CARD_BYTES).unwrap_or(self.raw),
                self.spaced,
            ),
        };
        let mut rest = text.split(|b| *b == b'\n').peekable();
        while let Some(line) = unfolded(&mut rest, spaced) {
            let text = match std::str::from_utf8(&line) {
                Ok(text) => text,
                // The limit can fall within a character.
                Err(e) if line.len() == LONGEST_LINE && e.error_len().is_none() => {
                    std::str::from_utf8(&line[..e.valid_up_to()]).unwrap_or_default()
                }
                Err(_) => continue,
            };
            let line = Line {
                range: 0..0,
                text: text.into(),
            };
            let is_name = key(&line).eq_ignore_ascii_case("FN");
            if !is_name && !key(&line).eq_ignore_ascii_case("N")
                || !is_plain(&line)
                || convert::is_encoded(text.as_bytes())
            {
                continue;
            }
            let value = line.value().unwrap_or_default();
            let name = if is_name {
                unescape(value)
            } else {
                joined(value)
            };
            let name: String = name
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let mut name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() {
                continue;
            }
            if name.chars().count() > LONGEST_NAME {
                name = cut(&name, LONGEST_NAME - 1);
            }
            if is_name {
                return Some(name);
            }
            parts = Some(name);
        }
        parts
    }
}

/// Every card of a file in vCard 2.1, 3.0 or 4.0, one after the other and without fetching
/// anything that it names. Text between cards is passed over.
///
/// A 3.0 card keeps its content lines. In the others only what 3.0 writes in another way
/// changes. A card whose text cannot be read for certain is left out as a whole.
#[must_use]
pub fn cards(file: &[u8]) -> Cards<'_> {
    Cards {
        file: file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file),
        at: 0,
        line: 0,
    }
}

/// The cards of a file, from [`cards`].
#[derive(Clone)]
pub struct Cards<'a> {
    file: &'a [u8],
    at: usize,
    line: usize,
}

impl std::fmt::Debug for Cards<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cards").finish_non_exhaustive()
    }
}

const BEGIN: &str = "BEGIN:VCARD";
const END: &str = "END:VCARD";

fn is(line: &[u8], wanted: &str) -> bool {
    line.trim_ascii_end()
        .eq_ignore_ascii_case(wanted.as_bytes())
}

/// The next line with the ones that continue it, up to [`LONGEST_LINE`]. The space that marks
/// those stays when it is `spaced`.
fn unfolded<'a>(
    rest: &mut Peekable<impl Iterator<Item = &'a [u8]>>,
    spaced: bool,
) -> Option<Cow<'a, [u8]>> {
    let clean = |line: &'a [u8]| line.strip_suffix(b"\r").unwrap_or(line);
    let first = clean(rest.next()?);
    let mut line = Cow::Borrowed(first.get(..LONGEST_LINE).unwrap_or(first));
    while let Some(next) = rest.next_if(|l| l.starts_with(b" ") || l.starts_with(b"\t")) {
        let next = &clean(next)[usize::from(!spaced)..];
        let room = LONGEST_LINE - line.len();
        if room > 0 {
            line.to_mut()
                .extend_from_slice(next.get(..room).unwrap_or(next));
        }
    }
    Some(line)
}

impl<'a> Cards<'a> {
    /// The next line of the file with its end.
    fn next_line(&mut self) -> Option<&'a [u8]> {
        let rest = self.file.get(self.at..).filter(|rest| !rest.is_empty())?;
        let end = rest
            .iter()
            .position(|b| *b == b'\n')
            .map_or(rest.len(), |at| at + 1);
        self.at += end;
        self.line += 1;
        Some(&rest[..end])
    }

    /// Whether a line that begins at `at` is only the start of `wanted`, and the lines that
    /// continue it are the rest.
    fn is_folded(&self, at: usize, line: &[u8], wanted: &str) -> bool {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let start = wanted.as_bytes().get(..line.len());
        if line.is_empty()
            || line.len() == wanted.len()
            || !start.is_some_and(|start| start.eq_ignore_ascii_case(line))
        {
            return false;
        }
        let mut rest = self.file[at..].split(|b| *b == b'\n').peekable();
        unfolded(&mut rest, false).is_some_and(|line| is(&line, wanted))
    }

    /// Passes over the lines that continue the last one.
    fn pass_folds(&mut self) {
        while matches!(self.file.get(self.at), Some(b' ' | b'\t')) {
            self.next_line();
        }
    }
}

impl<'a> Iterator for Cards<'a> {
    type Item = Found<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let (start, mut folded) = loop {
            let at = self.at;
            let text = self.next_line()?;
            if is(text, BEGIN) {
                break (at, false);
            }
            if self.is_folded(at, text, BEGIN) {
                break (at, true);
            }
        };
        let line = self.line;
        if folded {
            self.pass_folds();
        }
        let inside = self.at;
        let (mut version, mut count, mut inner, mut nested) = (None, 0, 0, false);
        let (mut agent, mut open) = (false, false);
        let end = loop {
            let (at, lines) = (self.at, self.line);
            let Some(text) = self.next_line() else {
                break None;
            };
            let continues = open || text.starts_with(b" ") || text.starts_with(b"\t");
            // Only 2.1 goes on behind an equals sign.
            let encoded = open || !continues && convert::is_encoded(text);
            open = encoded
                && !matches!(version, Some("3.0" | "4.0"))
                && convert::before_break(text).is_some();
            if continues || text.trim_ascii().is_empty() {
                continue;
            }
            // Base64 of 2.1 goes on without a mark, and has no colon.
            count += usize::from(text.contains(&b':'));
            let folded_end = self.is_folded(at, text, END);
            if folded_end || is(text, END) {
                if inner == 0 {
                    if folded_end {
                        self.pass_folds();
                        folded = true;
                    }
                    break Some(at);
                }
                inner -= 1;
            } else if is(text, BEGIN) || self.is_folded(at, text, BEGIN) {
                if !agent {
                    // The next card begins although this one has no end.
                    (self.at, self.line) = (at, lines);
                    break None;
                }
                inner += 1;
                nested = true;
            } else if inner == 0 && version.is_none() {
                let mut rest = self.file[at..].split(|b| *b == b'\n').peekable();
                version = unfolded(&mut rest, false).and_then(|line| convert::version(&line));
            }
            agent = is(text, "AGENT:");
        };
        let raw = &self.file[start..self.at];
        let card = if raw.len() > MAX_CARD_BYTES {
            Err(LeftOut::TooLarge)
        } else if let Some(end) = end {
            if nested {
                Err(LeftOut::Nested)
            } else if count > 2 * MAX_CARD_LINES {
                // Far above the limit, so it is not worth preparing.
                Err(LeftOut::TooManyLines)
            } else if folded {
                let whole = [
                    b"BEGIN:VCARD\r\n",
                    &self.file[inside..end],
                    b"END:VCARD\r\n",
                ];
                ready(&whole.concat(), version).map(|ready| Ready {
                    source: Cow::Owned(ready.source.into_owned()),
                    converted: ready.converted,
                    filled: ready.filled,
                })
            } else {
                ready(raw, version)
            }
        } else {
            Err(LeftOut::Unfinished)
        };
        Some(Found {
            line,
            card,
            raw,
            spaced: version == Some("2.1"),
            version,
        })
    }
}

/// The one vCard 4.0 card of a resource as 3.0 to store, with the checks of [`cards`].
/// A resource with no card, two cards or another version is left out.
///
/// # Errors
/// Returns why the resource does not hold one card that can be stored as 3.0.
pub fn one_4_0(raw: &[u8]) -> Result<Ready<'_>, LeftOut> {
    let mut found = cards(raw);
    let first = found.next().ok_or(LeftOut::Unreadable)?;
    if found.next().is_some() {
        return Err(LeftOut::Nested);
    }
    let ready = first.card?;
    if first.version != Some("4.0") {
        return Err(LeftOut::Version);
    }
    Ok(ready)
}

/// Whether the text fits the character sets that its lines name. 3.0 and 4.0 are always UTF-8,
/// but programs name one all the same.
fn fits(text: &str) -> Result<(), LeftOut> {
    for line in lines(text) {
        let set = line
            .params()
            .filter(|(name, _)| name.eq_ignore_ascii_case("CHARSET"))
            .last();
        if let (Some((_, set)), Some(value)) = (set, line.value()) {
            convert::text(value.as_bytes(), Some(set))?;
        }
    }
    Ok(())
}

fn ready<'a>(raw: &'a [u8], version: Option<&str>) -> Result<Ready<'a>, LeftOut> {
    let text = |raw| {
        let text = std::str::from_utf8(raw).map_err(|_| LeftOut::Characters)?;
        fits(text).map(|()| text)
    };
    let source = match version {
        Some("3.0") => tidy(text(raw)?),
        Some("4.0") => Cow::Owned(convert::from_4_0(text(raw)?)),
        Some("2.1") => Cow::Owned(convert::from_2_1(raw)?),
        _ => return Err(LeftOut::Version),
    };
    let (source, filled) = complete(source, raw)?;
    if source.len() > MAX_CARD_BYTES {
        return Err(LeftOut::TooLarge);
    }
    if lines(&source).nth(MAX_CARD_LINES).is_some() {
        return Err(LeftOut::TooManyLines);
    }
    Card::parse(&source).ok_or(LeftOut::Unreadable)?;
    Ok(Ready {
        source,
        converted: version != Some("3.0"),
        filled,
    })
}

/// The same content lines, each ending in CRLF as the format wants it.
fn tidy(text: &str) -> Cow<'_, str> {
    let clean = |line: &str| line.ends_with("\r\n") && !line.trim_end().is_empty();
    let first = text.split_inclusive('\n').next().unwrap_or_default();
    if text.split_inclusive('\n').all(clean)
        && first.trim_end().len() + 2 == first.len()
        && text.trim_end().len() + 2 == text.len()
    {
        return Cow::Borrowed(text);
    }
    let mut tidy = String::with_capacity(text.len() + 16);
    let mut rest = text.trim_end().lines();
    tidy.push_str(rest.next().unwrap_or_default().trim_end());
    tidy.push_str("\r\n");
    for line in rest.filter(|line| !line.is_empty()) {
        tidy.push_str(line);
        tidy.push_str("\r\n");
    }
    Cow::Owned(tidy)
}

/// The name parts in the order in which people say them.
fn joined(parts: &str) -> String {
    let mut parts = split(parts, ';').into_iter().map(|p| part(p, " "));
    let parts: [String; 5] = std::array::from_fn(|_| parts.next().unwrap_or_default());
    arranged(parts.each_ref().map(String::as_str), 0)
}

/// Adds what a stored card must have and the file left out: names and an identifier.
fn complete<'a>(
    source: Cow<'a, str>,
    raw: &[u8],
) -> Result<(Cow<'a, str>, Option<Filled>), LeftOut> {
    // Each with whether it can be read. A name that cannot be read stays, and nothing else
    // is made of it.
    let mut found: [Option<(String, bool)>; 6] = Default::default();
    let mut blank = Vec::new();
    for line in lines(&source) {
        let kinds = ["UID", "FN", "N", "ORG", "EMAIL", "TEL"];
        let Some(at) = kinds
            .iter()
            .position(|k| k.eq_ignore_ascii_case(key(&line)))
        else {
            continue;
        };
        let value = line.value().unwrap_or_default();
        let plain = is_plain(&line);
        let value = match at {
            0 | 2 => value.into(),
            5 => number(&line)
                .map_or_else(String::new, |number| escape(&number))
                .into(),
            _ if at > 2 && !plain => Cow::Borrowed(""),
            // A line break alone is no text.
            _ if unescape(value).trim().is_empty() => Cow::Borrowed(""),
            _ => value.into(),
        };
        if !value.trim().is_empty() {
            found[at].get_or_insert_with(|| (value.into_owned(), plain || at > 2));
        } else if at < 3 {
            blank.push(line.range.clone());
        }
    }
    let [uid, name, parts, company, email, phone] = found;
    if uid.is_some() && name.is_some() && parts.is_some() && blank.is_empty() {
        return Ok((source, None));
    }
    let read = |value: Option<(String, bool)>| {
        let readable = value.filter(|(_, plain)| *plain);
        readable.map_or_default(|(value, _)| value)
    };
    let text = |value| unescape(&read(value)).trim().to_owned();
    let no_parts = parts.is_none();
    let mut filled = None;
    let mut added = String::new();
    if uid.is_none() {
        added.push_str(&fold(&format!("UID:{}", identifier(raw))));
    }
    let company = split(&read(company), ';')
        .first()
        .map_or_default(|name| part(name, ", "));
    if name.is_none() {
        let sources = [
            (joined(&read(parts)), Filled::Name),
            (company, Filled::Company),
            (text(email), Filled::Email),
            (text(phone), Filled::Phone),
        ];
        let (name, from) = sources
            .into_iter()
            .find(|(name, _)| !name.is_empty())
            .ok_or(LeftOut::NoName)?;
        filled = Some(from);
        added.push_str(&fold(&format!("FN:{}", escape(&name))));
        if no_parts {
            added.push_str("N:;;;;\r\n");
        }
    } else if no_parts {
        let name = text(name);
        // A company has no first name.
        let first = if name == company { "" } else { &name };
        filled = Some(Filled::Name);
        added.push_str(&fold(&format!("N:;{};;;", escape(first))));
    }
    let end = source.trim_end().rfind('\n').map_or(0, |at| at + 1);
    let mut all = String::with_capacity(source.len() + added.len());
    let mut at = 0;
    for range in blank {
        all.push_str(&source[at..range.start]);
        at = range.end;
    }
    all.push_str(&source[at..end]);
    all.push_str(&added);
    all.push_str(&source[end..]);
    Ok((Cow::Owned(all), filled))
}

/// The same for the same card, so that importing a file again finds what it added. Line ends
/// do not count, because programs change them on the way.
fn identifier(raw: &[u8]) -> String {
    let mut hash = Sha256::new();
    for line in raw.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if !line.is_empty() {
            hash.update(line);
            hash.update(b"\n");
        }
    }
    let mut name = String::from("stube-import-");
    for byte in &hash.finalize()[..16] {
        // Writing to a string cannot fail.
        let _ = write!(name, "{byte:02x}");
    }
    name
}

/// Whether two cards say the same. Where a line is folded and how it ends does not count.
#[must_use]
pub fn same_lines(one: &str, other: &str) -> bool {
    one == other || lines(one).map(text).eq(lines(other).map(text))
}

fn text(line: Line<'_>) -> Cow<'_, str> {
    line.text
}
