use super::{Card, ContactFields};

pub(crate) const PHONE_A: &str = include_str!("../../../../docs/contacts/samples/phone-a.vcf");
pub(crate) const PHONE_B: &str = include_str!("../../../../docs/contacts/samples/phone-b.vcf");
pub(crate) const OLD_APP: &str = include_str!("../../../../docs/contacts/samples/old-app.vcf");
const GROUP: &str = include_str!("../../../../docs/contacts/samples/group.vcf");

pub(crate) fn fields(source: &str) -> ContactFields {
    Card::parse(source).unwrap().fields()
}

type Entry = (u32, String, Option<String>, bool);
fn plain(entries: Vec<super::ContactEntry>) -> Vec<Entry> {
    entries
        .into_iter()
        .map(|e| (e.id, e.value, e.label, e.readable))
        .collect()
}

fn entry(id: u32, value: &str, label: &str) -> Entry {
    let label = Some(label.to_owned()).filter(|label| !label.is_empty());
    (id, value.to_owned(), label, true)
}

fn extras(fields: &ContactFields) -> Vec<(&str, Option<&str>, &str)> {
    let all = fields.extras.iter();
    all.map(|e| (e.kind.as_str(), e.label.as_deref(), e.value.as_str()))
        .collect()
}

#[test]
fn reads_every_field_of_phone_cards() {
    let ada = fields(PHONE_A);
    assert_eq!(ada.name, "Dr. Ada Mary Example Jr.");
    let parts = [
        &ada.prefix,
        &ada.first_name,
        &ada.middle_name,
        &ada.last_name,
        &ada.suffix,
    ];
    assert_eq!(parts, ["Dr.", "Ada", "Mary", "Example", "Jr."]);
    assert_eq!(
        plain(ada.phones.clone()),
        [
            entry(0, "+1 (202) 555-0100", "mobile"),
            entry(1, "+1 202 555 0101", "work fax"),
            entry(2, "+1 202 555 0102", "Ski hut"),
        ]
    );
    assert_eq!(
        plain(ada.emails.clone()),
        [
            entry(0, "ada@example.test", "Choir"),
            entry(1, "ada.work@example.test", "work")
        ]
    );
    let home = &ada.addresses[0];
    assert_eq!(home.street, "1 Example Street\nHouse B");
    assert_eq!(
        [
            &home.po_box,
            &home.extended,
            &home.city,
            &home.region,
            &home.postal_code,
            &home.country
        ],
        ["", "", "Springfield", "IL", "62701", "USA"]
    );
    assert_eq!(home.label.as_deref(), Some("home"));
    assert_eq!(ada.birthday.as_deref(), Some("--04-12"));
    assert_eq!(ada.company.as_deref(), Some("Example Works; North"));
    assert_eq!(ada.job_title.as_deref(), Some("Engineer"));
    assert_eq!(
        ada.notes.as_deref(),
        Some("Likes tea, not coffee.\nCall after 6.")
    );
    assert!(ada.has_photo && ada.unreadable.is_empty());
    assert_eq!(
        extras(&ada),
        [
            ("nickname", None, "Addie"),
            ("department", None, "Research"),
            ("website", Some("Home page"), "https://example.test/ada"),
            ("social profile", None, "https://social.example.test/ada"),
        ]
    );

    let bo = fields(PHONE_B);
    assert_eq!(
        plain(bo.phones.clone()),
        [
            entry(0, "0151 555 0103", "mobile"),
            entry(1, "030/555 0104", "home"),
            entry(2, "+49-30-555-0105", "work"),
        ]
    );
    let work = &bo.addresses[0];
    assert_eq!(
        [&work.po_box, &work.extended, &work.street],
        ["PO 12", "2nd floor", "Example Allee 5"]
    );
    assert_eq!(bo.birthday.as_deref(), Some("1985-04-12"));
    assert_eq!(bo.notes.as_deref(), Some("First note"));
    assert_eq!(
        extras(&bo),
        [
            ("notes", None, "Second note"),
            ("website", None, "https://bo.example.test")
        ]
    );
    assert!(!bo.has_photo);
}

#[test]
fn names_what_it_cannot_read() {
    let cy = fields(OLD_APP);
    assert_eq!(
        plain(cy.phones.clone()),
        [
            entry(0, "+1 202 555 0106", "mobile"),
            (1, String::new(), None, false)
        ]
    );
    assert!(!cy.addresses[0].readable);
    assert_eq!(cy.birthday, None);
    assert_eq!(cy.unreadable, ["birthday"]);
    assert_eq!(extras(&cy), [("birthday", None, "circa 1800")]);
    // Its photo is only an address.
    assert!(!cy.has_photo);
}

#[test]
fn reads_birthdays_as_programs_write_them() {
    for (line, day) in [
        ("BDAY:1985-04-12", Some("1985-04-12")),
        ("BDAY:1985-04-12T00:00:00Z", Some("1985-04-12")),
        ("BDAY;VALUE=date-time:19850412T000000Z", Some("1985-04-12")),
        ("BDAY:--0229", Some("--02-29")),
        ("BDAY:--04-12", Some("--04-12")),
        ("BDAY:1985-02-29", None),
        ("BDAY:+985-04-12", None),
        ("BDAY:ä985-04-12", None),
        ("BDAY:1985", None),
        ("BDAY:1985-13-01", None),
    ] {
        let source = PHONE_B.replace("BDAY:19850412", line);
        assert_eq!(fields(&source).birthday.as_deref(), day, "{line}");
    }
}

#[test]
fn shows_a_photo_by_its_first_bytes_only() {
    for (line, shown) in [
        ("PHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQSkZJRg==", true),
        ("PHOTO;BASE64:R0lGODlhAQABAA", true),
        (
            "PHOTO;VALUE=uri:data:image/webp;base64,UklGRhIAAABXRUJQVlA4",
            true,
        ),
        ("PHOTO;ENCODING=b;TYPE=JPEG:PHN2ZyB4bWxucz0i", false),
        ("PHOTO;VALUE=uri:https://example.test/a.jpg", false),
        ("PHOTO;ENCODING=b:not base64!", false),
    ] {
        let source = PHONE_B.replace("NOTE:Second note", line);
        assert_eq!(fields(&source).has_photo, shown, "{line}");
    }
}

#[test]
fn a_summary_has_what_a_search_needs() {
    let ada = Card::parse(PHONE_A).unwrap().summary();
    assert_eq!(ada.phones.len(), 3);
    assert_eq!(ada.emails, ["ada@example.test", "ada.work@example.test"]);
    assert_eq!(ada.company.as_deref(), Some("Example Works; North"));
    assert!(ada.has_photo && !ada.is_group);
    assert!(Card::parse(GROUP).unwrap().summary().is_group);
    assert_eq!(ada.sort_name, "Ada Mary Example Jr.");
    // Only a whole word in front is the title, and a title alone is a name.
    for (name, parts, sorted) in [
        ("Drake Test", "Test;Drake;;Dr;", "Drake Test"),
        ("Dr.", ";;;Dr.;", "Dr."),
        ("Bo Dr. Test", "Test;Bo;;Dr.;", "Bo Dr. Test"),
    ] {
        let card = PHONE_B
            .replace("FN:Bo Sample", &format!("FN:{name}"))
            .replace("N:Sample;Bo;;;", &format!("N:{parts}"));
        assert!(card.contains(parts));
        assert_eq!(Card::parse(&card).unwrap().summary().sort_name, sorted);
    }
    // An imported field can be almost as large as a card.
    let long = PHONE_B.replace("FN:Bo", &format!("FN:{}", "é".repeat(300)));
    let name = Card::parse(&long).unwrap().summary().name;
    assert_eq!(name, format!("{}…", "é".repeat(256)));
}

#[test]
fn a_card_with_very_many_lines_is_read_in_a_moment() {
    let many = "a.TEL:1\r\na.X-ABLabel:b\r\n".repeat(40_000);
    let source = PHONE_B.replace("NOTE:Second note\r\n", &many);
    let started = std::time::Instant::now();
    assert_eq!(fields(&source).phones.len(), 40_003);
    assert!(started.elapsed().as_secs() < 5);
}

const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:shop\r\nFN:Café\r\nN:Shop;;;;\r\nitem1.TEL;TYPE=WORK:+15550100\r\nX-NOTE:unchanged\r\n text\r\nEND:VCARD\r\n";

#[test]
fn selected_card_round_trip() {
    let card = Card::parse(CARD).unwrap_or_else(|| unreachable!());
    assert_eq!(card.uid(), "shop");
    assert_eq!(card.source(), CARD);
    let folded = CARD.replace("UID:shop", "uid:sh\r\n op");
    assert_eq!(
        Card::parse(&folded).map(|c| c.uid().to_owned()),
        Some("shop".into())
    );
}

#[test]
fn reject_ambiguous_import() {
    for invalid in [
        CARD.repeat(2),
        CARD.replace("UID:shop", r#"UID;X-SOURCE="urn:example:shop"#),
        CARD.replace("FN:", "BEGIN:VCARD\r\nFN:"),
        CARD.replace("FN:", "item.BEGIN:VCARD\r\nFN:"),
        CARD.replace("UID:shop", "UID:a\r\nUID:b"),
        CARD.replace("UID:shop", "UID: "),
        CARD.replace("FN:Café", "NOTE:other"),
        CARD.replace("N:Shop;;;;", "NOTE:other"),
        CARD.replace("3.0", "4.0"),
        CARD.replace("shop", "x\rprivate"),
        CARD.replace("shop", "x\0"),
        CARD.replace("unchanged", &"x".repeat(1 << 20)),
    ] {
        assert!(Card::parse(&invalid).is_none());
    }
}

#[test]
fn quoted_parameter_does_not_change_identity() {
    let source = CARD.replace("UID:shop", r#"UID;X-SOURCE="urn:example":shop"#);
    assert_eq!(Card::parse(&source).as_ref().map(Card::uid), Some("shop"));
}
