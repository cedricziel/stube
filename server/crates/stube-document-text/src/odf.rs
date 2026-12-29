//! The text of an ODT, ODS or ODP file.

use std::collections::HashSet;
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
    let mut is_book = false;
    let mut tables = 0_usize;
    let mut in_title = false;
    let mut styles = Styles::default();
    // How many tables and slides are open in a hidden one, with it.
    let mut hidden = 0_usize;
    let mut skipped = 0_usize;
    parts.each("content.xml", |node| {
        if hidden > 0 {
            hidden = still_open(node, hidden);
            return Ok(());
        }
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                name if left_out(name) => skipped += 1,
                _ if skipped > 0 => {}
                // A number style has a `text` too.
                name @ ("text" | "presentation" | "spreadsheet") if is_office(element) => {
                    in_body = true;
                    is_book = name == "spreadsheet";
                }
                _ if !in_body => styles.describe(element),
                "page" if styles.hide(element) => hidden = 1,
                "frame" => {
                    in_title = attribute(element, "class").is_some_and(|class| class == "title");
                }
                "h" => {
                    let level: u8 = number(element, "outline-level").unwrap_or(1);
                    out.start_paragraph()?;
                    open.push(Role::Heading(level.clamp(1, 9)));
                }
                "p" => {
                    out.start_paragraph()?;
                    open.push(match numbered.unwrap_or(lists) {
                        _ if in_title => Role::Heading(1),
                        0 => Role::Paragraph,
                        level => Role::Item(level.min(9)),
                    });
                }
                "list" => lists = lists.saturating_add(1),
                "numbered-paragraph" => numbered = Some(number(element, "level").unwrap_or(1)),
                "table" => {
                    if is_book && tables == 0 {
                        if styles.hide(element) {
                            hidden = 1;
                            return Ok(());
                        }
                        let name = attribute(element, "name").unwrap_or_default();
                        out.line(&name, Role::Heading(1))?;
                        out.start_sheet()?;
                    } else {
                        out.start_table()?;
                    }
                    tables += 1;
                }
                "table-row" => {
                    out.start_row()?;
                    repeats.push(number(element, "number-rows-repeated").unwrap_or(1));
                }
                "table-cell" | "covered-table-cell" => {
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
                name if left_out(name) => skipped = skipped.saturating_sub(1),
                _ if skipped > 0 || !in_body => {}
                "h" | "p" => out.end_paragraph(open.pop().unwrap_or_default())?,
                "list" => lists = lists.saturating_sub(1),
                "numbered-paragraph" => numbered = None,
                "table-row" => out.repeat_row(repeats.pop().unwrap_or(1))?,
                "table-cell" | "covered-table-cell" => {
                    out.repeat_cell(repeats.pop().unwrap_or(1))?;
                }
                "frame" => in_title = false,
                "table" => {
                    tables = tables.saturating_sub(1);
                    out.end_table();
                }
                _ => {}
            },
            Node::Text(text) if skipped == 0 => flow(out, text)?,
            Node::Text(_) => {}
        }
        Ok(())
    })?;
    if in_body { Ok(()) } else { Err(Stop::Refused) }
}

/// How many of the `open` tables and slides are open after `node`.
fn still_open(node: &Node<'_>, open: usize) -> usize {
    match node {
        Node::Open(element) if matches!(element.local_name().as_ref(), "table" | "page") => {
            open + 1
        }
        Node::Close("table" | "page") => open - 1,
        _ => open,
    }
}

/// Adds `text`, in which line breaks and runs of spaces are one space.
fn flow(out: &mut Out, text: &str) -> Result<(), Stop> {
    for (at, word) in text.split([' ', '\t', '\r', '\n']).enumerate() {
        if at > 0 {
            out.space()?;
        }
        out.text(word)?;
    }
    Ok(())
}

/// The styles that hide a sheet or a slide.
#[derive(Default)]
struct Styles {
    open: Option<String>,
    hiding: HashSet<String>,
}

impl Styles {
    fn describe(&mut self, element: &BytesStart<'_>) {
        match element.local_name().as_ref() {
            "style" => self.open = attribute(element, "name"),
            "table-properties"
                if attribute(element, "display").is_some_and(|shown| shown == "false") =>
            {
                self.hiding.extend(self.open.take());
            }
            "drawing-page-properties"
                if attribute(element, "visibility").is_some_and(|shown| shown == "hidden") =>
            {
                self.hiding.extend(self.open.take());
            }
            _ => {}
        }
    }

    fn hide(&self, element: &BytesStart<'_>) -> bool {
        attribute(element, "style-name").is_some_and(|name| self.hiding.contains(&name))
    }
}

/// Deleted text, comments, footnotes, what a picture says about itself, the notes to a slide, and
/// what a sheet says when a value does not fit or copies from another file.
fn left_out(name: &str) -> bool {
    matches!(
        name,
        "tracked-changes"
            | "annotation"
            | "note"
            | "title"
            | "desc"
            | "notes"
            | "content-validations"
            | "dde-links"
    )
}

fn is_office(element: &BytesStart<'_>) -> bool {
    let prefix = element.name().prefix();
    prefix.is_some_and(|prefix| prefix.as_ref() == "office")
}

fn number<T: std::str::FromStr>(element: &BytesStart<'_>, name: &str) -> Option<T> {
    attribute(element, name)?.parse().ok()
}
