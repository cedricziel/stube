//! The text of an XLSX file: each sheet as a heading with its name and a table of its stored
//! values. No formula is computed. Hidden sheets are left out.

use std::io::{Read, Seek};

use quick_xml::events::BytesStart;

use crate::number::Format;
use crate::out::{Out, Role};
use crate::{Node, Parts, Stop, attribute, ooxml};

/// The most columns a sheet has.
const COLUMNS: usize = 16_384;

pub(crate) fn read<R: Read + Seek>(
    parts: &mut Parts<R>,
    main: &str,
    out: &mut Out,
) -> Result<(), Stop> {
    let links = ooxml::links(parts, main)?;
    let folder = ooxml::folder(main);
    let mut sheets = Vec::new();
    let mut from_1904 = false;
    parts.each(main, |node| {
        if let Node::Open(element) = node {
            match element.local_name().as_ref() {
                "workbookPr" => {
                    from_1904 = attribute(element, "date1904")
                        .is_some_and(|value| value == "1" || value == "true");
                }
                "sheet" if attribute(element, "state").is_none_or(|state| state == "visible") => {
                    if let Some(link) = ooxml::link(element).and_then(|id| links.get(&id)) {
                        sheets.push((attribute(element, "name").unwrap_or_default(), link));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    let book = Book {
        texts: shared_texts(parts, &format!("{folder}sharedStrings.xml"))?,
        formats: formats(parts, &format!("{folder}styles.xml"))?,
        from_1904,
    };
    for (name, link) in sheets {
        if link.kind == "worksheet" && parts.has(&link.part) {
            out.line(&name, Role::Heading(1))?;
            book.read_sheet(parts, &link.part, out)?;
        }
    }
    Ok(())
}

/// What the cells of every sheet refer to.
struct Book {
    texts: Vec<String>,
    formats: Vec<Format>,
    from_1904: bool,
}

/// An open cell.
#[derive(Default)]
struct Cell {
    kind: String,
    style: Option<usize>,
    value: String,
}

impl Book {
    fn read_sheet<R: Read + Seek>(
        &self,
        parts: &mut Parts<R>,
        name: &str,
        out: &mut Out,
    ) -> Result<(), Stop> {
        let mut cell: Option<Cell> = None;
        let mut in_value = false;
        // How a word is spoken, beside the word.
        let mut spoken = false;
        out.start_sheet()?;
        parts.each(name, |node| {
            match node {
                Node::Open(element) => match element.local_name().as_ref() {
                    "row" => out.start_row()?,
                    "c" => {
                        if let Some(column) = column(element) {
                            out.go_to(column);
                        }
                        cell = Some(Cell {
                            kind: attribute(element, "t").unwrap_or_default(),
                            style: attribute(element, "s").and_then(|at| at.parse().ok()),
                            value: String::new(),
                        });
                    }
                    "rPh" => spoken = true,
                    "v" | "t" => in_value = !spoken,
                    _ => {}
                },
                Node::Close(name) => match *name {
                    "row" => out.repeat_row(1)?,
                    "c" => {
                        out.start_cell()?;
                        let cell = cell.take().unwrap_or_default();
                        out.line(&self.shown(&cell), Role::Paragraph)?;
                        out.repeat_cell(1)?;
                    }
                    "rPh" => spoken = false,
                    "v" | "t" => in_value = false,
                    _ => {}
                },
                Node::Text(text) if in_value => {
                    if let Some(cell) = &mut cell {
                        cell.value.push_str(text);
                    }
                }
                Node::Text(_) => {}
            }
            Ok(())
        })?;
        out.end_table();
        Ok(())
    }

    /// What a cell holds, as a person reads it.
    fn shown<'a>(&'a self, cell: &'a Cell) -> std::borrow::Cow<'a, str> {
        let value = cell.value.as_str();
        match cell.kind.as_str() {
            "s" => {
                let text = value
                    .trim()
                    .parse()
                    .ok()
                    .and_then(|at: usize| self.texts.get(at));
                text.map_or("", String::as_str).into()
            }
            "b" => if value.trim() == "1" { "TRUE" } else { "FALSE" }.into(),
            "" | "n" => {
                let format = cell.style.and_then(|at| self.formats.get(at)).copied();
                let shown = format.unwrap_or_default().show(value, self.from_1904);
                shown.map_or(value.into(), Into::into)
            }
            _ => value.into(),
        }
    }
}

/// The column in a place such as `AB12`, counted from 0.
fn column(element: &BytesStart<'_>) -> Option<usize> {
    let place = attribute(element, "r")?;
    let mut column = 0_usize;
    for letter in place.bytes().take_while(u8::is_ascii_uppercase) {
        column = column * 26 + usize::from(letter - b'A') + 1;
        if column > COLUMNS {
            return None;
        }
    }
    column.checked_sub(1)
}

/// The texts that cells name by their number.
fn shared_texts<R: Read + Seek>(parts: &mut Parts<R>, name: &str) -> Result<Vec<String>, Stop> {
    let mut texts = Vec::new();
    if !parts.has(name) {
        return Ok(texts);
    }
    let mut in_text = false;
    let mut spoken = false;
    parts.each(name, |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "si" => texts.push(String::new()),
                "rPh" => spoken = true,
                "t" => in_text = !spoken,
                _ => {}
            },
            Node::Close("rPh") => spoken = false,
            Node::Close("t") => in_text = false,
            Node::Text(text) if in_text => {
                if let Some(last) = texts.last_mut() {
                    last.push_str(text);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(texts)
}

/// How the cells of each style show a number.
fn formats<R: Read + Seek>(parts: &mut Parts<R>, name: &str) -> Result<Vec<Format>, Stop> {
    let mut formats = Vec::new();
    if !parts.has(name) {
        return Ok(formats);
    }
    let mut own = std::collections::HashMap::new();
    let mut in_cells = false;
    parts.each(name, |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "cellXfs" => in_cells = true,
                "numFmt" => {
                    if let (Some(id), Some(code)) = (
                        attribute(element, "numFmtId"),
                        attribute(element, "formatCode"),
                    ) {
                        own.insert(id, Format::of(&code));
                    }
                }
                "xf" if in_cells => {
                    let id = attribute(element, "numFmtId").unwrap_or_default();
                    let known = own.get(&id).copied();
                    formats.push(known.unwrap_or_else(|| Format::built_in(&id)));
                }
                _ => {}
            },
            Node::Close("cellXfs") => in_cells = false,
            _ => {}
        }
        Ok(())
    })?;
    Ok(formats)
}
