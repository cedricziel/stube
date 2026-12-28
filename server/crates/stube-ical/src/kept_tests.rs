//! What a change does not name stays: every other day of the event, at its exact time.
use super::*;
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
