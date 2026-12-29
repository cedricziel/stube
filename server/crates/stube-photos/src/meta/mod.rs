//! Metadata parsers and the capture-time precedence of design D4.

pub mod exif;
pub mod precedence;
pub mod time;
pub mod video;

use ::time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};

/// The most bytes of an original a metadata parser reads (design D4): the format's
/// headers live at the start, and an MP4's `moov` may sit at the end, which
/// [`video::parse`] reaches by seeking instead of reading the file.
pub const HEADER_BYTES: usize = 4 * 1024 * 1024;

/// A location in degrees and metres above sea level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geo {
    /// Latitude in degrees north.
    pub latitude: f64,
    /// Longitude in degrees east.
    pub longitude: f64,
    /// Altitude in metres above sea level, when the source said which way.
    pub altitude: Option<f64>,
}

impl Geo {
    /// The location, or `None` for the `(0, 0)` and out-of-range values design D4
    /// discards.
    #[must_use]
    pub fn checked(latitude: f64, longitude: f64, altitude: Option<f64>) -> Option<Self> {
        if latitude == 0.0 && longitude == 0.0 {
            return None;
        }
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            return None;
        }
        Some(Self {
            latitude,
            longitude,
            altitude,
        })
    }
}

/// A capture time as the API writes it. The hour always has two digits: clients read the text as
/// a date, and `7:52` is none to a browser.
pub(crate) fn wall_clock_text(at: PrimitiveDateTime) -> String {
    let time = at.time().to_string();
    let width = time.len() + usize::from(at.hour() < 10);
    format!("{} {time:0>width$}", at.date())
}

/// Where the chosen capture time came from (design D4), stored as `taken_source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TakenSource {
    /// The member's override.
    Override,
    /// An XMP sidecar file.
    Sidecar,
    /// XMP embedded in the original.
    EmbeddedXmp,
    /// EXIF of the original.
    Exif,
    /// The video container.
    Container,
    /// A pattern in the file name.
    FileName,
    /// The file's modification time.
    FileTime,
}

impl TakenSource {
    /// The name stored in `assets.taken_source`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Override => "override",
            Self::Sidecar => "sidecar",
            Self::EmbeddedXmp => "embedded-xmp",
            Self::Exif => "exif",
            Self::Container => "container",
            Self::FileName => "file-name",
            Self::FileTime => "file-time",
        }
    }
}

/// The capture time Photos stores: the wall clock Always, and the offset when a source
/// stated one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// The wall clock, stored as `taken_local`.
    pub local: PrimitiveDateTime,
    /// The offset from UTC, stored as `tz_offset_min`; `None` means unknown.
    pub offset: Option<UtcOffset>,
    /// Which candidate won, stored as `taken_source`.
    pub source: TakenSource,
}

impl Taken {
    /// A capture time.
    #[must_use]
    pub const fn new(
        local: PrimitiveDateTime,
        offset: Option<UtcOffset>,
        source: TakenSource,
    ) -> Self {
        Self {
            local,
            offset,
            source,
        }
    }

    /// The instant, stored as `taken_at`: with an unknown offset the wall clock is read
    /// as UTC (design D4).
    #[must_use]
    pub fn instant(&self) -> OffsetDateTime {
        OffsetDateTime::new_in_offset(
            self.local.date(),
            self.local.time(),
            self.offset.unwrap_or(UtcOffset::UTC),
        )
    }

    /// Whether the offset is known, stored as `tz_known`.
    #[must_use]
    pub const fn tz_known(&self) -> bool {
        self.offset.is_some()
    }
}

/// A chrono wall clock as the `time` crate states it.
pub(crate) fn wall_clock(value: chrono::NaiveDateTime) -> Option<PrimitiveDateTime> {
    let utc = value.and_utc();
    let instant = OffsetDateTime::from_unix_timestamp(utc.timestamp())
        .ok()?
        .replace_nanosecond(utc.timestamp_subsec_nanos())
        .ok()?;
    Some(PrimitiveDateTime::new(instant.date(), instant.time()))
}

/// A parser's datetime as the capture time Photos stores, tagged with its source.
pub(crate) fn taken_from(value: nom_exif::ExifDateTime, source: TakenSource) -> Option<Taken> {
    Some(match value.aware() {
        Some(aware) => Taken::new(
            wall_clock(aware.naive_local())?,
            UtcOffset::from_whole_seconds(aware.offset().local_minus_utc()).ok(),
            source,
        ),
        None => Taken::new(wall_clock(value.into_naive())?, None, source),
    })
}

/// The location an EXIF or `QuickTime` GPS block states.
pub(crate) fn geo_from_gps(gps: &nom_exif::GPSInfo) -> Option<Geo> {
    let latitude = signed(
        degrees(gps.latitude),
        matches!(gps.latitude_ref, nom_exif::LatRef::South),
    );
    let longitude = signed(
        degrees(gps.longitude),
        matches!(gps.longitude_ref, nom_exif::LonRef::West),
    );
    Geo::checked(latitude, longitude, gps.altitude.meters())
}

/// Degrees, minutes and seconds as one number of degrees.
fn degrees(value: nom_exif::LatLng) -> f64 {
    value.degrees.to_f64().unwrap_or(0.0)
        + value.minutes.to_f64().unwrap_or(0.0) / 60.0
        + value.seconds.to_f64().unwrap_or(0.0) / 3600.0
}

/// `value` with the hemisphere's sign.
fn signed(value: f64, negative: bool) -> f64 {
    if negative { -value } else { value }
}

/// A Live Photo content identifier: 1 to 64 bytes of printable ASCII without whitespace.
pub(crate) fn identifier(raw: &[u8]) -> Option<String> {
    let valid = (1..=64).contains(&raw.len()) && raw.iter().all(u8::is_ascii_graphic);
    valid.then(|| String::from_utf8_lossy(raw).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_early_hour_is_as_wide_as_a_late_one() {
        use ::time::macros::datetime;
        for (at, text) in [
            (
                datetime!(2026-12-29 7:52:02.162782),
                "2026-12-29 07:52:02.162782",
            ),
            (datetime!(2026-12-29 0:00:00), "2026-12-29 00:00:00.0"),
            (datetime!(2026-12-24 10:49:13.5), "2026-12-24 10:49:13.5"),
        ] {
            assert_eq!(wall_clock_text(at), text);
        }
    }

    #[test]
    fn zero_and_out_of_range_coordinates_are_discarded() {
        assert_eq!(Geo::checked(0.0, 0.0, None), None);
        assert_eq!(Geo::checked(95.0, 10.0, None), None);
        assert_eq!(Geo::checked(10.0, -181.0, None), None);
        assert!(Geo::checked(46.4417, 14.5033, Some(250.0)).is_some());
    }
}
