use super::super::*;
use super::{Week, this_week as whole};

/// How the week of the date stands, and the next date.
fn this_week(source: &str) -> Option<(Week, Option<Date>)> {
    whole(source).map(|week| (week.state, week.next))
}

const PLANTS: &str = include_str!("../../../../../docs/tasks/samples/plants-weekly.ics");
const BINS: &str = include_str!("../../../../../docs/tasks/samples/bins-weekly.ics");

fn day_of(text: &str) -> Date {
    text.parse().unwrap()
}

/// With these lines in the task itself, before its rule.
fn with(source: &str, lines: &str) -> String {
    source.replacen("RRULE", &format!("{lines}\r\nRRULE"), 1)
}

/// With one more `VTODO` for a single week.
fn week(source: &str, lines: &str) -> String {
    let uid = Task::parse(source).unwrap().uid;
    let part = format!("BEGIN:VTODO\r\nUID:{uid}\r\n{lines}\r\nEND:VTODO\r\nEND:VCALENDAR");
    source.replace("END:VCALENDAR", &part)
}

fn done(source: &str, id: &str) -> String {
    week(source, &format!("RECURRENCE-ID{id}\r\nSTATUS:COMPLETED"))
}

fn on(source: &str, due: &str) -> String {
    let now = "2027-03-02T18:30:00Z".parse().unwrap();
    let change = TaskChange {
        due: Some(day_of(due)),
        ..TaskChange::default()
    };
    change_task(source, now, &change).unwrap()
}

#[test]
fn single_weeks_that_are_done_or_left_out() {
    use Week::{Done, LeftOut, Open};
    let plants = |days: &[&str]| {
        days.iter().fold(PLANTS.to_owned(), |text, day| {
            done(&text, &format!(";VALUE=DATE:{day}"))
        })
    };
    let berlin = ";TZID=Europe/Berlin:";
    for (source, now, next) in [
        (PLANTS.to_owned(), Open, "2027-03-13"),
        (plants(&["20270306"]), Done, "2027-03-13"),
        (plants(&["20270313", "20270306"]), Done, "2027-03-20"),
        (plants(&["20270313"]), Open, "2027-03-20"),
        // A week before the date says nothing about what is next.
        (plants(&["20270227"]), Open, "2027-03-13"),
        (
            with(PLANTS, "EXDATE;VALUE=DATE:20270306"),
            LeftOut,
            "2027-03-13",
        ),
        (
            with(PLANTS, "EXDATE;VALUE=DATE:20270313,20270320"),
            Open,
            "2027-03-27",
        ),
        // There is nothing on a Sunday that could be left out.
        (
            with(PLANTS, "EXDATE;VALUE=DATE:20270307"),
            Open,
            "2027-03-13",
        ),
        (
            done(BINS, &format!("{berlin}20270302T190000")),
            Done,
            "2027-03-09",
        ),
        // The same moment in UTC, before and after the clocks change.
        (done(BINS, ":20270302T180000Z"), Done, "2027-03-09"),
        (done(BINS, ":20270330T170000Z"), Open, "2027-03-09"),
    ] {
        assert_eq!(Task::parse(&source).unwrap().repeat, TaskRepeat::Weekly);
        assert_eq!(
            this_week(&source),
            Some((now, Some(day_of(next)))),
            "{source}"
        );
    }
    let cancelled = done(PLANTS, ";VALUE=DATE:20270306").replace("COMPLETED", "CANCELLED");
    assert_eq!(this_week(&cancelled).unwrap().0, Done);
}

#[test]
fn a_week_that_differs_leaves_the_task_weekly() {
    let part = |day: &str, lines: &str| {
        week(
            PLANTS,
            &format!("RECURRENCE-ID;VALUE=DATE:{day}\r\n{lines}"),
        )
    };
    let title = "SUMMARY:Water the plants";
    let day = "DUE;VALUE=DATE:20270313";
    for (source, due) in [
        (
            part("20270313", &format!("{day}\r\nSUMMARY:Water the roses")),
            "2027-03-06",
        ),
        (
            part("20270313", &format!("{day}\r\n{title}\r\nDESCRIPTION:Less")),
            "2027-03-06",
        ),
        (
            part("20270313", &format!("{title}\r\nDUE;VALUE=DATE:20270314")),
            "2027-03-06",
        ),
        (part("20270306", title), "2027-03-06"),
        // This week is on another day, also when that has a time.
        (
            part("20270306", &format!("{title}\r\nDUE;VALUE=DATE:20270308")),
            "2027-03-08",
        ),
        (
            part("20270306", &format!("{title}\r\nDUE:20270308T090000")),
            "2027-03-08",
        ),
        // Half past midnight in Berlin is still the day before in UTC.
        (
            week(
                BINS,
                "RECURRENCE-ID:20270302T180000Z\r\nDUE:20270303T233000Z",
            ),
            "2027-03-04",
        ),
    ] {
        let task = Task::parse(&source).unwrap();
        assert_eq!(
            (task.repeat, task.more),
            (TaskRepeat::Differs, true),
            "{source}"
        );
        assert_eq!(whole(&source).unwrap().due, day_of(due), "{source}");
    }
    // The week that differs is next, and goes when it is over.
    let source = part("20270313", &format!("{day}\r\nSUMMARY:Water the roses"));
    let moved = on(&source, "2027-03-13");
    assert!(moved.contains("SUMMARY:Water the roses"), "{moved}");
    assert_eq!(Task::parse(&moved).unwrap().repeat, TaskRepeat::Differs);
    let over = on(&moved, "2027-03-20");
    assert_eq!(Task::parse(&over).unwrap().repeat, TaskRepeat::Weekly);
    assert!(!over.contains("RECURRENCE-ID"), "{over}");
}

#[test]
fn a_week_that_does_not_fit_is_no_weekly_task() {
    for source in [
        // All weeks from this one on, a day that the rule has not, and another kind of time.
        done(PLANTS, ";RANGE=THISANDFUTURE;VALUE=DATE:20270306"),
        done(PLANTS, ";VALUE=DATE:20270307"),
        done(PLANTS, ":20270306T080000"),
        done(BINS, ";VALUE=DATE:20270302"),
        done(BINS, ";TZID=Europe/Berlin:20270302T200000"),
        with(PLANTS, "RDATE;VALUE=DATE:20270307"),
        with(PLANTS, "EXDATE:soon"),
        week(
            PLANTS,
            "RECURRENCE-ID;VALUE=DATE:20270307\r\nSUMMARY:Sunday",
        ),
    ] {
        assert_eq!(
            Task::parse(&source).unwrap().repeat,
            TaskRepeat::Other,
            "{source}"
        );
        assert_eq!(this_week(&source), None);
    }
}

#[test]
fn a_new_date_takes_out_the_weeks_that_are_over() {
    let source = with(PLANTS, "EXDATE;VALUE=DATE:20270306,20270320");
    let source = done(&source, ";VALUE=DATE:20270313");
    let source = done(&source, ";VALUE=DATE:20270327");
    let moved = on(&source, "2027-03-13");
    assert!(
        moved.contains("\r\nEXDATE;VALUE=DATE:20270320\r\n"),
        "{moved}"
    );
    assert!(
        !moved.contains("RECURRENCE-ID;VALUE=DATE:20270313"),
        "{moved}"
    );
    assert!(
        moved.contains("RECURRENCE-ID;VALUE=DATE:20270327"),
        "{moved}"
    );
    assert_eq!(
        this_week(&moved),
        Some((Week::Open, Some(day_of("2027-04-03"))))
    );
    // On another weekday none of them is left.
    let moved = on(&source, "2027-03-11");
    assert!(
        !moved.contains("EXDATE") && !moved.contains("RECURRENCE-ID"),
        "{moved}"
    );
    assert_eq!(on(&source, "2027-03-06"), source);
    // A time keeps its zone, and the alarm its place.
    let moved = on(
        &done(BINS, ";TZID=Europe/Berlin:20270302T190000"),
        "2027-03-09",
    );
    assert!(
        moved.contains("\r\nDUE;TZID=Europe/Berlin:20270309T190000\r\n"),
        "{moved}"
    );
    assert_eq!(moved.matches("BEGIN:VTODO").count(), 1, "{moved}");
    assert!(moved.contains("\r\nTRIGGER:-PT30M\r\n"), "{moved}");
}

#[test]
fn a_week_that_is_open_again_says_nothing_new() {
    let open = week(
        PLANTS,
        "RECURRENCE-ID;VALUE=DATE:20270313\r\nSUMMARY:Water the plants\r\n\
         DTSTART;VALUE=DATE:20270313\r\nDUE;VALUE=DATE:20270313\r\n\
         STATUS:NEEDS-ACTION\r\nX-MOZ-GENERATION:2",
    );
    let next = Some(day_of("2027-03-13"));
    assert_eq!(this_week(&open), Some((Week::Open, next)), "{open}");
    // It would keep the old name, so it goes with a new one.
    let now = "2027-03-02T18:30:00Z".parse().unwrap();
    let change = TaskChange {
        title: Some("Roses".into()),
        ..TaskChange::default()
    };
    let named = change_task(&open, now, &change).unwrap();
    assert!(!named.contains("RECURRENCE-ID"), "{named}");
    assert_eq!(Task::parse(&named).unwrap().repeat, TaskRepeat::Weekly);
}
