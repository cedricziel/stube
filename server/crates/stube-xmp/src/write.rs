//! Writing the Stube sidecar (design D5): one XMP packet with the fields Photos owns.

use std::fmt::Write as _;

use crate::{MAX_STRING_BYTES, Metadata, Timestamp};

/// Renders the Stube sidecar packet for `metadata` (design D5).
///
/// The packet is RDF/XML stating only the fields `metadata` has, so a caller that leaves
/// `subjects` empty keeps album titles out of the shared sidecar. Coordinates are
/// written in the degrees-and-decimal-minutes form the XMP EXIF schema uses.
#[must_use]
pub fn render(metadata: &Metadata) -> String {
    let mut packet = String::new();
    packet.push_str("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
    packet.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Stube\">\n");
    let _ = writeln!(packet, "<rdf:RDF xmlns:rdf=\"{}\">", crate::ns::RDF);
    packet.push_str("<rdf:Description rdf:about=\"\"\n");
    for (prefix, uri) in [
        ("dc", crate::ns::DC),
        ("exif", crate::ns::EXIF),
        ("xmp", crate::ns::XMP),
    ] {
        push_namespace(&mut packet, prefix, uri);
    }
    if !metadata.regions.is_empty() {
        push_namespace(&mut packet, "mwg-rs", crate::ns::MWG_RS);
        push_namespace(&mut packet, "stArea", crate::ns::ST_AREA);
    }
    if metadata.document_id.is_some() {
        push_namespace(&mut packet, "xmpMM", crate::ns::XMP_MM);
    }
    if metadata.revision.is_some() || metadata.supplement {
        push_namespace(&mut packet, "stube", crate::ns::STUBE);
    }
    packet.push_str(">\n");
    write_description(&mut packet, metadata);
    write_date(&mut packet, metadata);
    write_location(&mut packet, metadata);
    write_rating(&mut packet, metadata);
    write_regions(&mut packet, metadata);
    write_subjects(&mut packet, metadata);
    write_document_id(&mut packet, metadata);
    write_revision(&mut packet, metadata);
    if metadata.supplement {
        packet.push_str("<stube:supplement>True</stube:supplement>\n");
    }
    packet.push_str("</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>\n");
    packet
}

/// `dc:description`, as an alt text with the default language.
fn write_description(packet: &mut String, metadata: &Metadata) {
    let Some(description) = &metadata.description else {
        return;
    };
    packet.push_str("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">");
    escape(packet, &clean(description));
    packet.push_str("</rdf:li></rdf:Alt></dc:description>\n");
}

/// `exif:DateTimeOriginal`, with its offset when it has one.
fn write_date(packet: &mut String, metadata: &Metadata) {
    let Some(timestamp) = metadata.date_time_original else {
        return;
    };
    let _ = writeln!(
        packet,
        "<exif:DateTimeOriginal>{}</exif:DateTimeOriginal>",
        timestamp_text(&timestamp)
    );
}

/// The GPS properties, with the altitude as a rational and its reference.
fn write_location(packet: &mut String, metadata: &Metadata) {
    let Some(location) = metadata.location else {
        return;
    };
    let _ = writeln!(
        packet,
        "<exif:GPSLatitude>{}</exif:GPSLatitude>",
        coordinate(location.latitude, 'N', 'S')
    );
    let _ = writeln!(
        packet,
        "<exif:GPSLongitude>{}</exif:GPSLongitude>",
        coordinate(location.longitude, 'E', 'W')
    );
    let Some(altitude) = location.altitude else {
        return;
    };
    let _ = writeln!(
        packet,
        "<exif:GPSAltitude>{:?}/1</exif:GPSAltitude>",
        altitude.abs()
    );
    let reference = if altitude < 0.0 { "1" } else { "0" };
    packet.push_str("<exif:GPSAltitudeRef>");
    packet.push_str(reference);
    packet.push_str("</exif:GPSAltitudeRef>\n");
}

/// `xmp:Rating`, as read from the original.
fn write_rating(packet: &mut String, metadata: &Metadata) {
    if let Some(rating) = metadata.rating {
        let _ = writeln!(packet, "<xmp:Rating>{rating}</xmp:Rating>");
    }
}

/// The named faces in MWG's centre-based, normalised form.
fn write_regions(packet: &mut String, metadata: &Metadata) {
    if metadata.regions.is_empty() {
        return;
    }
    packet
        .push_str("<mwg-rs:Regions rdf:parseType=\"Resource\">\n<mwg-rs:RegionList>\n<rdf:Bag>\n");
    for region in &metadata.regions {
        packet.push_str("<rdf:li rdf:parseType=\"Resource\">\n<mwg-rs:Type>Face</mwg-rs:Type>\n");
        if let Some(name) = &region.name {
            let name = clean(name);
            if !name.is_empty() {
                packet.push_str("<mwg-rs:Name>");
                escape(packet, &name);
                packet.push_str("</mwg-rs:Name>\n");
            }
        }
        let _ = writeln!(
            packet,
            "<mwg-rs:Area stArea:x=\"{:?}\" stArea:y=\"{:?}\" stArea:w=\"{:?}\" \
             stArea:h=\"{:?}\" stArea:unit=\"normalized\"/>\n</rdf:li>",
            region.area.x, region.area.y, region.area.width, region.area.height
        );
    }
    packet.push_str("</rdf:Bag>\n</mwg-rs:RegionList>\n</mwg-rs:Regions>\n");
}

/// `dc:subject`, only in the exporter's copy of a sidecar.
fn write_subjects(packet: &mut String, metadata: &Metadata) {
    if metadata.subjects.is_empty() {
        return;
    }
    packet.push_str("<dc:subject><rdf:Bag>");
    for subject in &metadata.subjects {
        let subject = clean(subject);
        if subject.is_empty() {
            continue;
        }
        packet.push_str("<rdf:li>");
        escape(packet, &subject);
        packet.push_str("</rdf:li>");
    }
    packet.push_str("</rdf:Bag></dc:subject>\n");
}

/// `xmpMM:DocumentID`, the asset's global id.
fn write_document_id(packet: &mut String, metadata: &Metadata) {
    let Some(document_id) = &metadata.document_id else {
        return;
    };
    packet.push_str("<xmpMM:DocumentID>");
    escape(packet, document_id);
    packet.push_str("</xmpMM:DocumentID>\n");
}

/// `stube:revision`, the asset revision the sidecar was written for.
fn write_revision(packet: &mut String, metadata: &Metadata) {
    if let Some(revision) = metadata.revision {
        let _ = writeln!(packet, "<stube:revision>{revision}</stube:revision>");
    }
}

/// One namespace declaration line.
fn push_namespace(packet: &mut String, prefix: &str, uri: &str) {
    let _ = writeln!(packet, "  xmlns:{prefix}=\"{uri}\"");
}

/// `value` as XML text or attribute value, with the five predefined entities escaped.
fn escape(packet: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '&' => packet.push_str("&amp;"),
            '<' => packet.push_str("&lt;"),
            '>' => packet.push_str("&gt;"),
            '"' => packet.push_str("&quot;"),
            '\'' => packet.push_str("&apos;"),
            _ => packet.push(character),
        }
    }
}

/// `value`, cleaned and capped before it is escaped, so the reader sees the same string.
fn clean(value: &str) -> String {
    let mut cleaned = crate::clean(value);
    if cleaned.len() > MAX_STRING_BYTES {
        let mut end = MAX_STRING_BYTES;
        while !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    cleaned
}

/// A timestamp in ISO 8601, with its offset when it has one.
fn timestamp_text(timestamp: &Timestamp) -> String {
    let date = timestamp.local.date();
    let clock = timestamp.local.time();
    let mut text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        date.year(),
        date.month() as u8,
        date.day(),
        clock.hour(),
        clock.minute(),
        clock.second()
    );
    if let Some(offset) = timestamp.offset {
        let minutes = offset.whole_minutes();
        if minutes == 0 {
            text.push('Z');
        } else {
            let sign = if minutes < 0 { '-' } else { '+' };
            let minutes = minutes.abs();
            let _ = write!(text, "{sign}{:02}:{:02}", minutes / 60, minutes % 60);
        }
    }
    text
}

/// `value` in the `DDD,MM.mmmmk` form XMP's GPS properties use.
fn coordinate(value: f64, positive: char, negative: char) -> String {
    let hemisphere = if value < 0.0 { negative } else { positive };
    let magnitude = value.abs();
    let degrees = magnitude.trunc();
    let minutes = (magnitude - degrees) * 60.0;
    format!("{degrees:.0},{minutes:.6}{hemisphere}")
}

#[cfg(test)]
mod tests {
    use quick_xml::NsReader;
    use quick_xml::events::Event;
    use quick_xml::name::ResolveResult;
    use time::{Date, Month, PrimitiveDateTime, Time, UtcOffset};

    use super::*;
    use crate::{Area, Location, Region};

    /// The fields design D5 writes, and nothing else.
    fn sample() -> Metadata {
        Metadata {
            description: Some("Lake Bled at dawn".into()),
            date_time_original: Some(Timestamp {
                local: PrimitiveDateTime::new(
                    Date::from_calendar_date(2014, Month::May, 5).unwrap(),
                    Time::from_hms(14, 0, 0).unwrap(),
                ),
                offset: Some(UtcOffset::from_hms(1, 0, 0).unwrap()),
            }),
            location: Some(Location {
                latitude: 46.4417,
                longitude: 14.5033,
                altitude: Some(250.0),
            }),
            rating: Some(4),
            regions: vec![Region {
                name: Some("Alice".into()),
                area: Area {
                    x: 0.5,
                    y: 0.4,
                    width: 0.1,
                    height: 0.12,
                },
            }],
            subjects: vec!["Slovenia".into()],
            document_id: Some("stube:photos:asset:0190aa00-0000-7000-8000-000000000001".into()),
            revision: Some(8),
            ..Metadata::default()
        }
    }

    #[test]
    fn round_trips_description_date_gps_rating_regions() {
        let metadata = sample();

        let parsed = crate::parse(render(&metadata).as_bytes()).unwrap();

        assert_eq!(parsed.description, metadata.description);
        assert_eq!(parsed.date_time_original, metadata.date_time_original);
        assert_eq!(parsed.rating, metadata.rating);
        assert_eq!(parsed.regions, metadata.regions);
        assert_eq!(parsed.subjects, metadata.subjects);
        assert_eq!(parsed.document_id, metadata.document_id);
        assert_eq!(parsed.revision, metadata.revision);
        let (want, got) = (metadata.location.unwrap(), parsed.location.unwrap());
        assert!((want.latitude - got.latitude).abs() < 1e-6, "{got:?}");
        assert!((want.longitude - got.longitude).abs() < 1e-6, "{got:?}");
        assert_eq!(want.altitude, got.altitude);
    }

    #[test]
    fn output_is_valid_rdf_xml() {
        let packet = render(&sample());

        assert!(packet.starts_with("<?xpacket begin="), "{packet:.80}");
        assert!(packet.ends_with("<?xpacket end=\"w\"?>\n"), "{packet:.80}");
        let mut reader = NsReader::from_str(&packet);
        let mut elements = 0_usize;
        loop {
            let (ns, event) = reader.read_resolved_event().unwrap();
            match event {
                Event::Start(element) | Event::Empty(element) => {
                    elements += 1;
                    assert!(
                        !matches!(ns, ResolveResult::Unbound),
                        "element {:?} has no namespace",
                        element.name().as_ref().to_owned()
                    );
                    for attribute in element.attributes() {
                        let attribute = attribute.unwrap();
                        if attribute.key.as_ref().starts_with("xmlns") {
                            continue;
                        }
                        let (resolved, _) = reader.resolver().resolve_attribute(attribute.key);
                        assert!(
                            !matches!(resolved, ResolveResult::Unbound),
                            "attribute {:?} has no namespace",
                            attribute.key.as_ref().to_owned()
                        );
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        assert!(elements >= 8, "{elements} elements");

        // Every namespace the packet uses is one the schema names.
        for uri in [
            crate::ns::DC,
            crate::ns::EXIF,
            crate::ns::XMP,
            crate::ns::MWG_RS,
            crate::ns::ST_AREA,
            crate::ns::RDF,
            crate::ns::XMP_MM,
            crate::ns::STUBE,
        ] {
            assert!(packet.contains(uri), "{uri} missing");
        }
    }

    #[test]
    fn escapes_user_text() {
        let metadata = Metadata {
            description: Some("Bled & <Kozjak> \"best\" 'day'".into()),
            subjects: vec!["A & B".into()],
            ..Metadata::default()
        };

        let packet = render(&metadata);

        assert!(packet.contains("Bled &amp; &lt;Kozjak&gt;"), "{packet}");
        assert!(!packet.contains("<Kozjak>"), "{packet}");
        let parsed = crate::parse(packet.as_bytes()).unwrap();
        assert_eq!(
            parsed.description.as_deref(),
            Some("Bled & <Kozjak> \"best\" 'day'")
        );
        assert_eq!(parsed.subjects, ["A & B"]);
    }
}
