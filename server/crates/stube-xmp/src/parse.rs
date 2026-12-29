//! Reading XMP packets (design D4): an embedded packet or a sidecar file, best effort,
//! with the size, depth and string limits of design D4.

use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{LocalName, ResolveResult};
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};

use crate::{Area, Location, MAX_DEPTH, MAX_PACKET_BYTES, Metadata, Region, Timestamp, clean, ns};

/// The most elements one packet may produce; a larger packet is truncated, not refused.
const MAX_NODES: usize = 4096;

/// Why a packet could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseError {
    /// The packet is not well-formed XML.
    #[error("the XMP packet is not well-formed: {0}")]
    Malformed(String),
    /// The packet declares a DTD or an entity; XMP needs neither, and resolving entities
    /// is how a small file grows without bound.
    #[error("the XMP packet declares a DTD or entities")]
    Unsafe,
}

impl ParseError {
    /// The kind of failure, without a word from the packet, so it may be logged.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "malformed",
            Self::Unsafe => "unsafe",
        }
    }
}

/// The fields of the first XMP packet inside a picture or video; `None` when it has none.
///
/// Only the packet is read, from its `xmpmeta` element, whatever its prefix, to the end
/// tag. A packet without one is read as far as it is text, and what lies before the cut is
/// returned. Either way at most [`crate::MAX_PACKET_BYTES`] are read.
///
/// # Errors
///
/// As [`parse`].
#[must_use]
pub fn embedded(bytes: &[u8]) -> Option<Result<Metadata, ParseError>> {
    let (start, name) = packet_start(bytes)?;
    let rest = &bytes[start..];
    let rest = &rest[..rest.len().min(MAX_PACKET_BYTES)];
    if let Some(end) = packet_end(rest, name) {
        return Some(parse(&rest[..end]));
    }
    let text = match std::str::from_utf8(rest) {
        Ok(_) => rest,
        Err(cause) => &rest[..cause.valid_up_to()],
    };
    let text = text.split(|byte| *byte == 0).next().unwrap_or_default();
    Some(read(text, true))
}

/// The local name of the element that holds a packet.
const PACKET: &[u8] = b"xmpmeta";

/// The most bytes of a namespace prefix that are looked at.
const MAX_PREFIX_BYTES: usize = 32;

/// Where the first `xmpmeta` element starts, and its name with the prefix.
fn packet_start(bytes: &[u8]) -> Option<(usize, &[u8])> {
    bytes
        .windows(PACKET.len())
        .enumerate()
        .filter(|(_, window)| *window == PACKET)
        .find_map(|(local, _)| {
            let end = local + PACKET.len();
            if !matches!(bytes.get(end), Some(b'>' | b' ' | b'\t' | b'\r' | b'\n')) {
                return None;
            }
            let from = local.saturating_sub(MAX_PREFIX_BYTES + 2);
            let open = from + bytes[from..local].iter().rposition(|byte| *byte == b'<')?;
            let prefixed = match &bytes[open + 1..local] {
                [] => true,
                [prefix @ .., b':'] => {
                    !prefix.is_empty()
                        && prefix
                            .iter()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"_-.".contains(byte))
                }
                _ => false,
            };
            prefixed.then(|| (open, &bytes[open + 1..end]))
        })
}

/// Where the packet of element `name` ends, just after its end tag.
fn packet_end(bytes: &[u8], name: &[u8]) -> Option<usize> {
    let tag = [b"</", name].concat();
    bytes
        .windows(tag.len())
        .enumerate()
        .filter(|(_, window)| *window == tag)
        .find_map(|(at, _)| {
            let after = at + tag.len();
            let spaces = bytes[after..]
                .iter()
                .take_while(|byte| byte.is_ascii_whitespace())
                .count();
            (bytes.get(after + spaces) == Some(&b'>')).then_some(after + spaces + 1)
        })
}

/// The fields of the first XMP packet in `bytes`: fields a later packet states replace
/// earlier ones.
///
/// # Errors
///
/// [`ParseError::Unsafe`] for a DTD, [`ParseError::Malformed`] for XML that is not
/// well-formed inside the read limit. A packet longer than
/// [`crate::MAX_PACKET_BYTES`] is truncated and whatever lies before
/// the cut is returned.
pub fn parse(bytes: &[u8]) -> Result<Metadata, ParseError> {
    read(bytes, bytes.len() > MAX_PACKET_BYTES)
}

/// [`parse`], where `truncated` says that the packet goes on after `bytes` or after the
/// read limit, so an error at the cut keeps what lies before it.
fn read(bytes: &[u8], truncated: bool) -> Result<Metadata, ParseError> {
    if declares_dtd(bytes) {
        return Err(ParseError::Unsafe);
    }
    let body = &bytes[..bytes.len().min(MAX_PACKET_BYTES)];
    match document(body) {
        Document {
            root: Some(root),
            error: None,
        } => Ok(extract(&root)),
        Document {
            root: Some(root),
            error: Some(_),
        } if truncated => Ok(extract(&root)),
        Document {
            root,
            error: Some(error),
        } if root.is_none() && truncated => {
            let _ = error;
            Ok(Metadata::default())
        }
        Document {
            error: Some(error), ..
        } => Err(error),
        Document { root: None, .. } => Ok(Metadata::default()),
    }
}

/// Whether `bytes` declares a DTD or an entity, which the parser never resolves.
fn declares_dtd(bytes: &[u8]) -> bool {
    let lower = bytes.to_ascii_lowercase();
    ["<!doctype", "<!entity"].iter().any(|marker| {
        lower
            .windows(marker.len())
            .any(|window| window == marker.as_bytes())
    })
}

/// One element of the packet with its resolved namespace.
#[derive(Debug)]
struct Node {
    ns: String,
    local: String,
    attributes: Vec<(String, String, String)>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    /// The attribute `local` of `namespace`, cleaned.
    fn attribute(&self, namespace: &str, local: &str) -> Option<String> {
        self.attributes
            .iter()
            .find(|(ns, name, _)| ns == namespace && name == local)
            .map(|(_, _, value)| value.clone())
    }
}

/// What reading produced: the tree as far as it got, and why it stopped.
struct Document {
    root: Option<Node>,
    error: Option<ParseError>,
}

/// Reads the element tree, stopping at the depth and node limits and at the first
/// malformed event.
fn document(body: &[u8]) -> Document {
    let mut reader = NsReader::from_reader(body);
    let mut stack: Vec<Node> = Vec::new();
    let mut root = None;
    let mut nodes = 0_usize;
    let mut error = None;
    loop {
        let (ns, event) = match reader.read_resolved_event() {
            Ok(event) => event,
            Err(cause) => {
                error = Some(ParseError::Malformed(cause.to_string()));
                break;
            }
        };
        // The resolver borrows the reader mutably; ending both borrows lets attributes be
        // resolved against the reader below.
        let ns = namespace(&ns);
        let event = event.into_owned();
        match event {
            Event::Start(start) => {
                if stack.len() >= MAX_DEPTH || nodes >= MAX_NODES {
                    // Design D4: beyond the limits the packet is truncated, not refused.
                    break;
                }
                nodes += 1;
                match element(&reader, &ns, &start) {
                    Ok(node) => stack.push(node),
                    Err(cause) => {
                        error = Some(cause);
                        break;
                    }
                }
            }
            Event::Empty(start) => {
                if nodes >= MAX_NODES {
                    break;
                }
                nodes += 1;
                match element(&reader, &ns, &start) {
                    Ok(node) => attach(&mut stack, &mut root, node),
                    Err(cause) => {
                        error = Some(cause);
                        break;
                    }
                }
            }
            Event::End(_) => {
                if let Some(node) = stack.pop() {
                    attach(&mut stack, &mut root, node);
                }
            }
            Event::Text(text) => append(&mut stack, &text.xml10_content()),
            Event::CData(text) => append(&mut stack, &text.xml10_content()),
            Event::GeneralRef(reference) => match resolve(&reference) {
                Ok(Some(character)) => append(&mut stack, &character.to_string()),
                Ok(None) => {}
                Err(cause) => {
                    error = Some(cause);
                    break;
                }
            },
            Event::DocType(_) => {
                error = Some(ParseError::Unsafe);
                break;
            }
            Event::Eof => break,
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
        }
    }
    while let Some(node) = stack.pop() {
        attach(&mut stack, &mut root, node);
    }
    Document { root, error }
}

/// Adds `node` to the open parent, or makes it the root.
fn attach(stack: &mut [Node], root: &mut Option<Node>, node: Node) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => *root = Some(node),
    }
}

/// Appends direct text to the open element; text outside any element is ignored.
fn append(stack: &mut [Node], text: &str) {
    if let Some(node) = stack.last_mut() {
        node.text.push_str(text);
    }
}

/// Resolves one entity reference: a character reference, a predefined entity, or an
/// error for anything else (unknown entities need a DTD, which `parse` refuses).
fn resolve(reference: &quick_xml::events::BytesRef<'_>) -> Result<Option<char>, ParseError> {
    if let Some(character) = reference
        .resolve_char_ref()
        .map_err(|cause| ParseError::Malformed(cause.to_string()))?
    {
        return Ok(Some(character));
    }
    let name = reference.xml10_content().into_owned();
    match quick_xml::escape::resolve_predefined_entity(&name) {
        Some(resolved) => Ok(resolved.chars().next()),
        None => Err(ParseError::Malformed(format!("unknown entity `{name}`"))),
    }
}

/// One element with its attributes resolved to namespaces.
fn element(reader: &NsReader<&[u8]>, ns: &str, start: &BytesStart<'_>) -> Result<Node, ParseError> {
    let mut attributes = Vec::new();
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|cause| ParseError::Malformed(cause.to_string()))?;
        let key = attribute.key;
        if key.as_ref() == "xmlns" || key.as_ref().starts_with("xmlns:") {
            continue;
        }
        let (resolved, local) = reader.resolver().resolve_attribute(key);
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|cause| ParseError::Malformed(cause.to_string()))?;
        attributes.push((namespace(&resolved), local_name(local), clean(&value)));
    }
    Ok(Node {
        ns: ns.to_owned(),
        local: local_name(start.local_name()),
        attributes,
        text: String::new(),
        children: Vec::new(),
    })
}

/// The URI of a resolved namespace; empty when the name has none.
fn namespace(ns: &ResolveResult<'_>) -> String {
    match ns {
        ResolveResult::Bound(quick_xml::name::Namespace(uri)) => (*uri).to_owned(),
        ResolveResult::Unbound | ResolveResult::Unknown(_) => String::new(),
    }
}

/// The local name of an element or attribute.
fn local_name(name: LocalName<'_>) -> String {
    name.as_ref().to_owned()
}

/// The first node named `namespace`/`local` at or below `node`, without descending into a
/// match.
fn find<'a>(node: &'a Node, namespace: &str, local: &str) -> Option<&'a Node> {
    for child in &node.children {
        if child.ns == namespace && child.local == local {
            return Some(child);
        }
        if let Some(found) = find(child, namespace, local) {
            return Some(found);
        }
    }
    None
}

/// A property written either as an attribute of `rdf:Description` (the RDF shorthand) or
/// as an element; the element form wins when both exist.
fn property(node: &Node, namespace: &str, local: &str) -> Option<String> {
    if let Some(element) = find(node, namespace, local) {
        let text = clean(&element.text);
        if !text.is_empty() {
            return Some(text);
        }
    }
    attribute(node, namespace, local)
}

/// The first attribute `namespace`/`local` at or below `node`.
fn attribute(node: &Node, namespace: &str, local: &str) -> Option<String> {
    if let Some(value) = node.attribute(namespace, local) {
        return Some(value);
    }
    node.children
        .iter()
        .find_map(|child| attribute(child, namespace, local))
}

/// The selected text of an `rdf:Alt`, preferring the `x-default` item.
fn alt_text(node: &Node) -> Option<String> {
    let list = node
        .children
        .iter()
        .find(|child| child.ns == ns::RDF && child.local == "Alt")
        .unwrap_or(node);
    let items: Vec<&Node> = list
        .children
        .iter()
        .filter(|child| child.ns == ns::RDF && child.local == "li")
        .collect();
    if items.is_empty() {
        // Some writers put the text directly in `dc:description`, without an alt.
        let text = clean(&list.text);
        return (!text.is_empty()).then_some(text);
    }
    let item = items
        .iter()
        .find(|item| item.attribute(ns::XML, "lang").as_deref() == Some("x-default"))
        .or_else(|| items.first())?;
    let text = clean(&item.text);
    (!text.is_empty()).then_some(text)
}

/// The items of an `rdf:Bag` or `rdf:Seq` inside `node`, or of `node` itself.
fn list_items(node: &Node) -> Vec<&Node> {
    let list = node
        .children
        .iter()
        .find(|child| child.ns == ns::RDF && (child.local == "Bag" || child.local == "Seq"))
        .unwrap_or(node);
    list.children
        .iter()
        .filter(|child| child.ns == ns::RDF && child.local == "li")
        .collect()
}

/// Everything the packet states, as Photos stores it.
fn extract(root: &Node) -> Metadata {
    Metadata {
        description: find(root, ns::DC, "description")
            .and_then(alt_text)
            .or_else(|| attribute(root, ns::DC, "description")),
        date_time_original: timestamp(root, ns::EXIF, "DateTimeOriginal"),
        photoshop_date_created: timestamp(root, ns::PHOTOSHOP, "DateCreated"),
        create_date: timestamp(root, ns::XMP, "CreateDate"),
        location: location(root),
        rating: property(root, ns::XMP, "Rating")
            .and_then(|value| value.parse::<u8>().ok())
            .filter(|rating| *rating <= 5),
        regions: regions(root),
        subjects: find(root, ns::DC, "subject")
            .map(|node| {
                list_items(node)
                    .into_iter()
                    .map(|item| clean(&item.text))
                    .filter(|text| !text.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        document_id: property(root, ns::XMP_MM, "DocumentID"),
        revision: property(root, ns::STUBE, "revision").and_then(|value| value.parse().ok()),
        supplement: property(root, ns::STUBE, "supplement").as_deref() == Some("True"),
    }
}

/// A timestamp property, parsed in the forms sidecars use.
fn timestamp(root: &Node, namespace: &str, local: &str) -> Option<Timestamp> {
    parse_timestamp(&property(root, namespace, local)?)
}

/// An ISO 8601 timestamp with an optional offset, or the EXIF form
/// `YYYY:MM:DD HH:MM:SS`.
fn parse_timestamp(text: &str) -> Option<Timestamp> {
    let text = text.trim();
    if let Ok(instant) = OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
    {
        return Some(Timestamp {
            local: PrimitiveDateTime::new(instant.date(), instant.time()),
            offset: Some(instant.offset()),
        });
    }
    for format in [
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]"),
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
        format_description!("[year]:[month]:[day] [hour]:[minute]:[second]"),
    ] {
        if let Ok(local) = PrimitiveDateTime::parse(text, format) {
            return Some(Timestamp {
                local,
                offset: None,
            });
        }
    }
    None
}

/// The GPS properties as one location; a coordinate without its pair, or a zero
/// coordinate, states no location.
fn location(root: &Node) -> Option<Location> {
    let latitude = coordinate(&property(root, ns::EXIF, "GPSLatitude")?)?;
    let longitude = coordinate(&property(root, ns::EXIF, "GPSLongitude")?)?;
    if latitude == 0.0 && longitude == 0.0 {
        return None;
    }
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }
    let altitude = property(root, ns::EXIF, "GPSAltitude")
        .and_then(|value| rational(&value))
        .map(|metres| {
            if property(root, ns::EXIF, "GPSAltitudeRef").as_deref() == Some("1") {
                -metres
            } else {
                metres
            }
        });
    Some(Location {
        latitude,
        longitude,
        altitude,
    })
}

/// A coordinate in the `DDD,MM.mmk`, `DDD,MM,SSk` or decimal form XMP sidecars use.
fn coordinate(text: &str) -> Option<f64> {
    let text = text.trim();
    let (number, hemisphere) = match text.chars().last() {
        Some(sign @ ('N' | 'S' | 'E' | 'W')) => (&text[..text.len() - 1], Some(sign)),
        _ => (text, None),
    };
    let negative = matches!(hemisphere, Some('S' | 'W'));
    let parts: Vec<&str> = number.split(',').map(str::trim).collect();
    let value = match parts.as_slice() {
        [decimal] => decimal.parse::<f64>().ok()?,
        [degrees, minutes] => degrees.parse::<f64>().ok()? + minutes.parse::<f64>().ok()? / 60.0,
        [degrees, minutes, seconds] => {
            degrees.parse::<f64>().ok()?
                + minutes.parse::<f64>().ok()? / 60.0
                + seconds.parse::<f64>().ok()? / 3600.0
        }
        _ => return None,
    };
    Some(if negative { -value } else { value })
}

/// A rational such as `500/2`, or a plain number.
fn rational(text: &str) -> Option<f64> {
    match text.trim().split_once('/') {
        Some((numerator, denominator)) => {
            let denominator = denominator.trim().parse::<f64>().ok()?;
            if denominator == 0.0 {
                return None;
            }
            Some(numerator.trim().parse::<f64>().ok()? / denominator)
        }
        None => text.trim().parse::<f64>().ok(),
    }
}

/// The named face regions of the packet, normalised as design D5 writes them.
fn regions(root: &Node) -> Vec<Region> {
    let Some(region_list) =
        find(root, ns::MWG_RS, "Regions").and_then(|node| find(node, ns::MWG_RS, "RegionList"))
    else {
        return Vec::new();
    };
    let list = region_list
        .children
        .iter()
        .find(|child| child.ns == ns::RDF && (child.local == "Bag" || child.local == "Seq"))
        .unwrap_or(region_list);
    list.children
        .iter()
        .filter(|child| child.ns == ns::RDF && child.local == "li")
        .filter_map(region)
        .collect()
}

/// One region, when it is a face with a normalised area.
fn region(item: &Node) -> Option<Region> {
    if property(item, ns::MWG_RS, "Type").as_deref() != Some("Face") {
        return None;
    }
    let area = find(item, ns::MWG_RS, "Area")?;
    if let Some(unit) = area.attribute(ns::ST_AREA, "unit")
        && unit != "normalized"
    {
        return None;
    }
    let coordinate = |name: &str| {
        area.attribute(ns::ST_AREA, name)
            .and_then(|value| value.parse::<f64>().ok())
    };
    let name = property(item, ns::MWG_RS, "Name").filter(|name| !name.is_empty());
    Some(Region {
        name,
        area: Area {
            x: coordinate("x")?,
            y: coordinate("y")?,
            width: coordinate("w")?,
            height: coordinate("h")?,
        },
    })
}

#[cfg(test)]
mod tests {
    use time::{Date, Month, Time, UtcOffset};

    use super::*;
    use crate::MAX_STRING_BYTES;

    /// A timestamp with an optional `(hours, minutes)` offset.
    fn ts(day: u8, hour: u8, offset: Option<(i8, i8)>) -> Timestamp {
        Timestamp {
            local: PrimitiveDateTime::new(
                Date::from_calendar_date(2014, Month::May, day).unwrap(),
                Time::from_hms(hour, 0, 0).unwrap(),
            ),
            offset: offset.map(|(h, m)| UtcOffset::from_hms(h, m, 0).unwrap()),
        }
    }

    /// A Lightroom sidecar: properties as attributes, a description alt text, subjects
    /// and a named face region.
    const LIGHTROOM: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 5.6-c140 79.160451">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:exif="http://ns.adobe.com/exif/1.0/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
    xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/"
    xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#"
    xmlns:stDim="http://ns.adobe.com/xmp/sType/Dimensions#"
    xmp:Rating="4"
    exif:GPSLatitude="46,26.50N"
    exif:GPSLongitude="14,30.20E"
    exif:GPSAltitude="500/2"
    exif:GPSAltitudeRef="0"
    exif:DateTimeOriginal="2014-05-05T14:00:00+01:00"
    xmpMM:DocumentID="stube:photos:asset:0190aa00-0000-7000-8000-000000000001">
   <dc:description>
    <rdf:Alt>
     <rdf:li xml:lang="x-default">Lake Bled at dawn</rdf:li>
    </rdf:Alt>
   </dc:description>
   <dc:subject>
    <rdf:Bag>
     <rdf:li>Slovenia</rdf:li>
     <rdf:li>2014</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <mwg-rs:Regions rdf:parseType="Resource">
    <mwg-rs:AppliedToDimensions stDim:w="4032" stDim:h="3024" stDim:unit="pixel"/>
    <mwg-rs:RegionList>
     <rdf:Bag>
      <rdf:li rdf:parseType="Resource">
       <mwg-rs:Type>Face</mwg-rs:Type>
       <mwg-rs:Name>Alice</mwg-rs:Name>
       <mwg-rs:Area stArea:x="0.5" stArea:y="0.4" stArea:w="0.1" stArea:h="0.12"
         stArea:unit="normalized"/>
      </rdf:li>
     </rdf:Bag>
    </mwg-rs:RegionList>
   </mwg-rs:Regions>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;

    #[test]
    fn reads_the_supplement_mark() {
        let marked = |value: &str| {
            let xml = format!(
                r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:stube="https://stube.dev/ns/1.0/"><stube:supplement>{value}</stube:supplement></rdf:Description></rdf:RDF>"#
            );
            parse(xml.as_bytes()).unwrap().supplement
        };
        assert!(marked("True"));
        assert!(!marked("False"));
        assert!(!parse(LIGHTROOM.as_bytes()).unwrap().supplement);

        let metadata = Metadata {
            supplement: true,
            ..Metadata::default()
        };
        assert!(
            parse(crate::render(&metadata).as_bytes())
                .unwrap()
                .supplement
        );
    }

    /// A darktable sidecar: the same fields as elements, `photoshop:DateCreated`, and a
    /// `Seq` region list with an unnamed face and a non-face region.
    const DARKTABLE: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="darktable 3.8">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:exif="http://ns.adobe.com/exif/1.0/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"
    xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/"
    xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#"
    xmp:Rating="3"
    photoshop:DateCreated="2019-01-01T00:00:00">
   <dc:description>
    <rdf:Alt>
     <rdf:li xml:lang="x-default">Darktable caption</rdf:li>
    </rdf:Alt>
   </dc:description>
   <exif:GPSLatitude>46,26.500N</exif:GPSLatitude>
   <exif:GPSLongitude>14,30.200E</exif:GPSLongitude>
   <mwg-rs:Regions rdf:parseType="Resource">
    <mwg-rs:RegionList>
     <rdf:Seq>
      <rdf:li rdf:parseType="Resource">
       <mwg-rs:Type>Face</mwg-rs:Type>
       <mwg-rs:Area stArea:x="0.25" stArea:y="0.75" stArea:w="0.2" stArea:h="0.2"
         stArea:unit="normalized"/>
      </rdf:li>
      <rdf:li rdf:parseType="Resource">
       <mwg-rs:Type>Pet</mwg-rs:Type>
       <mwg-rs:Name>Rex</mwg-rs:Name>
       <mwg-rs:Area stArea:x="0.6" stArea:y="0.6" stArea:w="0.3" stArea:h="0.3"
         stArea:unit="normalized"/>
      </rdf:li>
     </rdf:Seq>
    </mwg-rs:RegionList>
   </mwg-rs:Regions>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;

    #[test]
    fn reads_lightroom_sidecar() {
        let metadata = parse(LIGHTROOM.as_bytes()).unwrap();

        assert_eq!(metadata.description.as_deref(), Some("Lake Bled at dawn"));
        assert_eq!(metadata.rating, Some(4));
        assert_eq!(metadata.date_time_original, Some(ts(5, 14, Some((1, 0)))));
        assert_eq!(metadata.subjects, ["Slovenia", "2014"]);
        assert_eq!(
            metadata.document_id.as_deref(),
            Some("stube:photos:asset:0190aa00-0000-7000-8000-000000000001")
        );
        let location = metadata.location.unwrap();
        assert!((location.latitude - 46.441_666_666_666_67).abs() < 1e-9);
        assert!((location.longitude - 14.503_333_333_333_33).abs() < 1e-9);
        assert_eq!(location.altitude, Some(250.0));
    }

    #[test]
    fn reads_darktable_sidecar() {
        let metadata = parse(DARKTABLE.as_bytes()).unwrap();

        assert_eq!(metadata.description.as_deref(), Some("Darktable caption"));
        assert_eq!(metadata.rating, Some(3));
        let created = Timestamp {
            local: PrimitiveDateTime::new(
                Date::from_calendar_date(2019, Month::January, 1).unwrap(),
                Time::from_hms(0, 0, 0).unwrap(),
            ),
            offset: None,
        };
        assert_eq!(metadata.photoshop_date_created, Some(created));
        assert_eq!(metadata.date_time_original, None);
        assert_eq!(metadata.capture_time(), metadata.photoshop_date_created);
        let location = metadata.location.unwrap();
        assert!((location.latitude - 46.441_666_666_666_67).abs() < 1e-9);
        assert!((location.longitude - 14.503_333_333_333_33).abs() < 1e-9);
    }

    #[test]
    fn reads_mwg_face_regions() {
        let lightroom = parse(LIGHTROOM.as_bytes()).unwrap();
        assert_eq!(lightroom.regions.len(), 1);
        assert_eq!(lightroom.regions[0].name.as_deref(), Some("Alice"));
        assert_eq!(
            lightroom.regions[0].area,
            Area {
                x: 0.5,
                y: 0.4,
                width: 0.1,
                height: 0.12
            }
        );

        // Only faces are regions Photos hands to the hook; a pet stays unknown here.
        let darktable = parse(DARKTABLE.as_bytes()).unwrap();
        assert_eq!(darktable.regions.len(), 1, "{:?}", darktable.regions);
        assert_eq!(darktable.regions[0].name, None);
        assert_eq!(
            darktable.regions[0].area,
            Area {
                x: 0.25,
                y: 0.75,
                width: 0.2,
                height: 0.2
            }
        );
    }

    #[test]
    fn reads_description_without_alt() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
          xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
          <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/">
            <dc:description>Plain caption</dc:description>
          </rdf:Description></rdf:RDF></x:xmpmeta>"#;

        let metadata = parse(packet.as_bytes()).unwrap();

        assert_eq!(metadata.description.as_deref(), Some("Plain caption"));
    }

    /// A packet whose elements use `prefix` for the `xmpmeta` element.
    fn packet(prefix: &str, caption: &str) -> String {
        let (name, xmlns) = if prefix.is_empty() {
            ("xmpmeta".to_owned(), "xmlns".to_owned())
        } else {
            (format!("{prefix}:xmpmeta"), format!("xmlns:{prefix}"))
        };
        format!(
            r#"<{name} {xmlns}="adobe:ns:meta/"><rdf:RDF
             xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
             <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"
               xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="5">
             <dc:description><rdf:Alt><rdf:li xml:lang="x-default">{caption}</rdf:li></rdf:Alt></dc:description>
             </rdf:Description></rdf:RDF></{name}>"#
        )
    }

    /// Picture bytes that are no XML and declare a DTD by accident.
    const PICTURE: &[u8] = b"\xff\xda\x00<\x01&\xfe<!DOCTYPE </rdf:li> <";

    #[test]
    fn an_embedded_packet_ends_at_its_end_tag() {
        for prefix in ["x", "", "xap", "my-x.1"] {
            for repeat in [0, 1, 60_000] {
                let mut bytes = b"\xff\xd8\xff\xe1 xmpmeta <x:xmpmetadata>".to_vec();
                bytes.extend_from_slice(packet(prefix, "Lake").as_bytes());
                bytes.extend(PICTURE.repeat(repeat));

                let metadata = embedded(&bytes).unwrap().unwrap();

                assert_eq!(metadata.description.as_deref(), Some("Lake"), "{prefix:?}");
                assert_eq!(metadata.rating, Some(5), "{prefix:?} {repeat}");
            }
        }
        let spaced = packet("x", "Lake").replace("</x:xmpmeta>", "</x:xmpmeta \n>");
        let bytes = [spaced.as_bytes(), PICTURE].concat();
        assert!(embedded(&bytes).unwrap().is_ok());
    }

    #[test]
    fn an_embedded_packet_without_its_end_keeps_what_was_read() {
        let whole = packet("x", "Lake");
        for end in ["</x:xmpmeta>", "</rdf:RDF></x:xmpmeta>"] {
            let cut = whole.strip_suffix(end).unwrap();
            for repeat in [0, 1, 60_000] {
                let bytes = [cut.as_bytes(), &PICTURE.repeat(repeat)].concat();

                let metadata = embedded(&bytes).unwrap().unwrap();

                assert_eq!(metadata.description.as_deref(), Some("Lake"), "{end}");
                assert_eq!(metadata.rating, Some(5), "{end} {repeat}");
            }
        }
    }

    #[test]
    fn an_embedded_packet_over_the_limit_is_cut() {
        let bytes = packet("x", &"a".repeat(MAX_PACKET_BYTES + 4096));

        let metadata = embedded(bytes.as_bytes()).unwrap().unwrap();

        assert_eq!(metadata.rating, Some(5));
        assert_eq!(metadata.description.unwrap().len(), MAX_STRING_BYTES);
    }

    #[test]
    fn a_broken_embedded_packet_fails_without_its_words() {
        let broken = packet("x", "private words &unknown;");
        let error = embedded(broken.as_bytes()).unwrap().unwrap_err();
        assert_eq!(error.kind(), "malformed");

        let dtd = packet("x", "Lake").replace("<rdf:RDF", "<!DOCTYPE a><rdf:RDF");
        let error = embedded(dtd.as_bytes()).unwrap().unwrap_err();
        assert_eq!(error.kind(), "unsafe");
    }

    #[test]
    fn a_file_without_a_packet_has_none() {
        for bytes in [
            &b""[..],
            b"xmpmeta",
            b"<xmpmeta",
            b"<a b:xmpmeta ",
            b"<:xmpmeta>",
        ] {
            assert!(embedded(bytes).is_none(), "{bytes:?}");
        }
    }

    #[test]
    fn truncates_packet_over_limit() {
        let mut packet = String::from(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
             xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
             <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"
               xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="5">
             <dc:description><rdf:Alt><rdf:li xml:lang="x-default">"#,
        );
        packet.push_str(&"a".repeat(MAX_PACKET_BYTES + 4096));
        packet.push_str(
            "</rdf:li></rdf:Alt></dc:description></rdf:Description></rdf:RDF></x:xmpmeta>",
        );

        let metadata = parse(packet.as_bytes()).unwrap();

        // The fields before the cut survive; the oversized string is capped, not refused.
        assert_eq!(metadata.rating, Some(5));
        let description = metadata.description.unwrap();
        assert_eq!(description.len(), MAX_STRING_BYTES);
    }

    #[test]
    fn rejects_entity_expansion() {
        let bomb = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<!DOCTYPE x [
  <!ENTITY boom "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">
  <!ENTITY twice "&boom;&boom;&boom;&boom;">
]>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/">
   <dc:description><rdf:Alt><rdf:li xml:lang="x-default">&twice;</rdf:li></rdf:Alt></dc:description>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

        assert_eq!(
            parse(bomb.as_bytes()),
            Err(ParseError::Unsafe),
            "a DTD must be refused, not resolved"
        );
    }
}
