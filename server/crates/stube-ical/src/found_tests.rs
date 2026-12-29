use super::*;
use std::time::Duration;

fn event(lines: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        lines.replace('\n', "\r\n")
    )
}

fn found(lines: &str) -> [String; 2] {
    let words = words(&event(lines)).unwrap();
    [words.title, words.text]
}

#[test]
fn words_are_title_place_and_note() {
    let start = "DTSTART:20270323T100000Z\n";
    let said = format!("{start}SUMMARY:Choir\\, large\nLOCATION:Hall 5\nDESCRIPTION:Bring\\nnotes");
    assert_eq!(found(&said), ["Choir, large", "Hall 5\nBring\nnotes"]);
    assert_eq!(found(start.trim_end()), ["", ""]);
    assert!(words("BEGIN:VCALENDAR").is_none());
}

#[test]
fn a_changed_day_adds_only_what_it_says_differently() {
    let series = "DTSTART:20270323T100000Z\nRRULE:FREQ=WEEKLY\nSUMMARY:Choir\nLOCATION:Hall";
    let day =
        "RECURRENCE-ID:20270330T100000Z\nDTSTART:20270330T110000Z\nSUMMARY:Choir\nLOCATION:Church";
    let next = "\nEND:VEVENT\nBEGIN:VEVENT\nUID:one\n";
    let wanted = ["Choir", "Hall\nChurch"];
    assert_eq!(found(&format!("{series}{next}{day}")), wanted);
    // Some programs write the changed day first.
    assert_eq!(found(&format!("{day}{next}{series}")), wanted);
}

/// The day that a result names at noon on 1 April 2027.
fn day(lines: &str) -> String {
    let now = "2027-04-01T12:00:00Z".parse().unwrap();
    let budget = Budget::new(Duration::from_secs(3_600), 0);
    let day = nearest(&event(lines), now, &budget).unwrap();
    let zone = match &day {
        Point::Time(_, Some(zone)) => zone.as_str(),
        _ => "",
    };
    format!("{} {zone}", day.text()).trim_end().to_owned()
}

#[test]
fn the_next_day_counts_and_else_the_last() {
    let berlin = "DTSTART;TZID=Europe/Berlin:20270105T140000\nDURATION:PT1H";
    let cases = [
        // Once, long ago, today and far ahead.
        (berlin.to_owned(), "2027-01-05T14:00:00"),
        (
            "DTSTART:19700105T140000Z".to_owned(),
            "1970-01-05T14:00:00 UTC",
        ),
        (
            "DTSTART:20270401T113000Z\nDURATION:PT1H".to_owned(),
            "2027-04-01T11:30:00 UTC",
        ),
        ("DTSTART;VALUE=DATE:20270401".to_owned(), "2027-04-01"),
        ("DTSTART:20620105T140000".to_owned(), "2062-01-05T14:00:00"),
        // The clock of the event stays the same in summer.
        (
            format!("{berlin}\nRRULE:FREQ=WEEKLY"),
            "2027-04-06T14:00:00",
        ),
        (
            format!("{berlin}\nRRULE:FREQ=WEEKLY;COUNT=3"),
            "2027-01-19T14:00:00",
        ),
        (
            format!("{berlin}\nRRULE:FREQ=YEARLY;INTERVAL=5"),
            "2032-01-05T14:00:00",
        ),
        (
            "DTSTART;VALUE=DATE:20160229\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29".to_owned(),
            "2028-02-29",
        ),
        // Too many days to list them.
        (
            "DTSTART:20270105T140000Z\nRRULE:FREQ=MINUTELY".to_owned(),
            "2027-01-05T14:00:00 UTC",
        ),
    ];
    for (lines, wanted) in cases {
        assert_eq!(day(&lines), wanted, "{lines}");
    }
}

#[test]
fn a_zone_from_the_file_is_followed() {
    let zone = "BEGIN:VTIMEZONE\r\nTZID:Harbour\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0530\r\nTZOFFSETTO:+0530\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT";
    let event = event("DTSTART;TZID=Harbour:20270405T090000").replacen("BEGIN:VEVENT", zone, 1);
    let now = "2027-04-01T12:00:00Z".parse().unwrap();
    let day = nearest(&event, now, &Budget::new(Duration::from_secs(3_600), 0)).unwrap();
    assert_eq!(day, Point::time("2027-04-05T09:00:00", None).unwrap());
}

#[test]
fn no_day_after_the_time_is_over() {
    let event = event("DTSTART:20270105T140000Z\nRRULE:FREQ=WEEKLY");
    let now = "2027-04-01T12:00:00Z".parse().unwrap();
    assert!(nearest(&event, now, &Budget::new(Duration::ZERO, 0)).is_none());
}
