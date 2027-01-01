use super::*;
use crate::guard::FOLLOWED;
use std::{fs, path::Path, time::Duration};

const SAMPLES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/calendar/samples"
);

fn sample(name: &str) -> String {
    fs::read_to_string(Path::new(SAMPLES).join(format!("{name}.ics"))).unwrap()
}

fn now() -> Timestamp {
    "2027-01-01T12:00:00Z".parse().unwrap()
}

fn berlin(clock: &str) -> Option<Point> {
    Point::time(clock, Some("Europe/Berlin"))
}

/// Days from January to the middle of July, as `which day / start / end / title`.
fn days(source: &str) -> Vec<(Option<String>, String)> {
    let window = Window::days("2027-01-01", "2027-07-15", "UTC").unwrap();
    let budget = Budget::new(Duration::from_secs(3_600), 0);
    assert!(Resource::parse(source).is_some(), "{source}");
    occurrences(source, &window, &budget)
        .unwrap()
        .into_iter()
        .map(|day| {
            let shown = format!(
                "{} {} {} {:?}",
                window.show(day.start),
                window.show(day.end),
                day.title,
                day.place
            );
            (day.recurrence_id, shown)
        })
        .collect()
}

/// The lines that only one of the two has, without the revision marks.
fn differences(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let marks = ["DTSTAMP", "SEQUENCE", "LAST-MODIFIED"];
    let only = |a: &str, b: &str| {
        let mut others: Vec<_> = b.split("\r\n").collect();
        a.split("\r\n")
            .filter(|line| match others.iter().position(|other| other == line) {
                Some(at) => {
                    others.remove(at);
                    false
                }
                None => !marks.iter().any(|mark| line.starts_with(mark)),
            })
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    (only(old, new), only(new, old))
}

/// One event with these lines besides the required ones.
fn event(lines: &str) -> String {
    let source = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:one\nSUMMARY:One\n{lines}\nEND:VEVENT\nEND:VCALENDAR\n"
    );
    let source = source.replace('\n', "\r\n");
    assert!(Resource::parse(&source).is_some());
    source
}

/// The same reminder again, as a form sends it.
fn keep(reminder: &Reminder) -> WantedReminder {
    WantedReminder {
        id: Some(reminder.id),
        minutes_before_start: reminder.minutes_before_start,
    }
}

fn fields(refusal: &Refusal) -> Vec<&'static str> {
    match refusal {
        Refusal::Fields(faults) => faults.iter().map(|fault| fault.field).collect(),
        _ => panic!("{refusal:?}"),
    }
}

#[test]
fn change_keeps_every_other_line() {
    let source = sample("weekly-changed");
    let edit = Change {
        title: Some("Swimming; indoors".into()),
        ..Change::default()
    };
    let changed = change(&source, None, now(), &edit).unwrap();
    let (gone, new) = differences(&source, &changed);
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert!(gone[0].starts_with("SUMMARY"));
    assert_eq!(new, ["SUMMARY:Swimming\\; indoors"]);
    assert_eq!(
        days(&source).iter().map(|day| &day.0).collect::<Vec<_>>(),
        days(&changed).iter().map(|day| &day.0).collect::<Vec<_>>()
    );

    // What is already so is no change, for every kind of event.
    for file in fs::read_dir(SAMPLES).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "ics") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let Ok(Details { fields, reminders }) = details(&source, None) else {
            assert!(path.ends_with("one-invited-day.ics"), "{path:?}");
            continue;
        };
        let same = Change {
            title: Some(fields.title),
            start: Some(fields.start),
            end: Some(fields.end),
            repeat: Some(fields.repeat),
            location: Some(fields.location),
            notes: Some(fields.notes),
            reminders: Some(reminders.iter().map(keep).collect()),
            discard_changed_days: false,
        };
        assert_eq!(
            change(&source, None, now(), &same).unwrap(),
            source,
            "{path:?}"
        );
    }
}

/// Each day of each sample is moved and deleted on its own; all others stay as they are.
#[test]
fn moves_one_day() {
    let mut moved_days = 0;
    for file in fs::read_dir(SAMPLES).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "ics") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let before = days(&source);
        for (at, (id, _)) in before.iter().enumerate() {
            // A day moved in July could leave the range that is compared.
            let Some(id) = id.as_deref().filter(|id| !id.starts_with("2027-07")) else {
                continue;
            };
            let old = match details(&source, Some(id)) {
                Ok(details) => details.fields,
                Err(Refusal::Fields(_)) => {
                    // This day speaks for all later ones.
                    assert!(path.ends_with("this-and-future.ics"), "{path:?} {id}");
                    assert_eq!(id, "2027-03-18T17:00:00Z");
                    continue;
                }
                Err(other) => panic!("{path:?} {id} {other:?}"),
            };
            assert_eq!(old.repeat, Repeat::Never);
            // On March 28 one hour is missing, and a short event cannot end in it.
            let skip = jiff::Span::new().days(if old.start.text().contains("-03-2") {
                9
            } else {
                1
            });
            let next = |point: &Point| match point {
                Point::Day(day) => Point::Day(day.checked_add(skip).unwrap()),
                Point::Time(clock, zone) => {
                    Point::Time(clock.checked_add(skip).unwrap(), zone.clone())
                }
            };
            let edit = Change {
                start: Some(next(&old.start)),
                end: Some(next(&old.end)),
                title: Some("Moved".into()),
                ..Change::default()
            };
            let changed = change(&source, Some(id), now(), &edit).unwrap();
            let read = details(&changed, Some(id)).unwrap().fields;
            assert_eq!(read, edit.apply(&old), "{path:?} {id}");
            let mut after = days(&changed);
            after.sort_by(|a, b| a.0.cmp(&b.0));
            let mut expected = before.clone();
            expected.remove(at);
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            let new = after.iter().position(|day| day.0.as_deref() == Some(id));
            let new = after.remove(new.unwrap_or_else(|| panic!("{path:?} {id} {changed}")));
            assert!(new.1.contains(" Moved "), "{new:?}");
            assert_eq!(after, expected, "{path:?} {id}");
            moved_days += 1;

            let left = delete_day(&source, id, now()).unwrap();
            let mut after = left.map_or_default(|left| days(&left));
            after.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(after, expected, "deleted {path:?} {id}");
        }
    }
    assert!(moved_days > 60, "{moved_days}");
}

#[test]
fn moves_one_day_with_its_alarm() {
    let source = event(
        "DTSTART:20270305T200000Z\nDURATION:PT2H\nRRULE:FREQ=WEEKLY;COUNT=3\nEXDATE:20270319T200000Z\nLOCATION:Hall\nX-PHONE;X-A=\"b;c\":kept\\,as it is\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT15M\nDESCRIPTION:One\nEND:VALARM",
    );
    let day = "2027-03-12T20:00:00Z";
    let found = details(&source, Some(day)).unwrap();
    assert_eq!(found.reminders[0].minutes_before_start, Some(15));
    assert_eq!(found.fields.end.text(), "2027-03-12T22:00:00");
    let edit = Change {
        location: Some(None),
        ..Change::default()
    };
    let changed = change(&source, Some(day), now(), &edit).unwrap();
    let (gone, new) = differences(&source, &changed);
    assert_eq!(gone, [""; 0]);
    let expected = "BEGIN:VEVENT|UID:one|SUMMARY:One|RECURRENCE-ID:20270312T200000Z|DTSTART:20270312T200000Z|DURATION:PT2H|LOCATION:|X-PHONE;X-A=\"b;c\":kept\\,as it is|BEGIN:VALARM|ACTION:DISPLAY|TRIGGER:-PT15M|DESCRIPTION:One|END:VALARM|END:VEVENT";
    assert_eq!(new.join("|"), expected);
    // The day has no place now, and the other one has.
    let places: Vec<_> = days(&changed).into_iter().map(|day| day.1).collect();
    assert!(places[0].ends_with("Some(\"Hall\")"), "{places:?}");
    assert!(places[1].ends_with("None"), "{places:?}");
    assert_eq!(details(&changed, Some(day)).unwrap().fields.location, None);
}

#[test]
fn deletes_one_day_that_was_moved() {
    let source = sample("moved-across");
    let id = "2027-02-22T09:00:00Z";
    let left = delete_day(&source, id, now()).unwrap().unwrap();
    assert!(!left.contains("moved in"));
    assert!(left.contains("moved out"));
    assert!(left.contains("EXDATE;TZID=Europe/Berlin:20270222T100000\r\n"));
    assert_eq!(days(&left).len(), days(&source).len() - 1);
    assert_eq!(delete_day(&left, id, now()), Err(Refusal::NoSuchDay));

    // Without its last day an event is gone.
    let two = event("DTSTART;VALUE=DATE:20270305\nRRULE:FREQ=DAILY;COUNT=2");
    let one = delete_day(&two, "2027-03-05", now()).unwrap().unwrap();
    assert_eq!(delete_day(&one, "2027-03-06", now()), Ok(None));
    assert_eq!(
        delete_day(&one, "2027-03-07", now()),
        Err(Refusal::NoSuchDay)
    );
    let alone = event("DTSTART;VALUE=DATE:20270305");
    assert_eq!(
        delete_day(&alone, "2027-03-05", now()),
        Err(Refusal::NoSuchDay)
    );
}

#[test]
fn a_new_time_loses_changed_days_only_with_consent() {
    let source = sample("weekly-changed");
    let mut edit = Change {
        start: berlin("2027-03-02T18:00:00"),
        end: berlin("2027-03-02T19:00:00"),
        ..Change::default()
    };
    assert_eq!(
        change(&source, None, now(), &edit),
        Err(Refusal::ChangedDays(3))
    );
    edit.discard_changed_days = true;
    let changed = change(&source, None, now(), &edit).unwrap();
    assert!(!changed.contains("RECURRENCE-ID") && !changed.contains("EXDATE"));
    // Only a longer end points at the same days.
    let old = details(&source, None).unwrap().fields;
    let Point::Time(clock, zone) = old.end else {
        panic!()
    };
    let longer = Change {
        end: Some(Point::Time(
            clock.checked_add(jiff::Span::new().minutes(5)).unwrap(),
            zone,
        )),
        ..Change::default()
    };
    let changed = change(&source, None, now(), &longer).unwrap();
    assert!(changed.contains("RECURRENCE-ID") && changed.contains("EXDATE"));
}

#[test]
fn a_repeat_follows_a_new_start() {
    let source = event(
        "DTSTART:20270305T200000Z\nDTEND:20270305T210000Z\nRRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20270326T200000Z",
    );
    let details = details(&source, None).unwrap().fields;
    let Repeat::By(rule) = &details.repeat else {
        panic!()
    };
    assert_eq!(rule.end, End::On(day("2027-03-26").unwrap()));
    let edit = Change {
        start: berlin("2027-03-04T23:30:00"),
        end: berlin("2027-03-05T00:30:00"),
        ..Change::default()
    };
    let changed = change(&source, None, now(), &edit).unwrap();
    assert!(
        changed.contains("RRULE:FREQ=WEEKLY;UNTIL=20270326T225959Z\r\n"),
        "{changed}"
    );
    assert!(changed.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n"));
    let starts: Vec<_> = days(&changed)
        .into_iter()
        .map(|day| day.1[..16].to_owned())
        .collect();
    assert_eq!(
        starts,
        [
            "2027-03-04T22:30",
            "2027-03-11T22:30",
            "2027-03-18T22:30",
            "2027-03-25T22:30"
        ]
    );
    let all_day = Change {
        start: Point::day("2027-03-05"),
        end: Point::day("2027-03-06"),
        ..Change::default()
    };
    let changed = change(&source, None, now(), &all_day).unwrap();
    assert!(changed.contains(";UNTIL=20270326\r\n"), "{changed}");
    assert_eq!(days(&changed).len(), 4);
}

#[test]
fn a_repeat_that_the_fields_cannot_say_is_kept() {
    for rule in [
        "FREQ=MONTHLY;BYDAY=-1FR",
        "FREQ=WEEKLY;BYDAY=MO",
        "FREQ=WEEKLY;INTERVAL=2;WKST=SU",
        "FREQ=MONTHLY;BYMONTHDAY=5,20",
        "FREQ=YEARLY;BYMONTHDAY=5",
        "FREQ=HOURLY;COUNT=3",
        "FREQ=DAILY;BYHOUR=20",
        "FREQ=DAILY;COUNT=100000",
    ] {
        let source = event(&format!("DTSTART:20270305T200000Z\nRRULE:{rule}"));
        assert_eq!(
            details(&source, None).unwrap().fields.repeat,
            Repeat::Custom,
            "{rule}"
        );
        // Later on the same day keeps the days, unless the rule itself names times.
        // Another day needs a new rule.
        let to = |clock| Change {
            start: Point::time(clock, Some("UTC")),
            end: Point::time(clock, Some("UTC")),
            ..Change::default()
        };
        let later = change(&source, None, now(), &to("2027-03-05T21:00:00"));
        if rule.contains("HOUR") {
            assert_eq!(fields(&later.unwrap_err()), ["repeat"], "{rule}");
        } else if rule.contains("COUNT") {
            // Too many days to list, so only the rule can be compared.
            assert!(later.unwrap().contains(&format!("RRULE:{rule}\r\n")));
        } else {
            let dates = |source: &str| -> Vec<_> {
                let days = days(source).into_iter();
                days.map(|day| day.1[..10].to_owned()).collect()
            };
            assert_eq!(dates(&later.unwrap()), dates(&source), "{rule}");
        }
        let refused = change(&source, None, now(), &to("2027-03-06T20:00:00")).unwrap_err();
        assert_eq!(fields(&refused), ["repeat"]);
    }
    for rule in [
        "FREQ=WEEKLY;BYDAY=FR,MO;WKST=SU",
        "FREQ=MONTHLY;BYMONTHDAY=5",
        "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=5;COUNT=4",
    ] {
        let source = event(&format!("DTSTART:20270305T200000Z\nRRULE:{rule}"));
        let repeat = details(&source, None).unwrap().fields.repeat;
        assert!(matches!(repeat, Repeat::By(_)), "{rule} {repeat:?}");
    }
}

#[test]
fn refuses_what_it_cannot_write() {
    let times = |start, end| Change {
        start,
        end,
        ..Change::default()
    };
    // Without a definition of the zone nobody knows which day is meant.
    let source = event("DTSTART;TZID=Office:20270305T200000\nRRULE:FREQ=WEEKLY");
    let day = days(&source)[1].0.clone().unwrap();
    assert_eq!(
        fields(&details(&source, Some(&day)).unwrap_err()),
        ["recurrence_id"]
    );
    assert_eq!(
        fields(&delete_day(&source, &day, now()).unwrap_err()),
        ["recurrence_id"]
    );
    let office = |clock| Point::time(clock, Some("Office"));
    let edit = times(office("2027-03-05T21:00:00"), office("2027-03-05T22:00:00"));
    assert_eq!(
        fields(&change(&source, None, now(), &edit).unwrap_err()),
        ["start"]
    );
    let edit = times(berlin("2027-03-05T21:00:00"), berlin("2027-03-05T22:00:00"));
    let changed = change(&source, None, now(), &edit).unwrap();
    assert!(changed.contains("TZID:Europe/Berlin\r\n") && !changed.contains("Office"));

    // A name that is known gets the definition that was missing.
    let source = event("DTSTART;TZID=Europe/Berlin:20270305T200000\nRRULE:FREQ=WEEKLY");
    let day = days(&source)[1].0.clone().unwrap();
    let left = delete_day(&source, &day, now()).unwrap().unwrap();
    assert!(left.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n"));

    let source = event("DTSTART:20270305T200000Z\nRRULE:FREQ=SECONDLY");
    let day = "2027-03-05T20:00:00Z";
    assert_eq!(
        fields(&delete_day(&source, day, now()).unwrap_err()),
        ["recurrence_id"]
    );

    let source = event("DTSTART:20270305T200000Z\nRRULE:FREQ=WEEKLY");
    let edit = Change {
        repeat: Some(Repeat::Custom),
        ..Change::default()
    };
    assert_eq!(
        fields(&change(&source, None, now(), &edit).unwrap_err()),
        ["repeat/frequency"]
    );
    let edit = Change {
        title: Some(String::new()),
        notes: Some(Some("a\0b".into())),
        ..Change::default()
    };
    assert_eq!(
        fields(&change(&source, Some(day), now(), &edit).unwrap_err()),
        ["title", "notes"]
    );
    let edit = Change {
        repeat: details(&source, None)
            .ok()
            .map(|details| details.fields.repeat),
        ..Change::default()
    };
    assert_eq!(
        fields(&change(&source, Some(day), now(), &edit).unwrap_err()),
        ["repeat"]
    );
    for day in ["", "2027-03-05", "2027-03-06T20:00:00Z", "ä027-03-05T"] {
        assert_eq!(
            delete_day(&source, day, now()),
            Err(Refusal::NoSuchDay),
            "{day}"
        );
    }
}

/// A definition that starts with a later year would give programs a wrong time.
#[test]
fn an_earlier_start_gets_a_definition_that_covers_it() {
    let created = Fields {
        title: "One".into(),
        start: berlin("2027-07-05T20:00:00").unwrap(),
        end: berlin("2027-07-05T21:00:00").unwrap(),
        repeat: Repeat::Never,
        location: None,
        notes: None,
    };
    let source = create("one", now(), &created, &[]).unwrap();
    let edit = Change {
        start: berlin("1975-07-05T20:00:00"),
        end: berlin("1975-07-05T21:00:00"),
        ..Change::default()
    };
    let changed = change(&source, None, now(), &edit).unwrap();
    let calendar = read(&changed).unwrap();
    assert_eq!(changed.matches("BEGIN:VTIMEZONE").count(), 1);
    let clock = zones::Clock::of(&calendar, "Europe/Berlin").unwrap();
    let at = clock
        .instant("1975-07-05T20:00:00".parse().unwrap())
        .unwrap();
    assert_eq!(at.to_string(), "1975-07-05T19:00:00Z");
}

#[test]
fn a_large_or_damaged_event_costs_little() {
    let mut source = sample("own-zone-changed");
    let part = source.rfind("BEGIN:VEVENT").unwrap()..source.rfind("END:VCALENDAR").unwrap();
    let text = source[part.clone()].to_owned();
    let days: String = (0..1_900)
        .map(|n| {
            let day = day("2028-01-01")
                .unwrap()
                .checked_add(jiff::Span::new().days(n))
                .unwrap();
            text.replace(
                "RECURRENCE-ID:20270329T210000Z",
                &format!(
                    "RECURRENCE-ID;TZID=Customized Time Zone:{}T230000",
                    day.strftime("%Y%m%d")
                ),
            )
        })
        .collect();
    source.insert_str(part.end, &days);
    assert!(Resource::parse(&source).is_some());
    // Counted, because a clock also measures how busy the machine is. All these days name one
    // zone, which must not be followed again for each of them.
    FOLLOWED.set(0);
    let left = delete_day(&source, "2027-03-29T21:00:00Z", now()).unwrap();
    assert!(!left.unwrap().contains("RECURRENCE-ID:20270329T210000Z"));
    assert!(FOLLOWED.get() <= 50_000, "{}", FOLLOWED.get());

    for name in ["own-zone-changed", "this-and-future", "clock-gap"] {
        let source = sample(name);
        for at in (0..source.len()).step_by(61) {
            for damage in ["", "\r\n", "9", ":", ";TZID=X", "\u{e4}"] {
                let damaged = format!("{}{damage}{}", &source[..at], &source[at + 1..]);
                if Resource::parse(&damaged).is_none() {
                    continue;
                }
                let edit = Change {
                    title: Some("New".into()),
                    ..Change::default()
                };
                for day in [None, Some("2027-03-25T17:00:00Z")] {
                    let _ = details(&damaged, day);
                    if let Ok(changed) = change(&damaged, day, now(), &edit) {
                        assert!(Resource::parse(&changed).is_some(), "{changed}");
                    }
                }
            }
        }
    }
}

#[test]
fn first_day_names_what_the_fields_cannot() {
    // A phone keeps an invitation to one day of somebody's series without the series.
    let source = event("RECURRENCE-ID:20270312T200000Z\nDTSTART:20270313T200000Z");
    assert_eq!(details(&source, None), Err(Refusal::Unreadable));
    let (title, start) = first_day(&source).unwrap();
    assert_eq!(title, "One");
    assert_eq!(start.words(), "13 March 2027, 20:00 (UTC)");
    assert_eq!(first_day("nothing"), None);
}

#[test]
fn first_day_of_a_series_without_an_end() {
    for (lines, wanted) in [
        (
            "DTSTART:20270313T200000Z\nRRULE:FREQ=WEEKLY",
            "2027-03-13T20:00:00",
        ),
        (
            "DTSTART;VALUE=DATE:20270313\nRRULE:FREQ=YEARLY",
            "2027-03-13",
        ),
        (
            "DTSTART:20270313T200000Z\nRRULE:FREQ=DAILY\nEXDATE:20270313T200000Z",
            "2027-03-14T20:00:00",
        ),
    ] {
        let (_, start) = first_day(&event(lines)).unwrap();
        assert_eq!(start.text(), wanted, "{lines}");
    }
}

#[test]
fn a_point_in_words_names_only_real_zones() {
    let clock = "2027-03-02T09:05:00";
    for (point, words) in [
        (Point::day("2027-03-02"), "2 March 2027"),
        (berlin(clock), "2 March 2027, 09:05 (Europe/Berlin)"),
        (Point::time(clock, None), "2 March 2027, 09:05"),
        // The text of a zone comes from whoever wrote the event.
        (
            Point::time(clock, Some("only today")),
            "2 March 2027, 09:05",
        ),
    ] {
        assert_eq!(point.unwrap().words(), words);
    }
}

/// The same event with only another end of its repeat.
fn until_or_after(source: &str, end: End) -> Change {
    let Repeat::By(rule) = details(source, None).unwrap().fields.repeat else {
        panic!("{source}")
    };
    Change {
        repeat: Some(Repeat::By(Rule { end, ..rule })),
        ..Change::default()
    }
}

fn until(date: &str) -> End {
    End::On(day(date).unwrap())
}

/// Swimming on Tuesdays and Thursdays: March 11 is left out, March 16 moved to the 17th and
/// March 30 to April 2.
#[test]
fn an_earlier_end_keeps_the_days_before_it() {
    let source = sample("weekly-changed");
    let edit = |end| until_or_after(&source, end);
    // The seventh day is March 23. A left-out one counts, as it does in the rule.
    for (end, rule) in [
        (until("2027-03-25"), "UNTIL=20270325T225959Z"),
        (until("2027-03-16"), "UNTIL=20270316T225959Z"),
        (End::After(7), "COUNT=7"),
        (End::After(5), "COUNT=5"),
    ] {
        let mut edit = edit(end);
        assert_eq!(
            change(&source, None, now(), &edit),
            Err(Refusal::ChangedDays(1)),
            "{rule}"
        );
        edit.discard_changed_days = true;
        let changed = change(&source, None, now(), &edit).unwrap();
        let (gone, new) = differences(&source, &changed);
        assert_eq!(new, [format!("RRULE:FREQ=WEEKLY;{rule};BYDAY=TU,TH")]);
        // Of the days, only the one after the end is gone.
        let parts: Vec<_> = gone.iter().filter(|line| line.contains("-ID")).collect();
        assert_eq!(
            parts,
            ["RECURRENCE-ID;TZID=Europe/Berlin:20270330T170000"],
            "{gone:?}"
        );
        assert_eq!(gone.len(), 1 + 7, "{gone:?}");
        assert!(details(&changed, Some("2027-03-16T16:00:00Z")).is_ok());
        assert_eq!(
            details(&changed, Some("2027-03-11T16:00:00Z")),
            Err(Refusal::NoSuchDay)
        );
    }
    // March 30 is the ninth day, and its own clock is an hour further from UTC.
    for end in [
        until("2027-03-30"),
        until("2027-05-01"),
        End::After(9),
        End::After(400),
        End::Never,
    ] {
        let changed = change(&source, None, now(), &edit(end)).unwrap();
        let (gone, new) = differences(&source, &changed);
        assert_eq!((gone.len(), new.len()), (1, 1), "{end:?} {gone:?} {new:?}");
    }
    assert_eq!(
        change(&source, None, now(), &edit(End::After(8))),
        Err(Refusal::ChangedDays(1))
    );
}

/// A day belongs to the series by the date it had there.
#[test]
fn a_moved_day_counts_by_its_original_date() {
    let moved = |from: &str, to: &str| {
        let day = format!(
            "END:VEVENT\nBEGIN:VEVENT\nUID:one\nSUMMARY:Moved\nRECURRENCE-ID;VALUE=DATE:{from}\nDTSTART;VALUE=DATE:{to}"
        );
        event(&format!(
            "DTSTART;VALUE=DATE:20270301\nRRULE:FREQ=DAILY;COUNT=20\n{day}"
        ))
    };
    let out = moved("20270305", "20270315");
    let into = moved("20270315", "20270305");
    for end in [until("2027-03-10"), End::After(10)] {
        let changed = change(&out, None, now(), &until_or_after(&out, end)).unwrap();
        let shown = days(&changed);
        assert_eq!(shown.len(), 10, "{shown:?}");
        assert!(shown[9].1.starts_with("2027-03-15"), "{shown:?}");

        let mut edit = until_or_after(&into, end);
        assert_eq!(
            change(&into, None, now(), &edit),
            Err(Refusal::ChangedDays(1))
        );
        edit.discard_changed_days = true;
        let shown = days(&change(&into, None, now(), &edit).unwrap());
        assert_eq!(shown.len(), 10, "{shown:?}");
        assert!(
            !shown.iter().any(|day| day.1.contains("Moved")),
            "{shown:?}"
        );
    }
}

/// Half past midnight in Berlin is the day before in UTC, by one hour or by two.
#[test]
fn a_changed_day_ends_by_the_clocks_of_the_series() {
    let other = |original: &str| {
        format!(
            "END:VEVENT\nBEGIN:VEVENT\nUID:one\nSUMMARY:Other\nRECURRENCE-ID{original}\nDTSTART:20270401T120000Z"
        )
    };
    let berlin = ";TZID=Europe/Berlin:20270326T003000";
    for (start, original) in [
        (berlin, ":20270329T223000Z"),
        (berlin, ";TZID=Europe/Berlin:20270330T003000"),
        (berlin, ";VALUE=DATE:20270330"),
        // The same time everywhere.
        (":20270326T003000", ":20270330T003000"),
    ] {
        let source = event(&format!(
            "DTSTART{start}\nRRULE:FREQ=DAILY\n{}",
            other(original)
        ));
        for kept in [until("2027-03-30"), End::After(5)] {
            let edit = until_or_after(&source, kept);
            let changed = change(&source, None, now(), &edit).unwrap();
            assert!(changed.contains("SUMMARY:Other"), "{original} {kept:?}");
        }
        for lost in [until("2027-03-29"), End::After(4)] {
            let edit = until_or_after(&source, lost);
            assert_eq!(
                change(&source, None, now(), &edit),
                Err(Refusal::ChangedDays(1)),
                "{original} {lost:?}"
            );
        }
    }
}

#[test]
fn another_end_needs_the_same_repeat_and_a_day_that_is_left() {
    let source = sample("weekly-changed");
    let mut edit = until_or_after(&source, until("2027-03-25"));
    let Some(Repeat::By(rule)) = &mut edit.repeat else {
        panic!()
    };
    rule.interval = 2;
    assert_eq!(
        change(&source, None, now(), &edit),
        Err(Refusal::ChangedDays(3))
    );
    let mut edit = until_or_after(&source, until("2027-03-25"));
    edit.start = berlin("2027-03-02T17:30:00");
    assert_eq!(
        change(&source, None, now(), &edit),
        Err(Refusal::ChangedDays(3))
    );

    let source = event(
        "DTSTART;VALUE=DATE:20270301\nRRULE:FREQ=DAILY;COUNT=20\nEXDATE;VALUE=DATE:20270301,20270302",
    );
    for (end, field) in [
        (until("2027-03-02"), "repeat/until"),
        (End::After(2), "repeat/count"),
    ] {
        let refused = change(&source, None, now(), &until_or_after(&source, end));
        assert_eq!(fields(&refused.unwrap_err()), [field]);
    }
    let changed = change(
        &source,
        None,
        now(),
        &until_or_after(&source, End::After(3)),
    );
    assert_eq!(days(&changed.unwrap()).len(), 1);
}
