use super::*;
use calcard_next::common::timezone::IanaTz;
use jiff::SignedDuration;
use std::{fs, path::Path, time::Duration};
use stube_content_lines::unescape;

fn point(text: &str, zone: &str) -> Point {
    if text.len() == 10 {
        Point::day(text).unwrap()
    } else {
        Point::time(text, (!zone.is_empty()).then_some(zone)).unwrap()
    }
}

fn event(start: &str, end: &str, zone: &str) -> Fields {
    Fields {
        title: "Choir".into(),
        start: point(start, zone),
        end: point(end, zone),
        repeat: Repeat::Never,
        location: None,
        notes: None,
    }
}

fn weekly(count: u32) -> Repeat {
    by(Frequency::Weekly, End::After(count))
}

fn by(frequency: Frequency, end: End) -> Repeat {
    Repeat::By(Rule {
        frequency,
        interval: 1,
        weekdays: Vec::new(),
        end,
    })
}

fn written(fields: &Fields) -> String {
    let zone = match &fields.start {
        Point::Time(_, Some(zone)) => zone.replace('/', "-"),
        _ => "day".into(),
    };
    let uid = format!("made-{zone}@example.invalid");
    let now = "2026-12-28T12:00:00Z".parse().unwrap();
    let source = create(&uid, now, fields).unwrap();
    assert_eq!(Resource::parse(&source).unwrap().uid(), uid);
    source
}

fn budget() -> Budget {
    Budget::new(Duration::from_secs(3_600), 0)
}

/// A zone with a yearly rule, one without a clock change and one that follows the moon.
/// `write_days.py` reads the same files with another program, by their own definitions.
#[test]
fn writes_a_zone_that_other_programs_agree_with() {
    for (name, zone) in [
        ("made-berlin", "Europe/Berlin"),
        ("made-tokyo", "Asia/Tokyo"),
        ("made-gaza", "Asia/Gaza"),
    ] {
        let mut fields = event("2027-03-04T19:30:00", "2027-03-04T21:00:00", zone);
        fields.repeat = weekly(6);
        let source = written(&fields);
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../docs/calendar/samples"
        ))
        .join(format!("{name}.ics"));
        if std::env::var_os("STUBE_WRITE_SAMPLES").is_some() {
            fs::write(&path, &source).unwrap();
        }
        assert_eq!(fs::read_to_string(path).unwrap(), source);
    }
    let berlin = written(&event(
        "2030-03-04T19:30:00",
        "2030-03-04T21:00:00",
        "Europe/Berlin",
    ));
    let rules: Vec<_> = berlin
        .lines()
        .filter(|line| line.starts_with("RRULE"))
        .collect();
    assert_eq!(
        rules,
        [
            "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
            "RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU",
        ]
    );
    assert!(berlin.contains("DTSTART:19960331T020000"), "{berlin}");
}

/// Every zone, read back by the definition alone: before and after each change of the
/// clocks for 20 years, and twelve times a year in between.
#[test]
fn every_zone_reads_back_by_its_definition() {
    let mut wrong = Vec::new();
    for (start, years) in [("2027-01-15", 20), ("1976-06-15", 20), ("1961-02-01", 5)] {
        for zone in IanaTz::all().filter(|zone| !matches!(zone.name(), "UTC" | "Etc/UTC")) {
            let start = Point::time(&format!("{start}T12:00:00"), Some(zone.name())).unwrap();
            let Point::Time(clock, _) = &start else {
                unreachable!()
            };
            let mut fields = event("2027-01-15", "2027-01-16", "");
            fields.end = start.clone();
            fields.start = start.clone();
            // Under this name nobody knows the zone but from the file.
            let source = written(&fields).replace(zone.name(), "Own");
            let calendar = read(&source).unwrap();
            let window = Window::between(None, Some("20600101T000000Z")).unwrap();
            let own = zones::own_zone(&calendar, "Own", &window).unwrap();
            let expected = zone.time_zone();
            let from = expected
                .to_ambiguous_timestamp(*clock)
                .compatible()
                .unwrap();
            let to = from + SignedDuration::from_hours(24 * 365 * years);
            let changes = expected.following(from).map(|change| change.timestamp());
            let months = (0..12 * years).map(|n| from + SignedDuration::from_hours(730 * n));
            for at in changes.take_while(|at| *at < to).chain(months) {
                for minutes in [-90, -30, 0, 30, 90] {
                    let clock = expected.to_datetime(at + SignedDuration::from_mins(minutes));
                    let right = expected.to_ambiguous_timestamp(clock).compatible().unwrap();
                    // The reader leaves out the seconds that a few old offsets have.
                    let whole = expected.to_offset(right).seconds() % 60 == 0;
                    if right >= from && whole && own.instant(clock) != right {
                        wrong.push(format!("{} {clock} {right}", zone.name()));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
}

#[test]
fn writes_each_repeat_and_reads_its_days() {
    let days = |fields: &Fields, from: &str, to: &str| -> Vec<String> {
        let window = Window::days(from, to, "Europe/Berlin").unwrap();
        occurrences(&written(fields), &window, &budget())
            .unwrap()
            .into_iter()
            .map(|day| window.show(day.start))
            .collect()
    };
    let mut fields = event(
        "2027-03-23T09:00:00",
        "2027-03-23T10:00:00",
        "Europe/Berlin",
    );
    let last = || End::On(day("2027-04-01").unwrap());
    for (repeat, line, count) in [
        (Repeat::Never, None, 1),
        (
            by(Frequency::Daily, last()),
            Some("FREQ=DAILY;UNTIL=20270401T215959Z"),
            10,
        ),
        (
            by(Frequency::Daily, End::After(3)),
            Some("FREQ=DAILY;COUNT=3"),
            3,
        ),
        (by(Frequency::Monthly, End::Never), Some("FREQ=MONTHLY"), 12),
        (by(Frequency::Yearly, End::Never), Some("FREQ=YEARLY"), 1),
        (
            Repeat::By(Rule {
                frequency: Frequency::Weekly,
                interval: 2,
                weekdays: vec![Weekday::Thursday, Weekday::Tuesday, Weekday::Thursday],
                end: last(),
            }),
            Some("FREQ=WEEKLY;INTERVAL=2;UNTIL=20270401T215959Z;BYDAY=TU,TH"),
            2,
        ),
    ] {
        fields.repeat = repeat;
        let source = written(&fields);
        // The zone has rules of its own.
        let (_, own) = source.split_once("BEGIN:VEVENT").unwrap();
        let rule = own.lines().find_map(|text| text.strip_prefix("RRULE:"));
        assert_eq!(rule, line);
        assert_eq!(
            days(&fields, "2027-03-01", "2028-03-01").len(),
            count,
            "{line:?}"
        );
    }
    let mut birthday = event("2028-02-29", "2028-03-01", "");
    birthday.repeat = by(Frequency::Yearly, End::On(day("2032-02-29").unwrap()));
    assert!(written(&birthday).contains("RRULE:FREQ=YEARLY;UNTIL=20320229\r\n"));
    assert_eq!(days(&birthday, "2032-02-01", "2032-04-01"), ["2032-02-29"]);
}

#[test]
fn keeps_every_character_of_the_texts() {
    let mut fields = event("2027-03-26", "2027-03-30", "");
    fields.title =
        "Käse; Brot, 100 % \\ Ümläute und ein sehr langer Titel, der gefaltet wird 🎉".into();
    fields.location = Some("Example Street 1, Berlin\nBack yard".into());
    fields.notes = Some("BEGIN:VALARM\nEND:VEVENT\n\ttab".into());
    let source = written(&fields);
    assert!(source.contains("DTSTART;VALUE=DATE:20270326\r\nDTEND;VALUE=DATE:20270330\r\n"));
    assert!(source.lines().all(|line| line.len() <= 75));
    let text = |name: &str| {
        lines(&source)
            .find(|line| line.name() == name)
            .map(|line| unescape(line.value().unwrap()))
    };
    assert_eq!(text("SUMMARY"), Some(fields.title));
    assert_eq!(text("LOCATION"), fields.location);
    assert_eq!(text("DESCRIPTION"), fields.notes);
}

#[test]
fn names_each_field_that_cannot_be_stored() {
    let good = event(
        "2027-03-23T09:00:00",
        "2027-03-23T10:00:00",
        "Europe/Berlin",
    );
    let change = |change: &dyn Fn(&mut Fields)| {
        let mut fields = good.clone();
        change(&mut fields);
        match create("made@example.invalid", Timestamp::UNIX_EPOCH, &fields) {
            Ok(source) => panic!("{source}"),
            Err(faults) => faults.iter().map(|fault| fault.field).collect::<Vec<_>>(),
        }
    };
    let time = |text: &str| point(text, "Europe/Berlin");
    let rule = |change: &dyn Fn(&mut Rule)| {
        let mut rule = Rule {
            frequency: Frequency::Weekly,
            interval: 1,
            weekdays: Vec::new(),
            end: End::Never,
        };
        change(&mut rule);
        Repeat::By(rule)
    };
    for (found, field) in [
        (change(&|f| f.title = " ".into()), "title"),
        (change(&|f| f.title = "a\u{b}".into()), "title"),
        (change(&|f| f.title = "a".repeat(256)), "title"),
        (
            change(&|f| f.location = Some("a".repeat(1_001))),
            "location",
        ),
        (change(&|f| f.notes = Some("\0".into())), "notes"),
        (change(&|f| f.end = time("2027-03-23T08:59:00")), "end"),
        (change(&|f| f.end = point("2027-03-24", "")), "end"),
        (change(&|f| f.start = time("1799-12-31T09:00:00")), "start"),
        (
            change(&|f| f.start = point("2027-03-23T09:00:00", "floating")),
            "start",
        ),
        // Known to some programs, and not a name that all of them know.
        (
            change(&|f| f.start = point("2027-03-23T09:00:00", "W. Europe Standard Time")),
            "start",
        ),
        // 02:30 does not exist on this night and counts as 03:30.
        (
            change(&|f| {
                f.start = time("2027-03-28T02:30:00");
                f.end = time("2027-03-28T03:15:00");
            }),
            "end",
        ),
        (
            change(&|f| f.repeat = rule(&|r| r.interval = 0)),
            "repeat/interval",
        ),
        (
            change(&|f| f.repeat = rule(&|r| r.end = End::After(0))),
            "repeat/count",
        ),
        (
            change(&|f| f.repeat = rule(&|r| r.end = End::On(day("2027-03-22").unwrap()))),
            "repeat/until",
        ),
        (
            change(&|f| f.repeat = rule(&|r| r.weekdays = vec![Weekday::Friday])),
            "repeat/weekdays",
        ),
    ] {
        assert_eq!(found, [field]);
    }
}
