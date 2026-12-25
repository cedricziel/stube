use super::*;

const ORIGINAL: &str = include_str!("../../../../docs/calendar/pickup.ics");
const EDITED: &str = include_str!("../../../../docs/calendar/pickup-moved.ics");

#[test]
fn preserves_pickup_bytes() {
    for source in [
        ORIGINAL,
        EDITED,
        &EDITED.replace("Practice", "Prac\r\n tice"),
    ] {
        let series = Series::parse(source.as_bytes()).unwrap();
        assert_eq!(series.uid(), "pickup@example.invalid");
        assert_eq!(series.bytes(), source.as_bytes());
    }
}

#[test]
fn rejects_mixed_calendar() {
    let extra = EDITED.replacen("pickup@example.invalid", "private@example.invalid", 1);
    for invalid in [
        extra,
        format!("{ORIGINAL}{EDITED}"),
        EDITED.replace("END:VEVENT", "UID:other\r\nEND:VEVENT"),
        EDITED.replace("END:VCALENDAR", "BEGIN:VTODO\r\nEND:VTODO\r\nEND:VCALENDAR"),
        EDITED.replace("END:VEVENT", "BEGIN:VALARM\r\nEND:VALARM\r\nEND:VEVENT"),
        EDITED.replace("END:VCALENDAR", "BEG\r\n IN:VEVENT\r\nEND:VCALENDAR"),
        EDITED.replace("SUMMARY:", "CLASS:PRIVATE\r\nSUMMARY:"),
    ] {
        assert!(Series::parse(invalid.as_bytes()).is_none());
    }
}

#[test]
fn rejects_orphan_and_ambiguous_occurrences() {
    for invalid in [
        EDITED.replace("20270328T090000", "20270329T090000"),
        EDITED.replace("20270328T090000", "20270328T100000"),
        EDITED.replace("COUNT=3", "COUNT=1"),
        EDITED.replace("WEEKLY", "DAILY"),
        EDITED.replace("20270328T113000", "20270328T103000"),
        EDITED.replace("TZID:Europe/Berlin", "TZID:Europe/London"),
        EDITED.replace("RRULE:FREQ=WEEKLY;COUNT=3\r\n", ""),
        EDITED.replace("20270321", "20270230"),
        EDITED.replace("END:VCALENDAR", ""),
    ] {
        assert!(Series::parse(invalid.as_bytes()).is_none());
    }
}

#[test]
fn bounds_untrusted_input() {
    assert!(Series::parse(&[0xff]).is_none());
    assert!(
        Series::parse(
            ORIGINAL
                .replace("Practice", &"x".repeat(MAX_BYTES))
                .as_bytes()
        )
        .is_none()
    );
}

#[test]
fn rejects_excessive_count_and_malformed_folds() {
    for invalid in [
        ORIGINAL.replace("COUNT=3", "COUNT=4294967295"),
        ORIGINAL.replace("Practice", "Prac\r\n\r\n \ttice"),
        ORIGINAL.replace("Practice", "Prac\ntice"),
        ORIGINAL.replace("Practice pickup", "Practice pickup\r\r\n \nSEQUENCE:1"),
        ORIGINAL.replace("COUNT=3", "COUNT=+3"),
    ] {
        assert!(Series::parse(invalid.as_bytes()).is_none());
    }
}

#[test]
fn rejects_invalid_sequence_and_negative_zero_offset() {
    for invalid in [
        EDITED.replace("SEQUENCE:1", "SEQUENCE:4294967295"),
        EDITED.replace("SEQUENCE:1", "SEQUENCE:-1"),
        EDITED.replace("TZOFFSETTO:+0100", "TZOFFSETTO:-0000"),
    ] {
        assert!(Series::parse(invalid.as_bytes()).is_none());
    }
    let largest = EDITED.replace("SEQUENCE:1", "SEQUENCE:2147483647");
    assert!(Series::parse(largest.as_bytes()).is_some());
}

#[test]
fn rejects_malformed_observance_numbers() {
    for invalid in [
        ORIGINAL.replace("BYMONTH=3", "BYMONTH=+3"),
        ORIGINAL.replace("BYMONTH=3", "BYMONTH=003"),
        ORIGINAL.replace("BYDAY=-1SU", "BYDAY=-001SU"),
    ] {
        assert!(Series::parse(invalid.as_bytes()).is_none());
    }
    let padded = ORIGINAL
        .replace("BYMONTH=3", "BYMONTH=03")
        .replace("BYDAY=-1SU", "BYDAY=-01SU");
    assert!(Series::parse(padded.as_bytes()).is_some());
}

#[test]
fn rejects_malformed_calendar_text() {
    for invalid in [
        ORIGINAL.replace("Practice", r"Practice\q"),
        ORIGINAL.replace("TZNAME:CET", "TZNAME:CE,T"),
        ORIGINAL.replace("Stube", "Stu;be"),
        ORIGINAL.replace("pickup\r", "pickup\\\r"),
    ] {
        assert!(Series::parse(invalid.as_bytes()).is_none());
    }
    let escaped = ORIGINAL.replace("Practice", r"Practice\;\nA\,B\\C");
    assert!(Series::parse(escaped.as_bytes()).is_some());
}
