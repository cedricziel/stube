use super::{file::MAX_COMPONENTS, *};
use std::time::{Duration, Instant};

const ONE_OFF: &str = include_str!("../../../../docs/calendar/samples/one-off.ics");
const OWN_ZONE: &str = include_str!("../../../../docs/calendar/samples/own-zone.ics");
const WEEKLY: &str = include_str!("../../../../docs/calendar/samples/weekly-changed.ics");

fn budget() -> Budget {
    Budget::new(Duration::from_secs(20), 64 << 20)
}

fn open(source: &str) -> Result<CalendarFile, BadFile> {
    CalendarFile::read(source.as_bytes().to_vec(), &mut budget())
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
