//! EXIF metadata of an image (design D4), parsed by `nom-exif` from the first bytes of the
//! original.

use std::ops::Range;

use bytes::Bytes;
use nom_exif::{Exif, ExifTag, MediaParser, MediaSource};

use crate::meta::{Geo, Taken, TakenSource};

/// Why an image's metadata could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseError {
    /// The bytes are not an image `nom-exif` knows, or its EXIF is malformed.
    #[error("the image metadata could not be read: {0}")]
    Malformed(String),
    /// The image carries no EXIF.
    #[error("the image carries no EXIF")]
    NoExif,
}

/// What Photos takes from an image's EXIF (design D4).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct ExifMeta {
    /// `DateTimeOriginal` with `OffsetTimeOriginal` when present.
    pub taken: Option<Taken>,
    /// `CreateDate`/`DateTimeDigitized`, the second capture-time candidate.
    pub created: Option<Taken>,
    /// The GPS coordinates.
    pub geo: Option<Geo>,
    /// `GPSDateStamp` and `GPSTimeStamp`, one instant in UTC.
    pub gps_stamp: Option<::time::PrimitiveDateTime>,
    /// The displayed width, after orientation.
    pub width: Option<u32>,
    /// The displayed height, after orientation.
    pub height: Option<u32>,
    /// The EXIF orientation, 1 to 8.
    pub orientation: Option<u16>,
    /// `ImageDescription`.
    pub description: Option<String>,
    /// `Make`.
    pub make: Option<String>,
    /// `Model`.
    pub model: Option<String>,
    /// `LensModel`.
    pub lens: Option<String>,
    /// `FNumber`.
    pub f_number: Option<f64>,
    /// `ExposureTime` in seconds.
    pub exposure_s: Option<f64>,
    /// `ISOSpeedRatings`.
    pub iso: Option<u32>,
    /// `FocalLengthIn35mmFilm`.
    pub focal_mm: Option<f64>,
    /// The Apple `MakerNote` `ContentIdentifier` that pairs a Live Photo with its video.
    pub content_identifier: Option<String>,
}

/// Reads an image's EXIF from the first bytes of the original (design D4's header limit).
///
/// # Errors
///
/// [`ParseError::Malformed`] when the bytes are not an image `nom-exif` can parse,
/// [`ParseError::NoExif`] when the image has no EXIF block.
pub fn parse(bytes: &[u8]) -> Result<ExifMeta, ParseError> {
    let head = &bytes[..bytes.len().min(crate::meta::HEADER_BYTES)];
    parse_as_is(head).or_else(|error| {
        // `nom-exif` finds a HEIF image's EXIF only behind an optional `Exif` marker.
        stube_image_size::heif::exif(head)
            .and_then(parse_tiff)
            .ok_or(error)
    })
}

/// Where the EXIF of a HEIF image is when its first bytes, `head`, end before it does; none when
/// it is larger than what is read of an image.
pub(crate) fn beyond(head: &[u8]) -> Option<Range<u64>> {
    let place = stube_image_size::heif::exif_place(head)?;
    let length = usize::try_from(place.end - place.start).ok()?;
    (place.end > head.len() as u64 && (1..=crate::meta::HEADER_BYTES).contains(&length))
        .then_some(place)
}

/// Reads the bytes of a HEIF image's EXIF item.
pub(crate) fn parse_item(item: &[u8]) -> Option<ExifMeta> {
    stube_image_size::heif::exif_in(item).and_then(parse_tiff)
}

/// Reads the EXIF a HEIF container holds.
fn parse_tiff(tiff: &[u8]) -> Option<ExifMeta> {
    Some(ExifMeta {
        // The container says the displayed size; these tags may be from before an edit.
        width: None,
        height: None,
        ..parse_as_is(tiff).ok()?
    })
}

fn parse_as_is(head: &[u8]) -> Result<ExifMeta, ParseError> {
    let source = MediaSource::from_memory(Bytes::copy_from_slice(head))
        .map_err(|error| ParseError::Malformed(error.to_string()))?;
    let iter = MediaParser::new()
        .parse_exif(source)
        .map_err(|error| match error {
            nom_exif::Error::ExifNotFound => ParseError::NoExif,
            other => ParseError::Malformed(other.to_string()),
        })?;
    let exif: Exif = iter.into();
    if exif.entries().next().is_none() && exif.gps_info().is_none() {
        return Err(ParseError::NoExif);
    }
    Ok(extract(&exif))
}

/// The fields Photos keeps, from the parsed EXIF.
fn extract(exif: &Exif) -> ExifMeta {
    let orientation = number::<u16>(exif, ExifTag::Orientation);
    let width = number::<u32>(exif, ExifTag::ImageWidth)
        .or_else(|| number::<u32>(exif, ExifTag::ExifImageWidth));
    let height = number::<u32>(exif, ExifTag::ImageHeight)
        .or_else(|| number::<u32>(exif, ExifTag::ExifImageHeight));
    // Design D4 stores dimensions as displayed: a quarter or half turn swaps them, and
    // the half turn is symmetric.
    let turned = matches!(orientation, Some(5..=8));
    ExifMeta {
        taken: timestamp(exif, ExifTag::DateTimeOriginal),
        created: timestamp(exif, ExifTag::CreateDate),
        geo: exif.gps_info().and_then(crate::meta::geo_from_gps),
        gps_stamp: gps_stamp(exif),
        width: if turned { height } else { width },
        height: if turned { width } else { height },
        orientation,
        description: text(exif, ExifTag::ImageDescription),
        make: text(exif, ExifTag::Make),
        model: text(exif, ExifTag::Model),
        lens: text(exif, ExifTag::LensModel),
        f_number: decimal(exif, ExifTag::FNumber),
        exposure_s: decimal(exif, ExifTag::ExposureTime),
        iso: number::<u32>(exif, ExifTag::ISOSpeedRatings),
        focal_mm: decimal(exif, ExifTag::FocalLengthIn35mmFilm),
        content_identifier: apple_content_identifier(exif),
    }
}

/// Where the IFD starts in an Apple `MakerNote`, after the 10-byte header, the version and the byte order.
const IFD: usize = 14;

/// The `ContentIdentifier` of an Apple `MakerNote`: `Apple iOS\0`, a two-byte version, the
/// byte order mark, then an IFD whose offsets count from the start of the note (the
/// `ExifTool` Apple tag table, tag 0x0011). Anything malformed states nothing.
fn apple_content_identifier(exif: &Exif) -> Option<String> {
    let value = exif.get(ExifTag::MakerNote)?;
    let note = value.as_undefined().or_else(|| value.as_u8_slice())?;
    let rest = note.strip_prefix(b"Apple iOS\0")?;
    let big_endian = match rest.get(2..4)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let bytes = note.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        })
    };
    let u32_at = |at: usize| {
        let bytes = note.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let count = usize::from(u16_at(IFD)?);
    note.get(IFD + 2..IFD + 2 + count.checked_mul(12)?)?;
    (0..count).find_map(|index| {
        let entry = IFD + 2 + index * 12;
        if u16_at(entry)? != 0x0011 || u16_at(entry + 2)? != 2 {
            return None;
        }
        let length = usize::try_from(u32_at(entry + 4)?).ok()?;
        let start = if length <= 4 {
            entry + 8
        } else {
            usize::try_from(u32_at(entry + 8)?).ok()?
        };
        let raw = note.get(start..start.checked_add(length)?)?;
        let raw = raw.split(|byte| *byte == 0).next()?;
        crate::meta::identifier(raw)
    })
}

/// A text tag, trimmed; blank values state nothing.
fn text(exif: &Exif, tag: ExifTag) -> Option<String> {
    let value = exif.get(tag)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// A numeric tag of any integer width.
fn number<T: TryFrom<u64>>(exif: &Exif, tag: ExifTag) -> Option<T> {
    let value = exif.get(tag)?;
    let raw = value
        .as_u64()
        .or_else(|| value.as_u32().map(u64::from))
        .or_else(|| value.as_u16().map(u64::from))
        .or_else(|| value.as_i64().and_then(|v| u64::try_from(v).ok()))?;
    T::try_from(raw).ok()
}

/// A tag that states a number, rational or plain.
fn decimal(exif: &Exif, tag: ExifTag) -> Option<f64> {
    let value = exif.get(tag)?;
    value
        .as_f64()
        .or_else(|| value.as_urational().and_then(|rational| rational.to_f64()))
        .or_else(|| value.as_irational().and_then(|rational| rational.to_f64()))
        .or_else(|| value.as_u32().map(f64::from))
        .or_else(|| value.as_u16().map(f64::from))
}

/// A datetime tag as Photos stores capture times.
fn timestamp(exif: &Exif, tag: ExifTag) -> Option<Taken> {
    crate::meta::taken_from(exif.get(tag)?.as_datetime()?, TakenSource::Exif)
}

/// One field of a clock, rounded from the rational the tag states.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is checked to lie in 0..60 before it is rounded"
)]
fn clock_part(value: f64) -> Option<u8> {
    let rounded = value.round();
    if !(0.0..60.0).contains(&rounded) {
        return None;
    }
    Some(rounded as u8)
}

/// `GPSDateStamp` and `GPSTimeStamp` as the UTC instant they state.
fn gps_stamp(exif: &Exif) -> Option<::time::PrimitiveDateTime> {
    let date = text(exif, ExifTag::GPSDateStamp)?;
    let clock = exif.get(ExifTag::GPSTimeStamp)?;
    let parts: Vec<f64> = match clock.as_urational_slice() {
        Some(parts) => parts
            .iter()
            .filter_map(nom_exif::URational::to_f64)
            .collect(),
        None => clock
            .as_str()?
            .split(':')
            .filter_map(|part| part.trim().parse::<f64>().ok())
            .collect(),
    };
    let [hour, minute, second] = parts.as_slice() else {
        return None;
    };
    let mut date_parts = date.split(':').filter_map(|part| part.parse::<u32>().ok());
    let (year, month, day) = (date_parts.next()?, date_parts.next()?, date_parts.next()?);
    Some(::time::PrimitiveDateTime::new(
        ::time::Date::from_calendar_date(
            i32::try_from(year).ok()?,
            ::time::Month::try_from(u8::try_from(month).ok()?).ok()?,
            u8::try_from(day).ok()?,
        )
        .ok()?,
        ::time::Time::from_hms(
            clock_part(*hour)?,
            clock_part(*minute)?,
            clock_part(*second)?,
        )
        .ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use stube_testkit::media::{TiffValue, jpeg_with_exif, tiff};

    use super::*;

    /// IFD0 tags a phone writes.
    fn phone_ifd0(description: &str) -> Vec<(u16, TiffValue)> {
        use stube_testkit::media::tag;
        vec![
            (tag::MAKE, TiffValue::Ascii("Google".into())),
            (tag::MODEL, TiffValue::Ascii("Pixel 8".into())),
            (tag::IMAGE_DESCRIPTION, TiffValue::Ascii(description.into())),
        ]
    }

    /// The Exif sub-IFD of a phone photo taken at 10:15 with an offset.
    fn phone_exif() -> Vec<(u16, TiffValue)> {
        use stube_testkit::media::tag;
        vec![
            (
                tag::DATE_TIME_ORIGINAL,
                TiffValue::Ascii("2026:07:04 10:15:00".into()),
            ),
            (tag::OFFSET_TIME_ORIGINAL, TiffValue::Ascii("+02:00".into())),
            (
                tag::LENS_MODEL,
                TiffValue::Ascii("Pixel 8 back camera".into()),
            ),
            (tag::F_NUMBER, TiffValue::Rational(18, 10)),
            (tag::EXPOSURE_TIME, TiffValue::Rational(1, 120)),
            (tag::ISO, TiffValue::Short(100)),
            (tag::FOCAL_35MM, TiffValue::Short(24)),
            (tag::EXIF_IMAGE_WIDTH, TiffValue::Long(4032)),
            (tag::EXIF_IMAGE_HEIGHT, TiffValue::Long(3024)),
        ]
    }

    /// The GPS sub-IFD of the same photo: Bled, 250 m up.
    fn bled_gps() -> Vec<(u16, TiffValue)> {
        use stube_testkit::media::tag;
        vec![
            (tag::GPS_LATITUDE_REF, TiffValue::Ascii("N".into())),
            (
                tag::GPS_LATITUDE,
                TiffValue::Rationals(vec![(46, 1), (26, 1), (30, 1)]),
            ),
            (tag::GPS_LONGITUDE_REF, TiffValue::Ascii("E".into())),
            (
                tag::GPS_LONGITUDE,
                TiffValue::Rationals(vec![(14, 1), (30, 1), (12, 1)]),
            ),
            (tag::GPS_ALTITUDE_REF, TiffValue::Bytes(vec![0])),
            (tag::GPS_ALTITUDE, TiffValue::Rational(250, 1)),
            (tag::GPS_DATE_STAMP, TiffValue::Ascii("2026:07:04".into())),
            (
                tag::GPS_TIME_STAMP,
                TiffValue::Rationals(vec![(8, 1), (15, 1), (0, 1)]),
            ),
        ]
    }

    #[test]
    fn pixel_jpeg_with_offset() {
        let jpeg = jpeg_with_exif(&tiff(phone_ifd0(""), phone_exif(), bled_gps()));

        let meta = parse(&jpeg).unwrap();

        let taken = meta.taken.unwrap();
        assert_eq!(taken.source, TakenSource::Exif);
        assert_eq!(taken.local.to_string(), "2026-07-04 10:15:00.0");
        assert_eq!(
            taken.offset.map(::time::UtcOffset::whole_minutes),
            Some(120)
        );
        assert_eq!(meta.make.as_deref(), Some("Google"));
        assert_eq!(meta.model.as_deref(), Some("Pixel 8"));
        assert_eq!(meta.f_number, Some(1.8));
        assert_eq!(meta.exposure_s, Some(1.0 / 120.0));
        assert_eq!(meta.iso, Some(100));
        assert_eq!(meta.focal_mm, Some(24.0));
        assert_eq!(meta.width, Some(4032));
        assert_eq!(meta.height, Some(3024));
        let geo = meta.geo.unwrap();
        assert!((geo.latitude - 46.441_666_7).abs() < 1e-6, "{geo:?}");
        assert!((geo.longitude - 14.503_333_3).abs() < 1e-6, "{geo:?}");
        assert_eq!(geo.altitude, Some(250.0));
        assert_eq!(
            meta.gps_stamp.map(|stamp| stamp.to_string()),
            Some("2026-07-04 8:15:00.0".to_owned())
        );
    }

    #[test]
    fn iphone_heic() {
        use stube_testkit::media::tag;
        let mut ifd0 = phone_ifd0("");
        ifd0.push((tag::ORIENTATION, TiffValue::Short(6)));
        ifd0.push((tag::IMAGE_WIDTH, TiffValue::Long(3024)));
        ifd0.push((tag::IMAGE_HEIGHT, TiffValue::Long(4032)));
        let heic = stube_testkit::media::heic_with_exif(&tiff(ifd0, phone_exif(), vec![]));

        let meta = parse(&heic).unwrap();

        assert_eq!(meta.model.as_deref(), Some("Pixel 8"));
        assert_eq!(meta.orientation, Some(6));
        // Orientation 6 is a quarter turn: dimensions are stored as displayed (D4).
        assert_eq!(meta.width, Some(4032));
        assert_eq!(meta.height, Some(3024));
        assert_eq!(
            meta.taken
                .unwrap()
                .offset
                .map(::time::UtcOffset::whole_hours),
            Some(2)
        );
    }

    /// A HEIF photo whose Exif item says the TIFF header is `offset` bytes on, after `before`.
    fn heic(offset: u32, before: &[u8]) -> Vec<u8> {
        let tiff = tiff(phone_ifd0(""), phone_exif(), bled_gps());
        stube_testkit::media::heic_with_exif_item(
            &[&offset.to_be_bytes()[..], before, &tiff].concat(),
        )
    }

    #[test]
    fn heic_camera_data_is_read_with_and_without_the_marker() {
        let with_marker = parse(&heic(6, b"Exif\0\0")).unwrap();
        assert_eq!(with_marker.make.as_deref(), Some("Google"));

        for (offset, before) in [(0, &b""[..]), (4, b"\0\0\0\0")] {
            let meta = parse(&heic(offset, before)).unwrap();

            assert_eq!(meta.taken, with_marker.taken, "{offset}");
            assert_eq!(meta.geo, with_marker.geo, "{offset}");
            assert_eq!(meta.model, with_marker.model, "{offset}");
            assert_eq!(meta.lens, with_marker.lens, "{offset}");
            // The container says how big the picture is; these tags may be from before an edit.
            assert_eq!((meta.width, meta.height), (None, None), "{offset}");
        }
    }

    #[test]
    fn files_of_other_programs_are_read() {
        for sample in [
            &include_bytes!("../../testdata/exif-without-marker.heic")[..],
            include_bytes!("../../testdata/exif-without-marker.avif"),
        ] {
            let meta = parse(sample).unwrap();

            let taken = meta.taken.unwrap();
            assert_eq!(taken.local.to_string(), "2025-07-14 15:16:17.0");
            assert_eq!(
                taken.offset.map(::time::UtcOffset::whole_minutes),
                Some(120)
            );
            assert_eq!(meta.model.as_deref(), Some("Camera 7"));
            assert!((meta.geo.unwrap().latitude - 52.52).abs() < 1e-6);
        }
    }

    #[test]
    fn heic_camera_data_out_of_place_is_none() {
        let length = u32::try_from(tiff(phone_ifd0(""), phone_exif(), bled_gps()).len()).unwrap();
        for offset in [1, length, length + 1, u32::MAX - 3, u32::MAX] {
            assert!(parse(&heic(offset, b"")).is_err(), "{offset}");
        }
        for item in [
            &b""[..],
            b"\0",
            b"\0\0\0\0",
            b"\0\0\0\0II*\0",
            b"\0\0\0\0no camera data",
        ] {
            let file = stube_testkit::media::heic_with_exif_item(item);
            assert!(parse(&file).is_err(), "{item:?}");
        }
        let mut none = heic(0, b"");
        let kind = none.windows(4).position(|four| four == b"Exif").unwrap();
        none[kind..kind + 4].copy_from_slice(b"mime");
        assert!(parse(&none).is_err());
        // Cut off before the camera data, as the first bytes of a large file are.
        let whole = heic(0, b"");
        assert!(parse(&whole[..whole.len() - 1]).is_err());
    }

    #[test]
    fn nikon_nef() {
        use stube_testkit::media::tag;
        let nef = tiff(
            vec![
                (tag::MAKE, TiffValue::Ascii("NIKON CORPORATION".into())),
                (tag::MODEL, TiffValue::Ascii("NIKON Z 6".into())),
            ],
            vec![(
                tag::DATE_TIME_ORIGINAL,
                TiffValue::Ascii("2019:05:01 08:00:00".into()),
            )],
            vec![
                (tag::GPS_LATITUDE_REF, TiffValue::Ascii("S".into())),
                (
                    tag::GPS_LATITUDE,
                    TiffValue::Rationals(vec![(33, 1), (51, 1), (36, 1)]),
                ),
                (tag::GPS_LONGITUDE_REF, TiffValue::Ascii("E".into())),
                (
                    tag::GPS_LONGITUDE,
                    TiffValue::Rationals(vec![(151, 1), (12, 1), (36, 1)]),
                ),
            ],
        );

        let meta = parse(&nef).unwrap();

        assert_eq!(meta.make.as_deref(), Some("NIKON CORPORATION"));
        assert_eq!(meta.model.as_deref(), Some("NIKON Z 6"));
        assert_eq!(meta.taken.unwrap().local.date().to_string(), "2019-05-01");
        let geo = meta.geo.unwrap();
        assert!(geo.latitude < 0.0, "{geo:?}");
        assert!(geo.longitude > 0.0, "{geo:?}");
    }

    #[test]
    fn image_without_exif_is_no_exif() {
        assert_eq!(parse(&jpeg_with_exif(&[])).unwrap_err(), ParseError::NoExif);
        assert!(parse(b"not an image").is_err());
    }

    /// An Apple `MakerNote`: header, byte order, then two IFD entries; the second is the
    /// `ContentIdentifier`, whose value is addressed from the start of the note.
    fn apple_note(big_endian: bool, identifier: &[u8]) -> Vec<u8> {
        let u16b = |value: u16| {
            if big_endian {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        };
        let u32b = |value: u32| {
            if big_endian {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        };
        let mut note = b"Apple iOS\0\0\x01".to_vec();
        note.extend_from_slice(if big_endian { b"MM" } else { b"II" });
        note.extend_from_slice(&u16b(2));
        note.extend_from_slice(&u16b(0x0001));
        note.extend_from_slice(&u16b(9));
        note.extend_from_slice(&u32b(1));
        note.extend_from_slice(&u32b(0));
        note.extend_from_slice(&u16b(0x0011));
        note.extend_from_slice(&u16b(2));
        note.extend_from_slice(&u32b(u32::try_from(identifier.len() + 1).unwrap()));
        note.extend_from_slice(&u32b(u32::try_from(note.len() + 8).unwrap()));
        note.extend_from_slice(&u32b(0));
        note.extend_from_slice(identifier);
        note.push(0);
        note
    }

    fn jpeg_with_note(note: Vec<u8>) -> Vec<u8> {
        use stube_testkit::media::tag;
        jpeg_with_exif(&tiff(
            vec![(tag::MAKE, TiffValue::Ascii("Apple".into()))],
            vec![(tag::MAKER_NOTE, TiffValue::Undefined(note))],
            vec![],
        ))
    }

    const IDENTIFIER: &str = "6B5A1F3C-2D4E-4A7B-9C8D-0E1F2A3B4C5D";

    #[test]
    fn apple_maker_note_content_identifier() {
        for big_endian in [true, false] {
            let jpeg = jpeg_with_note(apple_note(big_endian, IDENTIFIER.as_bytes()));
            assert_eq!(
                parse(&jpeg).unwrap().content_identifier.as_deref(),
                Some(IDENTIFIER),
                "big endian: {big_endian}"
            );
        }
    }

    #[test]
    fn malformed_maker_note_has_no_identifier() {
        let good = apple_note(true, IDENTIFIER.as_bytes());
        let mut wrong_header = good.clone();
        wrong_header[0] = b'B';
        let mut offset_past_end = good.clone();
        offset_past_end[36..40].copy_from_slice(&0xffff_u32.to_be_bytes());
        let mut entry_count_past_end = good.clone();
        entry_count_past_end[14..16].copy_from_slice(&500_u16.to_be_bytes());
        for note in [
            good[..30].to_vec(),
            good[..good.len() - 10].to_vec(),
            wrong_header,
            offset_past_end,
            entry_count_past_end,
            apple_note(true, &[b'a'; 65]),
            apple_note(true, b"has space"),
            apple_note(true, b"tab\there"),
            apple_note(true, "caf\u{e9}".as_bytes()),
            apple_note(true, b""),
        ] {
            let jpeg = jpeg_with_note(note.clone());
            assert_eq!(parse(&jpeg).unwrap().content_identifier, None, "{note:?}");
        }
    }

    #[test]
    fn header_limit_is_four_mib() {
        assert_eq!(crate::meta::HEADER_BYTES, 4 * 1024 * 1024);
    }
}
