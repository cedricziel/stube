//! A bounded addressbook-multiget with one book and no remote references.

use super::{
    Book, IntoResponse, Response, Status,
    discovery::{CARD, card_props, entry, xml},
    resource,
};
use quick_xml::{
    NsReader,
    events::Event,
    name::{Namespace, ResolveResult},
};
use stube_dav::{DAV, Multistatus, PropFindMode, PropName, Property, Response as Entry};

struct Selection {
    names: Vec<PropName>,
    hrefs: Vec<String>,
}

fn parse(body: &[u8]) -> Option<Selection> {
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
        let (ns, event) = reader.read_resolved_event().ok()?;
        match event {
            Event::Start(element) => {
                let ResolveResult::Bound(Namespace(uri)) = ns else {
                    return None;
                };
                let local = element.local_name();
                let name = local.as_ref();
                match depth {
                    0 if !root && uri == CARD && name == "addressbook-multiget" => root = true,
                    1 if !prop && uri == DAV && name == "prop" => prop = true,
                    1 if prop && uri == DAV && name == "href" => in_href = true,
                    2 if !in_href && names.len() < 16 && uri.len() + name.len() <= 256 => {
                        names.push(PropName::new(uri, name));
                    }
                    _ => return None,
                }
                depth += 1;
            }
            Event::End(_) => {
                if depth == 2 && in_href {
                    resource(&path)?;
                    if hrefs.len() >= 100 {
                        return None;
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
                return Some(Selection { names, hrefs });
            }
            _ => return None,
        }
    }
}

pub(super) async fn multiget(book: &mut Book, body: &[u8]) -> Result<Response, Response> {
    let selection = parse(body).ok_or_else(|| Status::BAD_REQUEST.into_response())?;
    let data = PropName::new(CARD, "address-data");
    let include = selection.names.contains(&data);
    let mode = PropFindMode::Prop(selection.names);
    let mut result = Multistatus::new();
    // The answer is built in memory, and a card can carry a photo.
    let mut remaining = 8_usize << 20;
    for path in selection.hrefs {
        let href = resource(&path).ok_or_else(|| Status::BAD_REQUEST.into_response())?;
        if let Some((id, source)) = book
            .get(href)
            .await
            .map_err(|p| p.status().into_response())?
        {
            let mut props = card_props(id);
            if include {
                remaining = remaining
                    .checked_sub(source.len())
                    .ok_or_else(|| Status::INSUFFICIENT_STORAGE.into_response())?;
                props.push(Property::text(data.clone(), source));
            }
            result.push(entry(&path, props, &mode));
        } else {
            result.push(Entry::status(path, Status::NOT_FOUND));
        }
    }
    Ok(xml(&result))
}
