//! The text of an ODT file.

use std::io::{Read, Seek};

use quick_xml::events::BytesStart;

use crate::out::{Out, Role};
use crate::{Node, Parts, Stop, attribute};

/// The most spaces one element may stand for.
const SPACES: usize = 100;

pub(crate) fn read<R: Read + Seek>(parts: &mut Parts<R>, out: &mut Out) -> Result<(), Stop> {
    // A text box puts a paragraph inside another.
    let mut open: Vec<Role> = Vec::new();
    let mut lists = 0_u8;
    // The level of a list item that is written without its list.
    let mut numbered = None;
    // How often the open rows and cells are there, one after the other.
    let mut repeats: Vec<usize> = Vec::new();
    let mut in_body = false;
    // Deleted text, comments, footnotes and what a picture says about itself.
    let mut skipped = 0_usize;
    parts.each("content.xml", |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "tracked-changes" | "annotation" | "note" | "title" | "desc" => skipped += 1,
                _ if skipped > 0 => {}
                // A table or a presentation has another element here.
                "text" => in_body = true,
                _ if !in_body => {}
                "h" => {
                    let level: u8 = number(element, "outline-level").unwrap_or(1);
                    out.start_paragraph()?;
                    open.push(Role::Heading(level.clamp(1, 9)));
                }
                "p" => {
                    out.start_paragraph()?;
                    open.push(match numbered.unwrap_or(lists) {
                        0 => Role::Paragraph,
                        level => Role::Item(level.min(9)),
                    });
                }
                "list" => lists = lists.saturating_add(1),
                "numbered-paragraph" => numbered = Some(number(element, "level").unwrap_or(1)),
                "table" => out.start_table()?,
                "table-row" => {
                    out.start_row()?;
                    repeats.push(number(element, "number-rows-repeated").unwrap_or(1));
                }
                "table-cell" => {
                    out.start_cell()?;
                    repeats.push(number(element, "number-columns-repeated").unwrap_or(1));
                }
                "tab" => out.text("\t")?,
                "line-break" => out.text("\n")?,
                "s" => {
                    let count = number(element, "c").unwrap_or(1);
                    out.text(&" ".repeat(count.min(SPACES)))?;
                }
                _ => {}
            },
            Node::Close(name) => match *name {
                "tracked-changes" | "annotation" | "note" | "title" | "desc" => {
                    skipped = skipped.saturating_sub(1);
                }
                _ if skipped > 0 || !in_body => {}
                "h" | "p" => out.end_paragraph(open.pop().unwrap_or_default())?,
                "list" => lists = lists.saturating_sub(1),
                "numbered-paragraph" => numbered = None,
                "table-row" => out.repeat_row(repeats.pop().unwrap_or(1))?,
                "table-cell" => out.repeat_cell(repeats.pop().unwrap_or(1))?,
                "table" => out.end_table(),
                _ => {}
            },
            // Line breaks and runs of spaces in the file are one space in the text.
            Node::Text(text) if skipped == 0 => {
                for (at, word) in text.split([' ', '\t', '\r', '\n']).enumerate() {
                    if at > 0 {
                        out.space()?;
                    }
                    out.text(word)?;
                }
            }
            Node::Text(_) => {}
        }
        Ok(())
    })?;
    if in_body { Ok(()) } else { Err(Stop::Refused) }
}

fn number<T: std::str::FromStr>(element: &BytesStart<'_>, name: &str) -> Option<T> {
    attribute(element, name)?.parse().ok()
}
