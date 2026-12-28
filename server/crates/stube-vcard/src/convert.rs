//! Writing a card in vCard 2.1 or 4.0 as 3.0. Only lines that 3.0 writes in another way
//! change. Every step reads its input once, and no value grows to more than six times its
//! length before the card meets its limit.
use crate::{edit::Written, file::LeftOut, key, read::is_day};
use encoding_rs::Encoding;
use std::borrow::Cow;
use stube_content_lines::{Line, fold, lines};

fn header(line: &[u8]) -> &[u8] {
    let end = line.iter().position(|b| *b == b':').unwrap_or(line.len());
    &line[..end]
}

fn holds(text: &[u8], wanted: &[u8]) -> bool {
    text.windows(wanted.len())
        .any(|part| part.eq_ignore_ascii_case(wanted))
}

/// Whether the value of this line is quoted-printable.
pub(crate) fn is_encoded(line: &[u8]) -> bool {
    holds(header(line), b"QUOTED-PRINTABLE")
}

/// What stands before the equals sign that continues a quoted-printable value on the next
/// line.
pub(crate) fn before_break(line: &[u8]) -> Option<&[u8]> {
    line.trim_ascii_end().strip_suffix(b"=")
}

/// The version that a line names.
pub(crate) fn version(line: &[u8]) -> Option<&'static str> {
    if !header(line).eq_ignore_ascii_case(b"VERSION") {
        return None;
    }
    let value = line[b"VERSION".len()..].strip_prefix(b":")?.trim_ascii();
    let known = ["2.1", "3.0", "4.0"];
    Some(
        known
            .into_iter()
            .find(|known| known.as_bytes() == value)
            .unwrap_or("other"),
    )
}

/// Keeps a value readable for programs that take a year for granted, in the way in which
/// phones do it: they name one that they leave out.
fn birthday(line: &mut Written) {
    let Some(rest) = line.value.trim().strip_prefix("--") else {
        return;
    };
    let (Some(month), Some(day)) = (rest.get(..2), rest.get(2..)) else {
        return;
    };
    let day = day.strip_prefix('-').unwrap_or(day);
    // 1604 is a leap year.
    let date = format!("1604-{month}-{day}");
    if is_day(&date) {
        line.value = date;
        line.without("VALUE", None);
        line.params.push("X-APPLE-OMIT-YEAR=1604".into());
    }
}

const PICTURES: &[&str] = &["PHOTO", "LOGO", "SOUND", "KEY"];

/// In 4.0 these are addresses unless they say otherwise, and in 3.0 they are data.
fn picture(line: &mut Written) {
    let data = line.value.split_once(',').and_then(|(kind, data)| {
        let kind = kind.strip_suffix('\\').unwrap_or(kind);
        let lower = kind.to_ascii_lowercase();
        let media = lower.strip_prefix("data:")?.strip_suffix(";base64")?;
        Some((media.to_owned(), data.to_owned()))
    });
    let named = |name: &str| {
        let is = |param: &String| {
            let name_of = param.split('=').next().unwrap_or_default();
            name_of.eq_ignore_ascii_case(name)
        };
        line.params.iter().any(is)
    };
    let Some((media, data)) = data else {
        if !named("VALUE") && !named("ENCODING") {
            line.params.push("VALUE=uri".into());
        }
        return;
    };
    let typed = named("TYPE") || named("MEDIATYPE");
    line.without("VALUE", None);
    line.params.push("ENCODING=b".into());
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"+-./".contains(&b);
    if !typed && !media.is_empty() && media.bytes().all(plain) {
        line.params.push(match media.split_once('/') {
            Some(("image" | "audio", kind)) => format!("TYPE={}", kind.to_ascii_uppercase()),
            _ => format!("MEDIATYPE={media}"),
        });
    }
    line.value = data;
}

/// The number of a `tel:` address, as text.
fn number(line: &mut Written) {
    if let Some(number) = line.value.get(4..).filter(|number| {
        line.value[..4].eq_ignore_ascii_case("tel:") && number.bytes().any(|b| b.is_ascii_digit())
    }) {
        line.value = if number.contains('\\') {
            number.to_owned()
        } else {
            number.replace(';', "\\;").replace(',', "\\,")
        };
        line.without("VALUE", Some("uri"));
    }
}

/// 3.0 has neither quoted lists of types nor numbered preferences.
fn types(line: &mut Written) {
    for param in &mut line.params {
        let Some((name, value)) = param.split_once('=') else {
            continue;
        };
        if name.eq_ignore_ascii_case("PREF") && value.trim_matches('"') == "1" {
            *param = "TYPE=pref".into();
        } else if name.eq_ignore_ascii_case("TYPE") && value.starts_with('"') {
            let list = value.trim_matches('"');
            let plain = |b: u8| b.is_ascii_alphanumeric() || b"-,".contains(&b);
            if list.bytes().all(plain) {
                *param = format!("{name}={list}");
            }
        }
    }
}

/// 4.0 lets a card have several of these, and 3.0 has one.
fn once(seen: &mut Vec<&'static str>, key: &str) -> Option<&'static str> {
    let (kind, other) = match key {
        "FN" => ("FN", "X-ALTERNATE-FN"),
        "N" => ("N", "X-ALTERNATE-N"),
        _ => return None,
    };
    if seen.contains(&kind) {
        return Some(other);
    }
    seen.push(kind);
    None
}

fn rename(line: &mut Written, name: &str) {
    let group = line.name.rsplit_once('.').map(|(group, _)| group);
    line.name = group.map_or_else(|| name.to_owned(), |group| format!("{group}.{name}"));
}

const BEGIN: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\n";
const END: &str = "END:VCARD\r\n";

/// A line without a value stays, so that the reader refuses the card.
pub(crate) fn from_4_0(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 256);
    out.push_str(BEGIN);
    let mut seen = Vec::new();
    for line in lines(source) {
        let name = key(&line).to_ascii_uppercase();
        if name == "VERSION" || line.text.trim_end().eq_ignore_ascii_case("BEGIN:VCARD") {
            continue;
        }
        if line.text.trim_end().eq_ignore_ascii_case("END:VCARD") {
            break;
        }
        if line.value().is_some() {
            let mut new = Written::of(&line);
            types(&mut new);
            match name.as_str() {
                "TEL" => number(&mut new),
                "BDAY" => birthday(&mut new),
                name if PICTURES.contains(&name) => picture(&mut new),
                name => {
                    if let Some(other) = once(&mut seen, name) {
                        rename(&mut new, other);
                    }
                }
            }
            let new = new.text();
            if new != line.text {
                out.push_str(&fold(&new));
                continue;
            }
        }
        for line in source[line.range].lines() {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str(END);
    out
}

/// The bytes that quoted-printable stands for (RFC 2045, section 6.7).
fn decoded(text: &[u8]) -> Result<Vec<u8>, LeftOut> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.iter();
    while let Some(b) = rest.next() {
        if *b != b'=' {
            bytes.push(*b);
            continue;
        }
        let mut digit = || char::from(*rest.next()?).to_digit(16);
        let (Some(high), Some(low)) = (digit(), digit()) else {
            return Err(LeftOut::Characters);
        };
        bytes.push(u8::try_from(high * 16 + low).map_err(|_| LeftOut::Characters)?);
    }
    Ok(bytes)
}

/// Text in the character set that the card names. Nothing is guessed or replaced.
pub(crate) fn text(bytes: &[u8], charset: Option<&str>) -> Result<String, LeftOut> {
    let ascii = |name: &str| {
        ["US-ASCII", "ASCII"]
            .iter()
            .any(|a| a.eq_ignore_ascii_case(name))
    };
    let text = match charset {
        None => std::str::from_utf8(bytes).ok().map(Cow::Borrowed),
        // The label stands for windows-1252 on the web.
        Some(name) if ascii(name) && !bytes.is_ascii() => None,
        Some(name) => Encoding::for_label(name.as_bytes())
            .and_then(|set| set.decode_without_bom_handling_and_without_replacement(bytes)),
    };
    text.map(Cow::into_owned).ok_or(LeftOut::Characters)
}

/// The parameters of a 2.1 line that say how its value is written.
#[derive(Default)]
struct Coding {
    quoted: bool,
    base64: bool,
    charset: Option<String>,
}

impl Coding {
    /// Takes these out of the parameters and writes the bare types of 2.1 as a list.
    fn of(line: &mut Written) -> Result<Self, LeftOut> {
        let mut coding = Self::default();
        let (mut types, mut others) = (Vec::new(), Vec::new());
        for param in std::mem::take(&mut line.params) {
            let (name, value) = param.split_once('=').unwrap_or(("", &param));
            let value = value.trim_matches('"');
            match (
                name.trim().to_ascii_uppercase().as_str(),
                value.trim().to_ascii_uppercase().as_str(),
            ) {
                ("" | "ENCODING", "QUOTED-PRINTABLE") => coding.quoted = true,
                ("" | "ENCODING", "BASE64") | ("ENCODING", "B") => coding.base64 = true,
                ("" | "ENCODING", "" | "7BIT" | "8BIT") | ("VALUE", "INLINE") => {}
                ("ENCODING", _) => return Err(LeftOut::Characters),
                ("CHARSET", _) => coding.charset = Some(value.trim().to_owned()),
                ("VALUE", "URL") => others.push("VALUE=uri".to_owned()),
                ("" | "TYPE", _) => types.push(value.to_owned()),
                _ => others.push(param),
            }
        }
        if !types.is_empty() {
            line.params.push(format!("TYPE={}", types.join(",")));
        }
        line.params.append(&mut others);
        if coding.base64 {
            line.params.push("ENCODING=b".into());
        }
        Ok(coding)
    }
}

/// Text of 2.1 as 3.0 escapes it. A semicolon that is not escaped separates parts, if the
/// value has any. A backslash before anything else is just a backslash.
fn escaped(value: &str, parts: bool) -> String {
    let mut out = String::with_capacity(value.len() + 16);
    let mut rest = value.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\\' if rest.next_if_eq(&';').is_some() => out.push_str("\\;"),
            '\\' => out.push_str("\\\\"),
            ';' if parts => out.push(';'),
            ';' | ',' => out.extend(['\\', c]),
            '\r' | '\n' => {
                if c == '\r' {
                    rest.next_if_eq(&'\n');
                }
                out.push_str("\\n");
            }
            _ => out.push(c),
        }
    }
    out
}

/// Properties of 2.1 whose value is one text.
const TEXTS: &[&str] = &[
    "FN", "TITLE", "ROLE", "NOTE", "TEL", "EMAIL", "LABEL", "NICKNAME", "MAILER",
];
const PARTS: &[&str] = &["N", "ADR", "ORG"];

pub(crate) fn from_2_1(raw: &[u8]) -> Result<String, LeftOut> {
    let mut out = String::with_capacity(raw.len() + 256);
    out.push_str(BEGIN);
    let mut rest = raw
        .split(|b| *b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    rest.next();
    let mut rest = rest.peekable();
    while let Some(first) = rest.next() {
        if first.trim_ascii().is_empty() {
            continue;
        }
        if first.trim_ascii_end().eq_ignore_ascii_case(b"END:VCARD") {
            break;
        }
        let colon = header(first).len();
        if colon == first.len() {
            return Err(LeftOut::Unreadable);
        }
        let name = text(&first[..=colon], None)?;
        let mut line = Written::of(&Line {
            range: 0..0,
            text: name.into(),
        });
        let coding = Coding::of(&mut line)?;
        let mut value = first[colon + 1..].to_vec();
        if coding.quoted {
            while let Some(kept) = before_break(&value).map(<[u8]>::len) {
                value.truncate(kept);
                let Some(next) = rest.next() else { break };
                value.extend_from_slice(next);
                // Only the line that was just added can end in another break.
                if before_break(next).is_none() {
                    break;
                }
            }
        }
        let folded = |line: &&[u8]| line.starts_with(b" ") || line.starts_with(b"\t");
        let more = |line: &&[u8]| {
            let data = coding.base64 && !line.is_empty() && !line.contains(&b':');
            data || folded(line)
        };
        while let Some(next) = rest.next_if(more) {
            value.extend_from_slice(next);
        }
        if line.key().eq_ignore_ascii_case("VERSION") {
            continue;
        }
        if coding.base64 {
            value.retain(|b| !b.is_ascii_whitespace());
        }
        if coding.quoted {
            value = decoded(&value)?;
        }
        let value = text(&value, coding.charset.as_deref())?;
        let is = |list: &[&str]| list.iter().any(|k| k.eq_ignore_ascii_case(line.key()));
        line.value = if is(TEXTS) {
            escaped(&value, false)
        } else if is(PARTS) || coding.quoted && !is(&["URL", "SOURCE"]) {
            escaped(&value, true)
        } else {
            value.replace("\r\n", "\\n").replace(['\r', '\n'], "\\n")
        };
        if line.key().eq_ignore_ascii_case("BDAY") {
            birthday(&mut line);
        }
        out.push_str(&line.line());
    }
    out.push_str(END);
    Ok(out)
}
