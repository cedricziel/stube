use super::{
    Card, ContactAddressChange, ContactChange, ContactEntryChange, ContactFields, Refused, create,
    tests::{OLD_APP, PHONE_A, PHONE_B, fields},
};

#[expect(
    clippy::unnecessary_wraps,
    reason = "every field of a change is optional"
)]
fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

const TIME: &str = "2027-01-31T10:00:00Z";

fn keep(id: u32) -> ContactEntryChange {
    ContactEntryChange {
        id: Some(id),
        ..ContactEntryChange::default()
    }
}

fn new(value: &str, label: &str) -> ContactEntryChange {
    ContactEntryChange {
        id: None,
        value: some(value),
        label: some(label),
    }
}

fn change(source: &str, change: &ContactChange) -> String {
    changed(source, change, &time_of(source))
}

fn changed(source: &str, change: &ContactChange, time: &str) -> String {
    Card::parse(source).unwrap().changed(change, time).unwrap()
}

/// The time in the card, so that only the changed fields differ.
fn time_of(source: &str) -> String {
    let card = Card::parse(source).unwrap();
    let time = card.single(&["REV"]).and_then(|line| line.value());
    time.unwrap_or(TIME).to_owned()
}

fn faults(source: &str, change: &ContactChange) -> Vec<String> {
    match Card::parse(source).unwrap().changed(change, TIME) {
        Err(Refused::Fields(faults)) => faults.into_iter().map(|fault| fault.pointer).collect(),
        other => panic!("{other:?}"),
    }
}

/// Lines of `after` that are not in `before`, and the other way around.
fn difference(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let lines = |text: &str| {
        text.split_inclusive('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (before, after) = (lines(before), lines(after));
    let less =
        |a: &[String], b: &[String]| a.iter().filter(|line| !b.contains(line)).cloned().collect();
    (less(&before, &after), less(&after, &before))
}

#[test]
fn corrects_one_of_three_numbers() {
    let mut second = keep(1);
    second.value = some(" +1 202 555 0199 ");
    let wanted = ContactChange {
        phones: Some(vec![keep(0), second, keep(2)]),
        ..ContactChange::default()
    };
    let after = change(PHONE_A, &wanted);
    assert_eq!(after, PHONE_A.replace("555 0101", "555 0199"));
    // The same values again change nothing.
    let mut same = keep(1);
    same.value = some("+1 202 555 0101");
    same.label = some("Work fax");
    let wanted = ContactChange {
        phones: Some(vec![keep(2), same, keep(0)]),
        name: some("Dr. Ada Mary Example Jr."),
        notes: some("Likes tea, not coffee.\r\nCall after 6.\n"),
        birthday: some("--04-12"),
        company: some("Example Works; North"),
        ..ContactChange::default()
    };
    assert_eq!(change(PHONE_A, &wanted), PHONE_A);
    assert_eq!(change(PHONE_A, &ContactChange::default()), PHONE_A);
}

#[test]
fn removes_an_entry_with_its_label() {
    let wanted = ContactChange {
        phones: Some(vec![keep(0)]),
        addresses: Some(Vec::new()),
        ..ContactChange::default()
    };
    let after = change(PHONE_A, &wanted);
    let (gone, added) = difference(PHONE_A, &after);
    assert!(added.is_empty(), "{added:?}");
    assert_eq!(gone.len(), 5, "{gone:?}");
    assert!(!after.contains("Ski hut") && !after.contains("item3") && after.contains("Choir"));
    // One label for two numbers stays for as long as one of them does.
    let shared = PHONE_B.replace(
        "TEL;TYPE=CELL",
        "both.X-ABLabel:Hut\r\nboth.TEL:1\r\nboth.TEL:2\r\nTEL;TYPE=CELL",
    );
    let wanted = ContactChange {
        phones: Some(vec![keep(1)]),
        ..ContactChange::default()
    };
    let after = change(&shared, &wanted);
    assert_eq!(fields(&after).phones[0].label.as_deref(), Some("Hut"));
    let mut other = keep(1);
    other.label = some("work");
    let wanted = ContactChange {
        phones: Some(vec![keep(0), other]),
        ..ContactChange::default()
    };
    let after = change(&shared, &wanted);
    assert!(
        after.contains("both.TEL:1\r\nTEL;TYPE=WORK:2\r\n"),
        "{after}"
    );
}

#[test]
fn changes_a_label_and_nothing_else_about_a_number() {
    for (label, line) in [
        (
            "home",
            "TEL;type=VOICE;type=pref;TYPE=HOME:+1 (202) 555-0100\r\n",
        ),
        (
            "Home fax",
            "TEL;type=VOICE;type=pref;TYPE=HOME;TYPE=FAX:+1 (202) 555-0100\r\n",
        ),
        ("", "TEL;type=VOICE;type=pref:+1 (202) 555-0100\r\n"),
        (
            "Boat; the, blue one",
            "item5.TEL;type=VOICE;type=pref:+1 (202) 555-0100\r\nitem5.X-ABLabel:Boat\\; the\\, blue one\r\n",
        ),
    ] {
        let mut first = keep(0);
        first.label = some(label);
        let wanted = ContactChange {
            phones: Some(vec![first, keep(1), keep(2)]),
            ..ContactChange::default()
        };
        let after = change(PHONE_A, &wanted);
        assert_eq!(
            after,
            PHONE_A.replace(
                "TEL;type=CELL;type=VOICE;type=pref:+1 (202) 555-0100\r\n",
                line
            )
        );
        let shown = fields(&after).phones.swap_remove(0).label;
        assert_eq!(
            shown.unwrap_or_default().to_lowercase(),
            label.to_lowercase()
        );
    }
    // From own words to a word that vCard has, and to other words.
    for (label, line) in [
        ("mobile", "item2.TEL;TYPE=CELL:+1 202 555 0102\r\n"),
        (
            "Cabin",
            "item2.TEL:+1 202 555 0102\r\nitem2.X-ABLabel:Cabin\r\n",
        ),
    ] {
        let mut last = keep(2);
        last.label = some(label);
        let wanted = ContactChange {
            phones: Some(vec![keep(0), keep(1), last]),
            ..ContactChange::default()
        };
        let old = "item2.TEL:+1 202 555 0102\r\nitem2.X-ABLabel:Ski hut\r\n";
        assert_eq!(change(PHONE_A, &wanted), PHONE_A.replace(old, line));
    }
}

#[test]
fn adds_entries_behind_others_of_their_kind() {
    let wanted = ContactChange {
        phones: Some(vec![
            keep(0),
            keep(1),
            keep(2),
            new("5", "mobile"),
            new("6", "Barn"),
        ]),
        emails: Some(vec![keep(0), keep(1), new("a@b.test", "")]),
        ..ContactChange::default()
    };
    let after = change(PHONE_A, &wanted);
    let numbers =
        "item2.X-ABLabel:Ski hut\r\nTEL;TYPE=CELL:5\r\nitem5.TEL:6\r\nitem5.X-ABLabel:Barn\r\n";
    assert!(after.contains(numbers), "{after}");
    assert!(after.contains("ada.work@example.test\r\nEMAIL;TYPE=INTERNET:a@b.test\r\n"));
}

#[test]
fn writes_a_birthday_as_phones_do() {
    for (day, line) in [
        ("1999-12-31", "BDAY;VALUE=date:1999-12-31\r\n"),
        (
            "--02-29",
            "BDAY;X-APPLE-OMIT-YEAR=1604;VALUE=date:1604-02-29\r\n",
        ),
        ("", ""),
    ] {
        let wanted = ContactChange {
            birthday: some(day),
            ..ContactChange::default()
        };
        let after = change(PHONE_A, &wanted);
        let old = "BDAY;X-APPLE-OMIT-YEAR=1604;value=date:1604-04-12\r\n";
        assert_eq!(after, PHONE_A.replace(old, line));
        assert_eq!(fields(&after).birthday.unwrap_or_default(), day);
    }
}

#[test]
fn the_name_follows_its_parts_until_someone_chose_it() {
    let named = |name: &str| {
        PHONE_B
            .replace("FN:Bo Sample", &format!("FN:{name}"))
            .replace("N:Sample;Bo;;;", "N:Sample;Bo;Kim;Dr.;")
    };
    let wanted = ContactChange {
        last_name: some("Muster"),
        ..ContactChange::default()
    };
    for (old, new) in [
        ("Dr. Bo Kim Sample", "Dr. Bo Kim Muster"),
        ("Bo Sample", "Bo Muster"),
        ("Sample\\, Bo", "Muster, Bo"),
        ("Our neighbour", "Our neighbour"),
    ] {
        let after = change(&named(old), &wanted);
        assert_eq!(fields(&after).name, new);
        assert!(after.contains("N:Muster;Bo;Kim;Dr.;\r\n"));
    }
    // Without a name of a person, the company or an address names the contact.
    let cleared = ContactChange {
        name: some(""),
        first_name: some(""),
        last_name: some(""),
        ..ContactChange::default()
    };
    assert_eq!(fields(&change(PHONE_B, &cleared)).name, "Sample GmbH");
    let nothing = ContactChange {
        company: some(""),
        emails: Some(Vec::new()),
        phones: Some(Vec::new()),
        ..cleared
    };
    assert_eq!(faults(PHONE_B, &nothing), ["/name"]);
}

#[test]
fn a_company_keeps_its_department() {
    let company = |name: &str| ContactChange {
        company: some(name),
        ..ContactChange::default()
    };
    let old = "ORG:Example Works\\; North;Research\r\n";
    for (name, line) in [
        ("A; B", "ORG:A\\; B;Research\r\n"),
        ("", "ORG:;Research\r\n"),
    ] {
        assert_eq!(change(PHONE_A, &company(name)), PHONE_A.replace(old, line));
    }
    assert!(!change(PHONE_B, &company("")).contains("ORG"));
}

#[test]
fn keeps_what_it_cannot_read() {
    let card = fields(OLD_APP);
    let at = card
        .phones
        .iter()
        .position(|phone| !phone.readable)
        .unwrap();
    let mut wrong = keep(u32::try_from(at).unwrap());
    wrong.value = some("5");
    let phones = Some(vec![keep(0), wrong]);
    let wanted = ContactChange {
        phones,
        birthday: some("1999-01-01"),
        ..ContactChange::default()
    };
    assert_eq!(faults(OLD_APP, &wanted), ["/birthday", "/phones/1/value"]);
    let wanted = ContactChange {
        phones: Some(vec![keep(0), keep(1), new("5", "")]),
        birthday: some(""),
        ..ContactChange::default()
    };
    let (gone, added) = difference(OLD_APP, &change(OLD_APP, &wanted));
    assert_eq!((gone.len(), added), (0, vec!["TEL:5\r\n".to_owned()]));
}

#[test]
fn says_which_field_is_wrong() {
    let long = "x".repeat(20_001);
    let mut unknown = keep(9);
    unknown.value = some("1");
    let wanted = ContactChange {
        first_name: some("A\nNOTE:injected"),
        birthday: some("2001-02-29"),
        notes: some(&long),
        phones: Some(vec![
            keep(0),
            keep(0),
            unknown,
            new("none", ""),
            new("", ""),
        ]),
        emails: Some(vec![
            new("a b@c.test", ""),
            new("@c.test", ""),
            new("a@b@c", ""),
        ]),
        addresses: Some(vec![ContactAddressChange::default()]),
        ..ContactChange::default()
    };
    assert_eq!(
        faults(PHONE_A, &wanted),
        [
            "/notes",
            "/birthday",
            "/first_name",
            "/phones/1/id",
            "/phones/2/id",
            "/phones/3/value",
            "/phones/4/value",
            "/emails/0/value",
            "/emails/1/value",
            "/emails/2/value",
            "/addresses/0",
        ]
    );
    let many = ContactChange {
        phones: Some(vec![new("1", ""); 101]),
        ..ContactChange::default()
    };
    assert_eq!(faults(PHONE_A, &many), ["/phones"]);
    let photo = format!("PHOTO;ENCODING=b:{}\r\nEND:VCARD", "A".repeat(1_040_000));
    let full = PHONE_B.replace("END:VCARD", &photo);
    let wanted = ContactChange {
        notes: some(&"é".repeat(9_000)),
        ..ContactChange::default()
    };
    let refused = Card::parse(&full).unwrap().changed(&wanted, TIME);
    assert_eq!(refused, Err(Refused::TooLarge));
}

#[test]
fn makes_a_card_from_any_field_that_names_it() {
    let person = ContactChange {
        first_name: some("Ada; the"),
        last_name: some("Example"),
        phones: Some(vec![new("+1 202 555 0100", "mobile")]),
        birthday: some("1985-04-12"),
        ..ContactChange::default()
    };
    let card = create("one", &person).unwrap();
    assert_eq!(
        card,
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:one\r\nFN:Ada\\; the Example\r\n\
         N:Example;Ada\\; the;;;\r\nBDAY;VALUE=date:1985-04-12\r\n\
         TEL;TYPE=CELL:+1 202 555 0100\r\nEND:VCARD\r\n"
    );
    let only = |change: ContactChange| fields(&create("one", &change).unwrap()).name;
    let blank = ContactChange::default;
    assert_eq!(
        only(ContactChange {
            company: some("Shop"),
            ..blank()
        }),
        "Shop"
    );
    assert_eq!(
        only(ContactChange {
            name: some("Shop"),
            ..blank()
        }),
        "Shop"
    );
    let emails = Some(vec![new("a@b.test", "")]);
    assert_eq!(only(ContactChange { emails, ..blank() }), "a@b.test");
    let phones = Some(vec![new("5", "")]);
    assert_eq!(only(ContactChange { phones, ..blank() }), "5");
    assert!(create("one", &blank()).is_err());
}

/// A generator with a fixed seed, so that a failure repeats.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).unwrap()
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.roll(all.len())]
    }
}

const TEXTS: &[&str] = &[
    "Ada",
    "Zoë, B; C\\",
    "Grüße 👋🏽 an alle in der langen Straße mit den vielen Bäumen",
    "x",
];
const LABELS: &[&str] = &["", "home", "work", "other", "Ski hut", "Bei Oma, links"];

/// A card as some program could have written it. Lines that no form knows begin with `X-`.
fn card(dice: &mut Dice) -> String {
    use stube_content_lines::{escape, fold};
    let mut lines = vec![
        format!("N:{};{};;;", escape(dice.of(TEXTS)), escape(dice.of(TEXTS))),
        format!("FN:{}", escape(dice.of(TEXTS))),
        "UID:one".to_owned(),
    ];
    for item in 0..dice.roll(14) {
        let text = escape(dice.of(TEXTS));
        let number = dice.roll(90_000);
        let kind = dice.of(&[
            "TYPE=HOME",
            "type=work;type=pref",
            "TYPE=\"CELL,VOICE\"",
            "X-A=\"b;c:d\"",
            "FAX",
        ]);
        let line = match dice.roll(10) {
            0 | 1 => format!("TEL;{kind}:{number}"),
            2 => format!("g{item}.TEL:{number}\ng{item}.X-ABLabel:{text}"),
            3 => format!(
                "g{item}.X-ABLabel:{text}\ng{item}.X-ABADR:de\ng{item}.ADR;{kind}:;;{text};;;{number};"
            ),
            4 => format!("EMAIL;{kind}:a{number}@example.test"),
            5 => format!("g{item}.X-WEB:{text}\ng{item}.X-ABLabel:{text}"),
            6 => format!("TEL;ENCODING=QUOTED-PRINTABLE:=2B{number}"),
            7 => format!("X-LONG;X-B={item}:{}", "0123456789".repeat(dice.roll(30))),
            8 => format!("ORG:{text};{text}"),
            _ => format!("NOTE:{text}\\n{text}"),
        };
        lines.extend(line.split('\n').map(str::to_owned));
    }
    let at = dice.roll(lines.len() + 1);
    lines.insert(at, "VERSION:3.0".into());
    let body: String = lines
        .iter()
        .map(|line| match dice.roll(3) {
            // Some programs do not fold, and others fold early.
            0 => format!("{line}\r\n"),
            1 if line.is_ascii() && line.len() > 9 => {
                format!("{}\r\n\t{}\r\n", &line[..9], &line[9..])
            }
            _ => fold(line),
        })
        .collect();
    let card = format!("BEGIN:VCARD\r\n{body}END:VCARD\r\n");
    if dice.roll(4) == 0 {
        card.replace("\r\n", "\n")
    } else {
        card
    }
}

/// A change of some fields, and what the contact has to show after it.
fn pick(dice: &mut Dice, now: &ContactFields) -> (ContactChange, ContactFields) {
    let (mut wanted, mut then) = (ContactChange::default(), now.clone());
    if dice.roll(2) == 0 {
        let mut list = Vec::new();
        then.phones.clear();
        for old in &now.phones {
            let mut entry = keep(old.id);
            let mut shown = old.clone();
            match dice.roll(5) {
                0 => continue,
                1 if old.readable => {
                    shown.value = dice.roll(9_999).to_string();
                    entry.value = Some(shown.value.clone());
                }
                2 => {
                    let label = dice.of(LABELS);
                    shown.label = some(label).filter(|label| !label.is_empty());
                    entry.label = some(label);
                }
                _ => {}
            }
            then.phones.push(shown);
            list.push(entry);
        }
        for _ in 0..dice.roll(3) {
            let (value, label) = (dice.roll(9_999).to_string(), dice.of(LABELS));
            list.push(new(&value, label));
            then.phones.push(super::ContactEntry {
                id: 0,
                value,
                label: some(label).filter(|label| !label.is_empty()),
                readable: true,
            });
        }
        wanted.phones = Some(list);
    }
    if dice.roll(3) == 0 {
        wanted.addresses = Some(Vec::new());
        for (n, old) in now.addresses.iter().enumerate() {
            if dice.roll(2) == 0 {
                let city = some(dice.of(TEXTS));
                then.addresses[n].city = city.clone().unwrap();
                let entry = ContactAddressChange {
                    id: Some(old.id),
                    city,
                    ..ContactAddressChange::default()
                };
                wanted.addresses.as_mut().unwrap().push(entry);
            } else {
                then.addresses[n].street = "gone".into();
            }
        }
        then.addresses.retain(|address| address.street != "gone");
    }
    if dice.roll(3) == 0 {
        wanted.name = some(dice.of(TEXTS));
        then.name = wanted.name.clone().unwrap();
    }
    if dice.roll(3) == 0 {
        wanted.job_title = some(dice.of(TEXTS));
        then.job_title.clone_from(&wanted.job_title);
    }
    (wanted, then)
}

const PICTURE: &str = "iVBORw0KGgoAAAANSUhEUg==";

#[test]
fn photo_change_keeps_every_other_line() {
    let photo = |text: &str| ContactChange {
        photo: some(text),
        ..ContactChange::default()
    };
    let without = |text: &str| -> Vec<String> {
        let card = Card::parse(text).unwrap();
        let others = card.lines.iter().filter(|line| super::key(line) != "PHOTO");
        others
            .map(|line| text[line.range.clone()].to_owned())
            .collect()
    };
    let mut dice = Dice(0x5eed_2027);
    for round in 0..500 {
        let mut source = card(&mut dice);
        for _ in 0..dice.roll(3) {
            let line = dice.of(&[
                "PHOTO;VALUE=uri:https://example.test/a.jpg\r\n",
                "PHOTO;X-ABCROP-RECTANGLE=ABC;ENCODING=b;TYPE=JPEG:/9j/4AAQ\r\n SkZJRg==\r\n",
            ]);
            source = source.replacen(
                "VERSION:3.0",
                &format!("VERSION:3.0\r\n{}", line.trim_end()),
                1,
            );
        }
        let set = change(&source, &photo(PICTURE));
        assert_eq!(without(&set), without(&source), "{round}: {source}\n{set}");
        let shown = Card::parse(&set).unwrap();
        assert_eq!(shown.photo().unwrap().media_type, "image/png");
        assert_eq!(
            shown
                .lines
                .iter()
                .filter(|line| super::key(line) == "PHOTO")
                .count(),
            1
        );
        // The same picture again changes nothing.
        assert_eq!(change(&set, &photo(PICTURE)), set);
        let gone = change(&set, &photo(""));
        assert_eq!(without(&gone), without(&source), "{round}");
        assert!(Card::parse(&gone).unwrap().photo().is_none());
    }
    let new = create(
        "one",
        &ContactChange {
            name: some("Ada"),
            ..photo(PICTURE)
        },
    )
    .unwrap();
    assert!(new.contains(&format!("PHOTO;ENCODING=b;TYPE=PNG:{PICTURE}\r\n")));
    for unusable in [
        "not base64!",
        "PHN2Zz48L3N2Zz4=",
        "https://example.test/a.jpg",
    ] {
        assert_eq!(faults(PHONE_B, &photo(unusable)), ["/photo"]);
    }
}

#[test]
fn change_keeps_every_other_line() {
    let mut dice = Dice(0x5eed_2026);
    let mut changes = 0;
    for round in 0..3_000 {
        let source = card(&mut dice);
        let before = Card::parse(&source).unwrap_or_else(|| panic!("{round}: {source}"));
        let (wanted, mut then) = pick(&mut dice, &before.fields());
        let text = before
            .changed(&wanted, TIME)
            .unwrap_or_else(|e| panic!("{round}: {e:?}\n{source}"));
        let after = Card::parse(&text).unwrap();
        for (id, phone) in (0..).zip(&mut then.phones) {
            phone.id = id;
        }
        for (id, address) in (0..).zip(&mut then.addresses) {
            address.id = id;
        }
        let context = || format!("{round}: {wanted:?}\n{source}\n{text}");
        assert_eq!(after.fields(), then, "{}", context());
        // Every line of a kind that was not named is there with its bytes, in its order.
        let named = |key: &str| {
            (wanted.phones.is_some() && key == "TEL")
                || (wanted.addresses.is_some() && key == "ADR")
                || (wanted.name.is_some() && key == "FN")
                || (wanted.job_title.is_some() && key == "TITLE")
        };
        let others = |card: &Card<'_>, source: &str| {
            let groups: Vec<_> = card
                .lines
                .iter()
                .filter(|line| named(super::key(line)))
                .filter_map(super::group)
                .map(str::to_owned)
                .collect();
            card.lines
                .iter()
                .filter(|line| {
                    let tied = super::group(line).is_some_and(|g| groups.iter().any(|n| n == g));
                    let was = matches!(super::key(line), "X-ABLabel" | "X-ABADR");
                    !(named(super::key(line)) || tied && was)
                })
                .map(|line| source[line.range.clone()].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            others(&after, &text),
            others(&before, &source),
            "{}",
            context()
        );
        changes += usize::from(text != source);
        if wanted == ContactChange::default() {
            assert_eq!(text, source);
        }
    }
    assert!(changes > 1_500, "{changes}");
}

/// `PHONE_B` with these lines in place of its note.
fn with(lines: &str) -> String {
    PHONE_B.replace("NOTE:Second note", lines)
}

#[test]
fn keeps_an_entry_without_a_value() {
    let source = PHONE_B.replace("TEL;TYPE=CELL:0151 555 0103", "TEL;TYPE=CELL:");
    let mut second = keep(1);
    second.value = some("5");
    let wanted = ContactChange {
        phones: Some(vec![keep(0), second, keep(2)]),
        ..ContactChange::default()
    };
    assert_eq!(
        change(&source, &wanted),
        source.replace("030/555 0104", "5")
    );
}

#[test]
fn a_changed_card_is_newer_than_before() {
    let source = with("REV;VALUE=date-time:2020-01-01T00:00:00Z");
    let title = ContactChange {
        job_title: some("Baker"),
        ..ContactChange::default()
    };
    let text = changed(&source, &title, TIME);
    assert!(text.contains("\r\nREV:2027-01-31T10:00:00Z\r\n"), "{text}");
    // Without a change, nobody has to load it again. Without the line, none is made up.
    assert_eq!(change(&source, &ContactChange::default()), source);
    assert!(!changed(PHONE_B, &title, TIME).contains("REV"));
}

#[test]
fn a_new_label_leaves_no_older_kind() {
    let source = with("TEL;type=IPHONE;type=CELL;type=VOICE;type=pref:+1 202 555 0177");
    let id = u32::try_from(fields(&source).phones.len() - 1).unwrap();
    let mut phones: Vec<_> = (0..=id).map(keep).collect();
    phones[id as usize].label = some("work");
    let wanted = ContactChange {
        phones: Some(phones),
        ..ContactChange::default()
    };
    let text = change(&source, &wanted);
    assert!(
        text.contains("TEL;type=VOICE;type=pref;TYPE=WORK:"),
        "{text}"
    );
}

#[test]
fn nothing_outdated_stays_beside_an_address() {
    let own =
        "a.ADR:;;1 Side St;Town;;;USA\r\na.X-ABADR:us\r\na.X-ABLabel:Hut\r\na.LABEL:1 Side St";
    let loose = "ADR:;;1 Side St;Town;;;USA\r\nLABEL;TYPE=HOME:1 Side St";
    let moved = |city: Option<&str>, country: Option<&str>| ContactChange {
        addresses: Some(vec![ContactAddressChange {
            id: Some(0),
            city: city.map(str::to_owned),
            country: country.map(str::to_owned),
            ..ContactAddressChange::default()
        }]),
        ..ContactChange::default()
    };
    let gone = ContactChange {
        addresses: Some(Vec::new()),
        ..ContactChange::default()
    };
    for (lines, wanted, kept) in [
        (
            own,
            moved(Some("Port"), None),
            &["X-ABADR", "X-ABLabel"][..],
        ),
        (own, moved(None, Some("Peru")), &["X-ABLabel"]),
        (own, moved(None, None), &["X-ABADR", "X-ABLabel", "LABEL"]),
        (own, gone.clone(), &[]),
        (loose, moved(Some("Port"), None), &[]),
        (loose, gone, &[]),
    ] {
        let base = PHONE_B
            .split_inclusive("\r\n")
            .filter(|line| !line.starts_with("ADR"));
        let source = base.collect::<String>().replace("NOTE:Second note", lines);
        let text = change(&source, &wanted);
        let card = Card::parse(&text).unwrap();
        let found: Vec<_> = card
            .lines
            .iter()
            .map(super::key)
            .filter(|key| ["X-ABADR", "X-ABLabel", "LABEL"].contains(key))
            .collect();
        assert_eq!(found, kept, "{wanted:?}\n{text}");
    }
}

#[test]
fn a_shared_label_goes_with_its_last_entry() {
    let source = with("s.TEL:1\r\ns.EMAIL:a@example.test\r\ns.X-ABLabel:Boat");
    let id = |all: usize| u32::try_from(all - 1).unwrap();
    let now = fields(&source);
    let (phone, email) = (id(now.phones.len()), id(now.emails.len()));
    let phones = Some((0..phone).map(keep).collect());
    let emails = Some((0..email).map(keep).collect());
    let one = ContactChange {
        phones: phones.clone(),
        ..ContactChange::default()
    };
    assert!(change(&source, &one).contains("X-ABLabel:Boat"));
    let both = ContactChange { emails, ..one };
    assert!(!change(&source, &both).contains("X-ABLabel:Boat"));
}
