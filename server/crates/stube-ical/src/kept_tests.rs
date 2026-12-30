//! What a change does not name stays: every other day of the event, at its exact time.
use super::*;
use crate::guard::FOLLOWED;
use std::{fs, path::Path, time::Duration};

const SAMPLES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/calendar/samples"
);

fn now() -> Timestamp {
    "2027-01-01T12:00:00Z".parse().unwrap()
}

/// One event with these lines, and parts for days that were changed.
fn event(lines: &str, changed: &[&str]) -> String {
    let mut source = "BEGIN:VCALENDAR\nVERSION:2.0\n".to_owned();
    for lines in std::iter::once(&lines).chain(changed) {
        source.push_str("BEGIN:VEVENT\nUID:one\nSUMMARY:One\n");
        source.push_str(lines);
        source.push_str("\nEND:VEVENT\n");
    }
    source.push_str("END:VCALENDAR\n");
    let source = source.replace('\n', "\r\n");
    assert!(Resource::parse(&source).is_some(), "{source}");
    source
}

/// Which day, when it starts, when it ends, and its title.
type Shown = (Option<String>, String, String, String);

/// The days of 2027, as someone in this zone sees them.
fn days_in(source: &str, zone: &str) -> Vec<Shown> {
    let window = Window::days("2027-01-01", "2028-01-15", zone).unwrap();
    let mut days: Vec<_> =
        occurrences(source, &window, &Budget::new(Duration::from_secs(3_600), 0))
            .unwrap()
            .into_iter()
            .map(|day| {
                assert!(!day.too_often);
                let (start, end) = (window.show(day.start), window.show(day.end));
                (day.recurrence_id, start, end, day.title)
            })
            .collect();
    days.sort();
    days
}

fn starts(source: &str, zone: &str) -> Vec<String> {
    let mut starts: Vec<_> = days_in(source, zone).into_iter().map(|day| day.1).collect();
    starts.sort();
    starts
}

fn times(start: &str, end: &str, zone: &str) -> Change {
    Change {
        start: Point::time(start, Some(zone)),
        end: Point::time(end, Some(zone)),
        ..Change::default()
    }
}

fn title() -> Change {
    Change {
        title: Some("New".into()),
        ..Change::default()
    }
}

fn faults(refusal: &Refusal) -> Vec<&'static str> {
    match refusal {
        Refusal::Fields(faults) => faults.iter().map(|fault| fault.field).collect(),
        _ => panic!("{refusal:?}"),
    }
}

/// Events in which a clock change, a zone or another program makes a day hard to name.
fn hard() -> Vec<String> {
    let berlin = |start: &str, rest: &str| {
        event(&format!("DTSTART;TZID=Europe/Berlin:{start}\n{rest}"), &[])
    };
    vec![
        berlin(
            "20271028T220000",
            "DTEND;TZID=Europe/Berlin:20271029T030000\nRRULE:FREQ=DAILY;COUNT=5",
        ),
        berlin("20271029T013000", "DURATION:PT2H\nRRULE:FREQ=DAILY;COUNT=4"),
        berlin(
            "20271029T024500",
            "DURATION:PT30M\nRRULE:FREQ=DAILY;COUNT=4",
        ),
        berlin(
            "20271029T023000",
            "DTEND;TZID=Europe/Berlin:20271030T023000\nRRULE:FREQ=DAILY;COUNT=4",
        ),
        berlin("20270326T013000", "DURATION:PT1H\nRRULE:FREQ=DAILY;COUNT=4"),
        // Added at 02:30 for the second time that night.
        berlin(
            "20271029T023000",
            "DURATION:PT30M\nRRULE:FREQ=DAILY;COUNT=4\nRDATE:20271031T013000Z",
        ),
        berlin(
            "20270326T180000",
            "DURATION:PT1H\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20270625T160000Z",
        ),
        event(
            "DTSTART;TZID=W. Europe Standard Time:20270305T200000\nRRULE:FREQ=WEEKLY;COUNT=3",
            &[],
        ),
        event(
            "DTSTART;VALUE=DATE:20270305\nRRULE:FREQ=WEEKLY;COUNT=3",
            &[
                "RECURRENCE-ID;VALUE=DATE:20270312\nDTSTART;TZID=Europe/Berlin:20270313T100000\nDTEND;TZID=Europe/Berlin:20270313T110000",
            ],
        ),
        event(
            "DTSTART;TZID=Europe/Berlin:20270305T100000\nRRULE:FREQ=DAILY;COUNT=3",
            &["RECURRENCE-ID:20270306T100000\nDTSTART;TZID=America/New_York:20270306T120000"],
        ),
        event(
            "DTSTART:20270305T100000\nRRULE:FREQ=DAILY;COUNT=3",
            &["RECURRENCE-ID:20270306T100000\nDTSTART;TZID=America/New_York:20270306T120000"],
        ),
    ]
}

fn samples() -> Vec<String> {
    fs::read_dir(SAMPLES)
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "ics"))
        .map(|path| fs::read_to_string(Path::new(&path)).unwrap())
        .chain(hard())
        .collect()
}

/// Without the titles, which the change is about.
fn when(source: &str, zone: &str) -> Vec<(Option<String>, String, String)> {
    days_in(source, zone)
        .into_iter()
        .map(|(id, start, end, _)| (id, start, end))
        .collect()
}

/// A change that names neither times nor the repeat moves no day, for anyone.
#[test]
fn other_changes_keep_every_time() {
    const ZONES: [&str; 2] = ["Europe/Berlin", "America/New_York"];
    let mut changed_days = 0;
    for source in samples() {
        let before = ZONES.map(|zone| when(&source, zone));
        let ids = days_in(&source, "UTC").into_iter().filter_map(|day| day.0);
        for id in std::iter::once(None).chain(ids.map(Some)) {
            let changed = match change(&source, id.as_deref(), now(), &title()) {
                Ok(changed) => changed,
                // One day that speaks for all later ones, or no series to change.
                Err(refusal) => {
                    assert!(
                        source.contains("THISANDFUTURE") || id.is_none(),
                        "{id:?} {refusal:?} {source}"
                    );
                    continue;
                }
            };
            assert!(Resource::parse(&changed).is_some());
            assert_eq!(
                ZONES.map(|zone| when(&changed, zone)),
                before,
                "{id:?} {changed}"
            );
            if let Some(id) = &id {
                let new = days_in(&changed, "UTC")
                    .into_iter()
                    .filter(|day| day.3 == "New");
                assert_eq!(new.map(|day| day.0).collect::<Vec<_>>(), [Some(id.clone())]);
                // Asked for again, nothing is left to do.
                assert_eq!(
                    change(&changed, Some(id), now(), &title()).unwrap(),
                    changed
                );
                changed_days += 1;
            }
            // Deleting takes this day only.
            if let Some(id) = &id {
                let left = delete_day(&source, id, now()).unwrap();
                for (zone, before) in ZONES.iter().zip(&before) {
                    let after = left
                        .as_deref()
                        .map(|left| when(left, zone))
                        .unwrap_or_default();
                    let mut expected = before.clone();
                    expected.retain(|day| day.0.as_ref() != Some(id));
                    assert_eq!(after, expected, "{id} {zone} {source}");
                }
            }
        }
    }
    assert!(changed_days > 90, "{changed_days}");
}

/// An event that moves within its first date keeps the number of its days.
#[test]
fn a_new_time_keeps_the_number_of_days() {
    let mut moved = 0;
    for source in samples() {
        let Ok(Details { fields, .. }) = details(&source, None) else {
            continue;
        };
        let (Point::Time(start, zone), Point::Time(end, end_zone)) = (&fields.start, &fields.end)
        else {
            continue;
        };
        for minutes in [-55, 55, 180] {
            let later = |clock: &jiff::civil::DateTime| {
                clock
                    .checked_add(jiff::Span::new().minutes(minutes))
                    .unwrap()
            };
            if later(start).date() != start.date() {
                continue;
            }
            for zone in [
                zone.clone(),
                zone.as_ref().map(|_| "America/New_York".to_owned()),
            ] {
                let same = zone.is_none() || zone.as_deref() == end_zone.as_deref();
                let edit = Change {
                    start: Some(Point::Time(later(start), zone.clone())),
                    end: Some(Point::Time(
                        later(end),
                        if same { end_zone.clone() } else { zone.clone() },
                    )),
                    ..Change::default()
                };
                let changed = match change(&source, None, now(), &edit) {
                    Ok(changed) => changed,
                    Err(Refusal::ChangedDays(_)) => continue,
                    Err(refusal) => {
                        // The clock change can swallow a short event, and it says so.
                        assert_eq!(faults(&refusal), ["end"], "{source}");
                        continue;
                    }
                };
                assert_eq!(
                    days_in(&changed, "UTC").len(),
                    days_in(&source, "UTC").len(),
                    "{minutes} {zone:?} {changed}"
                );
                moved += 1;
            }
        }
    }
    assert!(moved > 50, "{moved}");
}

#[test]
fn a_later_time_keeps_the_last_day_of_a_rule() {
    let source = |until: &str| {
        event(
            &format!(
                "DTSTART;TZID=Europe/Berlin:20270326T180000\nDTEND;TZID=Europe/Berlin:20270326T190000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL={until}"
            ),
            &[],
        )
    };
    let dates = |source: &str| -> Vec<_> {
        starts(source, "Europe/Berlin")
            .iter()
            .map(|start| start[..10].to_owned())
            .collect()
    };
    let all = ["2027-03-26", "2027-04-30", "2027-05-28", "2027-06-25"];
    for (until, last) in [
        ("20270625T160000Z", 4),
        ("20270625T215959Z", 4),
        // Before the event starts on that date, so that day never happened.
        ("20270625T100000Z", 3),
    ] {
        let source = source(until);
        assert_eq!(dates(&source), all[..last], "{until}");
        for (from, to, zone) in [
            (
                "2027-03-26T19:00:00",
                "2027-03-26T20:00:00",
                "Europe/Berlin",
            ),
            (
                "2027-03-26T09:00:00",
                "2027-03-26T10:00:00",
                "Europe/Berlin",
            ),
            (
                "2027-03-26T12:00:00",
                "2027-03-26T13:00:00",
                "America/New_York",
            ),
        ] {
            let changed = change(&source, None, now(), &times(from, to, zone)).unwrap();
            assert_eq!(dates(&changed), all[..last], "{until} {from} {changed}");
            assert!(changed.contains("RRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL="));
        }
    }
}

#[test]
fn a_rule_that_names_times_needs_a_new_one_with_a_new_time() {
    for rule in [
        "FREQ=DAILY;BYHOUR=20;BYMINUTE=0;COUNT=3",
        "FREQ=DAILY;BYMINUTE=0,30;COUNT=3",
        "FREQ=DAILY;BYSECOND=0;COUNT=3",
        "FREQ=HOURLY;INTERVAL=12;COUNT=3",
        "freq=minutely;interval=300;count=3",
    ] {
        let source = event(
            &format!("DTSTART;TZID=Europe/Berlin:20270305T200000\nRRULE:{rule}"),
            &[],
        );
        let edit = times(
            "2027-03-05T21:00:00",
            "2027-03-05T21:00:00",
            "Europe/Berlin",
        );
        assert_eq!(
            faults(&change(&source, None, now(), &edit).unwrap_err()),
            ["repeat"],
            "{rule}"
        );
        // A longer end moves no day.
        let longer = Change {
            end: Point::time("2027-03-05T21:00:00", Some("Europe/Berlin")),
            ..Change::default()
        };
        let changed = change(&source, None, now(), &longer).unwrap();
        assert_eq!(starts(&changed, "UTC"), starts(&source, "UTC"));
    }
}

/// The last date stays as the form shows it, also when the weekday passes it.
#[test]
fn a_later_weekday_keeps_the_last_date() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270302T170000\nRRULE:FREQ=WEEKLY;UNTIL=20270316T160000Z",
        &[],
    );
    assert_eq!(days_in(&source, "UTC").len(), 3);
    let edit = times(
        "2027-03-04T17:00:00",
        "2027-03-04T17:00:00",
        "Europe/Berlin",
    );
    let changed = change(&source, None, now(), &edit).unwrap();
    let Repeat::By(rule) = details(&changed, None).unwrap().fields.repeat else {
        panic!()
    };
    assert_eq!(rule.end, End::On(day("2027-03-16").unwrap()));
    assert_eq!(
        starts(&changed, "Europe/Berlin"),
        ["2027-03-04T17:00:00+01:00", "2027-03-11T17:00:00+01:00"]
    );
}

#[test]
fn a_changed_day_replaces_its_all_day_original() {
    let source = event(
        "DTSTART;VALUE=DATE:20270305\nRRULE:FREQ=WEEKLY;COUNT=3",
        &[
            "RECURRENCE-ID;VALUE=DATE:20270312\nDTSTART;TZID=Europe/Berlin:20270313T100000\nDTEND;TZID=Europe/Berlin:20270313T110000",
        ],
    );
    for (zone, moved) in [
        ("UTC", "2027-03-13T09:00:00+00:00"),
        ("America/New_York", "2027-03-13T04:00:00-05:00"),
        ("Pacific/Auckland", "2027-03-13T22:00:00+13:00"),
    ] {
        assert_eq!(
            starts(&source, zone),
            ["2027-03-05", moved, "2027-03-19"],
            "{zone}"
        );
    }
    let left = delete_day(&source, "2027-03-12", now()).unwrap().unwrap();
    assert_eq!(starts(&left, "UTC"), ["2027-03-05", "2027-03-19"]);
}

#[test]
fn an_event_without_days_is_gone() {
    for (rule, count) in [
        ("FREQ=MONTHLY;COUNT=2", 2),
        ("FREQ=YEARLY;COUNT=1", 1),
        ("FREQ=DAILY;BYDAY=FR,SA;COUNT=2", 2),
        ("FREQ=MONTHLY;BYDAY=1FR;COUNT=3", 3),
    ] {
        let mut source = event(&format!("DTSTART:20270305T200000Z\nRRULE:{rule}"), &[]);
        let ids: Vec<_> = days_in(&source, "UTC")
            .into_iter()
            .map(|day| day.0.unwrap())
            .collect();
        assert_eq!(ids.len(), count, "{rule}");
        for (at, id) in ids.iter().enumerate() {
            match delete_day(&source, id, now()).unwrap() {
                Some(left) => {
                    assert!(at + 1 < count, "{rule} {left}");
                    source = left;
                }
                None => assert_eq!(at + 1, count, "{rule}"),
            }
        }
    }
    // The next day comes in 300 years, or cannot be found within bounds.
    for rule in [
        "FREQ=YEARLY;INTERVAL=300;COUNT=2",
        "FREQ=DAILY;INTERVAL=2;BYMONTH=2;BYMONTHDAY=29;BYDAY=MO;COUNT=4",
        "FREQ=SECONDLY;INTERVAL=86400;BYDAY=FR,MO;COUNT=2000",
    ] {
        let source = event(&format!("DTSTART:20270305T200000Z\nRRULE:{rule}"), &[]);
        match delete_day(&source, "2027-03-05T20:00:00Z", now()) {
            Ok(left) => assert!(left.is_some(), "{rule}"),
            Err(refusal) => assert_eq!(faults(&refusal), ["recurrence_id"], "{rule}"),
        }
    }
}

#[test]
fn a_day_named_without_a_zone_is_a_day_of_the_series() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270305T100000\nRRULE:FREQ=DAILY;COUNT=3",
        &["RECURRENCE-ID:20270306T100000\nDTSTART;TZID=America/New_York:20270306T120000"],
    );
    let id = "2027-03-06T09:00:00Z";
    for zone in ["UTC", "America/New_York", "Europe/Berlin"] {
        let ids: Vec<_> = days_in(&source, zone)
            .into_iter()
            .map(|day| day.0.unwrap())
            .collect();
        assert_eq!(
            ids,
            ["2027-03-05T09:00:00Z", id, "2027-03-07T09:00:00Z"],
            "{zone}"
        );
    }
    assert_eq!(
        details(&source, Some(id)).unwrap().fields.start,
        Point::time("2027-03-06T12:00:00", Some("America/New_York")).unwrap()
    );
    let left = delete_day(&source, id, now()).unwrap().unwrap();
    assert_eq!(starts(&left, "UTC").len(), 2);
}

#[test]
fn a_day_that_was_changed_twice_is_one_day() {
    let of = |title: &str, from: &str| {
        format!("RECURRENCE-ID{from}\nDTSTART:20270306T110000Z\nX-A:{title}\nDESCRIPTION:{title}")
    };
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270305T100000\nRRULE:FREQ=DAILY;COUNT=3",
        &[
            &of("old", ";TZID=Europe/Berlin:20270306T100000"),
            &of("shown", ":20270306T090000Z"),
        ],
    );
    let id = "2027-03-06T09:00:00Z";
    assert_eq!(days_in(&source, "UTC").len(), 3);
    assert_eq!(
        details(&source, Some(id)).unwrap().fields.notes.as_deref(),
        Some("shown")
    );
    let changed = change(&source, Some(id), now(), &title()).unwrap();
    let titles: Vec<_> = days_in(&changed, "UTC")
        .into_iter()
        .map(|day| day.3)
        .collect();
    assert_eq!(titles, ["One", "New", "One"]);
    let left = delete_day(&source, id, now()).unwrap().unwrap();
    assert!(!left.contains("RECURRENCE-ID"), "{left}");
    assert_eq!(
        starts(&left, "UTC"),
        ["2027-03-05T09:00:00+00:00", "2027-03-07T09:00:00+00:00"]
    );
}

#[test]
fn a_zone_of_another_program_needs_no_definition_to_leave_a_day_out() {
    let source = event(
        "DTSTART;TZID=W. Europe Standard Time:20270305T200000\nRRULE:FREQ=WEEKLY;COUNT=3",
        &[],
    );
    let left = delete_day(&source, "2027-03-12T19:00:00Z", now())
        .unwrap()
        .unwrap();
    assert!(left.contains("EXDATE;TZID=W. Europe Standard Time:20270312T200000\r\n"));
    assert_eq!(starts(&left, "UTC").len(), 2);
}

/// The limit for one change counts for the whole file, not for each zone in it.
#[test]
fn many_zones_cost_as_little_as_one() {
    use std::fmt::Write as _;
    let mut zones = String::new();
    let mut parts = String::new();
    for n in 0..900 {
        write!(zones, "BEGIN:VTIMEZONE\nTZID:Zone {n}\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\n").unwrap();
        let date = day("2027-03-05")
            .unwrap()
            .checked_add(jiff::Span::new().days(n))
            .unwrap()
            .strftime("%Y%m%d");
        write!(parts, "BEGIN:VEVENT\nUID:one\nSUMMARY:One\nRECURRENCE-ID;TZID=Zone {n}:{date}T100000\nDTSTART;TZID=Zone {n}:{date}T110000\nEND:VEVENT\n").unwrap();
    }
    let source = format!("BEGIN:VCALENDAR\nVERSION:2.0\n{zones}BEGIN:VEVENT\nUID:one\nSUMMARY:One\nDTSTART;TZID=Zone 0:20270305T100000\nRRULE:FREQ=DAILY\nEND:VEVENT\n{parts}END:VCALENDAR\n").replace('\n', "\r\n");
    assert!(Resource::parse(&source).is_some());
    // The limit of a change and that of the days around this one. Each zone takes 15,000.
    let most = 550_000;
    FOLLOWED.set(0);
    let _ = change(&source, Some("2029-01-01T09:00:00Z"), now(), &title());
    assert!(FOLLOWED.get() <= most, "{}", FOLLOWED.get());
    FOLLOWED.set(0);
    let _ = delete_day(&source, "2029-01-01T09:00:00Z", now());
    assert!(FOLLOWED.get() <= most, "{}", FOLLOWED.get());
}

/// A zone that only the file knows, with the clocks of Berlin.
fn own_zone(source: &str) -> String {
    let zone = "BEGIN:VTIMEZONE\nTZID:Mein Berlin\nBEGIN:STANDARD\nDTSTART:19701025T030000\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:19700329T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\n";
    let begin = "VERSION:2.0\r\n";
    source.replacen(begin, &format!("{begin}{}", zone.replace('\n', "\r\n")), 1)
}

#[test]
fn a_day_in_the_spring_gap_of_an_own_zone_can_be_changed() {
    let source = own_zone(&event(
        "DTSTART;TZID=Mein Berlin:20270321T023000\nRRULE:FREQ=WEEKLY;COUNT=3",
        &[],
    ));
    let id = "2027-03-28T01:30:00Z";
    let others = ["2027-03-21T01:30:00+00:00", "2027-04-04T00:30:00+00:00"];
    let left = delete_day(&source, id, now()).unwrap().unwrap();
    assert_eq!(starts(&left, "UTC"), others);
    let edit = times("2027-03-28T12:00:00", "2027-03-28T13:00:00", "Mein Berlin");
    let moved = change(&source, Some(id), now(), &edit).unwrap();
    let expected = [others[0], "2027-03-28T10:00:00+00:00", others[1]];
    assert_eq!(starts(&moved, "UTC"), expected);
    // Another program names that day in UTC.
    let named = source.replace("COUNT=3\r\n", "COUNT=3\r\nEXDATE:20270328T013000Z\r\n");
    assert_eq!(starts(&named, "UTC"), others);
}

#[test]
fn a_changed_day_in_an_own_zone_ends_by_its_clocks() {
    let source = own_zone(&event(
        "DTSTART;TZID=Mein Berlin:20270320T200000\nDTEND;TZID=Mein Berlin:20270320T210000\nRRULE:FREQ=WEEKLY;COUNT=3",
        &[
            "RECURRENCE-ID;TZID=Mein Berlin:20270327T200000\nDTSTART;TZID=Mein Berlin:20270327T220000\nDTEND;TZID=Mein Berlin:20270328T060000",
        ],
    ));
    let day = &days_in(&source, "Europe/Berlin")[1];
    assert_eq!(day.2, "2027-03-28T06:00:00+02:00");
}

/// The list takes a last date without a time as midnight, so an edit does the same.
#[test]
fn a_last_date_without_a_time_is_read_as_the_list_reads_it() {
    for (start, zone) in [
        (
            "DTSTART;TZID=Europe/Berlin:20270326T",
            Some("Europe/Berlin"),
        ),
        (
            "DTSTART;TZID=America/New_York:20270326T",
            Some("America/New_York"),
        ),
        ("DTSTART:20270326T", None),
    ] {
        for (time, count) in [("180000", 3), ("000000", 4)] {
            let source = event(
                &format!("{start}{time}\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20270625"),
                &[],
            );
            let ask = zone.unwrap_or("Europe/Berlin");
            assert_eq!(starts(&source, ask).len(), count, "{start}{time}");
            let edit = Change {
                start: Point::time("2027-03-26T19:00:00", zone),
                end: Point::time("2027-03-26T19:00:00", zone),
                ..Change::default()
            };
            let changed = change(&source, None, now(), &edit).unwrap();
            assert_eq!(starts(&changed, ask).len(), count, "{changed}");
        }
    }
    let weekly = event(
        "DTSTART;TZID=Europe/Berlin:20270305T180000\nRRULE:FREQ=WEEKLY;UNTIL=20270319",
        &[],
    );
    let Repeat::By(rule) = details(&weekly, None).unwrap().fields.repeat else {
        panic!()
    };
    assert_eq!(rule.end, End::On(day("2027-03-18").unwrap()));
}

#[test]
fn a_day_without_a_zone_keeps_its_name_in_the_spring_gap() {
    let source = event(
        "DTSTART:20270327T023000\nDURATION:PT26H\nRRULE:FREQ=DAILY;COUNT=3",
        &[],
    );
    let id = "2027-03-28T02:30:00";
    for zone in ["Europe/Berlin", "UTC"] {
        assert_eq!(days_in(&source, zone)[1].0.as_deref(), Some(id), "{zone}");
    }
    let left = delete_day(&source, id, now()).unwrap().unwrap();
    assert_eq!(days_in(&left, "Europe/Berlin").len(), 2);
    let changed = change(&source, Some(id), now(), &title()).unwrap();
    assert_eq!(
        when(&changed, "Europe/Berlin"),
        when(&source, "Europe/Berlin")
    );
    assert_eq!(changed.matches("DURATION:PT26H").count(), 2);
}

/// Numbers that look random and are the same in every run (xorshift).
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        let at = usize::try_from(self.roll(from.len() as u64)).unwrap();
        from[at]
    }
}

/// An event around a clock change, as some program could have written it.
fn thrown(dice: &mut Dice) -> String {
    let zone = dice.pick(&[
        ";TZID=Europe/Berlin",
        ";TZID=Mein Berlin",
        ";TZID=America/New_York",
        "Z",
        "",
        ";VALUE=DATE",
    ]);
    let (param, utc) = if zone == "Z" { ("", "Z") } else { (zone, "") };
    let date = dice.pick(&[
        "20270326", "20270327", "20270312", "20271029", "20271030", "20271105",
    ]);
    let time = if zone == ";VALUE=DATE" {
        String::new()
    } else {
        format!("T{:02}{}00", dice.roll(24), dice.pick(&["00", "30"]))
    };
    let length = if time.is_empty() {
        dice.pick(&["", "DURATION:P2D\n"])
    } else {
        dice.pick(&[
            "",
            "DURATION:PT30M\n",
            "DURATION:PT5H\n",
            "DURATION:PT26H\n",
            "DURATION:P1D\n",
            "DURATION:P1DT2H\n",
        ])
    };
    let rule = dice.pick(&[
        "FREQ=DAILY;COUNT=5",
        "FREQ=DAILY;INTERVAL=2;COUNT=4",
        "FREQ=WEEKLY;COUNT=3",
        "FREQ=DAILY;BYDAY=SA,SU,MO;COUNT=4",
        "FREQ=WEEKLY;UNTIL=20271107",
    ]);
    let lines = format!("DTSTART{param}:{date}{time}{utc}\n{length}RRULE:{rule}");
    // Sometimes the first day has moved, and says which one it is in one of several ways.
    let name = match dice.roll(6) {
        0 if zone != "Z" => format!("RECURRENCE-ID{param}:{date}{time}{utc}"),
        1 => format!("RECURRENCE-ID;VALUE=DATE:{date}"),
        2 if !time.is_empty() && zone != "Z" => format!("RECURRENCE-ID:{date}{time}"),
        _ => String::new(),
    };
    let moved = dice.pick(&[
        "DTSTART:20270327T220000Z\nDURATION:PT8H",
        "DTSTART;TZID=America/New_York:20271030T220000\nDTEND;TZID=America/New_York:20271031T060000",
    ]);
    let moved = format!("{name}\n{moved}");
    let changed = [moved.as_str()];
    let source = event(&lines, if name.is_empty() { &[] } else { &changed });
    if zone == ";TZID=Mein Berlin" {
        own_zone(&source)
    } else {
        source
    }
}

/// Whatever is thrown, only the named day changes.
#[test]
fn edits_of_random_events_keep_the_other_days() {
    const ZONES: [&str; 2] = ["Europe/Berlin", "America/New_York"];
    let mut dice = Dice(0x5EED_2027);
    for _ in 0..250 {
        let source = thrown(&mut dice);
        let before = ZONES.map(|zone| when(&source, zone));
        let ids: Vec<_> = days_in(&source, "UTC")
            .into_iter()
            .map(|day| day.0)
            .collect();
        assert!(!ids.is_empty(), "{source}");
        let id = ids[usize::try_from(dice.roll(ids.len() as u64)).unwrap()].clone();
        for day in [None, id.as_deref()] {
            let changed = change(&source, day, now(), &title())
                .unwrap_or_else(|refusal| panic!("{day:?} {refusal:?} {source}"));
            assert_eq!(
                ZONES.map(|zone| when(&changed, zone)),
                before,
                "{day:?} {changed}"
            );
        }
        // Later on the same date, no day comes or goes.
        let fields = details(&source, None).unwrap().fields;
        let later = |point: &Point| match point {
            Point::Time(clock, zone) => Some(Point::Time(
                clock.checked_add(jiff::Span::new().minutes(20)).ok()?,
                zone.clone(),
            )),
            Point::Day(_) => None,
        };
        let edit = Change {
            start: later(&fields.start),
            end: later(&fields.end),
            ..Change::default()
        };
        match change(&source, None, now(), &edit) {
            Ok(moved) => {
                let count = |source: &str| days_in(source, "UTC").len();
                assert_eq!(count(&moved), before[0].len(), "{moved}");
            }
            Err(Refusal::ChangedDays(1)) => {}
            // A short event can end in the hour that a clock skips.
            Err(refusal) => assert_eq!(faults(&refusal), ["end"], "{source}"),
        }
        let left = delete_day(&source, id.as_deref().unwrap(), now()).unwrap();
        for (zone, mut expected) in ZONES.into_iter().zip(before) {
            expected.retain(|day| day.0 != id);
            let left = left
                .as_deref()
                .map(|left| when(left, zone))
                .unwrap_or_default();
            assert_eq!(left, expected, "{id:?} {source}");
        }
    }
}
