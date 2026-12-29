//! The text of a DOCX file.

use std::collections::HashMap;
use std::io::{Read, Seek};

use quick_xml::events::BytesStart;

use crate::out::{Out, Role};
use crate::{Node, Parts, Stop, attribute};

/// How many styles a style may be based on, one on the other.
const STYLE_DEPTH: usize = 10;

/// What a paragraph, or the style of one, says about itself.
#[derive(Debug, Clone, Default)]
struct Paragraph {
    /// The style it has or is based on.
    style: Option<String>,
    /// Its heading level; 0 says that it is body text, whatever its style is.
    heading: Option<u8>,
    /// Whether it is in a list.
    listed: Option<bool>,
    level: u8,
}

impl Paragraph {
    /// Takes in a property element.
    fn describe(&mut self, name: &str, element: &BytesStart<'_>) {
        let value = || attribute(element, "val");
        match name {
            "pStyle" | "basedOn" => self.style = value(),
            // Nine levels, counted from 0; 9 stands for body text.
            "outlineLvl" => {
                self.heading = value()
                    .and_then(|level| level.parse::<u8>().ok())
                    .map(|level| if level < 9 { level + 1 } else { 0 });
            }
            "ilvl" => self.level = value().and_then(|level| level.parse().ok()).unwrap_or(0),
            // Number 0 takes a paragraph out of the list of its style.
            "numId" => self.listed = Some(value().is_some_and(|number| number != "0")),
            _ => {}
        }
    }

    fn role(&self, styles: &HashMap<String, Self>) -> Role {
        let (mut heading, mut listed) = (self.heading, self.listed);
        let mut above = self.style.as_ref();
        for _ in 0..STYLE_DEPTH {
            let Some(style) = above.and_then(|id| styles.get(id)) else {
                break;
            };
            heading = heading.or(style.heading);
            listed = listed.or(style.listed);
            above = style.style.as_ref();
        }
        match (heading, listed) {
            (Some(level @ 1..), _) => Role::Heading(level),
            (_, Some(true)) => Role::Item(self.level.min(8) + 1),
            _ => Role::Paragraph,
        }
    }
}

pub(crate) fn read<R: Read + Seek>(parts: &mut Parts<R>, out: &mut Out) -> Result<(), Stop> {
    let main = main_part(parts)?;
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let styles = styles(parts, &format!("{folder}/styles.xml"))?;
    // A text box puts a paragraph inside another.
    let mut open: Vec<Paragraph> = Vec::new();
    let mut described = false;
    let mut in_text = false;
    // Text that was moved elsewhere, the format before a tracked change, and the second copy of a text box for older programs.
    let mut skipped = 0_usize;
    parts.each(&main, |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "moveFrom" | "pPrChange" | "Fallback" => skipped += 1,
                _ if skipped > 0 => {}
                "p" => {
                    out.start_paragraph()?;
                    open.push(Paragraph::default());
                }
                "pPr" => described = true,
                name if described => {
                    if let Some(paragraph) = open.last_mut() {
                        paragraph.describe(name, element);
                    }
                }
                "tbl" => out.start_table()?,
                "tr" => out.start_row()?,
                "tc" => out.start_cell()?,
                "tab" => out.text("\t")?,
                "br" | "cr" => out.text("\n")?,
                "noBreakHyphen" => out.text("-")?,
                "t" => in_text = true,
                _ => {}
            },
            Node::Close(name) => match *name {
                "moveFrom" | "pPrChange" | "Fallback" => skipped = skipped.saturating_sub(1),
                _ if skipped > 0 => {}
                "p" => {
                    let paragraph = open.pop().unwrap_or_default();
                    out.end_paragraph(paragraph.role(&styles))?;
                }
                "pPr" => described = false,
                "tbl" => out.end_table(),
                "t" => in_text = false,
                _ => {}
            },
            Node::Text(text) if in_text && skipped == 0 => out.text(text)?,
            Node::Text(_) => {}
        }
        Ok(())
    })
}

/// The part that holds the text. The container names it; most call it `word/document.xml`.
fn main_part<R: Read + Seek>(parts: &mut Parts<R>) -> Result<String, Stop> {
    let mut found = None;
    parts.each("_rels/.rels", |node| {
        if let Node::Open(element) = node
            && attribute(element, "Type").is_some_and(|kind| kind.ends_with("/officeDocument"))
            && attribute(element, "TargetMode").is_none_or(|mode| mode != "External")
        {
            found = attribute(element, "Target");
        }
        Ok(())
    })?;
    let name = found.ok_or(Stop::Refused)?;
    let name = name.trim_start_matches('/').to_owned();
    // A workbook or a presentation has another main part, which has no paragraphs to give.
    if name.starts_with("word/") {
        Ok(name)
    } else {
        Err(Stop::Refused)
    }
}

/// The paragraph styles by their identifier, which is in the language of the program that wrote
/// the file. Their names are not: `heading 1` is the same everywhere.
fn styles<R: Read + Seek>(
    parts: &mut Parts<R>,
    name: &str,
) -> Result<HashMap<String, Paragraph>, Stop> {
    let mut styles = HashMap::new();
    if !parts.has(name) {
        return Ok(styles);
    }
    let mut open: Option<(String, Paragraph)> = None;
    parts.each(name, |node| {
        match node {
            Node::Open(element) => match (element.local_name().as_ref(), &mut open) {
                ("style", _) => {
                    open = attribute(element, "styleId").map(|id| (id, Paragraph::default()));
                }
                ("name", Some((_, style))) => {
                    let name = attribute(element, "val").unwrap_or_default().to_lowercase();
                    let level = if name == "title" {
                        Some(1)
                    } else {
                        name.strip_prefix("heading ")
                            .and_then(|level| level.parse().ok())
                            .filter(|level| (1..=9).contains(level))
                    };
                    if level.is_some() {
                        style.heading = level;
                    }
                }
                (name, Some((_, style))) => style.describe(name, element),
                _ => {}
            },
            Node::Close("style") => styles.extend(open.take()),
            _ => {}
        }
        Ok(())
    })?;
    Ok(styles)
}
