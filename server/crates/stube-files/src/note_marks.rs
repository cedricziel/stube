//! The `[[links]]` and `#tags` written in a Markdown note (notes-app D4). The web reader
//! follows the same rules; `web/test/note-marks.json` holds both to them.

use std::ops::Range;

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::names::name_key;

/// A link to another note, or a picture shown in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The name or the end of a path, as written; empty for a place in the same note.
    pub name: String,
    /// Where `name` stands in the source, blanks at its edges left out.
    pub at: Range<usize>,
    /// The heading after `#`.
    pub heading: Option<String>,
    /// The words shown instead of the name.
    pub text: Option<String>,
    /// Written with `!` in front.
    pub embed: bool,
}

/// The relative address of an ordinary link or picture, such as `(Trips/Lake%20house.md#way)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The path as it is meant, without `%20`; what follows `?` or `#` is left out.
    pub path: String,
    /// Where the path stands in the source, as written.
    pub at: Range<usize>,
}

/// What a note holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// The links in their order.
    pub links: Vec<Link>,
    /// The tags in their order, without `#`.
    pub tags: Vec<String>,
    /// The relative addresses in their order.
    pub addresses: Vec<Address>,
}

/// Whether two texts differ in nothing but what their links and pictures lead to.
#[must_use]
pub(crate) fn same_words(a: &str, b: &str) -> bool {
    a == b || words(a) == words(b)
}

/// The text around the targets of the links and pictures.
fn words(text: &str) -> Vec<&str> {
    let marks = read(text);
    let links = marks.links.into_iter().map(|link| link.at);
    let mut targets: Vec<_> = links
        .chain(marks.addresses.into_iter().map(|address| address.at))
        .collect();
    targets.sort_unstable_by_key(|at| at.start);
    let mut words = Vec::with_capacity(targets.len() + 1);
    let mut done = 0;
    for at in targets {
        words.push(&text[done..at.start]);
        done = at.end;
    }
    words.push(&text[done..]);
    words
}

/// The compared form of a note's name: its last part, without `.md` and without case.
#[must_use]
pub fn key(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name).trim();
    name_key(stem(last))
}

/// Whether a file of this name is a note.
#[must_use]
pub fn is_note(name: &str) -> bool {
    stem(name).len() < name.len()
}

/// A note's name as a person says it.
#[must_use]
pub fn stem(name: &str) -> &str {
    for ending in [".md", ".markdown"] {
        let cut = name.len().saturating_sub(ending.len());
        if name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(ending) {
            return &name[..cut];
        }
    }
    name
}

/// Reads the links and tags of `source`. Code, HTML, properties at the top and the words of
/// other links hold none.
#[must_use]
pub fn read(source: &str) -> Marks {
    let start = properties(source);
    let body = &source[start..];
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    let mut marks = Marks::default();
    let mut run = Run::default();
    let (mut code, mut inside_link) = (false, 0_u32);
    let parser = Parser::new_ext(body, options);
    for (_, found) in parser.reference_definitions().iter() {
        // Only this far, so that no part of the note is read for two definitions.
        let source = &source[..start + found.span.end];
        let words = start + found.span.start + 1;
        let end = unescaped(&source[words..], |sign| sign == ']');
        marks
            .addresses
            .extend(end.and_then(|end| address(source, words + end, "]:", &found.dest)));
    }
    // The links not closed yet: the address, and where the words inside end so far.
    let mut open: Vec<(Option<String>, usize)> = Vec::new();
    for (event, range) in parser.into_offset_iter() {
        match &event {
            Event::Start(
                Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }
                | Tag::Image {
                    link_type,
                    dest_url,
                    ..
                },
            ) => {
                let sign = if matches!(event, Event::Start(Tag::Image { .. })) {
                    2
                } else {
                    1
                };
                let inline = *link_type == LinkType::Inline;
                open.push((
                    inline.then(|| dest_url.to_string()),
                    start + range.start + sign,
                ));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some((Some(url), end)) = open.pop() {
                    let source = &source[..start + range.end];
                    marks.addresses.extend(address(source, end, "](", &url));
                }
                if let Some((_, end)) = open.last_mut() {
                    *end = start + range.end;
                }
            }
            _ => {
                if let Some((_, end)) = open.last_mut() {
                    *end = (*end).max(start + range.end);
                }
            }
        }
        match event {
            Event::Text(text) if !code && inside_link == 0 => {
                run.push(&text, &(range.start + start..range.end + start));
                continue;
            }
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_)) => {
                code = false;
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => inside_link += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => {
                inside_link = inside_link.saturating_sub(1);
            }
            _ => {}
        }
        run.finish(source, &mut marks);
    }
    run.finish(source, &mut marks);
    marks.addresses.sort_by_key(|address| address.at.start);
    marks
}

/// The first sign that `stop` wants and no backslash takes its meaning from. Each sign is looked
/// at once, however many backslashes there are.
fn unescaped(text: &str, mut stop: impl FnMut(char) -> bool) -> Option<usize> {
    let mut after = false;
    let found = text.char_indices().find(|&(_, sign)| {
        #[cfg(test)]
        tests::LOOKS.set(tests::LOOKS.get() + 1);
        let plain = !after || !sign.is_ascii_punctuation();
        after = sign == '\\' && !after;
        plain && stop(sign)
    });
    found.map(|(at, _)| at)
}

/// The address `url` that follows the `sign` at `from`; `None` when it is not a relative path,
/// or is written in a way that hides where the path ends.
fn address(source: &str, from: usize, sign: &str, url: &str) -> Option<Address> {
    let after = source.get(from..)?.strip_prefix(sign)?;
    let rest = after.trim_start_matches([' ', '\t', '\r', '\n']);
    let mut at = source.len() - rest.len();
    let written = if let Some(inner) = rest.strip_prefix('<') {
        at += 1;
        &inner[..unescaped(inner, |sign| sign == '>')?]
    } else {
        let mut open = 0_u32;
        let end = unescaped(rest, |sign| {
            match sign {
                '(' => open += 1,
                ')' if open == 0 => return true,
                ')' => open -= 1,
                _ => {}
            }
            sign.is_ascii_whitespace()
        });
        &rest[..end.unwrap_or(rest.len())]
    };
    let path = &url[..url.find(['?', '#']).unwrap_or(url.len())];
    let len = if written == url {
        path.len()
    } else if path.len() == url.len() {
        written.len()
    } else {
        return None;
    };
    // As the window reads it: what has a scheme leads out, and `/` starts at another place.
    let scheme = path.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    if scheme || path.is_empty() || path.starts_with('/') {
        return None;
    }
    Some(Address {
        path: percent_decode_str(path).decode_utf8().ok()?.into_owned(),
        at: at..at + len,
    })
}

/// `name` as one part of an address.
#[must_use]
pub fn encoded(name: &str) -> String {
    const SIGNS: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'#')
        .add(b'%')
        .add(b'&')
        .add(b'(')
        .add(b')')
        .add(b'*')
        .add(b':')
        .add(b'<')
        .add(b'>')
        .add(b'?')
        .add(b'[')
        .add(b'\\')
        .add(b']')
        .add(b'_')
        .add(b'`')
        .add(b'|')
        .add(b'~');
    let mut out = String::with_capacity(name.len());
    for sign in name.chars() {
        let mut bytes = [0; 4];
        let text = sign.encode_utf8(&mut bytes);
        if sign.is_ascii() {
            out.extend(utf8_percent_encode(text, SIGNS));
        } else {
            out.push_str(text);
        }
    }
    out
}

/// The parts of the place that `path` names in a note whose folder has the parts `folder`, from
/// the notebook down; `None` when it leads out of the notebook.
#[must_use]
pub fn leads(folder: &[String], path: &str) -> Option<Vec<String>> {
    let mut place = folder.to_vec();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                place.pop()?;
            }
            name => place.push(name.to_owned()),
        }
    }
    Some(place)
}

/// How many bytes the properties at the top take, as other programs write them.
fn properties(source: &str) -> usize {
    let mut lines = source.split_inclusive('\n');
    let mut end = 0;
    let Some(first) = lines.next() else { return 0 };
    if first
        .trim_start_matches('\u{feff}')
        .trim_end_matches(['\r', '\n'])
        != "---"
    {
        return 0;
    }
    end += first.len();
    for (at, line) in lines.enumerate() {
        let text = line.trim_end();
        if at == 0 {
            let named = text.split_once(':').is_some_and(|(name, _)| {
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '-'))
            });
            if !named {
                return 0;
            }
        }
        end += line.len();
        if at > 0 && (text == "---" || text == "...") {
            return end;
        }
    }
    0
}

/// Text that stands together: the parser hands out brackets and escaped signs one by one.
#[derive(Debug, Default)]
struct Run {
    text: String,
    /// For each byte of `text`, where it stands in the source.
    at: Vec<Range<usize>>,
}

impl Run {
    fn push(&mut self, text: &str, range: &Range<usize>) {
        // An entity such as `&amp;` is longer in the source; each of its bytes points at it.
        let same = range.len() == text.len();
        self.at.extend(
            (range.start..).take(text.len()).map(
                |at| {
                    if same { at..at + 1 } else { range.clone() }
                },
            ),
        );
        self.text.push_str(text);
    }

    fn finish(&mut self, source: &str, marks: &mut Marks) {
        let text = std::mem::take(&mut self.text);
        let at = std::mem::take(&mut self.at);
        // Where to look for the next link, and the text no link has taken yet.
        let (mut next, mut rest) = (0, 0);
        while let Some(open) = text[next..].find("[[").map(|found| found + next) {
            let Some(end) = closing(&text, open + 2) else {
                next = open + 1;
                continue;
            };
            let brackets = [open, open + 1, end, end + 1];
            let real = !brackets.iter().any(|&byte| escaped(source, at[byte].start));
            let link = real.then(|| link(&text, &at, open, end)).flatten();
            if let Some(link) = link {
                let from = if link.embed { open - 1 } else { open };
                tags(source, &text[rest..from], &at[rest..from], &mut marks.tags);
                marks.links.push(link);
                rest = end + 2;
            }
            next = end + 2;
        }
        tags(source, &text[rest..], &at[rest..], &mut marks.tags);
    }
}

/// Where `]]` ends a link that opened before `from`; a bracket or a new line ends the search.
fn closing(text: &str, from: usize) -> Option<usize> {
    let stop = text[from..].find(['[', ']', '\n'])? + from;
    text[stop..].starts_with("]]").then_some(stop)
}

fn escaped(source: &str, at: usize) -> bool {
    let before = source.as_bytes()[..at].iter().rev();
    let signs = before.take_while(|&&byte| byte == b'\\').count();
    #[cfg(test)]
    tests::LOOKS.set(tests::LOOKS.get() + signs);
    signs % 2 == 1
}

fn link(text: &str, at: &[Range<usize>], open: usize, end: usize) -> Option<Link> {
    let whole = &text[open + 2..end];
    let (target, words) = match whole.split_once('|') {
        Some((target, words)) => (target, Some(words)),
        None => (whole, None),
    };
    let (name, heading) = match target.split_once('#') {
        Some((name, heading)) => (name, Some(heading)),
        None => (target, None),
    };
    let some = |part: Option<&str>| {
        part.map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
    };
    let heading = some(heading);
    let from = open + 2 + (name.len() - name.trim_start().len());
    let name = name.trim();
    if name.is_empty() && heading.is_none() {
        return None;
    }
    let at = if name.is_empty() {
        at[open + 1].end..at[open + 1].end
    } else {
        at[from].start..at[from + name.len() - 1].end
    };
    Some(Link {
        name: name.to_owned(),
        at,
        heading,
        text: some(words),
        embed: open > 0 && text.as_bytes()[open - 1] == b'!',
    })
}

/// Tags stand after a blank or at the start of a line, and are not only digits.
fn tags(source: &str, text: &str, at: &[Range<usize>], found: &mut Vec<String>) {
    for (index, _) in text.match_indices('#') {
        let place = at[index].start;
        let first = source[..place]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if !first || !source[place..].starts_with('#') {
            continue;
        }
        let tag: String = text[index + 1..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/'))
            .collect();
        let tag = tag.trim_end_matches('/');
        let named = tag.chars().any(|c| !c.is_numeric() && c != '/');
        if named && !tag.starts_with('/') && !tag.contains("//") {
            found.push(tag.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    thread_local! {
        /// How many signs were looked at to tell which ones are escaped.
        pub(super) static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn only_targets_may_differ() {
        let before = "# Trip\n[[Bread#Oven|bake]] ![x](Map.png) `[[Bread]]`";
        let after = "# Trip\n[[Old/Bread#Oven|bake]] ![x](../Map.png) `[[Bread]]`";
        assert!(same_words(before, after));
        for other in [
            "# Trips\n[[Old/Bread#Oven|bake]] ![x](../Map.png) `[[Bread]]`",
            "# Trip\n[[Old/Bread#Fire|bake]] ![x](../Map.png) `[[Bread]]`",
            "# Trip\n[[Old/Bread#Oven|cook]] ![x](../Map.png) `[[Bread]]`",
            "# Trip\n[[Old/Bread#Oven|bake]] ![x](../Map.png) `[[Old/Bread]]`",
            "# Trip\n[[Old/Bread#Oven|bake]] `[[Bread]]`",
            "# Trip\n[[Old/Bread#Oven|bake]] ![x](../Map.png) `[[Bread]]` and more",
        ] {
            assert!(!same_words(before, other), "{other}");
        }
    }

    #[test]
    fn note_marks_are_the_same_as_in_the_window() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../web/test/note-marks.json")).unwrap();
        for case in cases {
            let source = case["source"].as_str().unwrap();
            let marks = read(source);
            let links: Vec<Value> = marks
                .links
                .iter()
                .map(|link| {
                    let mut value = json!({ "name": link.name });
                    if let Some(heading) = &link.heading {
                        value["heading"] = json!(heading);
                    }
                    if let Some(text) = &link.text {
                        value["text"] = json!(text);
                    }
                    if link.embed {
                        value["embed"] = json!(true);
                    }
                    value
                })
                .collect();
            assert_eq!(json!(links), case["links"], "{}", case["about"]);
            assert_eq!(json!(marks.tags), case["tags"], "{}", case["about"]);
        }
    }

    #[test]
    fn a_link_says_where_its_name_stands() {
        let source = "\u{feff}---\r\nup: x\r\n---\r\nSalt &amp; [[ Größe #A|b]] | \\[[no]]";
        let links = read(source).links;
        assert_eq!(links.len(), 1);
        assert_eq!(&source[links[0].at.clone()], "Größe");
        let entity = "[[Salt &amp; Pepper]]";
        let links = read(entity).links;
        assert_eq!(links[0].name, "Salt & Pepper");
        assert_eq!(&entity[links[0].at.clone()], "Salt &amp; Pepper");
        let table = "| a |\n| - |\n| [[Lake house\\|the lake]] |";
        let links = read(table).links;
        assert_eq!(&table[links[0].at.clone()], "Lake house");
    }

    #[test]
    fn an_address_says_where_it_stands() {
        let source = "---\nup: x\n---\n[a](Trips/Lake%20house.md#way \"Go](x)\") ![**b** `](c)`](<My map.png>)\n\
                      [![](in.png)](out.md) [d][1] [e](a\\(b.md) [f](x(1).md)\n\n[1]: ../Bread.md 'T'\n";
        let marks = read(source);
        let found: Vec<(&str, &str)> = marks
            .addresses
            .iter()
            .map(|address| (address.path.as_str(), &source[address.at.clone()]))
            .collect();
        assert_eq!(
            found,
            [
                ("Trips/Lake house.md", "Trips/Lake%20house.md"),
                ("My map.png", "My map.png"),
                ("in.png", "in.png"),
                ("out.md", "out.md"),
                ("a(b.md", "a\\(b.md"),
                ("x(1).md", "x(1).md"),
                ("../Bread.md", "../Bread.md"),
            ]
        );
        for none in [
            "[a](https://example.org/a.md)",
            "[a](mailto:a@example.org)",
            "[a](/a.md)",
            "[a](#way)",
            "[a]()",
            "<https://example.org>",
            "`[a](a.md)`",
            "[a](%FF.md)",
            "[a](a&amp;b.md#c)",
        ] {
            assert_eq!(read(none).addresses, [], "{none}");
        }
    }

    #[test]
    fn a_hostile_note_is_looked_at_once() {
        const MANY: usize = 2000;
        for (start, part, end) in [
            ("[a](", "\\", ".md)"),
            ("[a](", "\\(", ".md)"),
            ("[a](<", "\\", ".md>)"),
            ("[a](<", "\\>", ".md>)"),
            ("[", "\\]", "]: a.md"),
            ("[", "\\\\", "]: a.md"),
            ("[[", "\\", "]]"),
            ("", "[a](\\\\.md) ", ""),
        ] {
            let source = format!("{start}{}{end}", part.repeat(MANY / part.len()));
            LOOKS.set(0);
            assert_eq!(read(&source).tags, Vec::<String>::new());
            let looks = LOOKS.get();
            assert!(
                looks <= 4 * source.len(),
                "{start}{part}: {looks} looks at {} bytes",
                source.len()
            );
        }
    }

    #[test]
    fn a_name_in_an_address_reads_as_it_was() {
        for name in [
            "Lake house (1).md",
            "a_b*c#d%20?.md",
            "Größe & <x>.md",
            "x\\y|z.md",
            "Trip: Rome.md",
        ] {
            let link = format!("[a]({})", encoded(name));
            assert_eq!(read(&link).addresses[0].path, name, "{link}");
        }
        assert_eq!(encoded("Größe.md"), "Größe.md");
    }

    #[test]
    fn an_address_leads_from_the_folder() {
        let folder = ["Trips".to_owned(), "2026".to_owned()];
        let place = |path| leads(&folder, path).map(|parts| parts.join("/"));
        assert_eq!(place("../List.md").as_deref(), Some("Trips/List.md"));
        assert_eq!(
            place("./a//List.md").as_deref(),
            Some("Trips/2026/a/List.md")
        );
        assert_eq!(place("../../../List.md"), None);
    }

    #[test]
    fn a_name_is_compared_without_case_folder_and_ending() {
        assert_eq!(key("Trips/Packing LIST.MD"), key("packing list"));
        assert_eq!(key("Straße"), key("STRASSE.markdown"));
        assert_ne!(key("v1.2"), key("v1"));
    }
}
