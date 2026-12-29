//! The `[[links]]` and `#tags` written in a Markdown note (notes-app D4). The web reader
//! follows the same rules; `web/test/note-marks.json` holds both to them.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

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

/// What a note holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// The links in their order.
    pub links: Vec<Link>,
    /// The tags in their order, without `#`.
    pub tags: Vec<String>,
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
    for (event, range) in Parser::new_ext(body, options).into_offset_iter() {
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
    marks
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
    before.take_while(|&&byte| byte == b'\\').count() % 2 == 1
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
    fn a_name_is_compared_without_case_folder_and_ending() {
        assert_eq!(key("Trips/Packing LIST.MD"), key("packing list"));
        assert_eq!(key("Straße"), key("STRASSE.markdown"));
        assert_ne!(key("v1.2"), key("v1"));
    }
}
