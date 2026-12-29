use super::*;
use std::{fs, time::Duration};

const OWN_ZONE: &str = include_str!("../../../../docs/calendar/samples/own-zone.ics");
const DAYS: Duration = Duration::from_secs(20);

fn join(sources: &[String]) -> String {
    let mut file = JoinedFile::new("2027-03-01T00:00:00Z".parse().unwrap());
    for source in sources {
        file.note(source);
    }
    let mut text = file.head();
    for source in sources {
        text.push_str(&file.event(source));
    }
    text + JoinedFile::END
}

fn open(text: &str) -> CalendarFile {
    let budget = &mut Budget::new(DAYS, 64 << 20);
    CalendarFile::read(text.as_bytes().to_vec(), budget).unwrap()
}

/// When the event with this UID happens, read only by what the text defines.
fn days(text: &str, uid: &str) -> Vec<String> {
    days_of(text, uid, 2027)
}

fn days_of(text: &str, uid: &str, year: u16) -> Vec<String> {
    let file = open(text);
    let event = file.events().iter().find(|event| event.uid() == uid);
    let window = Window::days(
        &format!("{year}-01-01"),
        &format!("{}-01-01", year + 1),
        "UTC",
    )
    .unwrap();
    let found = occurrences(
        &file.resource(event.unwrap()),
        &window,
        &Budget::new(DAYS, 0),
    );
    let start = |day: &Occurrence| match day.start {
        Moment::Day(day) => day.to_string(),
        Moment::Time(at) => at.to_string(),
    };
    found.unwrap().iter().map(start).collect()
}

fn named(source: &str, uid: &str) -> String {
    source.replace("own-zone@example.invalid", uid)
}

#[test]
fn every_sample_reads_the_same_in_one_file() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/calendar/samples"
    );
    let mut sources: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().unwrap() == "ics")
        .enumerate()
        .map(|(n, path)| {
            // Some samples are versions of one event.
            let source = fs::read_to_string(path).unwrap();
            source.replace("\r\nUID:", &format!("\r\nUID:{n}-"))
        })
        .collect();
    sources.sort();
    let text = join(&sources);
    let file = open(&text);
    assert_eq!(file.events().len(), sources.len());
    assert_eq!(file.left_out(), []);
    for source in &sources {
        let uid = Resource::parse(source).unwrap().uid().to_owned();
        assert_eq!(days(&text, &uid), days(source, &uid), "{uid}");
        let first = source.find("BEGIN:VEVENT").unwrap();
        let event = &source[first..source.rfind("END:VEVENT").unwrap()];
        assert!(text.contains(event), "{uid}: its lines stay as they are");
    }
    assert_eq!(text.matches("TZID:Europe/Berlin\r\n").count(), 1);
}

#[test]
fn two_zones_with_one_name_keep_their_times() {
    // The same name for clocks that are five hours apart.
    let far = OWN_ZONE.replace("+0200", "-0300").replace("+0100", "-0400");
    // Nobody defines it here, so nobody may give it a meaning.
    let bare = {
        let (start, rest) = OWN_ZONE.split_once("BEGIN:VTIMEZONE").unwrap();
        let (_, end) = rest.split_once("END:VTIMEZONE\r\n").unwrap();
        format!("{start}{end}")
    };
    let sources = [
        named(OWN_ZONE, "near"),
        named(&far, "far"),
        named(OWN_ZONE, "near too"),
        named(&far, "far too"),
        named(&bare, "bare"),
    ];
    let text = join(&sources);
    for (source, uid) in sources
        .iter()
        .zip(["near", "far", "near too", "far too", "bare"])
    {
        assert_eq!(days(&text, uid), days(source, uid), "{uid}");
    }
    assert_ne!(days(&text, "near"), days(&text, "far"));
    assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 2);
    let quoted = "DTSTART;TZID=\"Customized Time Zone-2\":20270322T090000\r\n";
    assert_eq!(text.matches(quoted).count(), 2, "{text}");
    assert_eq!(
        text.matches("\r\nTZID:Customized Time Zone-2\r\n").count(),
        1
    );
}

/// A program that does not know the zone reads the file by its definition.
#[test]
fn a_known_zone_is_defined_since_its_first_event() {
    let event = |uid: &str, day: &str, zone: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{zone}BEGIN:VEVENT\r\nUID:{uid}\r\n\
             DTSTART;TZID=America/New_York:{day}T090000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    // It says only what holds today.
    let short = "BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:STANDARD\r\n\
                 DTSTART:20261101T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
                 END:STANDARD\r\nEND:VTIMEZONE\r\n";
    let text = join(&[
        event("new", "20270301", short),
        event("old", "19870701", ""),
        // Summer time began in April until 2006, and in March after that.
        event("april", "20060320", ""),
        event("march", "20070320", ""),
    ]);
    let unknown = text.replace("America/New_York", "Nowhere");
    for (uid, at) in [
        ("new", "2027-03-01T14:00:00Z"),
        ("old", "1987-07-01T13:00:00Z"),
        ("april", "2006-03-20T14:00:00Z"),
        ("march", "2007-03-20T13:00:00Z"),
    ] {
        let year = at[..4].parse().unwrap();
        assert_eq!(days_of(&text, uid, year), [at], "{uid}");
        assert_eq!(
            days_of(&unknown, uid, year),
            [at],
            "{uid} by the definition alone"
        );
    }
    // An event that was saved while the file was written still gets its zone.
    let mut file = JoinedFile::new("2027-03-01T00:00:00Z".parse().unwrap());
    let late = file.event(&event("late", "20270301", ""));
    assert!(late.starts_with("BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\n"));
    assert!(
        !file
            .event(&event("later", "20270301", ""))
            .contains("VTIMEZONE")
    );
}
