//! The capture-time candidates of design D4 and the time-zone rule that fills in an
//! offset EXIF did not state.

use ::time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};

use crate::meta::{Taken, TakenSource, exif::ExifMeta};

/// The most a GPS-derived offset may differ from UTC and still be believed.
const MAX_GPS_OFFSET: i64 = 14 * 60;

/// The capture time EXIF states: `DateTimeOriginal` with its offset, then
/// `CreateDate`/`DateTimeDigitized` (design D4's candidates 4 and 5).
#[must_use]
pub fn from_exif(meta: &ExifMeta) -> Option<Taken> {
    meta.taken.or(meta.created)
}

/// The offset between an instant GPS stated in UTC and the same moment's wall clock,
/// rounded to 15 minutes; `None` beyond 14 hours, where a wrong stamp is likelier than a
/// real time zone (design D4).
#[must_use]
pub fn offset_from_gps_time(
    gps_utc: PrimitiveDateTime,
    local: PrimitiveDateTime,
) -> Option<UtcOffset> {
    let minutes = (local - gps_utc).whole_minutes();
    if !(-MAX_GPS_OFFSET..=MAX_GPS_OFFSET).contains(&minutes) {
        return None;
    }
    let rounded = round_to(minutes, 15) * 60;
    UtcOffset::from_whole_seconds(i32::try_from(rounded).ok()?).ok()
}

/// `value` rounded to the nearest multiple of `unit`, halves away from zero.
fn round_to(value: i64, unit: i64) -> i64 {
    if value < 0 {
        -((-value + unit / 2) / unit) * unit
    } else {
        ((value + unit / 2) / unit) * unit
    }
}

/// The capture time a file name states (design D4's candidate 7): `IMG_`/`VID_`/`PXL_`
/// camera names, Android screenshots and `YYYY-MM-DD HH.MM.SS` exports.
#[must_use]
pub fn from_file_name(name: &str) -> Option<PrimitiveDateTime> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    for prefix in ["IMG_", "VID_", "PXL_"] {
        if let Some(rest) = stem.strip_prefix(prefix)
            && let Some(local) = compact(rest)
        {
            return Some(local);
        }
    }
    if let Some(rest) = stem.strip_prefix("Screenshot_")
        && let Some(local) = compact(&rest.replace('-', "_"))
    {
        return Some(local);
    }
    for separator in [' ', '_'] {
        if let Some((date, clock)) = stem.split_once(separator)
            && let Some(local) = dashed(date, clock)
        {
            return Some(local);
        }
    }
    None
}

/// The capture time a file time states when nothing else did (design D4's candidate 8):
/// its wall clock is UTC and the offset stays unknown.
#[must_use]
pub fn from_file_time(mtime: OffsetDateTime) -> Taken {
    Taken::new(
        PrimitiveDateTime::new(mtime.date(), mtime.time()),
        None,
        TakenSource::FileTime,
    )
}

/// `YYYYMMDD_HHMMSS` with an optional millisecond tail, as camera names carry it.
fn compact(text: &str) -> Option<PrimitiveDateTime> {
    let (date, clock) = text.split_once('_')?;
    if !text.is_ascii() || date.len() != 8 {
        return None;
    }
    let (clock, millis) = match clock.len() {
        6 => (clock, 0),
        9 => (&clock[..6], clock[6..].parse::<u32>().ok()?),
        _ => return None,
    };
    build(date, clock, millis)
}

/// `YYYY-MM-DD` and `HH.MM.SS`, as export tools name a file.
fn dashed(date: &str, clock: &str) -> Option<PrimitiveDateTime> {
    if date.len() != 10 || clock.len() < 8 {
        return None;
    }
    let digits: String = date.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 8 {
        return None;
    }
    let clock: String = clock.chars().filter(char::is_ascii_digit).collect();
    if clock.len() < 6 {
        return None;
    }
    build(&digits, &clock[..6], 0)
}

/// A date and clock as digits, with milliseconds.
fn build(date: &str, clock: &str, millis: u32) -> Option<PrimitiveDateTime> {
    if date.len() != 8 || clock.len() != 6 {
        return None;
    }
    let number = |text: &str| text.parse::<u32>().ok();
    let year = number(&date[..4])?;
    let month = number(&date[4..6])?;
    let day = number(&date[6..8])?;
    let hour = number(&clock[..2])?;
    let minute = number(&clock[2..4])?;
    let second = number(&clock[4..6])?;
    Some(PrimitiveDateTime::new(
        ::time::Date::from_calendar_date(
            i32::try_from(year).ok()?,
            ::time::Month::try_from(u8::try_from(month).ok()?).ok()?,
            u8::try_from(day).ok()?,
        )
        .ok()?,
        ::time::Time::from_hms_milli(
            u8::try_from(hour).ok()?,
            u8::try_from(minute).ok()?,
            u8::try_from(second).ok()?,
            u16::try_from(millis).ok()?,
        )
        .ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use ::time::macros::datetime;
    use stube_testkit::media::{TiffValue, jpeg_with_exif, tag, tiff};

    use super::*;
    use crate::meta::exif;

    #[test]
    fn offset_from_exif() {
        let jpeg = jpeg_with_exif(&tiff(
            vec![],
            vec![
                (
                    tag::DATE_TIME_ORIGINAL,
                    TiffValue::Ascii("2026:07:04 10:15:00".into()),
                ),
                (tag::OFFSET_TIME_ORIGINAL, TiffValue::Ascii("+02:00".into())),
            ],
            vec![],
        ));
        let meta = exif::parse(&jpeg).unwrap();

        let taken = from_exif(&meta).unwrap();

        assert_eq!(taken.local, datetime!(2026-07-04 10:15:00));
        assert_eq!(taken.offset.map(UtcOffset::whole_minutes), Some(120));
        assert_eq!(taken.instant(), datetime!(2026-07-04 08:15:00 UTC));
        assert_eq!(taken.source, TakenSource::Exif);
    }

    #[test]
    fn offset_from_gps_time() {
        let local = datetime!(2026-07-04 10:15:00);
        let gps = datetime!(2026-07-04 08:15:00);
        assert_eq!(
            super::offset_from_gps_time(gps, local).map(UtcOffset::whole_minutes),
            Some(120)
        );
        // 2 h 53 min rounds to 3 h, the nearest quarter hour.
        let gps = datetime!(2026-07-04 07:22:00);
        assert_eq!(
            super::offset_from_gps_time(gps, local).map(UtcOffset::whole_minutes),
            Some(180)
        );
        // Beyond 14 hours the stamp is wrong, not the time zone.
        let gps = datetime!(2026-07-03 16:00:00);
        assert_eq!(super::offset_from_gps_time(gps, local), None);
    }

    #[test]
    fn unicode_camera_fields_have_no_filename_date() {
        for name in [
            "VID_20260304_12345é00.mov",
            "VID_20260304_1é345.mov",
            "VID_202é304_123456.mov",
        ] {
            assert_eq!(from_file_name(name), None);
        }
    }

    #[test]
    fn filename_pattern_pixel() {
        assert_eq!(
            from_file_name("PXL_20260704_101500123.jpg"),
            Some(datetime!(2026-07-04 10:15:00.123))
        );
        assert_eq!(
            from_file_name("IMG_20190501_080000.JPG"),
            Some(datetime!(2019-05-01 08:00:00))
        );
        assert_eq!(
            from_file_name("VID_20260301_140000.mp4"),
            Some(datetime!(2026-03-01 14:00:00))
        );
        assert_eq!(
            from_file_name("Screenshot_20250102-081500.png"),
            Some(datetime!(2025-01-02 08:15:00))
        );
        assert_eq!(
            from_file_name("2026-07-04 10.15.00.jpg"),
            Some(datetime!(2026-07-04 10:15:00))
        );
        assert_eq!(from_file_name("tax-2025.pdf"), None);
    }

    #[test]
    fn mtime_fallback() {
        let mtime = datetime!(2025-01-02 08:15:00 UTC);

        let taken = from_file_time(mtime);

        assert_eq!(taken.local, datetime!(2025-01-02 08:15:00));
        assert_eq!(taken.offset, None);
        assert!(!taken.tz_known());
        assert_eq!(taken.source, TakenSource::FileTime);
    }
}
