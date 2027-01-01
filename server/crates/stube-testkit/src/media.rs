//! Media fixtures for the parsers a module tests: a TIFF/EXIF blob and the JPEG, HEIF and
//! ISO BMFF containers a camera wraps it in. The bytes are minimal but valid, so a parser
//! sees the structure and the tags it looks for.

/// One TIFF attribute value, as EXIF's field types express it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TiffValue {
    /// ASCII, the type EXIF uses for text and timestamps.
    Ascii(String),
    /// An unsigned short.
    Short(u16),
    /// An unsigned long.
    Long(u32),
    /// One unsigned rational, numerator over denominator.
    Rational(u32, u32),
    /// Several unsigned rationals, as a coordinate is.
    Rationals(Vec<(u32, u32)>),
    /// Raw bytes.
    Bytes(Vec<u8>),
    /// An `UNDEFINED` field, the type `MakerNote`s use.
    Undefined(Vec<u8>),
    /// A sub-IFD, written after this IFD's own data.
    Sub(Vec<(u16, TiffValue)>),
}

/// The tag codes the fixtures use, from EXIF 2.32.
pub mod tag {
    /// `Make`.
    pub const MAKE: u16 = 0x010f;
    /// `Model`.
    pub const MODEL: u16 = 0x0110;
    /// `Orientation`.
    pub const ORIENTATION: u16 = 0x0112;
    /// `ImageWidth`.
    pub const IMAGE_WIDTH: u16 = 0x0100;
    /// `ImageHeight`.
    pub const IMAGE_HEIGHT: u16 = 0x0101;
    /// `ImageDescription`.
    pub const IMAGE_DESCRIPTION: u16 = 0x010e;
    /// `DateTimeOriginal`.
    pub const DATE_TIME_ORIGINAL: u16 = 0x9003;
    /// `CreateDate`.
    pub const CREATE_DATE: u16 = 0x9004;
    /// `OffsetTimeOriginal`.
    pub const OFFSET_TIME_ORIGINAL: u16 = 0x9011;
    /// `LensModel`.
    pub const LENS_MODEL: u16 = 0xa434;
    /// `FNumber`.
    pub const F_NUMBER: u16 = 0x829d;
    /// `ExposureTime`.
    pub const EXPOSURE_TIME: u16 = 0x829a;
    /// `ISOSpeedRatings`.
    pub const ISO: u16 = 0x8827;
    /// `FocalLengthIn35mmFilm`.
    pub const FOCAL_35MM: u16 = 0xa405;
    /// `ExifImageWidth`.
    pub const EXIF_IMAGE_WIDTH: u16 = 0xa002;
    /// `ExifImageHeight`.
    pub const EXIF_IMAGE_HEIGHT: u16 = 0xa003;
    /// `GPSLatitudeRef`.
    pub const GPS_LATITUDE_REF: u16 = 0x0001;
    /// `GPSLatitude`.
    pub const GPS_LATITUDE: u16 = 0x0002;
    /// `GPSLongitudeRef`.
    pub const GPS_LONGITUDE_REF: u16 = 0x0003;
    /// `GPSLongitude`.
    pub const GPS_LONGITUDE: u16 = 0x0004;
    /// `GPSAltitudeRef`.
    pub const GPS_ALTITUDE_REF: u16 = 0x0005;
    /// `GPSAltitude`.
    pub const GPS_ALTITUDE: u16 = 0x0006;
    /// `GPSDateStamp`.
    pub const GPS_DATE_STAMP: u16 = 0x001d;
    /// `GPSTimeStamp`.
    pub const GPS_TIME_STAMP: u16 = 0x0007;
    /// `MakerNote`.
    pub const MAKER_NOTE: u16 = 0x927c;
    /// The Exif sub-IFD offset.
    pub const EXIF_IFD: u16 = 0x8769;
    /// The GPS sub-IFD offset.
    pub const GPS_IFD: u16 = 0x8825;
}

/// A little-endian TIFF blob with IFD0, an Exif sub-IFD and a GPS sub-IFD.
#[must_use]
pub fn tiff(
    ifd0: Vec<(u16, TiffValue)>,
    exif: Vec<(u16, TiffValue)>,
    gps: Vec<(u16, TiffValue)>,
) -> Vec<u8> {
    let mut ifd0 = ifd0;
    if !exif.is_empty() {
        ifd0.push((tag::EXIF_IFD, TiffValue::Sub(exif)));
    }
    if !gps.is_empty() {
        ifd0.push((tag::GPS_IFD, TiffValue::Sub(gps)));
    }
    let mut blob = Vec::from(*b"II");
    blob.extend_from_slice(&42_u16.to_le_bytes());
    blob.extend_from_slice(&8_u32.to_le_bytes());
    write_ifd(&mut blob, ifd0);
    blob
}

/// Writes one IFD and its sub-IFDs at the end of `blob`; returns the IFD's offset.
fn write_ifd(blob: &mut Vec<u8>, mut entries: Vec<(u16, TiffValue)>) -> u32 {
    entries.sort_by_key(|(tag, _)| *tag);
    let start = u32::try_from(blob.len()).unwrap_or(0);
    let count = u16::try_from(entries.len()).unwrap_or(0);
    blob.extend_from_slice(&count.to_le_bytes());
    let data_base = blob.len() + entries.len() * 12 + 4;
    let mut data: Vec<u8> = Vec::new();
    let mut sub_ifds: Vec<(usize, Vec<(u16, TiffValue)>)> = Vec::new();
    for (tag, value) in entries {
        blob.extend_from_slice(&tag.to_le_bytes());
        let value_at = blob.len();
        match value {
            TiffValue::Short(value) => {
                field_type(blob, 3, 1);
                blob.extend_from_slice(&value.to_le_bytes());
                blob.extend_from_slice(&[0, 0]);
            }
            TiffValue::Long(value) => {
                field_type(blob, 4, 1);
                blob.extend_from_slice(&value.to_le_bytes());
            }
            TiffValue::Rational(numerator, denominator) => {
                field_type(blob, 5, 1);
                let offset = data_base + data.len();
                blob.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
                data.extend_from_slice(&numerator.to_le_bytes());
                data.extend_from_slice(&denominator.to_le_bytes());
            }
            TiffValue::Rationals(values) => {
                let count = u32::try_from(values.len()).unwrap_or(0);
                field_type(blob, 5, count);
                let offset = data_base + data.len();
                blob.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
                for (numerator, denominator) in values {
                    data.extend_from_slice(&numerator.to_le_bytes());
                    data.extend_from_slice(&denominator.to_le_bytes());
                }
            }
            TiffValue::Ascii(text) => {
                let mut bytes = text.into_bytes();
                bytes.push(0);
                let count = u32::try_from(bytes.len()).unwrap_or(0);
                field_type(blob, 2, count);
                if bytes.len() <= 4 {
                    bytes.resize(4, 0);
                    blob.extend_from_slice(&bytes);
                } else {
                    let offset = data_base + data.len();
                    blob.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
                    data.extend_from_slice(&bytes);
                }
            }
            TiffValue::Bytes(bytes) => {
                let count = u32::try_from(bytes.len()).unwrap_or(0);
                field_type(blob, 1, count);
                if bytes.len() <= 4 {
                    let mut padded = bytes;
                    padded.resize(4, 0);
                    blob.extend_from_slice(&padded);
                } else {
                    let offset = data_base + data.len();
                    blob.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
                    data.extend_from_slice(&bytes);
                }
            }
            TiffValue::Undefined(bytes) => {
                let count = u32::try_from(bytes.len()).unwrap_or(0);
                field_type(blob, 7, count);
                if bytes.len() <= 4 {
                    let mut padded = bytes;
                    padded.resize(4, 0);
                    blob.extend_from_slice(&padded);
                } else {
                    let offset = data_base + data.len();
                    blob.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
                    data.extend_from_slice(&bytes);
                }
            }
            TiffValue::Sub(entries) => {
                field_type(blob, 4, 1);
                blob.extend_from_slice(&0_u32.to_le_bytes());
                sub_ifds.push((value_at + 6, entries));
            }
        }
    }
    blob.extend_from_slice(&0_u32.to_le_bytes());
    blob.extend_from_slice(&data);
    for (position, entries) in sub_ifds {
        let offset = write_ifd(blob, entries);
        blob[position..position + 4].copy_from_slice(&offset.to_le_bytes());
    }
    start
}

/// The type and count of one IFD entry.
fn field_type(blob: &mut Vec<u8>, field: u16, count: u32) {
    blob.extend_from_slice(&field.to_le_bytes());
    blob.extend_from_slice(&count.to_le_bytes());
}

/// A JPEG whose only segment before its end is the Exif `APP1` carrying `tiff`.
#[must_use]
pub fn jpeg_with_exif(tiff: &[u8]) -> Vec<u8> {
    let mut payload = Vec::from(*b"Exif\0\0");
    payload.extend_from_slice(tiff);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    let length = u16::try_from(payload.len() + 2).unwrap_or(u16::MAX);
    jpeg.extend_from_slice(&length.to_be_bytes());
    jpeg.extend_from_slice(&payload);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    jpeg
}

/// A HEIF file whose Exif item carries `tiff`.
#[must_use]
pub fn heic_with_exif(tiff: &[u8]) -> Vec<u8> {
    heic_with_exif_item(&[&[0, 0, 0, 6], &b"Exif\0\0"[..], tiff].concat())
}

/// A HEIF file whose Exif item is `payload` as it stands: four bytes that say how far after
/// them the TIFF header is, then the data.
#[must_use]
pub fn heic_with_exif_item(payload: &[u8]) -> Vec<u8> {
    heic_with_exif_item_amid(payload, 0, 0)
}

/// [`heic_with_exif_item`] with `before` and `after` bytes of picture around the Exif item.
#[must_use]
pub fn heic_with_exif_item_amid(payload: &[u8], before: usize, after: usize) -> Vec<u8> {
    let mut infe = Vec::from([2_u8, 0, 0, 0]);
    infe.extend_from_slice(&1_u16.to_be_bytes());
    infe.extend_from_slice(&0_u16.to_be_bytes());
    infe.extend_from_slice(b"Exif");
    infe.push(0);
    let infe = bbox(*b"infe", &infe);

    let mut iinf = Vec::from([0_u8, 0, 0, 0]);
    iinf.extend_from_slice(&1_u16.to_be_bytes());
    iinf.extend_from_slice(&infe);
    let iinf = bbox(*b"iinf", &iinf);

    let mut ftyp = Vec::from(*b"heic");
    ftyp.extend_from_slice(&0_u32.to_be_bytes());
    ftyp.extend_from_slice(b"heic");
    let ftyp = bbox(*b"ftyp", &ftyp);

    // The location entry holds the absolute offset of the Exif payload, which depends on
    // the size of the boxes before `mdat`; build it once with a placeholder.
    let mut iloc = iloc_box(1, 0, 0);
    let meta_len = 8 + 4 + iinf.len() + iloc.len();
    let payload_offset = ftyp.len() + meta_len + 8 + before;
    iloc = iloc_box(1, payload_offset, payload.len());

    let mut meta = Vec::from([0_u8, 0, 0, 0]);
    meta.extend_from_slice(&iinf);
    meta.extend_from_slice(&iloc);

    let mut file = ftyp;
    file.extend_from_slice(&bbox(*b"meta", &meta));
    let picture = [&vec![0; before], payload, &vec![0; after]].concat();
    file.extend_from_slice(&bbox(*b"mdat", &picture));
    file
}

/// An `iloc` box with one item, located at `offset` with `length` bytes.
fn iloc_box(item: u16, offset: usize, length: usize) -> Vec<u8> {
    let mut body = Vec::from([0_u8, 0, 0, 0, 0x44, 0x00]);
    body.extend_from_slice(&1_u16.to_be_bytes());
    body.extend_from_slice(&item.to_be_bytes());
    body.extend_from_slice(&0_u16.to_be_bytes());
    body.extend_from_slice(&1_u16.to_be_bytes());
    body.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_be_bytes());
    body.extend_from_slice(&u32::try_from(length).unwrap_or(0).to_be_bytes());
    bbox(*b"iloc", &body)
}

/// An ISO BMFF box: its size, its type and its body.
fn bbox(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut boxed = Vec::with_capacity(body.len() + 8);
    boxed.extend_from_slice(&u32::try_from(body.len() + 8).unwrap_or(0).to_be_bytes());
    boxed.extend_from_slice(&kind);
    boxed.extend_from_slice(body);
    boxed
}

/// An ISO BMFF movie: `ftyp`, a filler `mdat` and a `moov` with `mvhd` and, when asked,
/// a `udta/©xyz` location.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Movie<'a> {
    /// The `ftyp` major brand: `isom` for MP4, `qt  ` for `QuickTime` movies.
    pub brand: &'a str,
    /// The creation time in seconds since 1904-01-01, as `mvhd` stores it.
    pub creation: u32,
    /// The duration in `timescale` units.
    pub duration: u32,
    /// The time scale.
    pub timescale: u32,
    /// An ISO 6709 location for `udta/©xyz`.
    pub location: Option<&'a str>,
    /// The `com.apple.quicktime.content.identifier` value of `moov/meta`.
    pub content_identifier: Option<&'a str>,
    /// The bytes of filler `mdat`, which stands where video data would be.
    pub filler: usize,
    /// Whether `moov` follows the filler, as cameras write it.
    pub moov_at_end: bool,
}

impl Default for Movie<'_> {
    fn default() -> Self {
        Self {
            brand: "isom",
            creation: 0,
            duration: 0,
            timescale: 1000,
            location: None,
            content_identifier: None,
            filler: 0,
            moov_at_end: true,
        }
    }
}

/// The `QuickTime` `meta` box that keys one value as the content identifier.
fn quicktime_meta(identifier: &str) -> Vec<u8> {
    let mut hdlr = vec![0_u8; 8];
    hdlr.extend_from_slice(b"mdta");
    hdlr.extend_from_slice(&[0_u8; 13]);
    let name = b"com.apple.quicktime.content.identifier";
    let mut keys = vec![0_u8; 4];
    keys.extend_from_slice(&1_u32.to_be_bytes());
    keys.extend_from_slice(&u32::try_from(8 + name.len()).unwrap_or(0).to_be_bytes());
    keys.extend_from_slice(b"mdta");
    keys.extend_from_slice(name);
    let mut data = 1_u32.to_be_bytes().to_vec();
    data.extend_from_slice(&[0_u8; 4]);
    data.extend_from_slice(identifier.as_bytes());
    let item = bbox(1_u32.to_be_bytes(), &bbox(*b"data", &data));
    let mut meta = bbox(*b"hdlr", &hdlr);
    meta.extend_from_slice(&bbox(*b"keys", &keys));
    meta.extend_from_slice(&bbox(*b"ilst", &item));
    bbox(*b"meta", &meta)
}

/// The movie as bytes.
#[must_use]
pub fn movie(spec: &Movie<'_>) -> Vec<u8> {
    let mut brand = spec.brand.as_bytes().to_vec();
    brand.resize(4, b' ');
    let mut ftyp = brand.clone();
    ftyp.extend_from_slice(&0_u32.to_be_bytes());
    ftyp.extend_from_slice(&brand);
    let ftyp = bbox(*b"ftyp", &ftyp);

    let mdat = bbox(*b"mdat", &vec![0_u8; spec.filler]);

    let mut mvhd = Vec::from([0_u8, 0, 0, 0]);
    mvhd.extend_from_slice(&spec.creation.to_be_bytes());
    mvhd.extend_from_slice(&spec.creation.to_be_bytes());
    mvhd.extend_from_slice(&spec.timescale.to_be_bytes());
    mvhd.extend_from_slice(&spec.duration.to_be_bytes());
    mvhd.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    mvhd.extend_from_slice(&0x0100_u16.to_be_bytes());
    mvhd.extend_from_slice(&0_u16.to_be_bytes());
    mvhd.extend_from_slice(&[0_u8; 8]);
    mvhd.extend_from_slice(&[0_u8; 36]);
    mvhd.extend_from_slice(&[0_u8; 24]);
    mvhd.extend_from_slice(&2_u32.to_be_bytes());
    let mvhd = bbox(*b"mvhd", &mvhd);

    let mut moov_body = mvhd;
    if let Some(location) = spec.location {
        let mut xyz = vec![0_u8; 4];
        xyz.extend_from_slice(location.as_bytes());
        moov_body.extend_from_slice(&bbox(*b"udta", &bbox([0xa9, b'x', b'y', b'z'], &xyz)));
    }
    if let Some(identifier) = spec.content_identifier {
        moov_body.extend_from_slice(&quicktime_meta(identifier));
    }
    let moov = bbox(*b"moov", &moov_body);

    let mut file = ftyp;
    if spec.moov_at_end {
        file.extend_from_slice(&mdat);
        file.extend_from_slice(&moov);
    } else {
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiff_lays_out_one_ifd_per_directory() {
        let blob = tiff(
            vec![(tag::MAKE, TiffValue::Ascii("Google".into()))],
            vec![(
                tag::DATE_TIME_ORIGINAL,
                TiffValue::Ascii("2026:07:04 10:15:00".into()),
            )],
            vec![
                (tag::GPS_LATITUDE_REF, TiffValue::Ascii("N".into())),
                (
                    tag::GPS_LATITUDE,
                    TiffValue::Rationals(vec![(46, 1), (26, 1), (30, 1)]),
                ),
            ],
        );

        assert_eq!(&blob[..8], b"II*\0\x08\0\0\0");
        // IFD0: the Exif and GPS sub-IFD pointers are the only entries, sorted.
        assert_eq!(u16::from_le_bytes([blob[8], blob[9]]), 3);
    }

    #[test]
    fn heif_payload_offset_points_at_the_exif_item() {
        let tiff = tiff(vec![], vec![], vec![]);
        let blob = heic_with_exif(&tiff);

        assert_eq!(&blob[4..8], b"ftyp");
        assert_eq!(&blob[24..28], b"meta");
        // The Exif payload is the four-byte TIFF offset followed by the TIFF blob.
        let mut marked = vec![0_u8, 0, 0, 6];
        marked.extend_from_slice(b"Exif\0\0");
        marked.extend_from_slice(&tiff);
        let at = blob
            .windows(marked.len())
            .position(|window| window == marked)
            .unwrap();
        let mdat = blob
            .windows(4)
            .position(|window| window == b"mdat")
            .unwrap();
        assert_eq!(at, mdat + 4);
    }
}
