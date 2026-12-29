//! XMP sidecars for Stube Photos: reading the fields Photos stores (design D4) and
//! writing the Stube sidecar (design D5).
//!
//! The crate is pure: it takes bytes and returns values, with no I/O beyond its
//! arguments, so Files or a future importer can reuse it.
//!
//! Limits (design D4): a packet is read up to [`MAX_PACKET_BYTES`], nested containers
//! stop at [`MAX_DEPTH`] levels, and every string is NFC-normalised, stripped of control
//! characters and capped at [`MAX_STRING_BYTES`]. Anything larger is truncated, never an
//! error; a DTD is refused, because XMP never needs one and entity expansion is an attack.

pub mod parse;
pub mod write;

use time::{PrimitiveDateTime, UtcOffset};

pub use parse::{ParseError, embedded, parse};
pub use write::render;

/// The most bytes of an XMP packet that are read (design D4).
pub const MAX_PACKET_BYTES: usize = 1 << 20;

/// The deepest nesting of XMP containers that is read (design D4).
pub const MAX_DEPTH: usize = 8;

/// The most bytes of one string that are kept (design D4).
pub const MAX_STRING_BYTES: usize = 2 * 1024;

/// The XMP fields Photos reads and writes (design D4, D5).
///
/// Every field is optional: a sidecar holds only what its writer chose to write. The
/// value of `rating` is the original's `xmp:Rating`, never a per-account favourite.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Metadata {
    /// `dc:description`, the caption.
    pub description: Option<String>,
    /// `exif:DateTimeOriginal`, the first capture-time candidate of a sidecar (D4).
    pub date_time_original: Option<Timestamp>,
    /// `photoshop:DateCreated`, the second capture-time candidate.
    pub photoshop_date_created: Option<Timestamp>,
    /// `xmp:CreateDate`, the third capture-time candidate.
    pub create_date: Option<Timestamp>,
    /// `exif:GPSLatitude`/`GPSLongitude`/`GPSAltitude`, the location.
    pub location: Option<Location>,
    /// `xmp:Rating`, 0 to 5.
    pub rating: Option<u8>,
    /// Named `mwg-rs:Regions` of type `Face` (D4).
    pub regions: Vec<Region>,
    /// `dc:subject`: the album titles of the exporter's copy, never of the shared
    /// sidecar (D5).
    pub subjects: Vec<String>,
    /// `xmpMM:DocumentID`: the asset's global id.
    pub document_id: Option<String>,
    /// `stube:revision`: the asset revision the sidecar was written for.
    pub revision: Option<i64>,
    /// `stube:supplement`: the sidecar came from an imported library and only fills gaps,
    /// so whatever the original states itself ranks before it.
    pub supplement: bool,
}

impl Metadata {
    /// The capture time a sidecar states, in the precedence D4 gives its fields:
    /// `exif:DateTimeOriginal`, then `photoshop:DateCreated`, then `xmp:CreateDate`.
    #[must_use]
    pub fn capture_time(&self) -> Option<Timestamp> {
        self.date_time_original
            .or(self.photoshop_date_created)
            .or(self.create_date)
    }
}

/// A wall-clock capture time and, when its source carried one, its UTC offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    /// The wall clock.
    pub local: PrimitiveDateTime,
    /// The offset from UTC; `None` when the source did not state one.
    pub offset: Option<UtcOffset>,
}

impl Timestamp {
    /// The instant the timestamp names; a timestamp without an offset is read as UTC
    /// (design D4).
    #[must_use]
    pub fn instant(&self) -> time::OffsetDateTime {
        time::OffsetDateTime::new_in_offset(
            self.local.date(),
            self.local.time(),
            self.offset.unwrap_or(UtcOffset::UTC),
        )
    }
}

/// A location from XMP: degrees north and east, and the altitude in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Location {
    /// Latitude in degrees north; negative for south.
    pub latitude: f64,
    /// Longitude in degrees east; negative for west.
    pub longitude: f64,
    /// Altitude in metres above sea level when `stArea:GPSAltitudeRef` says so.
    pub altitude: Option<f64>,
}

/// One named region of a sidecar, in the normalised centre-based form of MWG's `stArea`.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The person's name, when the region is named.
    pub name: Option<String>,
    /// The region's box, normalised to the image's size.
    pub area: Area,
}

/// A box as MWG's `stArea` states it: the centre and the size, both as fractions of the
/// image's width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// The centre's x, 0 at the left edge and 1 at the right.
    pub x: f64,
    /// The centre's y, 0 at the top edge and 1 at the bottom.
    pub y: f64,
    /// The width as a fraction of the image's width.
    pub width: f64,
    /// The height as a fraction of the image's height.
    pub height: f64,
}

/// The namespaces the crate reads and writes.
pub(crate) mod ns {
    /// Dublin Core, the description and subject.
    pub(crate) const DC: &str = "http://purl.org/dc/elements/1.1/";
    /// The EXIF schema, capture time, GPS and altitude.
    pub(crate) const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
    /// The XMP core schema, rating and create date.
    pub(crate) const XMP: &str = "http://ns.adobe.com/xap/1.0/";
    /// The Photoshop schema, Lightroom's date created.
    pub(crate) const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
    /// The Metadata Working Group's regions schema.
    pub(crate) const MWG_RS: &str = "http://www.metadataworkinggroup.com/schemas/regions/";
    /// The sType Area schema of a region.
    pub(crate) const ST_AREA: &str = "http://ns.adobe.com/xmp/sType/Area#";
    /// The XMP media management schema, the document id.
    pub(crate) const XMP_MM: &str = "http://ns.adobe.com/xap/1.0/mm/";
    /// The RDF syntax the packet is serialized in.
    pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    /// Stube's own schema, the revision and the supplement mark.
    pub(crate) const STUBE: &str = "https://stube.dev/ns/1.0/";
    /// The `xml` namespace attributes such as `xml:lang` come from.
    pub(crate) const XML: &str = "http://www.w3.org/XML/1998/namespace";
}

/// `value` with control characters removed, NFC-normalised and capped at
/// [`MAX_STRING_BYTES`] on a character boundary, as design D4 requires.
pub(crate) fn clean(value: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;

    let filtered: String = value.chars().filter(|c| !c.is_control()).collect();
    let normalised: String = filtered.trim().nfc().collect();
    if normalised.len() <= MAX_STRING_BYTES {
        return normalised;
    }
    let mut end = MAX_STRING_BYTES;
    while !normalised.is_char_boundary(end) {
        end -= 1;
    }
    normalised[..end].trim_end().to_owned()
}
