use super::*;

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../../../../docs/calendar/samples/", $name, ".ics"))
    };
}

const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const MOVED: &str = include_str!("../../../../docs/calendar/pickup-moved.ics");
const ONE_OFF: &str = sample!("one-off");
const WEEKLY: &str = sample!("weekly-changed");

#[test]
fn reads_ordinary_events() {
    for (source, uid) in [
        (PICKUP, "pickup@example.invalid"),
        (MOVED, "pickup@example.invalid"),
        (ONE_OFF, "3F2504E0-4F89-11D3-9A0C-0305E82C3301"),
        (sample!("all-day"), "all-day@example.invalid"),
        (sample!("birthday"), "birthday@example.invalid"),
        (sample!("last-friday"), "last-friday@example.invalid"),
        (WEEKLY, "weekly-changed@example.invalid"),
        (sample!("own-zone"), "own-zone@example.invalid"),
        (sample!("one-invited-day"), "invited@example.invalid"),
    ] {
        assert_eq!(Resource::parse(source).unwrap().uid(), uid);
    }
    let folded = ONE_OFF.replace("UID:3F2504E0-4F89", "UID:3F25\r\n 04E0-4F89");
    let folded = Resource::parse(&folded).unwrap();
    assert_eq!(folded.uid(), "3F2504E0-4F89-11D3-9A0C-0305E82C3301");
}

#[test]
fn refuses_two_uids_methods_and_tasks() {
    let (_, second) = ONE_OFF.split_once("BEGIN:VEVENT").unwrap();
    let another = PICKUP.replace("END:VCALENDAR\r\n", &format!("BEGIN:VEVENT{second}"));
    for invalid in [
        another,
        WEEKLY.replacen("weekly-changed@", "private@", 1),
        // Two events that are both the series.
        WEEKLY.replace("RECURRENCE-ID", "X-RECURRENCE-ID"),
        format!("{PICKUP}{ONE_OFF}"),
        PICKUP.replace("VERSION:2.0", "VERSION:2.0\r\nMETHOD:REQUEST"),
        PICKUP.replace("VERSION:2.0", "VERSION:1.0"),
        PICKUP.replace("VERSION:2.0\r\n", ""),
        PICKUP.replace("VEVENT", "VTODO"),
        PICKUP.replace("VEVENT", "X-EVENT"),
        PICKUP.replace("END:VCALENDAR", "BEGIN:VTODO\r\nEND:VTODO\r\nEND:VCALENDAR"),
        // Only the calendar itself may hold events.
        PICKUP.replace("END:VEVENT", "BEGIN:VEVENT\r\nEND:VEVENT\r\nEND:VEVENT"),
        PICKUP.replace("END:VEVENT", "UID:other\r\nEND:VEVENT"),
        PICKUP.replace("UID:pickup@example.invalid\r\n", ""),
        PICKUP.replace("UID:pickup@example.invalid", "UID:"),
        PICKUP.replace("pickup@example.invalid", &"u".repeat(256)),
        String::new(),
    ] {
        assert!(Resource::parse(&invalid).is_none(), "{invalid}");
    }
}

#[test]
fn refuses_unreadable_events() {
    for invalid in [
        ONE_OFF.replace("DTSTART;TZID", "X-DTSTART;TZID"),
        ONE_OFF.replace("DTSTART;", "DTSTART;VALUE=DATE:20270101\r\nDTSTART;"),
        ONE_OFF.replace(":20270310T143000", ":20270230T143000"),
        ONE_OFF.replace(":20270310T143000", ":soon"),
        ONE_OFF.replace("END:VALARM\r\n", ""),
        ONE_OFF.replace("END:VALARM", "END:VEVENT"),
        ONE_OFF.replace("END:VCALENDAR\r\n", ""),
        ONE_OFF.replace("Zahn", "Zahn\n"),
        ONE_OFF.replace("Zahn", "Zahn\r"),
        ONE_OFF.replace("Zahn", "Zahn\u{b}"),
        ONE_OFF.replace("Zahn", "Zahn\0"),
        ONE_OFF.replace("Zahn", "Zahn\u{ffff}"),
        ONE_OFF.replace("SEQUENCE:0", "SEQUENCE"),
        format!("{ONE_OFF}SUMMARY:After the end\r\n"),
    ] {
        assert!(Resource::parse(&invalid).is_none(), "{invalid}");
    }
}

#[test]
fn bounds_size_nesting_and_parts() {
    let with = |extra: &str| ONE_OFF.replace("SEQUENCE:0\r\n", extra);
    let nested =
        |depth: usize| with(&("BEGIN:X-A\r\n".repeat(depth) + &"END:X-A\r\n".repeat(depth)));
    let (start, changed) = WEEKLY.split_once("BEGIN:VEVENT\r\nUID:weekly").unwrap();
    let (_, changed) = changed.split_once("END:VEVENT\r\n").unwrap();
    let (changed, _) = changed.split_once("END:VEVENT\r\n").unwrap();
    let changed_days = |count: usize| {
        let changed = format!("{changed}END:VEVENT\r\n");
        let short = changed.replace("DESCRIPTION:Reminder\r\n", "");
        format!("{start}{}END:VCALENDAR\r\n", short.repeat(count))
    };
    let days = |count: usize| with(&format!("EXDATE:{}\r\n", vec!["20270310"; count].join(",")));
    // VCALENDAR and VEVENT are the first two of the eight levels.
    for (accepted, refused) in [
        (nested(6), nested(7)),
        (changed_days(1_000), changed_days(2_001)),
        (days(5_000), days(5_001)),
        (
            with(&"X-A:1\r\n".repeat(19_900)),
            with(&"X-A:1\r\n".repeat(20_000)),
        ),
        (
            with(&format!("X-A:{}\r\n", "a".repeat(MAX_BYTES - 2_000))),
            with(&format!("X-A:{}\r\n", "a".repeat(MAX_BYTES))),
        ),
    ] {
        assert!(Resource::parse(&accepted).is_some());
        assert!(Resource::parse(&refused).is_none());
    }
}

/// Damaged input must never reach the caller as a panic.
#[test]
fn survives_damaged_input() {
    for source in [ONE_OFF, WEEKLY, sample!("own-zone")] {
        for at in (0..source.len()).filter(|at| source.is_char_boundary(*at)) {
            let _ = Resource::parse(&source[..at]);
            for piece in [
                "\r\n",
                ";",
                ":",
                "\"",
                "=",
                ",",
                "-",
                "99999999999",
                "\r\n ",
            ] {
                if at % 7 == piece.len() % 7 {
                    let _ = Resource::parse(&format!("{}{piece}{}", &source[..at], &source[at..]));
                }
            }
        }
    }
}
