//! The text of a DOCX file.

use std::collections::HashMap;
use std::io::{Read, Seek};

use quick_xml::events::BytesStart;

use crate::out::{Out, Role};
use crate::{Node, Parts, Stop, attribute, ooxml};

/// How many styles a style may be based on, one on the other.
const STYLE_DEPTH: usize = 10;

/// What a paragraph, or the style of one, says about itself.
#[derive(Debug, Clone, Default)]
struct Paragraph {
    /// The style it has or is based on.
    style: Option<String>,
    /// Its heading level; 0 says that it is body text, whatever its style is.
    heading: Option<u8>,
    /// The numbering of its list; 0 takes it out of the list of its style.
    number: Option<String>,
    /// Its level in the list, counted from 0.
    level: Option<u8>,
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
            "ilvl" => self.level = value().and_then(|level| level.parse().ok()),
            "numId" => self.number = value(),
            _ => {}
        }
    }

    fn role(&self, styles: &HashMap<String, Self>) -> Role {
        let (mut heading, mut level) = (self.heading, self.level);
        let mut number = self.number.as_ref();
        let mut above = self.style.as_ref();
        for _ in 0..STYLE_DEPTH {
            let Some(style) = above.and_then(|id| styles.get(id)) else {
                break;
            };
            heading = heading.or(style.heading);
            level = level.or(style.level);
            number = number.or(style.number.as_ref());
            above = style.style.as_ref();
        }
        match (heading, number) {
            (Some(level @ 1..), _) => Role::Heading(level),
            (_, Some(number)) if number != "0" => Role::Item(level.unwrap_or(0).min(8) + 1),
            _ => Role::Paragraph,
        }
    }
}

pub(crate) fn read<R: Read + Seek>(
    parts: &mut Parts<R>,
    main: &str,
    out: &mut Out,
) -> Result<(), Stop> {
    let folder = ooxml::folder(main);
    let mut styles = styles(parts, &format!("{folder}styles.xml"))?;
    number_styles(parts, &format!("{folder}numbering.xml"), &mut styles)?;
    // A text box puts a paragraph inside another.
    let mut open: Vec<Paragraph> = Vec::new();
    let mut described = false;
    let mut in_text = false;
    // Text that was moved elsewhere, and the format before a tracked change.
    let mut skipped = 0_usize;
    let mut alternatives = ooxml::Alternatives::default();
    parts.each(main, |node| {
        if alternatives.leave_out(node) {
            return Ok(());
        }
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "moveFrom" | "pPrChange" => skipped += 1,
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
                "moveFrom" | "pPrChange" => skipped = skipped.saturating_sub(1),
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

/// Gives each style the level that its numbering names it for.
fn number_styles<R: Read + Seek>(
    parts: &mut Parts<R>,
    name: &str,
    styles: &mut HashMap<String, Paragraph>,
) -> Result<(), Stop> {
    if !parts.has(name) {
        return Ok(());
    }
    // The levels by style of each definition, and the definition of each number.
    let mut definitions: HashMap<String, HashMap<String, u8>> = HashMap::new();
    let mut numbers = HashMap::new();
    let mut definition = None;
    let mut number = None;
    let mut levels = HashMap::new();
    let mut level = None;
    let end = parts.each(name, |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "abstractNum" => definition = attribute(element, "abstractNumId"),
                "lvl" => level = attribute(element, "ilvl").and_then(|level| level.parse().ok()),
                "pStyle" => levels.extend(attribute(element, "val").zip(level)),
                "num" => number = attribute(element, "numId"),
                "abstractNumId" => numbers.extend(number.take().zip(attribute(element, "val"))),
                _ => {}
            },
            Node::Close("abstractNum") => {
                definitions.extend(definition.take().zip(Some(std::mem::take(&mut levels))));
            }
            _ => {}
        }
        Ok(())
    });
    // Without the rest of a broken numbering the text is still there.
    if let Err(Stop::Refused) = end {
        return end;
    }
    for (id, style) in styles {
        let levels = style.number.as_ref().and_then(|number| {
            let definition = numbers.get(number)?;
            definitions.get(definition)
        });
        if let Some(level) = levels.and_then(|levels| levels.get(id)) {
            style.level = Some(*level);
        }
    }
    Ok(())
}
