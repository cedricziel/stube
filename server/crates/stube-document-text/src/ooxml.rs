//! What DOCX, XLSX and PPTX files have in common: parts that name other parts.

use std::collections::HashMap;
use std::io::{Read, Seek};

use quick_xml::events::BytesStart;

use crate::out::Out;
use crate::{Node, Parts, Stop, attribute, docx, pptx, xlsx};

pub(crate) fn read<R: Read + Seek>(parts: &mut Parts<R>, out: &mut Out) -> Result<(), Stop> {
    // The container names its main part; most call it `word/document.xml` or the like.
    let main = links(parts, "")?
        .into_values()
        .find(|link| link.kind == "officeDocument")
        .ok_or(Stop::Refused)?
        .part;
    match main.split('/').next() {
        Some("word") => docx::read(parts, &main, out),
        Some("xl") => xlsx::read(parts, &main, out),
        Some("ppt") => pptx::read(parts, &main, out),
        _ => Err(Stop::Refused),
    }
}

/// Which branches of `AlternateContent` count: the first `Choice`, whatever it requires, and the
/// `Fallback` only when there is none.
#[derive(Default)]
pub(crate) struct Alternatives {
    /// Whether each open `AlternateContent` had a `Choice`.
    chosen: Vec<bool>,
    /// How many elements are open in a branch that is left out, with it.
    skipped: usize,
}

impl Alternatives {
    /// Whether `node` is in a branch that is left out.
    pub(crate) fn leave_out(&mut self, node: &Node<'_>) -> bool {
        if self.skipped > 0 {
            self.skipped = node.still_open(self.skipped);
            return true;
        }
        match node {
            Node::Open(element) => match element.local_name().as_ref() {
                "AlternateContent" => self.chosen.push(false),
                "Choice" => {
                    if let Some(chosen) = self.chosen.last_mut() {
                        self.skipped = usize::from(std::mem::replace(chosen, true));
                    }
                }
                "Fallback" => self.skipped = usize::from(self.chosen.last() != Some(&false)),
                _ => {}
            },
            Node::Close("AlternateContent") => {
                self.chosen.pop();
            }
            _ => {}
        }
        self.skipped > 0
    }
}

/// Another part of the container.
pub(crate) struct Link {
    /// The last word of its type.
    pub(crate) kind: String,
    /// Its full name.
    pub(crate) part: String,
}

/// The folder of `part`, with the `/` at its end.
pub(crate) fn folder(part: &str) -> &str {
    part.rfind('/').map_or("", |at| &part[..=at])
}

/// The parts that `part` names, by the identifier it calls them by. What lies outside the
/// container is left out.
pub(crate) fn links<R: Read + Seek>(
    parts: &mut Parts<R>,
    part: &str,
) -> Result<HashMap<String, Link>, Stop> {
    let folder = folder(part);
    let file = &part[folder.len()..];
    let mut links = HashMap::new();
    parts.each(&format!("{folder}_rels/{file}.rels"), |node| {
        if let Node::Open(element) = node
            && attribute(element, "TargetMode").is_none_or(|mode| mode != "External")
            && let (Some(id), Some(kind), Some(target)) = (
                attribute(element, "Id"),
                attribute(element, "Type"),
                attribute(element, "Target"),
            )
        {
            let kind = kind.rsplit('/').next().unwrap_or_default().to_owned();
            let part = match target.strip_prefix('/') {
                Some(full) => full.to_owned(),
                None => format!("{folder}{target}"),
            };
            links.insert(id, Link { kind, part });
        }
        Ok(())
    })?;
    Ok(links)
}

/// The identifier by which `element` names another part. Its own `id` has no prefix.
pub(crate) fn link(element: &BytesStart<'_>) -> Option<String> {
    let found = element
        .attributes()
        .filter_map(Result::ok)
        .find(|attribute| {
            attribute.key.prefix().is_some() && attribute.key.local_name().as_ref() == "id"
        })?;
    let value = found.normalized_value(quick_xml::XmlVersion::Implicit1_0);
    value.ok().map(std::borrow::Cow::into_owned)
}
