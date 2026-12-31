//! A bounded addressbook-multiget with one book and no remote references.

use super::{
    Books, Folder, IntoResponse, Response, Status,
    discovery::{CARD, card_props},
    other_version,
};
use quick_xml::{
    NsReader,
    events::{BytesStart, Event},
    name::{Namespace, ResolveResult},
};
use stube_dav::{DAV, Multistatus, PropFindMode, PropName, Property, Response as Entry};

struct Selection {
    names: Vec<PropName>,
    hrefs: Vec<String>,
}

enum Refused {
    Unreadable,
    /// The phone asks for another format than vCard 3.0.
    Version,
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        match self {
            Self::Unreadable => Status::BAD_REQUEST.into_response(),
            Self::Version => other_version(),
        }
    }
}

/// Whether `address-data` asks for vCard 3.0. That is also what it means without attributes.
fn is_served(element: &BytesStart<'_>) -> bool {
    element.attributes().all(|attribute| {
        attribute.is_ok_and(|attribute| match attribute.key.as_ref() {
            "version" => attribute.value.as_ref() == "3.0",
            "content-type" => attribute.value.eq_ignore_ascii_case("text/vcard"),
            _ => true,
        })
    })
}

fn parse(folder: &Folder, body: &[u8]) -> Result<Selection, Refused> {
    use Refused::{Unreadable, Version};
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0;
    let mut root = false;
    let mut prop = false;
    let mut in_href = false;
    let mut names = Vec::new();
    let mut hrefs = Vec::new();
    let mut path = String::new();
    loop {
        let (ns, event) = reader.read_resolved_event().map_err(|_| Unreadable)?;
        match event {
            Event::Start(element) => {
                let ResolveResult::Bound(Namespace(uri)) = ns else {
                    return Err(Unreadable);
                };
                let local = element.local_name();
                let name = local.as_ref();
                match depth {
                    0 if !root && uri == CARD && name == "addressbook-multiget" => root = true,
                    1 if !prop && uri == DAV && name == "prop" => prop = true,
                    1 if prop && uri == DAV && name == "href" => in_href = true,
                    2 if !in_href && names.len() < 16 && uri.len() + name.len() <= 256 => {
                        if uri == CARD && name == "address-data" && !is_served(&element) {
                            return Err(Version);
                        }
                        names.push(PropName::new(uri, name));
                    }
                    _ => return Err(Unreadable),
                }
                depth += 1;
            }
            Event::End(_) => {
                if depth == 2 && in_href {
                    folder.name(&path).ok_or(Unreadable)?;
                    if hrefs.len() >= 100 {
                        return Err(Unreadable);
                    }
                    hrefs.push(std::mem::take(&mut path));
                    in_href = false;
                }
                depth -= 1;
            }
            Event::Text(text) if in_href => path.push_str(&text.xml10_content()),
            Event::Text(text) if text.xml10_content().trim().is_empty() => {}
            Event::Comment(_) => {}
            Event::Decl(_) if !root => {}
            Event::Eof if depth == 0 && !names.is_empty() && !hrefs.is_empty() => {
                return Ok(Selection { names, hrefs });
            }
            _ => return Err(Unreadable),
        }
    }
}

pub(super) async fn multiget(
    books: &mut Books,
    folder: &Folder,
    body: &[u8],
) -> Result<Response, Response> {
    let selection = parse(folder, body).map_err(IntoResponse::into_response)?;
    let data = PropName::new(CARD, "address-data");
    let include = selection.names.contains(&data);
    let mode = PropFindMode::Prop(selection.names);
    let mut result = Multistatus::new();
    // The answer is built in memory. A card that no longer fits gets its own 507, so the
    // phone keeps what it got and asks again for the rest; refusing the whole request
    // would have it repeat the same batch for ever.
    let mut remaining = 16_usize << 20;
    for path in selection.hrefs {
        let href = folder
            .name(&path)
            .ok_or_else(|| Status::BAD_REQUEST.into_response())?;
        if let Some((id, source)) = books
            .get(folder.place, href)
            .await
            .map_err(|p| p.status().into_response())?
        {
            let mut props = card_props(id);
            if include {
                let Some(left) = remaining.checked_sub(source.len()) else {
                    result.push(Entry::status(path, Status::INSUFFICIENT_STORAGE));
                    continue;
                };
                remaining = left;
                props.push(Property::text(data.clone(), source));
            }
            result.push(Entry::selected(&path, props, &mode));
        } else {
            result.push(Entry::status(path, Status::NOT_FOUND));
        }
    }
    Ok(result.answer().into_response())
}
