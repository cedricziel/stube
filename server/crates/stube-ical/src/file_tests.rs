use super::{
    file::{MAX_COMPONENTS, MAX_INNER_UIDS},
    *,
};
use std::time::{Duration, Instant};

const ONE_OFF: &str = include_str!("../../../../docs/calendar/samples/one-off.ics");
const OWN_ZONE: &str = include_str!("../../../../docs/calendar/samples/own-zone.ics");
const WEEKLY: &str = include_str!("../../../../docs/calendar/samples/weekly-changed.ics");

fn budget() -> Budget {
    Budget::new(Duration::from_secs(20), 64 << 20)
}

fn open(source: &str) -> Result<CalendarFile, BadFile> {
    open_bytes(source.as_bytes())
}

fn open_bytes(source: &[u8]) -> Result<CalendarFile, BadFile> {
    CalendarFile::read(source.to_vec(), &mut budget())
}

fn part<'a>(source: &'a str, name: &str) -> &'a str {
    let (begin, end) = (format!("BEGIN:{name}\r\n"), format!("END:{name}\r\n"));
    let from = source.find(&begin).unwrap();
    &source[from..source.rfind(&end).unwrap() + end.len()]
}

fn wrap(parts: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Export//EN\r\nMETHOD:PUBLISH\r\n\
         X-WR-CALNAME:Family\r\n{parts}END:VCALENDAR\r\n"
    )
}

fn event(lines: &str) -> String {
    format!("BEGIN:VEVENT\r\n{lines}END:VEVENT\r\n")
}

fn simple(uid: &str, more: &str) -> String {
    event(&format!(
        "UID:{uid}\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270301T090000Z\r\n{more}"
    ))
}

fn reasons(file: &CalendarFile) -> Vec<(usize, &str, Reason)> {
    file.left_out()
        .iter()
        .map(|part| (part.line, part.title.as_deref().unwrap_or(""), part.reason))
        .collect()
}

fn texts(file: &CalendarFile) -> Vec<String> {
    file.events()
        .iter()
        .map(|event| file.resource(event))
        .collect()
}

#[test]
fn splits_an_export_into_events_with_their_zones() {
    let (weekly_first, weekly_second) = part(WEEKLY, "VEVENT")
        .split_once("END:VEVENT\r\n")
        .map(|(first, rest)| (format!("{first}END:VEVENT\r\n"), rest))
        .unwrap();
    // The changed days stand elsewhere in the file, and the zone after its events.
    let source = wrap(
        &[
            weekly_first.as_str(),
            part(OWN_ZONE, "VEVENT"),
            part(ONE_OFF, "VEVENT"),
            weekly_second,
            part(OWN_ZONE, "VTIMEZONE"),
            part(WEEKLY, "VTIMEZONE"),
        ]
        .concat(),
    );
    let file = open(&source).unwrap();
    assert_eq!(reasons(&file), []);
    let uids: Vec<_> = file.events().iter().map(FileEvent::uid).collect();
    assert_eq!(
        uids,
        [
            "weekly-changed@example.invalid",
            "own-zone@example.invalid",
            "3F2504E0-4F89-11D3-9A0C-0305E82C3301"
        ]
    );
    let texts = texts(&file);
    assert!(texts[0].contains(part(WEEKLY, "VEVENT")), "{}", texts[0]);
    assert!(texts[1].contains(part(OWN_ZONE, "VEVENT")));
    assert!(texts[1].contains(part(OWN_ZONE, "VTIMEZONE")));
    assert!(texts[2].contains(part(ONE_OFF, "VEVENT")));
    for (event, text) in file.events().iter().zip(&texts) {
        assert_eq!(Resource::parse(text).unwrap().uid(), event.uid());
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1);
        assert!(text.contains("PRODID:-//Example//Export//EN\r\n"));
        assert!(!text.contains("METHOD"));
    }
    assert!(file.events()[1].is_private());
    assert!(!file.events()[0].is_private());
}

#[test]
fn reads_bare_line_ends_a_byte_order_mark_and_several_calendars() {
    let source = wrap(&simple("a", "SUMMARY:Lang\r\n er\r\n")) + &wrap(&simple("b", ""));
    let bare = format!("\u{feff}{}", source.replace("\r\n", "\n"));
    let (crlf, bare) = (open(&source).unwrap(), open(&bare).unwrap());
    assert_eq!(texts(&crlf), texts(&bare));
    assert_eq!(texts(&crlf).len(), 2);
    assert!(texts(&crlf)[0].contains("SUMMARY:Lang\r\n er\r\n"));
}

/// Each calendar of a file has time zones of its own.
#[test]
fn a_day_keeps_the_zone_of_its_calendar() {
    let own = "TZID=\"Customized Time Zone\"";
    let day = simple(
        "a",
        &format!("RECURRENCE-ID:20270308T090000Z\r\nDTEND;{own}:20270308T1200\r\n"),
    );
    let day = day.replace("T1200", "T120000");
    let zone = part(OWN_ZONE, "VTIMEZONE");
    let first = wrap(&simple("a", "RRULE:FREQ=WEEKLY\r\n"));
    let file = open(&(first + &wrap(&(day.clone() + zone)))).unwrap();
    assert!(texts(&file)[0].contains(zone));
    // Two calendars that mean different clocks by one name.
    let other = zone.replace("TZOFFSETTO:+0100", "TZOFFSETTO:+0300");
    let series = simple("a", &format!("DTEND;{own}:20270301T120000\r\n"));
    let file = open(&(wrap(&(series + zone)) + &wrap(&(day + &other)))).unwrap();
    assert_eq!(reasons(&file)[0].2, Reason::Unreadable);
}

#[test]
fn reports_what_is_left_out_and_why() {
    let day = |from: &str| format!("RECURRENCE-ID:{from}\r\nSUMMARY:Moved\r\n");
    let source = wrap(
        &[
            "BEGIN:VTODO\r\nUID:t\r\nSUMMARY:Buy\\, milk\r\nEND:VTODO\r\n".to_owned(),
            "BEGIN:VJOURNAL\r\nUID:j\r\nEND:VJOURNAL\r\n".to_owned(),
            "BEGIN:VFREEBUSY\r\nUID:f\r\nEND:VFREEBUSY\r\n".to_owned(),
            // Its alarm never ends. The next event must not be lost with it.
            event("UID:open\r\nDTSTART:20270301T090000Z\r\nSUMMARY:Broken\r\nBEGIN:VALARM\r\n"),
            simple("good", ""),
            event("UID:no-start\r\nSUMMARY:No start\r\n"),
            "BEGIN:VEVENT\r\nUID:unclosed\r\nSUMMARY:No end\r\n".to_owned(),
            simple("series", "SUMMARY:First\r\n"),
            simple("series", &day("20270301T090000Z")),
            simple("series", "SUMMARY:Second\r\n"),
            simple("series", &day("20270301T090000Z")),
            simple(
                "large",
                &format!("SUMMARY:Large\r\nX-A:{}\r\n", "a".repeat(MAX_BYTES)),
            ),
            simple(
                "many",
                &format!("SUMMARY:Many\r\n{}", "X-A:1\r\n".repeat(MAX_LINES)),
            ),
        ]
        .concat(),
    );
    let file = open(&source).unwrap();
    let uids: Vec<_> = file.events().iter().map(FileEvent::uid).collect();
    assert_eq!(uids, ["good", "series"]);
    assert_eq!(
        reasons(&file),
        [
            (6, "Buy, milk", Reason::Task),
            (10, "", Reason::Journal),
            (13, "", Reason::Other),
            (16, "Broken", Reason::Unreadable),
            (27, "No start", Reason::Unreadable),
            (31, "No end", Reason::Unreadable),
            (47, "Second", Reason::Repeated),
            (53, "Moved", Reason::Repeated),
            (60, "Large", Reason::TooLarge),
            (67, "Many", Reason::TooLarge),
        ]
    );
}

#[test]
fn a_title_is_short_plain_text() {
    let long = "ä".repeat(500);
    let source = wrap(&format!(
        "BEGIN:VTODO\r\nSUMMARY:One\\n\u{7}two \u{202e}three\r\nEND:VTODO\r\n\
         BEGIN:VTODO\r\nSUMMARY:{long}\r\nEND:VTODO\r\n"
    ));
    let file = open(&source).unwrap();
    assert_eq!(reasons(&file)[0].1, "One two three");
    assert_eq!(reasons(&file)[1].1.chars().count(), 101);
}

#[test]
fn event_without_uid_is_imported_once() {
    let bare = |stamp: &str, title: &str| {
        event(&format!(
            "DTSTAMP:{stamp}\r\nDTSTART:20270301T090000Z\r\nSUMMARY:{title}\r\n\
             BEGIN:VALARM\r\nUID:alarm\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n"
        ))
    };
    let read = |stamp: &str| {
        let source = wrap(&(bare(stamp, "Choir") + &bare(stamp, "Dentist")));
        let file = open(&source).unwrap();
        assert_eq!(reasons(&file), []);
        file
    };
    // Another export of the same calendar carries the time of that export.
    let (first, later) = (read("20270101T000000Z"), read("20270202T000000Z"));
    assert_ne!(first.events()[0].uid(), first.events()[1].uid());
    for (a, b) in first.events().iter().zip(later.events()) {
        assert_eq!((a.uid(), a.digest()), (b.uid(), b.digest()));
        let text = first.resource(a);
        assert_eq!(Resource::parse(&text).unwrap().uid(), a.uid());
        assert_eq!(digest(&text), a.digest());
    }
}

#[test]
fn an_event_is_the_same_unless_what_it_says_changes() {
    let text = |source: &str| texts(&open(source).unwrap()).remove(0);
    let plain = wrap(&simple("a", "SUMMARY:Choir practice\r\n"));
    let same = digest(&text(&plain));
    let folded = plain.replace("Choir practice", "Choir\r\n  practice");
    let stamped = plain.replace("DTSTAMP:20270101", "DTSTAMP:20270909");
    let program = plain.replace("//Export//", "//Other//");
    for other in [folded, stamped, program] {
        assert_ne!(other, plain);
        assert_eq!(digest(&text(&other)), same);
    }
    assert_ne!(digest(&text(&plain.replace("Choir", "Dance"))), same);
    // A zone with a name of its own decides when the event is.
    let moved = OWN_ZONE.replace("TZOFFSETTO:+0100", "TZOFFSETTO:+0300");
    assert_ne!(digest(OWN_ZONE), digest(&moved));
}

#[test]
fn refuses_other_files_and_says_why() {
    let good = wrap(&simple("a", ""));
    for (source, reason) in [
        (String::new(), BadFile::NotCalendar),
        ("%PDF-1.7".to_owned(), BadFile::NotCalendar),
        (simple("a", ""), BadFile::NotCalendar),
        (
            good.replace("VERSION:2.0", "VERSION:1.0"),
            BadFile::NotCalendar,
        ),
        (good.replace("END:VCALENDAR\r\n", ""), BadFile::CutShort),
        (good[..good.len() / 2].to_owned(), BadFile::CutShort),
        (
            wrap(&"BEGIN:VTODO\r\nEND:VTODO\r\n".repeat(MAX_COMPONENTS + 1)),
            BadFile::TooLarge,
        ),
        (wrap("").repeat(MAX_COMPONENTS + 1), BadFile::TooLarge),
        (" ".repeat(MAX_FILE_BYTES + 1), BadFile::TooLarge),
    ] {
        assert_eq!(open(&source).unwrap_err(), reason);
    }
    assert!(open(&wrap("")).unwrap().events().is_empty());
}

#[test]
fn text_that_is_not_utf8_costs_only_its_event() {
    let source = wrap(&(simple("a", "SUMMARY:Caf?\r\n") + &simple("b", "SUMMARY:Tea\r\n")));
    let bytes = source.replace("Caf?", "Caf\u{1}").into_bytes();
    let bytes = bytes
        .into_iter()
        .map(|byte| if byte == 1 { 0xe9 } else { byte })
        .collect();
    let file = CalendarFile::read(bytes, &mut budget()).unwrap();
    assert_eq!(file.events()[0].uid(), "b");
    assert_eq!(reasons(&file)[0].2, Reason::Unreadable);
}

/// A file must not grow in the calendar by naming one long zone in every event.
#[test]
fn bounds_what_the_events_take_together() {
    let zone = part(OWN_ZONE, "VTIMEZONE").replace(
        "END:VTIMEZONE",
        &format!("X-A:{}\r\nEND:VTIMEZONE", "a".repeat(500_000)),
    );
    let events: String = (0..200)
        .map(|n| {
            simple(
                &n.to_string(),
                "DTEND;TZID=Customized Time Zone:20270301T100000\r\n",
            )
        })
        .collect();
    let source = wrap(&(zone + &events));
    assert!(source.len() < 1 << 20);
    assert_eq!(open(&source).unwrap_err(), BadFile::TooMuchWork);
}

/// Work that grows with the lines times the length of a zone would hold a thread for minutes.
#[test]
fn a_long_zone_is_not_read_again_for_every_line() {
    let zone = |bytes| {
        part(OWN_ZONE, "VTIMEZONE").replace(
            "END:VTIMEZONE",
            &format!("X-A:{}\r\nEND:VTIMEZONE", "a".repeat(bytes)),
        )
    };
    let day = |uid: usize, more: &str| {
        event(&format!(
            "UID:{uid}\r\n{more}DTSTART;TZID=Customized Time Zone:20270301T090000\r\n"
        ))
    };
    let named = "A;TZID=Customized Time Zone:\r\n";
    let days = |more| (0..20_000).map(|n| day(n, more)).collect::<String>();
    let again = "RECURRENCE-ID:20270301T080000Z\r\n";
    let program = format!("PRODID:{}", "a".repeat(15 << 20));
    for (shape, source, left_out) in [
        (
            "one event with many lines",
            wrap(&(zone(8 << 20) + &day(1, &named.repeat(700_000)))),
            1,
        ),
        (
            "many events in two calendars that define the zone alike",
            wrap(&(zone(9 << 20) + &days(""))) + &wrap(&(zone(9 << 20) + &days(again))),
            20_000,
        ),
        (
            "many events by a program with a long name",
            wrap(&(zone(1) + &days(""))).replace("PRODID:-//Example//Export//EN", &program),
            20_000,
        ),
    ] {
        assert!(source.len() < MAX_FILE_BYTES, "{shape}: {}", source.len());
        let started = Instant::now();
        let file = open(&source).unwrap();
        let took = started.elapsed();
        // A clock, because comparing or copying a long text follows no rule and takes no steps.
        // This takes a second or two, and minutes when it goes wrong.
        assert!(took < Duration::from_secs(10), "{shape}: {took:?}");
        assert_eq!(file.left_out().len(), left_out, "{shape}");
        let reasons = reasons(&file);
        assert!(reasons.iter().all(|part| part.2 == Reason::TooLarge));
    }
}

#[test]
fn stops_when_the_time_is_over() {
    let mut late = Budget::new(Duration::ZERO, 64 << 20);
    let source = wrap(&simple("a", "")).into_bytes();
    let stopped = CalendarFile::read(source, &mut late).unwrap_err();
    assert_eq!(stopped, BadFile::TooMuchWork);
}

/// Damaged input must never reach the caller as a panic, and never lose an event in silence.
#[test]
fn survives_damaged_files() {
    let source = wrap(&(part(WEEKLY, "VEVENT").to_owned() + &simple("last", "SUMMARY:ä\r\n")));
    for at in (0..source.len()).step_by(3) {
        let _ = CalendarFile::read(source.as_bytes()[..at].to_vec(), &mut budget());
        for piece in [
            "\r\n",
            "\"",
            "BEGIN:VEVENT\r\n",
            "\r\nEND:VEVENT\r\n",
            "\u{0}",
        ] {
            let mut damaged = source.clone().into_bytes();
            damaged.splice(at..at, piece.bytes());
            let _ = CalendarFile::read(damaged, &mut budget());
        }
    }
}

fn public_two() -> String {
    simple("two", "SUMMARY:Public\r\n")
}

fn private_two(day: &str, more: &str) -> String {
    event(&format!(
        "UID:two\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:{day}T090000Z\r\n\
         SUMMARY:Secret\r\nCLASS:PRIVATE\r\n{more}"
    ))
}

fn assert_two_needs_consent(file: &CalendarFile, name: &str) {
    let events: Vec<_> = file
        .events()
        .iter()
        .filter(|event| event.uid() == "two")
        .collect();
    assert!(!events.is_empty(), "{name}: UID two is still an event");
    assert!(
        events.iter().all(|event| event.is_private()),
        "{name}: UID two needs consent"
    );
}

const WRAP_HEAD: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Export//EN\r\n\
                        METHOD:PUBLISH\r\nX-WR-CALNAME:Family\r\n";
const WRAP_END: &str = "END:VCALENDAR\r\n";

fn wrap_bytes(parts: &[u8]) -> Vec<u8> {
    let mut source = WRAP_HEAD.as_bytes().to_vec();
    source.extend_from_slice(parts);
    source.extend_from_slice(WRAP_END.as_bytes());
    source
}

fn placed_bytes(public_first: bool, public: &str, extra: &[u8]) -> Vec<u8> {
    let mut parts = Vec::new();
    if public_first {
        parts.extend_from_slice(public.as_bytes());
        parts.extend_from_slice(extra);
    } else {
        parts.extend_from_slice(extra);
        parts.extend_from_slice(public.as_bytes());
    }
    wrap_bytes(&parts)
}

fn both_orders(
    name: &'static str,
    build: impl Fn(bool) -> Vec<u8>,
) -> Vec<(&'static str, Vec<u8>)> {
    vec![(name, build(false)), (name, build(true))]
}

fn marked_event(mark: &[u8]) -> Vec<u8> {
    let mut part = b"BEGIN:VEVENT\r\nUID:other\r\nDTSTAMP:20270101T000000Z\r\n\
                     DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\n"
        .to_vec();
    part.extend_from_slice(mark);
    part.extend_from_slice(b"\r\nEND:VEVENT\r\n");
    part
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one table of the inputs beside both orders"
)]
fn a_damaged_file_with_a_private_mark_asks_for_every_event() {
    let public = public_two();
    let mut table: Vec<(&str, Vec<u8>)> = Vec::new();

    table.extend(both_orders("misspelt component", |first| {
        let bad = "BEGIN:VEVNT\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
                   DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\nEND:VEVNT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("event without BEGIN", |first| {
        let bad = "UID:two\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
                   SUMMARY:Secret\r\nCLASS:PRIVATE\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("mark between calendars", |first| {
        let bad = private_two("20270302", "");
        let (first_cal, second_cal) = if first {
            (wrap(&public), wrap(""))
        } else {
            (wrap(""), wrap(&public))
        };
        format!("{first_cal}{bad}{second_cal}").into_bytes()
    }));
    table.extend(both_orders("second calendar after BOM", |first| {
        let other = private_two("20270302", "");
        let source = if first {
            wrap(&public) + &format!("\u{feff}{}", wrap(&other))
        } else {
            wrap(&other) + &format!("\u{feff}{}", wrap(&public))
        };
        source.into_bytes()
    }));
    table.extend(both_orders("mark outside an event", |first| {
        placed_bytes(first, &public, b"CLASS:PRIVATE\r\n")
    }));
    table.extend(both_orders("space in the CLASS name", |first| {
        let bad = event(
            "UID:two\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
             SUMMARY:Secret\r\nCLASS :PRIVATE\r\n",
        );
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("unclosed alarm", |first| {
        let bad = "BEGIN:VEVENT\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
                   DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\n\
                   BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("nested alarm", |first| {
        let bad = "BEGIN:VEVENT\r\nCLASS:PRIVATE\r\nBEGIN:VALARM\r\nUID:two\r\n\
                   BEGIN:VALARM\r\nEND:VALARM\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("alarm ended by another name", |first| {
        let bad = "BEGIN:VEVENT\r\nCLASS:PRIVATE\r\nBEGIN:VALARM\r\nUID:two\r\n\
                   END:X-FOO\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("wrong END name", |first| {
        let bad = "BEGIN:VEVENT\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
                   DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\n\
                   END:VEVNT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("time zone inside an event", |first| {
        let bad = "BEGIN:VEVENT\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
                   DTSTART:20270302T090000Z\r\nBEGIN:VTIMEZONE\r\nTZID:X\r\n\
                   END:VTIMEZONE\r\nCLASS:PRIVATE\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("task inside an event", |first| {
        let bad = "BEGIN:VEVENT\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
                   DTSTART:20270302T090000Z\r\nBEGIN:VTODO\r\nUID:task\r\n\
                   END:VTODO\r\nCLASS:PRIVATE\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("class before an inner time zone", |first| {
        let bad = "BEGIN:VEVENT\r\nCLASS:PRIVATE\r\nBEGIN:VTIMEZONE\r\nTZID:X\r\n\
                   END:VTIMEZONE\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
                   DTSTART:20270302T090000Z\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("duplicate summary line", |first| {
        let bad = event(
            "UID:other\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
             SUMMARY:First\r\nSUMMARY:Second\r\nCLASS:PRIVATE\r\n",
        );
        placed_bytes(first, &public, bad.as_bytes())
    }));
    for name in ["VEVNT", "X-EVENT", "VALARM"] {
        table.extend(both_orders(name, |first| {
            let alarm = if name == "VALARM" {
                "ACTION:DISPLAY\r\nTRIGGER:-PT5M\r\n"
            } else {
                ""
            };
            let bad = event(&format!(
                "UID:outer\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270303T090000Z\r\n\
                 SUMMARY:Outer\r\nBEGIN:{name}\r\nUID:two\r\n\
                 RECURRENCE-ID:20270302T090000Z\r\nDTSTART:20270302T090000Z\r\n\
                 SUMMARY:Secret\r\nCLASS:PRIVATE\r\n{alarm}END:{name}\r\n"
            ));
            placed_bytes(first, &public, bad.as_bytes())
        }));
    }
    table.extend(both_orders(
        "changed day and alarm UID lines exchanged",
        |first| {
            let bad = event(
                "UID:outer\r\nDTSTAMP:20270101T000000Z\r\nRECURRENCE-ID:20270302T090000Z\r\n\
             DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\n\
             BEGIN:VALARM\r\nUID:two\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\n\
             END:VALARM\r\n",
            ) + &event(
                "UID:two\r\nDTSTAMP:20270101T000000Z\r\nRECURRENCE-ID:20270303T090000Z\r\n\
             DTSTART:20270303T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\n\
             BEGIN:VALARM\r\nUID:outer\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\n\
             END:VALARM\r\n",
            );
            placed_bytes(first, &public, bad.as_bytes())
        },
    ));
    table.extend(both_orders("two alarms with lines removed", |first| {
        let mut lines: Vec<&str> = vec![
            "BEGIN:VEVENT",
            "UID:outer",
            "DTSTAMP:20270101T000000Z",
            "DTSTART:20270301T090000Z",
            "SUMMARY:Outer",
            "CLASS:PRIVATE",
            "BEGIN:VALARM",
            "UID:two",
            "ACTION:DISPLAY",
            "TRIGGER:-PT5M",
            "END:VALARM",
            "END:VEVENT",
            "BEGIN:VEVENT",
            "UID:second",
            "DTSTAMP:20270101T000000Z",
            "DTSTART:20270302T090000Z",
            "SUMMARY:Second",
            "BEGIN:VALARM",
            "ACTION:DISPLAY",
            "TRIGGER:-PT10M",
            "END:VALARM",
            "END:VEVENT",
        ];
        // Remove END:VALARM, END:VEVENT, BEGIN:VEVENT and the second BEGIN:VALARM.
        for (wanted, nth) in [
            ("END:VALARM", 0),
            ("END:VEVENT", 0),
            ("BEGIN:VEVENT", 1),
            ("BEGIN:VALARM", 1),
        ] {
            let index = lines
                .iter()
                .enumerate()
                .filter(|(_, line)| **line == wanted)
                .nth(nth)
                .unwrap()
                .0;
            lines.remove(index);
        }
        let bad = format!("{}\r\n", lines.join("\r\n"));
        placed_bytes(first, &public, bad.as_bytes())
    }));
    for (name, twice) in [
        ("two DTSTAMP lines", "DTSTAMP:20270101T000000Z"),
        ("two SEQUENCE lines", "SEQUENCE:1"),
    ] {
        table.extend(both_orders(name, |first| {
            let bad = event(&format!(
                "UID:outer\r\n{twice}\r\n{twice}\r\nRECURRENCE-ID:20270302T090000Z\r\n\
                 DTSTART:20270302T100000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\n"
            ));
            placed_bytes(first, &public, bad.as_bytes())
        }));
    }
    table.extend(both_orders("mark inside a time zone", |first| {
        let bad = "BEGIN:VTIMEZONE\r\nTZID:X\r\nCLASS:PRIVATE\r\nEND:VTIMEZONE\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("mark inside a time zone with a UID", |first| {
        let bad = "BEGIN:VTIMEZONE\r\nTZID:X\r\nUID:zone\r\nCLASS:PRIVATE\r\nEND:VTIMEZONE\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.extend(both_orders("UID outside its part", |first| {
        let bad = "UID:two\r\nBEGIN:VEVENT\r\nDTSTAMP:20270101T000000Z\r\n\
                   RECURRENCE-ID:20270302T090000Z\r\nDTSTART:20270302T090000Z\r\n\
                   SUMMARY:Secret\r\nCLASS:PRIVATE\r\nEND:VEVENT\r\n";
        placed_bytes(first, &public, bad.as_bytes())
    }));
    table.push((
        "bare CR inside an event",
        placed_bytes(
            true,
            &public,
            b"BEGIN:VEVENT\r\nUID:two\r\nDTSTAMP:20270101T000000Z\r\n\
              DTSTART:20270302T090000Z\r\nSUMMARY:Secret\rCLASS:PRIVATE\r\n\
              END:VEVENT\r\n",
        ),
    ));
    for (name, mark) in [
        ("zero-width before class", "\u{200b}CLASS:PRIVATE"),
        ("class in quotes", "\"CLASS\":PRIVATE"),
        ("comma in class name", "CLASS,X:PRIVATE"),
        ("replacement before class", "\u{fffd}CLASS:PRIVATE"),
        ("CLASS without colon", "CLASS"),
        ("quoted colon in CLASS", "CLASS;X=\"y:PRIVATE"),
        ("space before class value", "CLASS PRIVATE"),
        ("equals after class", "CLASS=PRIVATE"),
        ("NUL before class", "\0CLASS:PRIVATE"),
        ("hyphen and space before class", "- CLASS:PRIVATE"),
        ("hyphen before class", "-CLASS:PRIVATE"),
    ] {
        table.extend(both_orders(name, |first| {
            let bad = marked_event(mark.as_bytes());
            placed_bytes(first, &public, &bad)
        }));
    }
    table.extend(both_orders("invalid byte before class", |first| {
        let mut mark = vec![0xff];
        mark.extend_from_slice(b"CLASS:PRIVATE");
        let bad = marked_event(&mark);
        placed_bytes(first, &public, &bad)
    }));

    for (name, source) in table {
        let file = open_bytes(&source).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_two_needs_consent(&file, name);
    }
}

#[test]
fn many_uids_in_inner_parts_ask_for_every_event() {
    let public = event(
        "UID:two\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270301T090000Z\r\n\
         SUMMARY:Public\r\n",
    );
    let with = |count: usize| {
        let lines: Vec<_> = (0..count).map(|n| format!("UID:{n}\r\n")).collect();
        let uids = lines.concat();
        let bad = event(&format!(
            "UID:outer\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
             CLASS:PRIVATE\r\nBEGIN:VALARM\r\n{uids}END:VALARM\r\n"
        ));
        open(&wrap(&format!("{public}{bad}"))).unwrap()
    };
    assert!(!with(MAX_INNER_UIDS).private_is_unclear());
    assert!(with(MAX_INNER_UIDS + 1).private_is_unclear());
}

#[test]
fn an_empty_first_line_after_a_byte_order_mark_is_skipped() {
    let source = wrap(&event(
        "UID:two\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270301T090000Z\r\n",
    ));
    let file = open(&format!("\u{feff}\r\n{source}")).unwrap();
    assert_eq!(file.events().len(), 1);
}

fn visible_private_class(source: &[u8]) -> bool {
    let text = String::from_utf8_lossy(source);
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        for piece in line.split('\r') {
            let piece = piece.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
            let end = piece
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(piece.len());
            if !piece[..end].eq_ignore_ascii_case("CLASS") {
                continue;
            }
            let rest = &piece[end..];
            let mut quoted = false;
            let colon = rest.char_indices().find_map(|(at, c)| {
                quoted ^= c == '"';
                (c == ':' && !quoted).then_some(at)
            });
            if colon.is_none_or(|at| !rest[at + 1..].trim().eq_ignore_ascii_case("PUBLIC")) {
                return true;
            }
        }
    }
    false
}

fn expected_private_uids(source: &[u8]) -> std::collections::HashSet<String> {
    let text = String::from_utf8_lossy(source);
    let mut stack: Vec<String> = Vec::new();
    let mut event: Option<(Option<String>, bool)> = None;
    let mut private = std::collections::HashSet::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let name = head.split(';').next().unwrap_or("").to_ascii_uppercase();
        let value = value.trim();
        if name == "BEGIN" {
            let part = value.to_ascii_uppercase();
            if stack.len() == 1 && part == "VEVENT" {
                event = Some((None, false));
            }
            stack.push(part);
        } else if name == "END" {
            let part = value.to_ascii_uppercase();
            if stack.last().is_some_and(|open| *open == part) {
                if stack.len() == 2 && part == "VEVENT" {
                    if let Some((Some(uid), true)) = event.take() {
                        private.insert(uid);
                    }
                    event = None;
                }
                stack.pop();
            }
        } else if let Some((uid, marked)) = &mut event {
            if name == "UID" && stack.len() == 2 && uid.is_none() {
                *uid = Some(value.to_owned());
            }
            if name == "CLASS" && !value.eq_ignore_ascii_case("PUBLIC") {
                *marked = true;
            }
        }
    }
    private
}

fn check_change(name: &str, changed: &[u8]) {
    let Ok(file) = open_bytes(changed) else {
        return;
    };
    if file.private_is_unclear() {
        assert!(
            visible_private_class(changed),
            "{name}: unclear only with a mark"
        );
        assert!(
            file.events().iter().all(FileEvent::is_private),
            "{name}: every event asks"
        );
        return;
    }
    let expected = expected_private_uids(changed);
    let actual: std::collections::HashSet<String> = file
        .events()
        .iter()
        .filter(|event| event.is_private())
        .map(|event| event.uid().to_owned())
        .collect();
    assert_eq!(actual, expected, "{name}: private UIDs");
}

#[test]
fn changed_lines_keep_the_private_marks_of_a_mixed_file_private() {
    let public = event(
        "UID:two\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270301T090000Z\r\n\
         SUMMARY:Public\r\n",
    );
    let private = event(
        "UID:two\r\nDTSTAMP:20270101T000000Z\r\nRECURRENCE-ID:20270302T090000Z\r\n\
         DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\n",
    );
    let source = wrap(&(public + &private));
    let sound = open(&source).unwrap();
    assert!(!sound.private_is_unclear());
    assert_two_needs_consent(&sound, "sound file");
    let lines: Vec<&str> = source.strip_suffix("\r\n").unwrap().split("\r\n").collect();
    let join = |lines: &[String]| format!("{}\r\n", lines.join("\r\n"));
    let mut checked = 0_usize;
    for i in 0..lines.len() {
        let mut dropped: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
        dropped.remove(i);
        check_change(&format!("drop line {i}"), join(&dropped).as_bytes());
        checked += 1;

        let mut duplicated: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
        duplicated.insert(i + 1, lines[i].to_owned());
        check_change(&format!("duplicate line {i}"), join(&duplicated).as_bytes());
        checked += 1;

        if i + 1 < lines.len() {
            let mut swapped: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
            swapped.swap(i, i + 1);
            check_change(
                &format!("swap lines {i} and {}", i + 1),
                join(&swapped).as_bytes(),
            );
            checked += 1;

            let mut joined: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
            let second = joined.remove(i + 1);
            joined[i].push_str(&second);
            check_change(
                &format!("join lines {i} and {}", i + 1),
                join(&joined).as_bytes(),
            );
            checked += 1;
        }

        for cut in 0..=lines[i].len() {
            let prefix = &lines[i][..cut];
            let mut truncated: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
            truncated[i] = prefix.to_owned();
            check_change(
                &format!("cut line {i} to {cut}"),
                join(&truncated).as_bytes(),
            );
            let ended = join(&truncated[..=i]);
            check_change(
                &format!("cut line {i} to {cut} and end there"),
                ended.as_bytes(),
            );
            checked += 2;

            let mut split: Vec<String> = Vec::new();
            for (at, line) in lines.iter().enumerate() {
                if at == i {
                    split.push(prefix.to_owned());
                    split.push(lines[i][cut..].to_owned());
                } else {
                    split.push((*line).to_owned());
                }
            }
            check_change(&format!("split line {i} at {cut}"), join(&split).as_bytes());
            checked += 1;
        }

        for to in 0..lines.len() {
            if to == i {
                continue;
            }
            let mut moved: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
            let line = moved.remove(i);
            moved.insert(to, line);
            check_change(&format!("move line {i} to {to}"), join(&moved).as_bytes());
            checked += 1;
        }
    }
    assert!(checked > 1_000, "mutations checked: {checked}");
}

#[test]
fn a_sound_file_marks_only_the_private_uid() {
    let source = wrap(&(public_two() + &private_two("20270302", "")));
    let file = open(&source).unwrap();
    assert_two_needs_consent(&file, "shared UID");
    assert!(!file.private_is_unclear());
    let source = wrap(
        &(simple("other", "SUMMARY:Other\r\n")
            + &event(
                "UID:seen\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
                 SUMMARY:Secret\r\nCLASS:PRIVATE\r\n",
            )),
    );
    let file = open(&source).unwrap();
    let other = file.events().iter().find(|e| e.uid() == "other").unwrap();
    let seen = file.events().iter().find(|e| e.uid() == "seen").unwrap();
    assert!(!other.is_private(), "another UID stays public");
    assert!(seen.is_private());
    assert!(!file.private_is_unclear());
}

#[test]
fn sound_files_with_common_structure_stay_precise() {
    let public = public_two();
    let private = event(
        "UID:secret\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
         SUMMARY:Secret\r\nCLASS:PRIVATE\r\n",
    );
    let with_alarm = event(
        "UID:secret\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
         SUMMARY:Secret\r\nCLASS:PRIVATE\r\nBEGIN:VALARM\r\nUID:alarm\r\n\
         ACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n",
    );
    let with_public_classes = event(
        "UID:secret\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
         SUMMARY:Secret\r\nCLASS:PRIVATE\r\nCLASS:PUBLIC\r\nCLASS:PUBLIC\r\n",
    );
    let zone = part(OWN_ZONE, "VTIMEZONE");
    let cases = [
        (
            "X- part",
            format!(
                "{WRAP_HEAD}BEGIN:X-CUSTOM\r\nX-FIELD:1\r\nEND:X-CUSTOM\r\n{public}{private}{WRAP_END}"
            ),
        ),
        (
            "VAVAILABILITY",
            format!(
                "{WRAP_HEAD}BEGIN:VAVAILABILITY\r\nUID:available\r\nEND:VAVAILABILITY\r\n{public}{private}{WRAP_END}"
            ),
        ),
        ("VALARM", wrap(&format!("{public}{with_alarm}"))),
        (
            "VTODO",
            wrap(&format!(
                "{public}{private}BEGIN:VTODO\r\nUID:task\r\nEND:VTODO\r\n"
            )),
        ),
        ("VTIMEZONE", wrap(&format!("{public}{private}{zone}"))),
        ("two calendars", wrap(&public) + &wrap(&private)),
        (
            "LF only",
            wrap(&format!("{public}{private}")).replace("\r\n", "\n"),
        ),
        (
            "leading BOM",
            format!("\u{feff}{}", wrap(&format!("{public}{private}"))),
        ),
        (
            "trailing blank lines",
            format!("{}\r\n\r\n", wrap(&format!("{public}{private}"))),
        ),
        (
            "two public classes",
            wrap(&format!("{public}{with_public_classes}")),
        ),
    ];
    for (name, source) in cases {
        let file = open(&source).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert!(!file.private_is_unclear(), "{name}");
        let two = file.events().iter().find(|e| e.uid() == "two").unwrap();
        let secret = file.events().iter().find(|e| e.uid() == "secret").unwrap();
        assert!(!two.is_private(), "{name}: other UID stays public");
        assert!(secret.is_private(), "{name}: private UID stays private");
    }
}

#[test]
fn a_damaged_file_without_a_private_mark_imports_as_before() {
    let source = wrap(&(public_two() + "END:VEVENT\r\n"));
    let file = open(&source).unwrap();
    let two = file.events().iter().find(|e| e.uid() == "two").unwrap();
    assert!(!two.is_private());
    assert!(!file.private_is_unclear());
}

#[test]
fn sound_files_mark_private_parts_and_leave_other_uids_public() {
    let cases = [
        ("missing", "", false),
        ("public", "CLASS:PUBLIC\r\n", false),
        ("private", "CLASS:PRIVATE\r\n", true),
        ("confidential", "CLASS:CONFIDENTIAL\r\n", true),
        ("unknown", "CLASS:X-SECRET\r\n", true),
        ("empty", "CLASS:\r\n", true),
        ("lower public", "CLASS:public\r\n", false),
        ("lower private", "CLASS:private\r\n", true),
        (
            "private then public",
            "CLASS:PRIVATE\r\nCLASS:PUBLIC\r\n",
            true,
        ),
        (
            "public then private",
            "CLASS:PUBLIC\r\nCLASS:PRIVATE\r\n",
            true,
        ),
        (
            "two public classes",
            "CLASS:PUBLIC\r\nCLASS:PUBLIC\r\n",
            false,
        ),
    ];
    for (name, lines, private) in cases {
        let source = wrap(&simple("one", &format!("SUMMARY:One\r\n{lines}")));
        let file = open(&source).unwrap();
        assert_eq!(file.events().len(), 1, "{name}");
        assert_eq!(file.events()[0].is_private(), private, "{name}");
        assert!(!file.private_is_unclear(), "{name}");
    }

    let alarm = open(&wrap(&simple(
        "one",
        "SUMMARY:One\r\nBEGIN:VALARM\r\nUID:alarm\r\nACTION:DISPLAY\r\n\
         TRIGGER:-PT5M\r\nCLASS:PRIVATE\r\nEND:VALARM\r\n",
    )))
    .unwrap();
    assert!(alarm.events()[0].is_private());
    assert!(!alarm.private_is_unclear());

    let changed = simple("one", "SUMMARY:One\r\nRRULE:FREQ=DAILY;COUNT=2\r\n")
        + &event(
            "UID:one\r\nDTSTAMP:20270101T000000Z\r\nRECURRENCE-ID:20270302T090000Z\r\n\
             DTSTART:20270302T090000Z\r\nSUMMARY:One\r\nCLASS:PRIVATE\r\n",
        );
    let file = open(&wrap(&changed)).unwrap();
    assert_eq!(file.events().len(), 1);
    assert!(file.events()[0].is_private(), "private changed day");

    let repeated =
        simple("one", "SUMMARY:One\r\n") + &simple("one", "SUMMARY:Again\r\nCLASS:PRIVATE\r\n");
    let file = open(&wrap(&repeated)).unwrap();
    assert_eq!(file.events().len(), 1);
    assert!(file.events()[0].is_private(), "private repeated part");
    assert!(!file.private_is_unclear());

    let other = open(&wrap(
        &(simple("one", "SUMMARY:One\r\n") + &simple("two", "SUMMARY:Two\r\nCLASS:PRIVATE\r\n")),
    ))
    .unwrap();
    assert!(
        !other
            .events()
            .iter()
            .find(|e| e.uid() == "one")
            .unwrap()
            .is_private()
    );
    assert!(
        other
            .events()
            .iter()
            .find(|e| e.uid() == "two")
            .unwrap()
            .is_private()
    );
}

#[test]
fn a_uid_with_a_trailing_space_stays_a_different_uid() {
    let spaced = event(
        "UID:two \r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270302T090000Z\r\n\
         SUMMARY:Secret\r\nCLASS:PRIVATE\r\n",
    );
    let file = open(&wrap(&(public_two() + &spaced))).unwrap();
    let two = file.events().iter().find(|e| e.uid() == "two").unwrap();
    let spaced = file.events().iter().find(|e| e.uid() == "two ").unwrap();
    assert!(!two.is_private());
    assert!(spaced.is_private());
    let file = open(&wrap(
        &(event(
            "UID:two \r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270301T090000Z\r\n\
             SUMMARY:Public\r\n",
        ) + &private_two("20270302", "")),
    ))
    .unwrap();
    let spaced = file.events().iter().find(|e| e.uid() == "two ").unwrap();
    let two = file.events().iter().find(|e| e.uid() == "two").unwrap();
    assert!(!spaced.is_private());
    assert!(two.is_private());
}

#[test]
fn a_damaged_file_with_a_private_mark_marks_every_event() {
    let source = wrap(
        &(simple("other", "SUMMARY:Other\r\n")
            + &simple("two", "SUMMARY:Public\r\n")
            + "BEGIN:VEVENT\r\nUID:secret\r\nDTSTAMP:20270101T000000Z\r\n\
           DTSTART:20270302T090000Z\r\nSUMMARY:Secret\r\nCLASS:PRIVATE\r\nEND:VEVNT\r\n"),
    );
    let file = open(&source).unwrap();
    assert!(file.private_is_unclear());
    assert_eq!(file.events().len(), 2);
    assert!(file.events().iter().all(FileEvent::is_private));
}

#[test]
fn open_parts_stop_at_one_hundred() {
    // The depth counts every open component, including the calendar itself.
    let nested = |depth: usize, private: bool| {
        let mut source = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n".to_owned();
        if private {
            source.push_str("CLASS:PRIVATE\r\n");
        }
        for _ in 1..depth {
            source.push_str("BEGIN:X-NESTED\r\n");
        }
        for _ in 1..depth {
            source.push_str("END:X-NESTED\r\n");
        }
        source.push_str("END:VCALENDAR\r\n");
        source
    };
    for private in [false, true] {
        let file = open(&nested(100, private)).unwrap();
        assert_eq!(file.private_is_unclear(), private);
        assert_eq!(
            open(&nested(101, private)).unwrap_err(),
            BadFile::TooLarge,
            "private={private}"
        );
    }
}
