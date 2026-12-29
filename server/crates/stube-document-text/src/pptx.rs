//! The text of a PPTX file: the slides in their order, without notes and hidden slides.

use std::io::{Read, Seek};

use crate::out::{Out, Role};
use crate::{Node, Parts, Stop, attribute, ooxml};

pub(crate) fn read<R: Read + Seek>(
    parts: &mut Parts<R>,
    main: &str,
    out: &mut Out,
) -> Result<(), Stop> {
    let links = ooxml::links(parts, main)?;
    let mut slides = Vec::new();
    parts.each(main, |node| {
        if let Node::Open(element) = node
            && element.local_name().as_ref() == "sldId"
        {
            slides.extend(ooxml::link(element).and_then(|id| links.get(&id)));
        }
        Ok(())
    })?;
    for slide in slides {
        if slide.kind == "slide" && parts.has(&slide.part) {
            read_slide(parts, &slide.part, out)?;
        }
    }
    Ok(())
}

/// What the text in a shape is.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Title,
    /// The main text of a slide, which is a list unless a paragraph says otherwise.
    Points,
    Other,
    /// The date, the footer and the number of the slide.
    Margin,
}

fn read_slide<R: Read + Seek>(parts: &mut Parts<R>, name: &str, out: &mut Out) -> Result<(), Stop> {
    let mut place = Place::Other;
    let mut level = 0_u8;
    let mut plain = false;
    let mut in_text = false;
    // A hidden slide, and the second copy of a shape for older programs.
    let mut skipped = 0_usize;
    parts.each(name, |node| {
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "Fallback" => skipped += 1,
                "sld"
                    if attribute(element, "show")
                        .is_some_and(|show| show == "0" || show == "false") =>
                {
                    skipped += 1;
                }
                _ if skipped > 0 => {}
                "sp" | "graphicFrame" => place = Place::Other,
                "ph" => {
                    place = match attribute(element, "type").as_deref() {
                        Some("title" | "ctrTitle") => Place::Title,
                        Some("dt" | "ftr" | "sldNum") => Place::Margin,
                        None | Some("obj") => Place::Points,
                        Some(_) => Place::Other,
                    }
                }
                "p" if place != Place::Margin => {
                    (level, plain) = (0, false);
                    out.start_paragraph()?;
                }
                "pPr" => {
                    level = attribute(element, "lvl")
                        .and_then(|level| level.parse().ok())
                        .unwrap_or(0);
                }
                "buNone" => plain = true,
                "tbl" => out.start_table()?,
                "tr" => out.start_row()?,
                "tc" => out.start_cell()?,
                "br" => out.text("\n")?,
                "t" => in_text = true,
                _ => {}
            },
            Node::Close(name) => match *name {
                "Fallback" => skipped = skipped.saturating_sub(1),
                _ if skipped > 0 => {}
                "p" if place != Place::Margin => out.end_paragraph(match place {
                    Place::Title => Role::Heading(1),
                    Place::Points if !plain => Role::Item(level.min(8) + 1),
                    _ => Role::Paragraph,
                })?,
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
