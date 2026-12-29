//! The text of an office document as headings, paragraphs, list items and tables. A sheet of a
//! workbook is a heading and a table; the title of a slide is a heading.
//!
//! Only the named parts of the ZIP container are read. No address in the document is followed,
//! no picture is loaded, no macro is run, and a document type declaration is refused.

mod docx;
mod number;
mod odf;
mod ooxml;
mod out;
mod pptx;
mod xlsx;

use std::io::{BufReader, Read, Seek};

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use serde::Serialize;
use zip::ZipArchive;

/// The most entries a container may have.
pub const MAX_ENTRIES: usize = 10_000;
/// The most bytes all parts that are read may unpack to.
pub const MAX_UNPACKED: u64 = 64 * 1024 * 1024;
/// The most bytes of JSON a document gives.
pub const MAX_OUTPUT: usize = 1024 * 1024;

/// One part of a document, in reading order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Block {
    /// A heading; `level` counts from 1.
    Heading {
        /// 1 for the title and the highest heading.
        level: u8,
        /// Its words.
        text: String,
    },
    /// A paragraph.
    Paragraph {
        /// Its words; a tab and a line break stay.
        text: String,
    },
    /// An item of a list; `level` counts from 1.
    Item {
        /// How deep the list is nested.
        level: u8,
        /// Its words, without the sign or number.
        text: String,
    },
    /// A table.
    Table {
        /// The words of each cell, row by row.
        rows: Vec<Vec<String>>,
    },
}

/// What a document says.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Document {
    /// Its parts, in reading order.
    pub blocks: Vec<Block>,
    /// The document goes on after the last block.
    pub truncated: bool,
}

/// Why a document gives no text. It says nothing about the content.
#[derive(Debug, PartialEq, Eq)]
pub struct NoText;

/// Why reading a part ends before its end.
enum Stop {
    /// A limit is reached, or the XML breaks off; what was read so far counts.
    Cut,
    /// Nothing of the document may be used.
    Refused,
}

/// Reads a DOCX, XLSX, PPTX, ODT, ODS or ODP file.
///
/// # Errors
///
/// [`NoText`] when the file is another type, needs a password, is broken from the start, has a
/// document type declaration or has more than [`MAX_ENTRIES`] entries.
pub fn read(file: impl Read + Seek) -> Result<Document, NoText> {
    let archive = ZipArchive::new(file).map_err(|_| NoText)?;
    if archive.len() > MAX_ENTRIES {
        return Err(NoText);
    }
    let mut parts = Parts {
        archive,
        left: MAX_UNPACKED,
    };
    let mut out = out::Out::default();
    let end = if parts.has("content.xml") {
        odf::read(&mut parts, &mut out)
    } else {
        ooxml::read(&mut parts, &mut out)
    };
    let document = out.finish(end.is_err());
    match end {
        Err(Stop::Refused) => Err(NoText),
        Err(Stop::Cut) if document.blocks.is_empty() => Err(NoText),
        _ => Ok(document),
    }
}

/// The container's parts, with what may still be unpacked from it.
struct Parts<R> {
    archive: ZipArchive<R>,
    left: u64,
}

impl<R: Read + Seek> Parts<R> {
    fn has(&self, name: &str) -> bool {
        self.archive.index_for_name(name).is_some()
    }

    /// Calls `on` for every event of the part `name`, with the element it opens or closes.
    fn each(
        &mut self,
        name: &str,
        mut on: impl FnMut(&Node<'_>) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let part = self.archive.by_name(name).map_err(|_| Stop::Refused)?;
        let mut reader = Reader::from_reader(BufReader::new(Counted {
            part,
            left: &mut self.left,
        }));
        let mut buffer = Vec::new();
        let mut open = 0_usize;
        loop {
            buffer.clear();
            match reader.read_event_into(&mut buffer).map_err(|_| Stop::Cut)? {
                Event::Start(start) => {
                    open += 1;
                    on(&Node::Open(&start))?;
                }
                Event::Empty(start) => {
                    on(&Node::Open(&start))?;
                    on(&Node::Close(start.local_name().as_ref()))?;
                }
                Event::End(end) => {
                    open = open.saturating_sub(1);
                    on(&Node::Close(end.local_name().as_ref()))?;
                }
                Event::Text(text) => on(&Node::Text(&text.xml10_content()))?,
                Event::CData(text) => on(&Node::Text(&text.xml10_content()))?,
                Event::GeneralRef(name) => {
                    // Only numbers and the five names of XML exist without a declaration.
                    let mut held = [0; 4];
                    let named = name.xml10_content();
                    let text = match name.resolve_char_ref().map_err(|_| Stop::Cut)? {
                        Some(char) => &*char.encode_utf8(&mut held),
                        None => resolve_predefined_entity(&named).ok_or(Stop::Cut)?,
                    };
                    on(&Node::Text(text))?;
                }
                Event::DocType(_) => return Err(Stop::Refused),
                Event::Eof if open == 0 => return Ok(()),
                // The file breaks off inside an element.
                Event::Eof => return Err(Stop::Cut),
                Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
            }
        }
    }
}

/// An event of a part; elements by their name without prefix.
enum Node<'a> {
    Open(&'a BytesStart<'a>),
    Close(&'a str),
    Text(&'a str),
}

impl Node<'_> {
    /// How many of the `open` elements are open after it.
    fn still_open(&self, open: usize) -> usize {
        match self {
            Node::Open(_) => open + 1,
            Node::Close(_) => open - 1,
            Node::Text(_) => open,
        }
    }
}

/// The attribute `name`, whatever its prefix.
fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = element
        .attributes()
        .filter_map(Result::ok)
        .find(|attribute| attribute.key.local_name().as_ref() == name)?;
    let value = found.normalized_value(quick_xml::XmlVersion::Implicit1_0);
    value.ok().map(std::borrow::Cow::into_owned)
}

/// Ends with an error, not with an early end, once the container may unpack no more.
struct Counted<'a, R> {
    part: R,
    left: &'a mut u64,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.part.read(buffer)?;
        *self.left = self
            .left
            .checked_sub(u64::try_from(read).unwrap_or(u64::MAX))
            .ok_or_else(|| std::io::Error::other("too much"))?;
        Ok(read)
    }
}
