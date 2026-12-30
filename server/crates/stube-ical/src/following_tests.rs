//! A change or deletion from one day on: every day is in one of the two parts, once.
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

/// Which day of 2027, when it starts and when it ends, for someone in Berlin.
fn days(source: &str) -> Vec<(String, String, String)> {
    assert!(Resource::parse(source).is_some(), "{source}");
    let window = Window::days("2027-01-01", "2028-01-15", "Europe/Berlin").unwrap();
    let budget = Budget::new(Duration::from_secs(3_600), 0);
    let mut days: Vec<_> = occurrences(source, &window, &budget)
        .unwrap()
        .into_iter()
        .map(|day| {
            assert!(!day.too_often);
            let (start, end) = (window.show(day.start), window.show(day.end));
            (day.recurrence_id.unwrap_or_default(), start, end)
        })
        .collect();
    days.sort();
    days
}

fn title() -> Change {
    Change {
        title: Some("New".into()),
        ..Change::default()
    }
}

/// The split at a day, with a new title.
fn split(source: &str, day: &str) -> Following {
    change_following(source, day, "two", now(), &title()).unwrap()
}

fn uid(source: &str) -> String {
    Resource::parse(source).unwrap().uid().to_owned()
}

/// What the text says at the day, when it cannot be split there.
fn refused(source: &str, day: &str) -> Refusal {
    let refused = change_following(source, day, "two", now(), &title()).unwrap_err();
    assert_eq!(
        delete_following(source, day, now()).unwrap_err(),
        refused,
        "{day}"
    );
    assert_eq!(details_following(source, day).unwrap_err(), refused);
    refused
}

fn at_the_day(refusal: &Refusal) -> bool {
    matches!(refusal, Refusal::Fields(faults) if faults.iter().all(|f| f.field == "recurrence_id"))
}

fn repeat_of(source: &str) -> Rule {
    match details(source, None).unwrap().fields.repeat {
        Repeat::By(rule) => rule,
        other => panic!("{other:?}"),
    }
}

/// These have no rule, or one that does not go on from another day.
const WHOLE: [&str; 4] = [
    "added-days",
    "one-invited-day",
    "starts-off-rule",
    "this-and-future",
];

#[test]
fn the_two_parts_have_every_day_once() {
    let zone = "DTSTART;TZID=Europe/Berlin:";
    let mut series: Vec<(String, String)> = [
        ("every second week", format!("{zone}20270105T170000\nDTEND;TZID=Europe/Berlin:20270105T180000\nRRULE:FREQ=WEEKLY;INTERVAL=2")),
        ("every second week, two days", format!("{zone}20270107T170000\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH")),
        ("the week starts on Sunday", format!("{zone}20270103T170000\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,SA;WKST=SU")),
        ("the last Friday", format!("{zone}20270129T170000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR")),
        ("the last Friday, ten times", format!("{zone}20270129T170000\nRRULE:FREQ=MONTHLY;COUNT=10;BYDAY=-1FR")),
        ("two whole days a week", "DTSTART;VALUE=DATE:20270104\nDTEND;VALUE=DATE:20270106\nRRULE:FREQ=WEEKLY".into()),
        ("whole days, ten times", "DTSTART;VALUE=DATE:20270104\nRRULE:FREQ=DAILY;INTERVAL=3;COUNT=10".into()),
        ("the 31st", format!("{zone}20270131T170000\nRRULE:FREQ=MONTHLY;UNTIL=20271031T160000Z")),
        ("a time that is skipped", format!("{zone}20270320T023000\nDTEND;TZID=Europe/Berlin:20270320T031500\nRRULE:FREQ=DAILY;COUNT=20")),
        ("a time that is shown twice", format!("{zone}20271020T023000\nDURATION:PT45M\nRRULE:FREQ=DAILY;COUNT=20")),
        ("through the night", format!("{zone}20270324T220000\nDTEND;TZID=Europe/Berlin:20270325T060000\nRRULE:FREQ=DAILY;COUNT=9")),
        ("no zone", "DTSTART:20270324T220000\nRRULE:FREQ=WEEKLY;BYDAY=WE,FR".into()),
    ]
    .into_iter()
    .map(|(name, lines)| (name.to_owned(), event(&lines, &[])))
    .collect();
    for file in fs::read_dir(SAMPLES).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "ics") {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            series.push((name, fs::read_to_string(Path::new(&path)).unwrap()));
        }
    }
    let mut splits = 0;
    for (name, source) in &series {
        let all = days(source);
        let whole = WHOLE.contains(&name.as_str());
        for (day, ..) in all.iter().filter(|(day, ..)| !day.is_empty()) {
            let found = match change_following(source, day, "two", now(), &title()) {
                Ok(found) => found,
                Err(refusal) => {
                    assert!(whole && at_the_day(&refusal), "{name} {day} {refusal:?}");
                    continue;
                }
            };
            let left = delete_following(source, day, now()).unwrap();
            assert_eq!(left, found.ended, "{name} {day}");
            let Some(ended) = &found.ended else {
                assert_eq!(uid(&found.event), uid(source), "{name} {day}");
                assert_eq!(days(&found.event), all, "{name} {day}");
                continue;
            };
            assert_eq!(uid(ended), uid(source));
            assert_eq!(uid(&found.event), "two");
            let (before, after) = (days(ended), days(&found.event));
            assert!(before.iter().all(|known| known.0 < *day), "{name} {day}");
            assert!(after.iter().all(|known| known.0 >= *day), "{name} {day}");
            let both: Vec<_> = before.into_iter().chain(after).collect();
            assert_eq!(both, all, "{name} {day}");
            splits += 1;
        }
    }
    assert!(splits > 300, "{splits}");
}

#[test]
fn the_number_of_times_is_shared_out() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270104T170000\nRRULE:FREQ=WEEKLY;COUNT=10",
        &[],
    );
    let day = "2027-02-01T16:00:00Z";
    let found = split(&source, day);
    assert_eq!(repeat_of(&found.ended.unwrap()).end, End::After(4));
    assert_eq!(repeat_of(&found.event).end, End::After(6));
    // A form is filled with what is left, and the same number is then no change of it.
    let shown = details_following(&source, day).unwrap().fields;
    assert_eq!(shown.start.text(), "2027-02-01T17:00:00");
    let Repeat::By(rule) = &shown.repeat else {
        panic!("{shown:?}")
    };
    assert_eq!(rule.end, End::After(6));
    let same = Change {
        repeat: Some(shown.repeat.clone()),
        start: Some(shown.start),
        ..title()
    };
    let same = change_following(&source, day, "two", now(), &same).unwrap();
    assert_eq!(same.event, split(&source, day).event);

    // An end by a date stays that of the second part.
    let source = source.replace("COUNT=10", "UNTIL=20270315T160000Z");
    let found = split(&source, day);
    let until = |text: &str| End::On(crate::day(text).unwrap());
    assert_eq!(repeat_of(&found.ended.unwrap()).end, until("2027-01-31"));
    assert_eq!(repeat_of(&found.event).end, until("2027-03-15"));
}

#[test]
fn the_first_day_means_all_days() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270104T170000\nRRULE:FREQ=WEEKLY;COUNT=10",
        &[],
    );
    let day = "2027-01-04T16:00:00Z";
    let found = split(&source, day);
    assert_eq!(found.ended, None);
    assert_eq!(found.event, change(&source, None, now(), &title()).unwrap());
    assert_eq!(delete_following(&source, day, now()), Ok(None));
    assert_eq!(details_following(&source, day), details(&source, None));
}

#[test]
fn a_change_of_nothing_makes_no_second_event() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270104T170000\nRRULE:FREQ=WEEKLY",
        &[],
    );
    let same = Change {
        title: Some("One".into()),
        ..Change::default()
    };
    let found = change_following(&source, "2027-02-01T16:00:00Z", "two", now(), &same).unwrap();
    assert_eq!((found.ended, found.event), (None, source));
}

#[test]
fn another_time_starts_on_the_day() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270105T170000\nDTEND;TZID=Europe/Berlin:20270105T180000\nRRULE:FREQ=WEEKLY",
        &[],
    );
    // One hour later, and on Wednesdays.
    let later = Change {
        start: Point::time("2027-03-03T18:00:00", Some("Europe/Berlin")),
        end: Point::time("2027-03-03T19:00:00", Some("Europe/Berlin")),
        ..Change::default()
    };
    let found = change_following(&source, "2027-03-02T16:00:00Z", "two", now(), &later).unwrap();
    let ended = days(&found.ended.unwrap());
    assert_eq!(ended.last().unwrap().1, "2027-02-23T17:00:00+01:00");
    let days = days(&found.event);
    assert_eq!(days[0].1, "2027-03-03T18:00:00+01:00");
    // The clocks change on 28 March.
    assert_eq!(days[4].1, "2027-03-31T18:00:00+02:00");
}

#[test]
fn everything_else_of_the_series_is_in_both() {
    let source = event(
        "SEQUENCE:7\nCREATED:20260101T000000Z\nX-OTHER;A=b:kept\nORGANIZER:mailto:robin@example.com\n\
         DTSTART;TZID=Europe/Berlin:20270105T170000\nRRULE:FREQ=WEEKLY\n\
         BEGIN:VALARM\nUID:a1\nACTION:DISPLAY\nDESCRIPTION:Before\nTRIGGER:-PT30M\nEND:VALARM\n\
         BEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:Early\nTRIGGER;VALUE=DATE-TIME:20270104T080000Z\nEND:VALARM\n\
         BEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:Late\nTRIGGER;VALUE=DATE-TIME:20270401T080000Z\nEND:VALARM",
        &[],
    );
    let found = split(&source, "2027-03-02T16:00:00Z");
    let ended = found.ended.unwrap();
    for line in [
        "X-OTHER;A=b:kept\r\n",
        "ORGANIZER:mailto:robin@example.com\r\n",
        "TRIGGER:-PT30M\r\n",
    ] {
        assert!(ended.contains(line) && found.event.contains(line), "{line}");
    }
    // An alarm has one name, and one at a fixed time rings once.
    assert!(ended.contains("UID:a1") && !found.event.contains("UID:a1"));
    assert!(ended.contains("Early") && !found.event.contains("Early"));
    assert!(!ended.contains("Late") && found.event.contains("Late"));
    assert!(ended.contains("SEQUENCE:8\r\n") && !found.event.contains("SEQUENCE:7"));
    assert!(ended.contains("CREATED:20260101T000000Z") && !found.event.contains("CREATED:2026"));
    assert!(ended.contains("SUMMARY:One\r\n") && found.event.contains("SUMMARY:New\r\n"));
}

#[test]
fn a_series_that_cannot_be_split_stays() {
    let zone = "DTSTART;TZID=Europe/Berlin:20270105T170000";
    for rules in [
        "RRULE:FREQ=WEEKLY\nRRULE:FREQ=MONTHLY",
        "RRULE:FREQ=WEEKLY\nEXRULE:FREQ=MONTHLY;BYDAY=1MO",
        "RDATE;TZID=Europe/Berlin:20270202T170000",
        "RRULE:FREQ=DAILY;BYHOUR=9,17",
    ] {
        let source = event(&format!("{zone}\n{rules}"), &[]);
        let refused = refused(&source, &days(&source).last().unwrap().0);
        assert!(at_the_day(&refused), "{rules} {refused:?}");
        // The answer says what is possible, and names no rule.
        let Refusal::Fields(faults) = refused else {
            panic!("{refused:?}")
        };
        assert!(faults[0].detail.contains("only this day, or all days"));
    }
    let weekly = event(&format!("{zone}\nRRULE:FREQ=WEEKLY"), &[]);
    for unknown in ["2027-02-03T16:00:00Z", "2027-02-02", "", "tomorrow"] {
        assert_eq!(refused(&weekly, unknown), Refusal::NoSuchDay);
    }
    let once = event(zone, &[]);
    assert_eq!(refused(&once, "2027-01-05T16:00:00Z"), Refusal::NoSuchDay);
}

#[test]
fn a_series_changed_from_a_day_on_elsewhere_stays() {
    let source = event(
        "DTSTART;TZID=Europe/Berlin:20270105T170000\nRRULE:FREQ=WEEKLY",
        &[
            "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Berlin:20270302T170000\nDTSTART;TZID=Europe/Berlin:20270302T180000",
        ],
    );
    for day in [
        "2027-01-05T16:00:00Z",
        "2027-02-02T16:00:00Z",
        "2027-03-02T16:00:00Z",
        "2027-03-09T16:00:00Z",
    ] {
        assert!(at_the_day(&refused(&source, day)), "{day}");
    }
    // Only one of its later days can still be changed.
    assert!(change(&source, Some("2027-03-09T16:00:00Z"), now(), &title()).is_ok());
}

/// Every Tuesday at 17:00. The days of 12 January and 6 April were left out, those of 19
/// January and 13 April changed, and 14 January and 15 April added.
fn with_changed_days() -> String {
    let zone = "TZID=Europe/Berlin";
    event(
        &format!(
            "DTSTART;{zone}:20270105T170000\nDTEND;{zone}:20270105T180000\nRRULE:FREQ=WEEKLY\n\
             EXDATE;{zone}:20270112T170000,20270406T170000\n\
             RDATE:20270114T160000Z\nRDATE;VALUE=PERIOD:20270415T150000Z/PT1H"
        ),
        &[
            &format!(
                "RECURRENCE-ID:20270119T160000Z\nLOCATION:Early\nDTSTART;{zone}:20270120T170000"
            ),
            &format!(
                "RECURRENCE-ID;{zone}:20270413T170000\nLOCATION:Late\nDTSTART;{zone}:20270412T170000"
            ),
        ],
    )
}

#[test]
fn days_changed_later_go_along() {
    let source = with_changed_days();
    let found = split(&source, "2027-03-02T16:00:00Z");
    let (ended, event) = (found.ended.unwrap(), found.event);
    for (line, first) in [
        ("EXDATE;TZID=Europe/Berlin:20270112T170000\r\n", true),
        ("EXDATE;TZID=Europe/Berlin:20270406T170000\r\n", false),
        ("RDATE:20270114T160000Z\r\n", true),
        ("RDATE;VALUE=PERIOD:20270415T150000Z/PT1H\r\n", false),
        ("LOCATION:Early\r\n", true),
        ("LOCATION:Late\r\n", false),
    ] {
        assert_eq!(ended.contains(line), first, "{line}");
        assert_eq!(event.contains(line), !first, "{line}");
    }
    let both: Vec<_> = days(&ended).into_iter().chain(days(&event)).collect();
    assert_eq!(both, days(&source));
}

#[test]
fn a_day_that_was_changed_goes_on_as_the_series() {
    let source = with_changed_days();
    let day = "2027-04-13T15:00:00Z";
    let shown = details_following(&source, day).unwrap().fields;
    assert_eq!(shown.start.text(), "2027-04-13T17:00:00");
    assert_eq!(shown.location, None);
    // That day itself stays changed.
    let days = days(&split(&source, day).event);
    assert_eq!(days[0].1, "2027-04-12T17:00:00+02:00");
    // One that was left out is no day, and an added one is not of the rule.
    assert_eq!(refused(&source, "2027-04-06T15:00:00Z"), Refusal::NoSuchDay);
    assert!(at_the_day(&refused(&source, "2027-04-15T15:00:00Z")));
}

#[test]
fn another_time_says_how_many_days_it_loses() {
    let source = with_changed_days();
    let day = "2027-03-02T16:00:00Z";
    let mut later = Change {
        start: Point::time("2027-03-02T18:00:00", Some("Europe/Berlin")),
        end: Point::time("2027-03-02T19:00:00", Some("Europe/Berlin")),
        ..Change::default()
    };
    let refused = change_following(&source, day, "two", now(), &later).unwrap_err();
    assert_eq!(refused, Refusal::ChangedDays(3));
    later.discard_changed_days = true;
    let found = change_following(&source, day, "two", now(), &later).unwrap();
    assert!(!found.event.contains("Late") && !found.event.contains("20270406"));

    // Without any after the day, there is nothing to lose.
    later.discard_changed_days = false;
    let day = "2027-04-20T15:00:00Z";
    later.start = Point::time("2027-04-20T18:00:00", Some("Europe/Berlin"));
    later.end = Point::time("2027-04-20T19:00:00", Some("Europe/Berlin"));
    let found = change_following(&source, day, "two", now(), &later).unwrap();
    // The days before keep what was changed, also on the last of them.
    let before = days(&found.ended.unwrap());
    let all = days(&source);
    assert_eq!(before, all[..before.len()]);
}

#[test]
fn days_changed_before_stay() {
    let source = with_changed_days();
    let day = "2027-04-20T15:00:00Z";
    let left = delete_following(&source, day, now()).unwrap().unwrap();
    let all = days(&source);
    let left = days(&left);
    assert_eq!(left, all[..left.len()]);
    assert_eq!(all[left.len()].0, day);
}

#[test]
fn a_series_whose_first_days_were_left_out_stays_one_event() {
    let source = event(
        "DTSTART;VALUE=DATE:20270104\nRRULE:FREQ=WEEKLY;COUNT=5\nEXDATE;VALUE=DATE:20270104,20270111",
        &[],
    );
    let found = split(&source, "2027-01-18");
    assert_eq!((found.ended, uid(&found.event)), (None, "one".to_owned()));
    assert_eq!(days(&found.event), days(&source));
    assert_eq!(repeat_of(&found.event).end, End::After(3));
    assert_eq!(delete_following(&source, "2027-01-18", now()), Ok(None));
}
