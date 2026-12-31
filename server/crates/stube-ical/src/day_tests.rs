use super::*;
use crate::guard::FOLLOWED;
use jiff::Timestamp;
use std::{fmt::Write as _, fs, path::Path};

const SAMPLES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/calendar/samples"
);

fn window(from: &str, to: &str, zone: &str) -> Window {
    Window::days(from, to, zone).unwrap()
}

fn spring() -> Window {
    window("2027-03-01", "2027-05-01", "Europe/Berlin")
}

fn shown(moment: Moment) -> String {
    match moment {
        Moment::Day(day) => day.to_string(),
        Moment::Time(at) => at.to_string(),
    }
}

fn sample(name: &str) -> String {
    fs::read_to_string(Path::new(SAMPLES).join(format!("{name}.ics"))).unwrap()
}

/// Without a limit on time.
fn occurrences(source: &str, window: &Window) -> Option<Vec<Occurrence>> {
    let hour = std::time::Duration::from_secs(3_600);
    super::occurrences(source, window, &Budget::new(hour, 0))
}

/// One event with these lines besides the required ones.
fn event(lines: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\nSUMMARY:One\r\n{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        lines.replace('\n', "\r\n")
    )
}

fn starts(source: &str, window: &Window) -> Vec<String> {
    assert!(Resource::parse(source).is_some());
    occurrences(source, window)
        .unwrap()
        .iter()
        .map(|day| shown(day.start))
        .collect()
}

#[test]
fn days_match_the_independent_reader() {
    // RFC 5545 gives each day of a series the same exact length (section 3.8.5.3). The
    // independent reader keeps the time on the clock instead, where the clock changes.
    let exact = [
        ("2027-03-28T01:15:00Z", "2027-03-28T02:15:00Z"),
        ("2027-03-29T04:00:00Z", "2027-03-29T05:00:00Z"),
    ];
    let table = fs::read_to_string(Path::new(SAMPLES).join("days.tsv")).unwrap();
    let mut wrong = Vec::new();
    let mut samples = 0;
    for file in fs::read_dir(SAMPLES).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        if path.extension().unwrap() != "ics" {
            continue;
        }
        samples += 1;
        let mut expected: Vec<_> = table
            .lines()
            .filter_map(|line| line.strip_prefix(&format!("{name}\t")))
            .map(str::to_owned)
            .collect();
        for (theirs, ours) in exact {
            if name == "clock-gap" || name == "overnight" {
                for line in &mut expected {
                    *line = line.replace(&format!("\t{theirs}\t"), &format!("\t{ours}\t"));
                }
            }
        }
        let source = sample(&name);
        assert!(Resource::parse(&source).is_some(), "{name}");
        let mut found: Vec<_> = occurrences(&source, &spring())
            .unwrap()
            .iter()
            .map(|day| format!("{}\t{}\t{}", shown(day.start), shown(day.end), day.title))
            .collect();
        found.sort();
        if found != expected {
            wrong.push((name, found, expected));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(samples, 20);
}

#[test]
fn each_day_says_what_it_is() {
    let days = occurrences(&sample("weekly-changed"), &spring()).unwrap();
    assert!(days.iter().all(|day| day.repeats && !day.too_often));
    let changed: Vec<_> = days.iter().filter(|day| day.changed).collect();
    assert_eq!(changed.len(), 2);
    assert_eq!(changed[0].title, "Swimming (other pool)");
    // The day keeps the identity of the series, not the time it moved to.
    assert_ne!(
        changed[0].recurrence_id.as_deref(),
        Some(&*shown(changed[0].start))
    );

    let one = &occurrences(
        &sample("one-off"),
        &window("2027-01-01", "2028-01-01", "UTC"),
    )
    .unwrap()[0];
    assert!(!one.repeats && !one.changed && one.recurrence_id.is_none());

    let long = event(&format!(
        "DTSTART:20270301T080000Z\nLOCATION:{}",
        "ä".repeat(300)
    ));
    let place = occurrences(&long, &spring()).unwrap()[0]
        .place
        .clone()
        .unwrap();
    assert_eq!(place.chars().count(), 255);
    assert!(place.ends_with('…'));
}

#[test]
fn a_series_says_which_day_is_its_first() {
    let first = |source: &str, window: &Window| {
        let days = occurrences(source, window).unwrap();
        let first = days.iter().filter(|day| day.first);
        first.map(|day| shown(day.start)).collect::<Vec<_>>()
    };
    let march = |day: &str| {
        let next = window(day, "2027-06-01", "America/New_York");
        [window("2027-03-01", "2027-06-01", "America/New_York"), next]
    };
    for (start, shown_as) in [
        ("DTSTART;VALUE=DATE:20270302", "2027-03-02"),
        ("DTSTART:20270302T090000Z", "2027-03-02T09:00:00Z"),
        ("DTSTART:20270302T090000", "2027-03-02T14:00:00Z"),
        (
            "DTSTART;TZID=Europe/Berlin:20270302T090000",
            "2027-03-02T08:00:00Z",
        ),
    ] {
        let source = event(&format!("{start}\r\nRRULE:FREQ=WEEKLY"));
        let [all, later] = march("2027-03-08");
        assert_eq!(first(&source, &all), [shown_as], "{start}");
        assert_eq!(first(&source, &later), [""; 0], "{start}");
        // An event that does not repeat has no other days.
        assert_eq!(first(&event(start), &all), [""; 0], "{start}");
    }
    let [all, _] = march("2027-03-08");
    // Also when it was changed.
    let moved = "END:VEVENT\r\nBEGIN:VEVENT\r\nUID:one\r\nDTSTAMP:20270101T000000Z\r\n\
                 RECURRENCE-ID:20270302T080000Z\r\nDTSTART:20270304T090000Z";
    let source = event(&format!(
        "DTSTART;TZID=Europe/Berlin:20270302T090000\r\nRRULE:FREQ=WEEKLY\r\n{moved}"
    ));
    assert_eq!(first(&source, &all), ["2027-03-04T09:00:00Z"]);
}

#[test]
fn a_window_starts_and_ends_at_midnight_of_its_zone() {
    let late = event("DTSTART:20270314T230000Z\nDTEND:20270315T010000Z");
    for (from, to, zone, found) in [
        ("2027-03-14", "2027-03-15", "UTC", 1),
        ("2027-03-14", "2027-03-15", "Europe/Berlin", 0),
        // It is still going on when the window starts.
        ("2027-03-15", "2027-03-16", "UTC", 1),
        ("2027-03-16", "2027-03-17", "UTC", 0),
    ] {
        assert_eq!(
            starts(&late, &window(from, to, zone)).len(),
            found,
            "{from} {zone}"
        );
    }
    // An all-day event is on its day everywhere.
    let day = event("DTSTART;VALUE=DATE:20270315");
    for zone in ["Pacific/Kiritimati", "America/Los_Angeles"] {
        assert_eq!(
            starts(&day, &window("2027-03-15", "2027-03-16", zone)),
            ["2027-03-15"]
        );
        for (from, to) in [("2027-03-16", "2027-03-17"), ("2027-03-14", "2027-03-15")] {
            assert_eq!(starts(&day, &window(from, to, zone)).len(), 0);
        }
    }
    for (from, to, zone) in [
        ("2027-03-01", "2027-03-01", "UTC"),
        ("2027-03-02", "2027-03-01", "UTC"),
        ("2027-01-01", "2028-02-06", "UTC"),
        ("20270301", "20270302", "UTC"),
        ("2027-02-30", "2027-03-02", "UTC"),
        ("2027-03-01", "2027-03-02", "Mars/Base"),
        ("2027-03-01", "2027-03-02", "+01:00"),
        ("2027-03-01", "2027-03-02", ""),
    ] {
        assert!(Window::days(from, to, zone).is_none(), "{from} {to} {zone}");
    }
    assert!(Window::days("2027-01-01", "2028-02-05", "UTC").is_some());
}

#[test]
fn a_window_can_be_open_on_either_side() {
    let daily = event("DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY;UNTIL=20270310T080000Z");
    let endless = event("DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY");
    let (early, late) = (Some("20270305T000000Z"), Some("20270320T000000Z"));
    for (from, to, ends, goes_on) in [
        (None, early, true, true),
        (early, late, true, true),
        (late, None, false, true),
        (None, None, true, true),
        (None, Some("20270301T080000Z"), false, false),
    ] {
        let window = Window::between(from, to).unwrap();
        let any = |source| !occurrences(source, &window).unwrap().is_empty();
        assert_eq!(
            (any(&daily), any(&endless)),
            (ends, goes_on),
            "{from:?} {to:?}"
        );
    }
    for (from, to) in [
        (late, early),
        (Some("20270305T000000"), None),
        (Some("2027-03-05"), None),
    ] {
        assert!(Window::between(from, to).is_none());
    }
}

#[test]
fn every_day_is_within_the_span() {
    let seconds = |moment| {
        match moment {
            Moment::Day(day) => day
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            Moment::Time(at) => at,
        }
        .as_second()
    };
    let year = window("2027-01-01", "2028-01-01", "Pacific/Kiritimati");
    let mut sources: Vec<_> = fs::read_dir(SAMPLES)
        .unwrap()
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .filter(|text| text.starts_with("BEGIN"))
        .collect();
    sources.extend(
        [
            "DTSTART:20270301T080000Z\nDURATION:P40D",
            "DTSTART:20270301T080000Z\nRRULE:FREQ=WEEKLY;INTERVAL=3;BYDAY=SU;COUNT=9",
            "DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY;COUNT=30;INTERVAL=5",
            "DTSTART:20270301T080000Z\nRDATE;VALUE=PERIOD:20270801T080000Z/P20D,20270201T000000Z/20270301T000000Z",
        ]
        .map(event),
    );
    let mut found = 0;
    for source in sources {
        let span = Resource::parse(&source).unwrap().span().unwrap();
        let days = occurrences(&source, &year).unwrap();
        found += days.len();
        for day in days {
            assert!(span.first <= seconds(day.start), "{source}");
            assert!(
                span.last.is_none_or(|last| last >= seconds(day.end)),
                "{source}"
            );
        }
    }
    assert!(found > 50, "{found}");
    let last = |lines: &str| Resource::parse(&event(lines)).unwrap().span().unwrap().last;
    let day = |day: i64| (20_513 + day) * 86_400;
    assert_eq!(last("DTSTART:20260301T000000Z"), Some(day(0) + 3 * 86_400));
    for (rule, ends) in [
        ("FREQ=DAILY", false),
        ("FREQ=MONTHLY;COUNT=2", false),
        ("FREQ=DAILY;COUNT=2;BYMONTH=2", false),
        ("FREQ=DAILY;COUNT=2", true),
        ("FREQ=MONTHLY;UNTIL=20270401", true),
    ] {
        let span = last(&format!("DTSTART:20260301T000000Z\nRRULE:{rule}"));
        assert_eq!(span.is_some(), ends, "{rule}");
    }
}

#[test]
fn times_are_shown_by_the_clocks_of_the_window() {
    let window = spring();
    let time = |text: &str| Moment::Time(text.parse().unwrap());
    assert_eq!(
        window.show(time("2027-03-27T08:00:00Z")),
        "2027-03-27T09:00:00+01:00"
    );
    assert_eq!(
        window.show(time("2027-03-28T07:00:00Z")),
        "2027-03-28T09:00:00+02:00"
    );
    assert_eq!(
        window.show(Moment::Day("2027-03-28".parse().unwrap())),
        "2027-03-28"
    );
}

#[test]
fn refuses_to_expand_a_rule_with_too_many_steps() {
    let window = spring();
    FOLLOWED.set(0);
    for rule in [
        // First, because the library would get to the end of this one without the limit.
        "FREQ=HOURLY;BYSECOND=0,1,2,3,4,5,6,7,8,9",
        "FREQ=SECONDLY",
        "FREQ=MINUTELY",
        "FREQ=SECONDLY;COUNT=4000000000",
        "FREQ=SECONDLY;INTERVAL=7;BYMONTH=2;BYMONTHDAY=30",
        "FREQ=MINUTELY;BYMONTH=2;BYMONTHDAY=30",
    ] {
        let days = occurrences(
            &event(&format!("DTSTART:19700101T000000Z\nRRULE:{rule}")),
            &window,
        )
        .unwrap();
        assert!(FOLLOWED.get() <= 50_000, "{rule} {}", FOLLOWED.get());
        assert_eq!(days.len(), 1, "{rule}");
        assert!(days[0].too_often && days[0].repeats, "{rule}");
        assert_eq!(shown(days[0].start), "1970-01-01T00:00:00Z", "{rule}");
    }
    let hours = (0..24).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let sixty = (0..60).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let within = format!("FREQ=YEARLY;BYHOUR={hours};BYMINUTE={sixty};BYSECOND={sixty}");
    let many = format!("FREQ=DAILY;BYHOUR={}", vec!["1"; 1_001].join(","));
    let recent = "FREQ=MINUTELY;INTERVAL=10".to_owned();
    for rule in [within, many, recent] {
        let source = event(&format!("DTSTART:20270201T000000Z\nRRULE:{rule}"));
        assert!(occurrences(&source, &window).unwrap()[0].too_often);
    }
    // A shifted series must not send the search thousands of years ahead.
    let far = event("DTSTART:20270201T000000Z\nRRULE:FREQ=DAILY").replace(
        "END:VCALENDAR",
        "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID;RANGE=THISANDFUTURE:20270202T000000Z\r\nDTSTART:99990101T000000Z\r\nEND:VEVENT\r\nEND:VCALENDAR",
    );
    assert!(occurrences(&far, &window).unwrap()[0].too_often);
    // All of them together, as most are refused before the library follows them.
    assert!(FOLLOWED.get() <= 50_000, "{}", FOLLOWED.get());
}

#[test]
fn stops_after_the_time_or_byte_budget() {
    let hour = std::time::Duration::from_secs(3_600);
    let mut bytes = Budget::new(hour, 10);
    assert!(bytes.take("12345"));
    assert!(!bytes.take("123456"));
    assert!(!bytes.take("1"));
    assert!(!Budget::new(std::time::Duration::ZERO, 10).take("1"));
}

#[test]
fn ordinary_rules_of_decades_are_expanded() {
    for (rule, found) in [
        ("FREQ=DAILY", 61),
        ("FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU", 1),
        ("FREQ=WEEKLY;BYDAY=MO,WE;BYHOUR=9,15", 36),
        ("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", 2),
        // These end long before the window, however often they repeat.
        ("FREQ=SECONDLY;UNTIL=19700102T000000Z", 0),
        ("FREQ=SECONDLY;COUNT=10", 0),
        ("FREQ=DAILY;UNTIL=19600101T000000Z", 0),
        // February has no 30th.
        ("FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30", 0),
    ] {
        let source = event(&format!("DTSTART:19700101T090000Z\nRRULE:{rule}"));
        assert_eq!(starts(&source, &spring()).len(), found, "{rule}");
    }
}

#[test]
fn a_zone_from_the_file_changes_its_clocks() {
    let source = |name: &str, lines: &str| {
        event(&lines.replace("ZONE", name)).replace(
            "BEGIN:VEVENT",
            &format!(
                "BEGIN:VTIMEZONE\r\nTZID:{name}\r\n\
                 BEGIN:STANDARD\r\nDTSTART:19961027T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
                 RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
                 BEGIN:DAYLIGHT\r\nDTSTART:19810329T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
                 RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT"
            ),
        )
    };
    let away = window("2027-01-01", "2028-01-01", "Asia/Tokyo");
    for lines in [
        "DTSTART;TZID=ZONE:20270327T023000\nDTEND;TZID=ZONE:20270327T033000\nRRULE:FREQ=DAILY;COUNT=3",
        "DTSTART;TZID=ZONE:20271030T023000\nDURATION:PT1H\nRRULE:FREQ=DAILY;UNTIL=20271101T013000Z",
        "DTSTART;TZID=ZONE:20270601T090000\nRDATE;TZID=ZONE:20271101T090000,20271201T100000",
        "DTSTART;TZID=ZONE:20270601T090000\nRRULE:FREQ=MONTHLY;COUNT=7\nEXDATE:20271101T080000Z",
        "DTSTART;TZID=ZONE:20270328T023000\nDTEND;TZID=ZONE:20270328T050000",
    ] {
        let read = |name| occurrences(&source(name, lines), &away).unwrap();
        let (own, known) = (read("Our own zone"), read("Europe/Berlin"));
        assert_ne!(own.len(), 0);
        assert_eq!(own, known, "{lines}");
        assert_eq!(own[0].first, own[0].repeats, "{lines}");
    }
    // Without the changes the times would be wrong, so the event counts as unreadable.
    let single = source("Our own zone", "DTSTART;TZID=ZONE:20270327T023000");
    let broken = single.replace("TZOFFSETFROM", "X-TZOFFSETFROM");
    assert!(occurrences(&broken, &away).is_none());
    let late = Budget::new(std::time::Duration::ZERO, 0);
    assert!(super::occurrences(&single, &away, &late).is_none());
    // One that only takes too much work is shown, near its day, so that it can be deleted.
    let costly = single.replace("FREQ=YEARLY", "FREQ=SECONDLY");
    let days = occurrences(&costly, &away).unwrap();
    assert!(days.len() == 1 && days[0].too_often && !days[0].repeats);
    let later = window("2027-05-01", "2027-06-01", "Asia/Tokyo");
    assert_eq!(occurrences(&costly, &later).unwrap(), []);
}

#[test]
fn hostile_text_never_panics() {
    let window = spring();
    for lines in [
        "DTSTART:99991231T235959Z\nDURATION:P99999999W",
        "DTSTART:00010101T000000Z\nDURATION:-P9999W",
        "DTSTART:20270301T000000Z\nDTEND:20260301T000000Z",
        "DTSTART:20270301T000000Z\nRRULE:FREQ=DAILY;BYDAY=99MO;BYMONTH=77;BYSETPOS=-999",
        "DTSTART:20270301T000000Z\nRRULE:nonsense",
        "DTSTART;TZID=\"\":20270301T000000\nRRULE:FREQ=DAILY;COUNT=0",
        "DTSTART;VALUE=DATE:20270230",
        "DTSTART;VALUE=DATE:20270301\nRRULE:FREQ=WEEKLY;BYWEEKNO=53,-53;BYYEARDAY=366",
    ] {
        for day in occurrences(&event(lines), &window).unwrap_or_default() {
            assert!(day.at < Timestamp::MAX, "{lines}");
        }
    }
}

/// A daily series with this many changed days, all moved to `start` and with these lines.
fn changed_days(count: usize, start: &str, extra: &str) -> String {
    let mut source = event("DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY");
    source.truncate(source.len() - "END:VCALENDAR\r\n".len());
    let first = jiff::civil::date(2027, 3, 2);
    for day in first.series(jiff::Span::new().days(1)).take(count) {
        let original = day.strftime("%Y%m%d");
        write!(
            source,
            "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:{original}T080000Z\r\n\
             DTSTART:{start}\r\n{extra}\r\nEND:VEVENT\r\n"
        )
        .unwrap();
    }
    source + "END:VCALENDAR\r\n"
}

/// An event in a zone that the file defines with this many parts.
fn zone_of(parts: usize) -> String {
    let part = "BEGIN:STANDARD\r\nDTSTART:00010101T000000\r\nTZOFFSETFROM:+0000\r\nTZOFFSETTO:+0100\r\n\
                RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30\r\nEND:STANDARD\r\n";
    event("DTSTART;TZID=Own:20270301T080000").replace(
        "BEGIN:VEVENT",
        &format!(
            "BEGIN:VTIMEZONE\r\nTZID:Own\r\n{}END:VTIMEZONE\r\nBEGIN:VEVENT",
            part.repeat(parts)
        ),
    )
}

#[test]
fn one_event_costs_no_more_than_one_limit() {
    let window = spring();
    let never = "RRULE:FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30";
    let series = event(&format!(
        "DTSTART:19700101T080000Z\n{}",
        vec![never; 2_000].join("\n")
    ));
    let yearly = "RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30";
    for (name, source, too_often) in [
        // Rules of changed days are not followed at all.
        (
            "changed days",
            changed_days(2_000, "19400101T080000Z", never),
            false,
        ),
        (
            "since year 1",
            changed_days(1_990, "00010101T080000Z", yearly),
            false,
        ),
        ("one series", series, true),
        ("one zone", zone_of(2_800), true),
    ] {
        assert!(Resource::parse(&source).is_some(), "{name}");
        // Counted, because a clock also measures how busy the machine is.
        FOLLOWED.set(0);
        let days = occurrences(&source, &window).unwrap();
        let followed = FOLLOWED.get();
        assert!(followed <= 50_000, "{name} {followed}");
        // Always shown, so that a person can find and delete it.
        assert_eq!(days.len(), 1, "{name}");
        assert_eq!(days[0].too_often, too_often, "{name}");
    }
}

#[test]
fn a_changed_day_does_not_repeat() {
    let changed = |extra: &str| {
        event("DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY;COUNT=6").replace(
            "END:VCALENDAR",
            &format!(
                "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:20270303T080000Z\r\n\
                 DTSTART:20270303T100000Z\r\n{extra}END:VEVENT\r\nEND:VCALENDAR"
            ),
        )
    };
    let plain = occurrences(&changed(""), &spring()).unwrap();
    assert_eq!(plain.len(), 6);
    for extra in [
        "RRULE:FREQ=DAILY;COUNT=6\r\n",
        "RDATE:20270401T080000Z,20270402T080000Z\r\n",
        "RRULE:FREQ=SECONDLY\r\n",
    ] {
        let source = changed(extra);
        assert_eq!(occurrences(&source, &spring()).unwrap(), plain, "{extra}");
    }
}

#[test]
fn a_date_alone_names_the_day_of_a_timed_series() {
    let zone = "DTSTART;TZID=America/New_York:20270301T200000";
    for (lines, left) in [
        // 20:00 in New York is the next day in UTC and in Berlin.
        (
            format!("{zone}\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE;VALUE=DATE:20270302,20270303"),
            2,
        ),
        (
            format!("{zone}\nRRULE:FREQ=DAILY;COUNT=4;BYHOUR=9,20\nEXDATE;VALUE=DATE:20270302"),
            2,
        ),
        (
            format!("{zone}\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE;VALUE=DATE:20270310"),
            4,
        ),
    ] {
        assert_eq!(starts(&event(&lines), &spring()).len(), left, "{lines}");
    }

    let moved = |range: &str| {
        event(&format!("{zone}\nRRULE:FREQ=DAILY;COUNT=4")).replace(
            "END:VCALENDAR",
            &format!(
                "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID;VALUE=DATE{range}:20270302\r\n\
                 DTSTART;TZID=America/New_York:20270302T210000\r\nEND:VEVENT\r\nEND:VCALENDAR"
            ),
        )
    };
    let hours = |range: &str| -> Vec<_> {
        let days = occurrences(&moved(range), &spring()).unwrap();
        days.iter()
            .map(|day| (shown(day.start), day.changed, day.recurrence_id.clone()))
            .collect()
    };
    let one = hours("");
    assert_eq!(one.len(), 4, "{one:?}");
    let changed = (
        "2027-03-03T02:00:00Z".into(),
        true,
        Some("2027-03-03T01:00:00Z".into()),
    );
    assert_eq!(one[1], changed);
    assert_eq!(one[2].0, "2027-03-04T01:00:00Z");
    let later = hours(";RANGE=THISANDFUTURE");
    assert_eq!((later.len(), &*later[2].0), (4, "2027-03-04T02:00:00Z"));
}

#[test]
fn cancelled_series_and_cancelled_day() {
    let series = event("DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY;COUNT=3\nSTATUS:CANCELLED");
    let days = occurrences(&series, &spring()).unwrap();
    assert_eq!(days.len(), 3);
    assert!(days.iter().all(|day| day.cancelled), "{days:?}");

    let normal = event("DTSTART:20270301T080000Z\nRRULE:FREQ=DAILY;COUNT=3");
    let cancelled_day = normal.replace(
        "END:VCALENDAR",
        "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:20270302T080000Z\r\n\
         DTSTART:20270302T080000Z\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR",
    );
    let days = occurrences(&cancelled_day, &spring()).unwrap();
    assert_eq!(days.len(), 3);
    assert_eq!(
        days.iter().map(|day| day.cancelled).collect::<Vec<_>>(),
        [false, true, false]
    );
}
