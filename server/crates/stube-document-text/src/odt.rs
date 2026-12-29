//! The text of an ODT file.

use std::io::{Read, Seek};

use crate::out::{Out, Role};
use crate::{Node, Parts, Stop, attribute};

/// The most spaces one element may stand for.
const SPACES: usize = 100;

pub(crate) fn read<R: Read + Seek>(parts: &mut Parts<R>, out: &mut Out) -> Result<(), Stop> {
    // A text box and a footnote put a paragraph inside another.
    let mut open: Vec<Role> = Vec::new();
    let mut lists = 0_u8;
    let mut in_body = false;
    // Deleted text, comments and what a picture says about itself.
    let mut skipped = 0_usize;
    parts.each("content.xml", |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "tracked-changes" | "annotation" | "title" | "desc" => skipped += 1,
                _ if skipped > 0 => {}
                // A table or a presentation has another element here.
                "text" => in_body = true,
                _ if !in_body => {}
                "h" => {
                    let level = attribute(element, "outline-level")
                        .and_then(|level| level.parse::<u8>().ok())
                        .unwrap_or(1);
                    out.start_paragraph();
                    open.push(Role::Heading(level.clamp(1, 9)));
                }
                "p" => {
                    out.start_paragraph();
                    open.push(if lists > 0 {
                        Role::Item(lists.min(9))
                    } else {
                        Role::Paragraph
                    });
                }
                "list" => lists = lists.saturating_add(1),
                "table" => out.start_table(),
                "table-row" => out.start_row()?,
                "table-cell" => out.start_cell()?,
                "tab" => out.text("\t")?,
                "line-break" => out.text("\n")?,
                "s" => {
                    let count = attribute(element, "c").and_then(|count| count.parse().ok());
                    out.text(&" ".repeat(count.unwrap_or(1).min(SPACES)))?;
                }
                _ => {}
            },
            Node::Close(name) => match *name {
                "tracked-changes" | "annotation" | "title" | "desc" => {
                    skipped = skipped.saturating_sub(1);
                }
                _ if skipped > 0 || !in_body => {}
                "h" | "p" => out.end_paragraph(open.pop().unwrap_or_default())?,
                "list" => lists = lists.saturating_sub(1),
                "table" => out.end_table()?,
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
