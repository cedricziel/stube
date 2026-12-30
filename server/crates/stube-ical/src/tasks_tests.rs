use super::*;
use std::time::{Duration, Instant};
use stube_content_lines::lines;

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../../../../docs/tasks/samples/", $name, ".ics"))
    };
}

const MILK: &str = sample!("milk");
const BREAD: &str = sample!("bread-done");
const CALL: &str = sample!("call-with-alarm");
const BINS: &str = sample!("bins-weekly");
const PLANTS: &str = sample!("plants-weekly");
const FILTER: &str = sample!("filter-monthly");
const SUBTASK: &str = sample!("subtask");
const NO_NAME: &str = sample!("no-name");
const ALL: [&str; 8] = [MILK, BREAD, CALL, BINS, PLANTS, FILTER, SUBTASK, NO_NAME];

fn now() -> Timestamp {
    "2027-03-02T18:30:00Z".parse().unwrap()
}

fn day_of(text: &str) -> Date {
    text.parse().unwrap()
}

fn read(source: &str) -> Task {
    Task::parse(source).unwrap_or_else(|| panic!("{source}"))
}

fn named(title: &str) -> TaskChange {
    TaskChange {
        title: Some(title.into()),
        ..TaskChange::default()
    }
}

fn set_done(done: bool) -> TaskChange {
    TaskChange {
        done: Some(done),
        ..TaskChange::default()
    }
}

fn on(due: &str) -> TaskChange {
    TaskChange {
        due: Some(day_of(due)),
        ..TaskChange::default()
    }
}

fn changed(source: &str, change: &TaskChange) -> String {
    change_task(source, now(), change).unwrap()
}

/// The stored bytes of every line, without those of the task itself that have such a name.
fn others<'a>(source: &'a str, names: &[&str]) -> Vec<&'a str> {
    let mut open = Vec::new();
    let mut first = true;
    lines(source)
        .filter(|line| {
            let value = line.value().unwrap().to_owned();
            let own = open.len() == 2 && open[1] == "VTODO" && first;
            match line.name() {
                "BEGIN" => open.push(value),
                "END" => {
                    first &= open.pop().unwrap() != "VTODO";
                }
                name => return !(own && names.contains(&name)),
            }
            true
        })
        .map(|line| &source[line.range])
        .collect()
}

#[test]
fn reads_tasks_of_common_phones() {
    use TaskRepeat::{Never, Other, Weekly};
    for (source, title, done, due, repeat) in [
        (MILK, Some("Milk"), false, None, Never),
        (BREAD, Some("Bread"), true, None, Never),
        (
            CALL,
            Some("Call the plumber; ask for a quote"),
            false,
            Some("2027-03-05"),
            Never,
        ),
        (BINS, Some("Bins out"), false, Some("2027-03-02"), Weekly),
        (
            PLANTS,
            Some("Water the plants"),
            false,
            Some("2027-03-06"),
            Weekly,
        ),
        (
            FILTER,
            Some("Clean the filter"),
            false,
            Some("2027-03-15"),
            Other,
        ),
        (SUBTASK, Some("Seeds 🌱 for Zoë"), true, None, Never),
        (NO_NAME, None, true, None, Never),
    ] {
        let task = read(source);
        assert_eq!(task.title.as_deref(), title);
        assert_eq!((task.done, task.repeat), (done, repeat), "{source}");
        assert_eq!(task.due, due.map(day_of), "{source}");
    }
    let folded = MILK.replace("UID:6F1D2C1A-0B7E", "UID:6F1D\r\n 2C1A-0B7E");
    assert_eq!(read(&folded).uid, "6F1D2C1A-0B7E-4C55-9C52-2A9D1E0C7B11");
    assert_eq!(format!("{:?}", read(MILK)), "Task { .. }");
}

#[test]
fn changing_a_task_keeps_every_other_line() {
    let marks = ["DTSTAMP", "LAST-MODIFIED"];
    let state = ["STATUS", "COMPLETED", "PERCENT-COMPLETE"];
    let days = ["DUE", "DTSTART", "RRULE", "SEQUENCE"];
    let keeps = |old: &str, new: &str, names: &[&str]| {
        let names = [&marks[..], names].concat();
        assert_eq!(others(old, &names), others(new, &names), "{new}");
        let stamp = |name: &str| new.matches(&format!("\r\n{name}:20270302T183000Z")).count();
        assert_eq!(stamp("DTSTAMP"), 1, "{new}");
        assert_eq!(stamp("LAST-MODIFIED"), old.matches("LAST-MODIFIED").count());
    };
    for source in ALL {
        let old = read(source);
        let new = changed(
            source,
            &named("Zoë’s; \\new, \"name\" 🌱 that is long enough to be folded"),
        );
        keeps(source, &new, &["SUMMARY"]);
        assert_eq!(
            read(&new),
            Task {
                title: Some("Zoë’s; \\new, \"name\" 🌱 that is long enough to be folded".into()),
                ..old.clone()
            }
        );
        let new = changed(source, &set_done(!old.done));
        keeps(source, &new, &state);
        assert_eq!(
            read(&new),
            Task {
                done: !old.done,
                ..old.clone()
            }
        );
        let back = changed(&new, &set_done(old.done));
        assert_eq!(others(source, &state).len(), others(&back, &state).len());
        assert_eq!(read(&back), old);
        // What is there already changes no byte, so a phone has nothing to fetch.
        let same = TaskChange {
            title: old.title.clone(),
            done: Some(old.done),
            due: old.due,
        };
        assert_eq!(changed(source, &same), source);
        assert_eq!(changed(source, &TaskChange::default()), source);
    }
    for source in [BINS, PLANTS] {
        let old = read(source);
        for due in ["2027-03-09", "2027-03-11", "2026-12-31", "2028-02-29"] {
            let new = changed(source, &on(due));
            keeps(source, &new, &days);
            assert_eq!(
                read(&new),
                Task {
                    due: Some(day_of(due)),
                    ..old.clone()
                }
            );
        }
    }
}

#[test]
fn ticking_says_when() {
    let done = changed(MILK, &set_done(true));
    assert!(done.contains("\r\nSTATUS:COMPLETED\r\n"), "{done}");
    assert!(done.contains("\r\nCOMPLETED:20270302T183000Z\r\n"));
    assert!(!done.contains("PERCENT-COMPLETE"));
    // A line of its own comes before the alarms (RFC 5545, section 3.6.2).
    let done = changed(CALL, &set_done(true));
    let at = "3.4\r\nCOMPLETED:20270302T183000Z\r\nBEGIN:VALARM\r\n";
    assert!(done.contains(at), "{done}");
    let open = changed(BREAD, &set_done(false));
    assert!(open.contains("\r\nSTATUS:NEEDS-ACTION\r\nPERCENT-COMPLETE:0\r\n"));
    assert!(!open.contains("\r\nCOMPLETED:"), "{open}");
}

#[test]
fn the_status_counts_before_other_signs() {
    for (lines, done) in [
        ("STATUS:needs-action\r\nCOMPLETED:20270301T080000Z", false),
        ("STATUS:IN-PROCESS\r\nPERCENT-COMPLETE:100", false),
        ("status:completed", true),
        ("STATUS:CANCELLED", true),
        ("PERCENT-COMPLETE:100", true),
        ("PERCENT-COMPLETE:99", false),
        ("COMPLETED:20270301T080000Z", true),
        ("X-NOTHING:1", false),
    ] {
        let source = MILK.replace("STATUS:NEEDS-ACTION", lines);
        assert_eq!(read(&source).done, done, "{lines}");
        let other = changed(&source, &set_done(!done));
        assert_eq!(read(&other).done, !done, "{other}");
    }
}

#[test]
fn moving_a_weekly_task_keeps_its_time() {
    let new = changed(BINS, &on("2027-03-11"));
    for line in [
        "DTSTART;TZID=Europe/Berlin:20270311T190000",
        "DUE;TZID=Europe/Berlin:20270311T190000",
        "RRULE:FREQ=WEEKLY;BYDAY=TH",
        "SEQUENCE:4",
        "TRIGGER:-PT30M",
    ] {
        assert!(new.contains(&format!("\r\n{line}\r\n")), "{line}\n{new}");
    }
    let new = changed(PLANTS, &on("2027-03-13"));
    assert!(new.contains("\r\nDUE;VALUE=DATE:20270313\r\nRRULE:FREQ=WEEKLY\r\n"));
    // Two days to do it: the start moves as far as the date.
    let long = BINS.replace(
        "DUE;TZID=Europe/Berlin:20270302",
        "DUE;TZID=Europe/Berlin:20270304",
    );
    let new = changed(&long, &on("2027-03-12"));
    assert!(
        new.contains("DTSTART;TZID=Europe/Berlin:20270310T190000"),
        "{new}"
    );
    assert!(new.contains("RRULE:FREQ=WEEKLY;BYDAY=WE"));
    assert_eq!(read(&new).repeat, TaskRepeat::Weekly);
}

#[test]
fn other_repeats_are_not_weekly_and_keep_their_date() {
    let rule = |rule: &str| BINS.replace("FREQ=WEEKLY;INTERVAL=1;BYDAY=TU", rule);
    let others = [
        FILTER.to_owned(),
        rule("FREQ=WEEKLY;INTERVAL=2"),
        rule("FREQ=WEEKLY;COUNT=10"),
        rule("FREQ=WEEKLY;UNTIL=20271231T000000Z"),
        rule("FREQ=WEEKLY;BYDAY=TU,FR"),
        rule("FREQ=WEEKLY;BYDAY=WE"),
        rule("FREQ=DAILY"),
        rule("FREQ=WEEKLY;BYHOUR=7"),
        rule("nonsense"),
        rule("FREQ=WEEKLY\r\nRRULE:FREQ=DAILY"),
        rule("FREQ=WEEKLY\r\nEXDATE;TZID=Europe/Berlin:20270309T190000"),
        rule("FREQ=WEEKLY\r\nRDATE;TZID=Europe/Berlin:20270310T190000"),
        // Half past midnight in Berlin is still the day before in UTC.
        BINS.replace(";TZID=Europe/Berlin:20270302T190000", ":20270301T233000Z")
            .replace("BYDAY=TU", "BYDAY=MO"),
        BINS.replace(
            "DUE;TZID=Europe/Berlin:20270302T190000",
            "DUE:20270302T230000Z",
        ),
        PLANTS.replace("DUE;VALUE=DATE:20270306\r\n", ""),
        PLANTS.replace("DUE;VALUE=DATE:20270306", "DUE:soon"),
    ];
    for source in others {
        let task = read(&source);
        assert_eq!(task.repeat, TaskRepeat::Other, "{source}");
        let moved = change_task(&source, now(), &on("2027-04-06"));
        assert!(matches!(moved, Err(Refusal::Fields(_))), "{source}");
        let ticked = changed(&source, &set_done(true));
        assert!(read(&ticked).done && read(&ticked).repeat == TaskRepeat::Other);
    }
    assert!(change_task(CALL, now(), &on("2027-04-06")).is_err());
    assert!(change_task(MILK, now(), &on("2027-04-06")).is_err());
}

#[test]
fn refuses_what_is_not_one_task() {
    let (_, second) = BREAD.split_once("BEGIN:VTODO").unwrap();
    let main = FILTER.split_inclusive("END:VTODO\r\n").next().unwrap();
    for invalid in [
        MILK.replace("END:VCALENDAR\r\n", &format!("BEGIN:VTODO{second}")),
        FILTER.replacen("filter-monthly@", "private@", 1),
        // Two that are both the task, and a changed day of a task that is missing.
        FILTER.replace("RECURRENCE-ID", "X-RECURRENCE-ID"),
        FILTER.replace(main, "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"),
        format!("{MILK}{BREAD}"),
        MILK.replace("VERSION:2.0", "VERSION:2.0\r\nMETHOD:REQUEST"),
        MILK.replace("VERSION:2.0", "VERSION:1.0"),
        MILK.replace("VERSION:2.0\r\n", ""),
        MILK.replace("VTODO", "VEVENT"),
        MILK.replace("VTODO", "VJOURNAL"),
        MILK.replace("VTODO", "X-TODO"),
        MILK.replace(
            "END:VCALENDAR",
            "BEGIN:VEVENT\r\nEND:VEVENT\r\nEND:VCALENDAR",
        ),
        MILK.replace("END:VTODO", "BEGIN:VTODO\r\nEND:VTODO\r\nEND:VTODO"),
        CALL.replace("END:VALARM\r\n", ""),
        CALL.replace("END:VALARM", "END:VTODO"),
        MILK.replace("END:VCALENDAR\r\n", ""),
        MILK.replace("UID:6F1D", "X-UID:6F1D"),
        MILK.replace("UID:6F1D", &format!("UID:{}", "u".repeat(256))),
        MILK.replace("SUMMARY:Milk", "UID:other\r\nSUMMARY:Milk"),
        MILK.replace("SUMMARY:Milk", "SUMMARY:Milk\r\nSUMMARY:Bread"),
        MILK.replace("SUMMARY:Milk", "SUMMARY"),
        MILK.replace("STATUS:", "STATUS:COMPLETED\r\nstatus:"),
        MILK.replace("Milk", "Milk\n"),
        MILK.replace("Milk", "Milk\r"),
        MILK.replace("Milk", "Milk\0"),
        MILK.replace("Milk", "Milk\u{ffff}"),
        format!("{MILK}SUMMARY:After the end\r\n"),
        String::new(),
    ] {
        assert!(Task::parse(&invalid).is_none(), "{invalid}");
        let changed = change_task(&invalid, now(), &named("New"));
        assert_eq!(changed, Err(Refusal::Unreadable));
    }
}

#[test]
fn an_event_is_no_task_and_a_task_no_event() {
    let event = include_str!("../../../../docs/calendar/pickup.ics");
    assert!(Task::parse(event).is_none());
    assert!(Resource::parse(event).is_some());
    for task in ALL {
        assert!(Resource::parse(task).is_none());
    }
}

#[test]
fn limits_hold_and_cost_little() {
    let fill = |text: &str| MILK.replace("SUMMARY:Milk", &format!("{text}\r\nSUMMARY:Milk"));
    let nested = |depth: usize| {
        let (open, close) = ("BEGIN:X-A\r\n".repeat(depth), "END:X-A\r\n".repeat(depth));
        fill(&format!("{open}{}", close.trim_end()))
    };
    let days = |count: usize| fill(&format!("EXDATE:{}", vec!["20270301"; count].join(",")));
    let part = "BEGIN:VTODO\r\nUID:6F1D2C1A-0B7E-4C55-9C52-2A9D1E0C7B11\r\nRECURRENCE-ID:20270301\r\nEND:VTODO\r\n";
    let parts = |count: usize| {
        MILK.replace(
            "END:VCALENDAR",
            &format!("{}END:VCALENDAR", part.repeat(count)),
        )
    };
    let long = |bytes: usize| fill(&format!("X-A:{}", "a".repeat(bytes)));
    let room = MAX_BYTES - long(0).len();
    let began = Instant::now();
    for (most, more) in [
        (nested(6), nested(7)),
        (days(5_000), days(5_001)),
        (parts(2_000), parts(2_001)),
        (long(room), long(room + 1)),
        (
            fill("X-A:1\r\n".repeat(19_900).trim_end()),
            fill("X-A:1\r\n".repeat(20_000).trim_end()),
        ),
    ] {
        assert!(Task::parse(&most).is_some());
        assert!(Task::parse(&more).is_none());
    }
    let largest = long(room);
    assert_eq!(
        change_task(&largest, now(), &named("Longer")),
        Err(Refusal::TooLarge)
    );
    // A clock, because reading a task follows no rule and takes no steps. This takes a tenth of
    // a second.
    assert!(began.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_new_task_reads_as_it_was_made() {
    let due = day_of("2027-03-02");
    for (done, weekly) in [(false, None), (true, None), (false, Some(due))] {
        let source = create_task("one@stube", now(), "Milk, 2 l; fresh", done, weekly).unwrap();
        assert_eq!(
            read(&source),
            Task {
                uid: "one@stube".into(),
                title: Some("Milk, 2 l; fresh".into()),
                done,
                due: weekly,
                repeat: weekly.map_or(TaskRepeat::Never, |_| TaskRepeat::Weekly),
                more: false,
            }
        );
        assert_eq!(source.contains("COMPLETED:20270302T183000Z"), done);
    }
    for title in ["", "  ", "Two\nlines", "Two\r\nlines", "Nul\0"] {
        assert!(create_task("one", now(), title, false, None).is_err());
        assert!(matches!(
            change_task(MILK, now(), &named(title)),
            Err(Refusal::Fields(_))
        ));
    }
}

#[test]
fn a_separate_task_has_no_link_to_others() {
    let linked = SUBTASK.replacen(
        "END:VTODO",
        "RELATED-TO;RELTYPE=CHILD:one\r\nRELATED-TO:a very long identifier that goes on for \r\n more than one line\r\nBEGIN:VALARM\r\nUID:alarm\r\nRELATED-TO:alarm-before\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VTODO",
        1,
    );
    let separate = separate_task(&linked, "new").unwrap();
    assert_eq!(read(&separate).uid, "new");
    assert_eq!(read(&separate).title, read(SUBTASK).title);
    let old = read(SUBTASK).uid;
    for gone in [old.as_str(), "CHILD", "a very long", "more than one line"] {
        assert!(!separate.contains(gone), "{gone}: {separate}");
    }
    assert!(separate.contains("\r\nUID:alarm\r\nRELATED-TO:alarm-before\r\n"));

    // Changed days carry the same UID as their series.
    let separate = separate_task(FILTER, "new").unwrap();
    assert_eq!(separate.matches("UID:new\r\n").count(), 2);
    assert!(!separate.contains(&read(FILTER).uid) && !separate.contains("RELATED-TO"));

    for source in [MILK, BREAD, CALL, BINS, PLANTS, SUBTASK, NO_NAME] {
        let separate = separate_task(source, "new").unwrap();
        assert_eq!(
            others(&separate, &["UID", "RELATED-TO"]),
            others(source, &["UID", "RELATED-TO"])
        );
    }
    assert_eq!(separate_task("no task", "new"), None);
    assert_eq!(separate_task(MILK, ""), None);
}

#[test]
fn says_whether_the_text_holds_more() {
    let with = |line: &str| {
        let text = format!("{line}\r\nEND:VTODO");
        read(&MILK.replacen("END:VTODO", &text, 1)).more
    };
    for line in [
        "DESCRIPTION:Oat",
        "LOCATION:Shop",
        "URL:https://example.invalid",
        "PRIORITY:1",
        "DUE;VALUE=DATE:20270301",
        "RRULE:FREQ=DAILY",
        "X-PLACE:geo:52.5,13.4",
        "BEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM",
    ] {
        assert!(with(line), "{line}");
    }
    for line in [
        "PRIORITY:0",
        "X-ORDER:812",
        "DESCRIPTION:",
        "RELATED-TO:x",
        "SEQUENCE:2",
    ] {
        assert!(!with(line), "{line}");
    }
    let weekly = |due: &str| {
        let text = format!("{due}\r\nRRULE:FREQ=WEEKLY\r\nEND:VTODO");
        read(&MILK.replacen("END:VTODO", &text, 1))
    };
    let day = weekly("DUE;VALUE=DATE:20270301");
    assert_eq!((day.repeat, day.more), (TaskRepeat::Weekly, false));
    // The web shows the day and not the time.
    let time = weekly("DUE:20270301T080000");
    assert_eq!((time.repeat, time.more), (TaskRepeat::Weekly, true));
}

/// A weekly task with these alarms.
fn with_alarms(due: &str, triggers: &[&str]) -> String {
    let alarms = triggers
        .iter()
        .map(|trigger| format!("BEGIN:VALARM\r\nACTION:DISPLAY\r\n{trigger}\r\nEND:VALARM\r\n"))
        .collect::<Vec<_>>()
        .concat();
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:a\r\n{due}\r\nRRULE:FREQ=WEEKLY\r\n{alarms}END:VTODO\r\nEND:VCALENDAR\r\n"
    )
}

fn triggers(source: &str) -> Vec<&str> {
    let lines = source.split("\r\n");
    lines.filter(|line| line.starts_with("TRIGGER")).collect()
}

#[test]
fn alarms_at_a_fixed_time_move_with_the_date() {
    let relative = "TRIGGER;RELATED=END:-PT30M";
    let utc = "TRIGGER;VALUE=DATE-TIME:20270324T050000Z";
    // The clocks change on 28 March, so 6 in the morning is another hour in UTC.
    let berlin = with_alarms("DUE;TZID=Europe/Berlin:20270324T070000", &[relative, utc]);
    let moved = changed(&berlin, &on("2027-03-31"));
    let summer = "TRIGGER;VALUE=DATE-TIME:20270331T040000Z";
    assert_eq!(triggers(&moved), [relative, summer]);
    assert_eq!(
        triggers(&changed(&moved, &on("2027-03-24"))),
        [relative, utc]
    );

    // Without a zone nobody knows where the clocks change.
    for due in ["DUE;VALUE=DATE:20270324", "DUE:20270324T070000"] {
        let local = "TRIGGER;VALUE=DATE-TIME:20270324T060000";
        let moved = changed(&with_alarms(due, &[utc, local]), &on("2027-03-31"));
        assert_eq!(
            triggers(&moved),
            [
                "TRIGGER;VALUE=DATE-TIME:20270331T050000Z",
                "TRIGGER;VALUE=DATE-TIME:20270331T060000"
            ]
        );
    }
    // Some programs write a small z, which is UTC as well.
    let small = with_alarms(
        "DUE;VALUE=DATE:20270324",
        &["TRIGGER;VALUE=DATE-TIME:20270324T050000z"],
    );
    assert_eq!(
        triggers(&changed(&small, &on("2027-03-31"))),
        ["TRIGGER;VALUE=DATE-TIME:20270331T050000Z"]
    );
    // Only a new date moves them.
    let done = changed(&berlin, &set_done(true));
    assert_eq!(triggers(&changed(&done, &named("Plants"))), [relative, utc]);
    let last = with_alarms(
        "DUE;VALUE=DATE:20270324",
        &["TRIGGER;VALUE=DATE-TIME:99991230T050000Z"],
    );
    assert!(change_task(&last, now(), &on("2027-03-31")).is_err());
}
