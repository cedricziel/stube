use crate::{
    Change, Fields, Point, Refusal, Reminder, Repeat, WantedReminder, change, create, details,
    new_reminders, reminder_words,
};
use jiff::Timestamp;

const TIMED: &str = "DTSTART:20270105T180000Z\nDTEND:20270105T190000Z";
const WHOLE_DAY: &str = "DTSTART;VALUE=DATE:20270105\nDTEND;VALUE=DATE:20270106";

fn now() -> Timestamp {
    "2027-01-01T12:00:00Z".parse().unwrap()
}

fn event(times: &str, alarms: &[&str]) -> String {
    let alarms: Vec<_> = alarms
        .iter()
        .map(|lines| format!("BEGIN:VALARM\n{lines}\nEND:VALARM\n"))
        .collect();
    let alarms = alarms.concat();
    format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:one\nDTSTAMP:20260101T000000Z\nSUMMARY:One\n{times}\n{alarms}END:VEVENT\nEND:VCALENDAR\n"
    )
    .replace('\n', "\r\n")
}

fn rings(trigger: &str) -> String {
    format!("ACTION:DISPLAY\nDESCRIPTION:One\nTRIGGER{trigger}")
}

fn minutes(source: &str) -> Vec<(usize, Option<i32>)> {
    let found = details(source, None).unwrap().reminders;
    found
        .iter()
        .map(|found: &Reminder| (found.id, found.minutes_before_start))
        .collect()
}

fn new(minutes: i32) -> WantedReminder {
    WantedReminder {
        id: None,
        minutes_before_start: Some(minutes),
    }
}

fn keep(id: usize) -> WantedReminder {
    WantedReminder {
        id: Some(id),
        minutes_before_start: None,
    }
}

fn at(id: usize, minutes: i32) -> WantedReminder {
    WantedReminder {
        id: Some(id),
        minutes_before_start: Some(minutes),
    }
}

fn set(source: &str, day: Option<&str>, wanted: &[WantedReminder]) -> Result<String, Refusal> {
    let edit = Change {
        reminders: Some(wanted.to_vec()),
        ..Change::default()
    };
    change(source, day, now(), &edit)
}

/// The fields that are refused.
fn faults(source: &str, wanted: &[WantedReminder]) -> Vec<&'static str> {
    match set(source, None, wanted) {
        Err(Refusal::Fields(faults)) => faults.iter().map(|fault| fault.field).collect(),
        other => panic!("{other:?}"),
    }
}

/// The file with the time of its last change as it was.
fn unmarked(changed: &str) -> String {
    changed.replace("DTSTAMP:20270101T120000Z", "DTSTAMP:20260101T000000Z")
}

#[test]
fn reads_the_reminders_of_common_apps() {
    let timed = [
        (rings(":-PT15M"), Some(15)),
        (rings(":PT0S"), Some(0)),
        (rings(":-P1DT2H"), Some(1_560)),
        (rings(";RELATED=START:-P1W"), Some(10_080)),
        (rings(";VALUE=DURATION:-PT1H"), Some(60)),
        (
            "ACTION:AUDIO\nTRIGGER:-PT5M\nATTACH;VALUE=URI:Chord".into(),
            Some(5),
        ),
        // Each of these rings, but not at a time that the form can say.
        (rings(";VALUE=DATE-TIME:20270105T170000Z"), None),
        (rings(";RELATED=END:-PT5M"), None),
        (rings(":-PT90S"), None),
        (rings(":PT5M"), Some(-5)),
        (rings(":soon"), None),
        (rings(":-PT5M\nREPEAT:2\nDURATION:PT5M"), None),
        (
            "ACTION:EMAIL\nTRIGGER:-PT5M\nSUMMARY:One\nDESCRIPTION:One".into(),
            None,
        ),
    ];
    for (alarm, expected) in timed {
        let source = event(TIMED, &[&alarm]);
        assert_eq!(minutes(&source), [(0, expected)], "{alarm}");
    }
    for (trigger, expected) in [(":PT9H", -540), (":-PT15H", 900), (":-P1D", 1_440)] {
        let source = event(WHOLE_DAY, &[&rings(trigger)]);
        assert_eq!(minutes(&source), [(0, Some(expected))], "{trigger}");
    }
    // An alarm that never rings is no reminder, and the next one keeps its place.
    let silent = "ACTION:NONE\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z";
    let source = event(TIMED, &[silent, &rings(":-PT10M")]);
    assert_eq!(minutes(&source), [(1, Some(10))]);
}

#[test]
fn keeps_other_alarms_byte_for_byte() {
    let silent = "ACTION:NONE\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z";
    let fixed = "UID:a\nX-OWN;X-A=\"b:c\":long\n  folded\nTRIGGER;VALUE=DATE-TIME:20270105T170000Z\nACTION:DISPLAY\nDESCRIPTION:One";
    let source = event(TIMED, &[silent, fixed, &rings(":-PT10M")]);

    let renamed = Change {
        title: Some("Two".into()),
        ..Change::default()
    };
    let changed = change(&source, None, now(), &renamed).unwrap();
    assert_eq!(
        unmarked(&changed),
        source.replace("SUMMARY:One", "SUMMARY:Two")
    );
    assert_eq!(set(&source, None, &[keep(1), keep(2)]).unwrap(), source);

    let added =
        "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-P1D\r\nEND:VALARM\r\n";
    let changed = set(&source, None, &[new(1_440), keep(1), keep(2)]).unwrap();
    let expected = source.replace("END:VEVENT", &format!("{added}END:VEVENT"));
    assert_eq!(unmarked(&changed), expected);

    // An empty list removes what rings, and only that.
    let changed = set(&source, None, &[]).unwrap();
    assert_eq!(unmarked(&changed), event(TIMED, &[silent]));
}

#[test]
fn changes_only_the_trigger() {
    let sound = "ACTION:AUDIO\nTRIGGER;RELATED=START:-PT5M\nATTACH;VALUE=URI:Chord";
    let source = event(TIMED, &[sound, &rings(":-PT10M")]);
    let changed = set(&source, None, &[at(0, 60), at(1, 10)]).unwrap();
    // The number of the version stays: no guest has to answer again.
    assert_eq!(
        unmarked(&changed),
        source.replace("TRIGGER;RELATED=START:-PT5M", "TRIGGER:-PT1H")
    );
    assert_eq!(minutes(&changed), [(0, Some(60)), (1, Some(10))]);
}

/// Lines that a change adds to the event itself stay before the alarm.
#[test]
fn a_new_alarm_comes_after_all_lines_of_the_event() {
    let edit = Change {
        location: Some(Some("Hall".into())),
        reminders: Some(vec![new(10)]),
        ..Change::default()
    };
    let changed = change(&event(TIMED, &[]), None, now(), &edit).unwrap();
    assert!(
        changed.find("LOCATION:Hall") < changed.find("BEGIN:VALARM"),
        "{changed}"
    );
    assert!(
        changed.contains("END:VALARM\r\nEND:VEVENT\r\n"),
        "{changed}"
    );
    assert_eq!(minutes(&changed), [(0, Some(10))]);
}

#[test]
fn one_day_gets_its_own_reminders() {
    let source = event(
        &format!("{TIMED}\nRRULE:FREQ=DAILY;COUNT=3"),
        &[&rings(":-PT10M")],
    );
    let second = details_of_day(&source, 1);
    let changed = set(&source, Some(&second), &[at(0, 30), new(0)]).unwrap();
    assert_eq!(minutes(&changed), [(0, Some(10))]);
    let own = details(&changed, Some(&second)).unwrap().reminders;
    let own: Vec<_> = own.iter().map(|one| one.minutes_before_start).collect();
    assert_eq!(own, [Some(30), Some(0)]);

    // Again on the day that has its own, and the series stays.
    let silenced = set(&changed, Some(&second), &[]).unwrap();
    assert_eq!(details(&silenced, Some(&second)).unwrap().reminders, []);
    assert_eq!(minutes(&silenced), [(0, Some(10))]);
}

/// The name of one day of a series.
fn details_of_day(source: &str, day: usize) -> String {
    let window = crate::Window::days("2027-01-01", "2027-02-01", "UTC").unwrap();
    let budget = crate::Budget::new(std::time::Duration::from_secs(3_600), 0);
    let days = crate::occurrences(source, &window, &budget).unwrap();
    days[day].recurrence_id.clone().unwrap()
}

#[test]
fn refuses_two_at_one_time() {
    let source = event(TIMED, &[&rings(":-PT10M"), &rings(":-PT5M")]);
    assert_eq!(
        faults(&source, &[keep(0), keep(1), new(10)]),
        ["reminders/2"]
    );
    assert_eq!(
        faults(&source, &[new(10), keep(0), keep(1)]),
        ["reminders/0"]
    );
    assert_eq!(faults(&source, &[at(0, 5), keep(1)]), ["reminders/0"]);
    assert_eq!(faults(&source, &[new(30), new(30)]), ["reminders/1"]);
    // Two can change places.
    let changed = set(&source, None, &[at(0, 5), at(1, 10)]).unwrap();
    assert_eq!(minutes(&changed), [(0, Some(5)), (1, Some(10))]);
    // Two that another program set to one time stay, and one of them can move.
    let source = event(TIMED, &[&rings(":-PT10M"), &rings(":-PT10M")]);
    assert_eq!(set(&source, None, &[keep(0), at(1, 10)]).unwrap(), source);
    let changed = set(&source, None, &[at(0, 5), keep(1)]).unwrap();
    assert_eq!(minutes(&changed), [(0, Some(5)), (1, Some(10))]);
}

#[test]
fn never_reads_past_the_limits() {
    let timed = event(TIMED, &[]);
    for minutes in [-1, 40_321, i32::MAX, i32::MIN + 1, i32::MIN] {
        assert_eq!(
            faults(&timed, &[new(minutes)]),
            ["reminders/0"],
            "{minutes}"
        );
    }
    let whole_day = event(WHOLE_DAY, &[]);
    for minutes in [-1_440, 40_321] {
        assert_eq!(
            faults(&whole_day, &[new(minutes)]),
            ["reminders/0"],
            "{minutes}"
        );
    }
    for (source, wanted) in [(&timed, [0, 40_320]), (&whole_day, [-1_439, 40_320])] {
        let changed = set(source, None, &wanted.map(new)).unwrap();
        assert_eq!(
            minutes(&changed),
            [(0, Some(wanted[0])), (1, Some(wanted[1]))]
        );
    }
    // What another program stored beyond them is shown without a time.
    for trigger in [":-PT40321M", ":-P999999W", ":-P9999999999D", ":-"] {
        assert_eq!(
            minutes(&event(TIMED, &[&rings(trigger)])),
            [(0, None)],
            "{trigger}"
        );
    }
    let six = [1, 2, 3, 4, 5, 6].map(|minute| rings(&format!(":-PT{minute}M")));
    let source = event(TIMED, &six.each_ref().map(String::as_str));
    let all = [0, 1, 2, 3, 4, 5].map(keep);
    assert_eq!(set(&source, None, &all).unwrap(), source);
    assert_eq!(
        faults(
            &source,
            &[new(9), keep(0), keep(1), keep(2), keep(3), keep(4)]
        ),
        ["reminders/0"]
    );
    let many = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(new);
    assert_eq!(faults(&timed, &many).last(), Some(&"reminders"));
}

#[test]
fn refuses_a_reminder_that_is_not_there() {
    let source = event(TIMED, &["ACTION:NONE\nTRIGGER:PT0S", &rings(":soon")]);
    // The first one never rings, so no list can name it.
    for wrong in [at(0, 5), keep(2), at(1, 5)] {
        assert_eq!(faults(&source, &[wrong]), ["reminders/0"], "{wrong:?}");
    }
    assert_eq!(faults(&source, &[keep(1), keep(1)]), ["reminders/1"]);
    let nothing = WantedReminder {
        id: None,
        minutes_before_start: None,
    };
    assert_eq!(faults(&source, &[nothing]), ["reminders/0"]);
}

#[test]
fn creates_an_event_with_reminders() {
    let fields = Fields {
        title: "Choir".into(),
        start: Point::time("2027-01-05T18:00:00", Some("Europe/Berlin")).unwrap(),
        end: Point::time("2027-01-05T19:00:00", Some("Europe/Berlin")).unwrap(),
        repeat: Repeat::Never,
        location: None,
        notes: None,
    };
    let source = create("one", now(), &fields, &[new(10), new(1_440)]).unwrap();
    assert_eq!(minutes(&source), [(0, Some(10)), (1, Some(1_440))]);
    let wrong = create("one", now(), &fields, &[new(10), new(10)]).unwrap_err();
    assert_eq!(wrong[0].field, "reminders/1");
}

/// Switches an event of whole days to a time, with these reminders or without a word on them.
fn timed(source: &str, wanted: Option<&[WantedReminder]>) -> Result<String, Refusal> {
    let edit = Change {
        start: Point::time("2027-01-05T18:00:00", Some("Europe/Berlin")),
        end: Point::time("2027-01-05T19:00:00", Some("Europe/Berlin")),
        reminders: wanted.map(<[_]>::to_vec),
        ..Change::default()
    };
    change(source, None, now(), &edit)
}

#[test]
fn an_event_with_a_time_refuses_a_reminder_after_its_start() {
    let source = event(WHOLE_DAY, &[&rings(":-PT15H"), &rings(":PT9H")]);
    let wrong = |wanted: Option<&[WantedReminder]>| -> Vec<&str> {
        match timed(&source, wanted) {
            Err(Refusal::Fields(faults)) => faults.iter().map(|fault| fault.field).collect(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(wrong(None), ["reminders/1"]);
    assert_eq!(wrong(Some(&[keep(1), keep(0)])), ["reminders/0"]);
    assert_eq!(wrong(Some(&[keep(0), at(1, -540)])), ["reminders/1"]);
    assert_eq!(wrong(Some(&[at(1, -5)])), ["reminders/0"]);
    // Another time, or none at all.
    let moved = timed(&source, Some(&[keep(0), at(1, 10)])).unwrap();
    assert_eq!(minutes(&moved), [(0, Some(900)), (1, Some(10))]);
    let left_out = timed(&source, Some(&[keep(0)])).unwrap();
    assert_eq!(minutes(&left_out), [(0, Some(900))]);
    // What fits stays without a word.
    let fits = event(WHOLE_DAY, &[&rings(":-PT15H")]);
    assert_eq!(minutes(&timed(&fits, None).unwrap()), [(0, Some(900))]);
}

#[test]
fn reads_a_reminder_after_the_start_that_a_phone_left() {
    let source = event(TIMED, &[&rings(":PT9H")]);
    assert_eq!(minutes(&source), [(0, Some(-540))]);
    assert_eq!(
        minutes(&event(TIMED, &[&rings(":PT23H59M")])),
        [(0, Some(-1_439))]
    );
    assert_eq!(minutes(&event(TIMED, &[&rings(":PT24H")])), [(0, None)]);
    // It stays with every other change, and nobody can set one.
    let edit = Change {
        title: Some("Two".into()),
        ..Change::default()
    };
    assert_eq!(
        minutes(&change(&source, None, now(), &edit).unwrap()),
        [(0, Some(-540))]
    );
    assert_eq!(set(&source, None, &[at(0, -540)]).unwrap(), source);
    assert_eq!(faults(&source, &[at(0, -60)]), ["reminders/0"]);
}

#[test]
fn an_alarm_rings_unless_all_its_actions_are_none() {
    let source = event(TIMED, &["ACTION:NONE\nACTION:DISPLAY\nTRIGGER:-PT5M"]);
    assert_eq!(new_reminders(&source, None).unwrap().len(), 1);
    assert_eq!(
        new_reminders(&event(TIMED, &["ACTION:NONE\nTRIGGER:-PT5M"]), None).unwrap(),
        []
    );
}

#[test]
fn finds_the_reminders_that_a_text_adds() {
    let (ten, five) = (rings(":-PT10M"), rings(":-PT5M"));
    let found = |source: &str, stored: Option<&str>| -> Vec<Option<i32>> {
        let found = new_reminders(source, stored).unwrap();
        found.iter().map(|one| one.minutes_before_start).collect()
    };
    let stored = event(TIMED, &[&ten]);
    let more = event(TIMED, &[&five, &ten]);
    assert_eq!(found(&more, None), [Some(5), Some(10)]);
    assert_eq!(found(&more, Some(&stored)), [Some(5)]);
    assert_eq!(found(&stored, Some(&more)), []);
    let renamed = more.replace("SUMMARY:One", "SUMMARY:Two");
    assert_eq!(found(&renamed, Some(&more)), []);

    // The same alarm on one day is not that of the series, nor that of another day.
    let one_day = |day: &str, alarm: &str| {
        let part = format!(
            "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:202701{day}T180000Z\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:202701{day}T180000Z\r\n{}END:VEVENT\r\nEND:VCALENDAR",
            format!("BEGIN:VALARM\n{alarm}\nEND:VALARM\n").replace('\n', "\r\n")
        );
        event(&format!("{TIMED}\nRRULE:FREQ=DAILY;COUNT=5"), &[&ten])
            .replace("END:VCALENDAR", &part)
    };
    let series = event(&format!("{TIMED}\nRRULE:FREQ=DAILY;COUNT=5"), &[&ten]);
    assert_eq!(found(&one_day("06", &ten), Some(&series)), [Some(10)]);
    let changed = one_day("06", &five);
    assert_eq!(found(&changed, Some(&changed)), []);
    assert_eq!(found(&one_day("07", &five), Some(&changed)), [Some(5)]);
    assert_eq!(new_reminders("", None), Err(Refusal::Unreadable));
}

#[test]
fn says_when_a_reminder_rings() {
    let time = Point::time("2027-01-05T18:00:00", Some("UTC")).unwrap();
    let day = Point::day("2027-01-05").unwrap();
    for (start, minutes, words) in [
        (&time, 0, "at the start"),
        (&time, 1, "1 minute before"),
        (&time, 25, "25 minutes before"),
        (&time, 60, "1 hour before"),
        (&time, 1_440, "1 day before"),
        (&time, -540, "9 hours after the start"),
        (&day, -540, "on the day at 09:00"),
        (&day, 0, "on the day at 00:00"),
        (&day, 10, "1 day before at 23:50"),
        (&day, 900, "1 day before at 09:00"),
        (&day, 1_440, "1 day before at 00:00"),
        (&day, 9_540, "7 days before at 09:00"),
    ] {
        assert_eq!(reminder_words(Some(minutes), start).unwrap(), words);
    }
    assert_eq!(reminder_words(None, &time), None);
}
