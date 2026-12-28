//! The line format that iCalendar (RFC 5545, section 3.1) and vCard (RFC 6350,
//! section 3.2) share: where each logical line is, what it is called and what it holds.
//! It gives no meaning to a line and never changes one.

use std::{borrow::Cow, ops::Range};

#[cfg(test)]
mod tests;

/// One logical line, unfolded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<'a> {
    /// Its bytes in the source, with every fold and the line end.
    pub range: Range<usize>,
    /// The unfolded text without the line end.
    pub text: Cow<'a, str>,
}

impl Line<'_> {
    /// The property name as written, before any parameter.
    #[must_use]
    pub fn name(&self) -> &str {
        // Quotes hide a colon here too, or the value would begin somewhere else.
        let ends = [self.text.find(';'), unquoted(&self.text, ':')];
        let end = ends.into_iter().flatten().min().unwrap_or(self.text.len());
        &self.text[..end]
    }

    /// Everything after the first colon outside quotes, still escaped.
    #[must_use]
    pub fn value(&self) -> Option<&str> {
        let colon = unquoted(&self.text, ':')?;
        Some(&self.text[colon + 1..])
    }

    /// Parameter names and their values as written, without surrounding quotes.
    pub fn params(&self) -> impl Iterator<Item = (&str, &str)> {
        let end = unquoted(&self.text, ':').unwrap_or(self.text.len());
        let mut rest = self.text[..end].get(self.name().len() + 1..);
        std::iter::from_fn(move || {
            let current = rest.take()?;
            let param = match unquoted(current, ';') {
                Some(at) => {
                    rest = Some(&current[at + 1..]);
                    &current[..at]
                }
                None => current,
            };
            let (name, value) = param.split_once('=').unwrap_or((param, ""));
            let bare = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
            Some((name, bare.unwrap_or(value)))
        })
    }
}

fn unquoted(text: &str, wanted: char) -> Option<usize> {
    let mut quoted = false;
    text.char_indices().find_map(|(at, c)| {
        quoted ^= c == '"';
        (c == wanted && !quoted).then_some(at)
    })
}

/// Every logical line that is not blank, in order. Accepts CRLF and bare LF line ends.
pub fn lines(source: &str) -> impl Iterator<Item = Line<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let start = at;
            let first = physical(source, &mut at)?;
            let mut text = Cow::Borrowed(first);
            while source[at..].starts_with([' ', '\t']) {
                let next = physical(source, &mut at)?;
                text.to_mut().push_str(&next[1..]);
            }
            if !text.is_empty() {
                return Some(Line {
                    range: start..at,
                    text,
                });
            }
        }
    })
}

fn physical<'a>(source: &'a str, at: &mut usize) -> Option<&'a str> {
    let rest = source.get(*at..).filter(|rest| !rest.is_empty())?;
    let (line, length) = match rest.split_once('\n') {
        Some((line, _)) => (line.strip_suffix('\r').unwrap_or(line), line.len() + 1),
        None => (rest, rest.len()),
    };
    *at += length;
    Some(line)
}

/// One logical line in physical lines of at most 75 bytes, each ending in CRLF.
#[must_use]
pub fn fold(line: &str) -> String {
    let mut folded = String::with_capacity(line.len() + line.len() / 25 + 2);
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 75 {
            folded.push_str("\r\n ");
            width = 1;
        }
        folded.push(c);
        width += c.len_utf8();
    }
    folded.push_str("\r\n");
    folded
}

/// A text value as both formats write it (RFC 5545, section 3.3.11).
#[must_use]
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\\' | ';' | ',' => escaped.extend(['\\', c]),
            '\n' => escaped.push_str("\\n"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// The text of a written value. What is not an escape stays as it is.
#[must_use]
pub fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut rest = value.chars();
    while let Some(c) = rest.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match rest.next() {
            Some('n' | 'N') => text.push('\n'),
            // Some programs escape the colon as well (RFC 2426 lets them).
            Some(c @ ('\\' | ';' | ',' | ':')) => text.push(c),
            other => {
                text.push('\\');
                text.extend(other);
            }
        }
    }
    text
}
