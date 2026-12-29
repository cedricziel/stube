use crate::{
    Card, Filled, LeftOut, MAX_CARD_BYTES, MAX_CARD_LINES, MAX_PHOTO_BYTES, Ready, cards,
    same_lines,
    tests::{OLD_APP, PHONE_A, PHONE_B, fields},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::time::{Duration, Instant};

const JPEG: &str = "/9j/4AAQSkZJRgABAQEASABIAAD/2wBD";

fn only(file: &[u8]) -> Result<Ready<'_>, LeftOut> {
    let mut all = cards(file);
    let card = all.next().unwrap().card;
    assert!(all.next().is_none());
    card
}

fn card(version: &str, lines: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:{version}\r\n{lines}END:VCARD\r\n")
}

/// The lines of a converted card between its version and its end, unfolded.
fn converted(version: &str, lines: &str) -> Vec<String> {
    let file = card(version, lines);
    let ready = only(file.as_bytes()).unwrap();
    assert!(ready.converted);
    let unfolded = ready.source.replace("\r\n ", "");
    let all: Vec<_> = unfolded.split_terminator("\r\n").collect();
    assert_eq!(all[..2], ["BEGIN:VCARD", "VERSION:3.0"]);
    let inner = &all[2..all.len() - 1];
    inner.iter().map(|line| (*line).to_owned()).collect()
}

/// A line of each version behind the names that every card needs, and how 3.0 has it.
fn pairs(version: &str, pairs: &[(&str, &str)]) {
    for (old, new) in pairs {
        let lines = converted(
            version,
            &format!("UID:1\r\nFN:Ada\r\nN:Ada;;;;\r\n{old}\r\n"),
        );
        assert_eq!(lines[3..], [*new], "{old}");
    }
}

#[test]
fn converts_other_versions_and_keeps_every_property() {
    let photo = format!("PHOTO:data:image/jpeg;base64,{JPEG}");
    let photo_3 = format!("PHOTO;ENCODING=b;TYPE=JPEG:{JPEG}");
    let kept = [
        "TZ:+0030",
        "TZ;VALUE=utc-offset:-0500",
        "NOTE:one\\ntwo\\\\ back \\x keep",
        "item1.URL:https://example.test/a;b,c",
        "item1.X-ABLabel:_$!<HomePage>!$_",
        "X-ANDROID-CUSTOM:vnd.example/nickname;Jo;1;;;",
        "x-foo;X-P=a^nb;Y=\"c;d:e\":one\\,two;three,four\\;five",
        "GENDER:F;she/her",
        "GEO:geo:37.3861800,-122.0839000",
        "ANNIVERSARY:--0905",
        "REV:2020-01-01T10:11:12.345Z",
        "ADR;LABEL=\"1 Main St\";TYPE=home:;;1 Main St;Town;;12345;Land",
        "BDAY;VALUE=text:circa 1800",
        "BDAY:1985-04",
        "TEL;PREF=2;TYPE=cell:+1 202 555 0101",
        "TEL;VALUE=uri:sip:ada@example.test",
        "RELATED;TYPE=friend:urn:uuid:2",
        "KIND:group",
        "MEMBER:urn:uuid:3",
    ];
    pairs("4.0", &kept.map(|line| (line, line)));
    pairs(
        "4.0",
        &[
            (
                "TEL;VALUE=uri;PREF=1;TYPE=\"voice,cell\":tel:+1-202-555-0100",
                "TEL;TYPE=pref;TYPE=voice,cell:+1-202-555-0100",
            ),
            (
                "TEL;VALUE=uri:tel:+1-202-555-0100;ext=5",
                "TEL:+1-202-555-0100\\;ext=5",
            ),
            ("BDAY:--0412", "BDAY;X-APPLE-OMIT-YEAR=1604:1604-04-12"),
            (&photo, &photo_3),
            (
                "KEY:data:application/pgp-keys;base64,AAAA",
                "KEY;ENCODING=b;MEDIATYPE=application/pgp-keys:AAAA",
            ),
            (
                "LOGO:https://example.test/l.png",
                "LOGO;VALUE=uri:https://example.test/l.png",
            ),
            ("item2.FN:Ada in full", "item2.X-ALTERNATE-FN:Ada in full"),
        ],
    );
    pairs(
        "2.1",
        &[
            ("TZ:+0030", "TZ:+0030"),
            ("TEL;CELL;PREF:+49 30 555", "TEL;TYPE=CELL,PREF:+49 30 555"),
            ("TEL;TYPE=HOME;FAX:1", "TEL;TYPE=HOME,FAX:1"),
            (
                "NOTE;ENCODING=QUOTED-PRINTABLE:one=0D=0Atwo\\nthree, C:\\dir;x",
                "NOTE:one\\ntwo\\\\nthree\\, C:\\\\dir\\;x",
            ),
            (
                "NOTE;CHARSET=UTF-8;QUOTED-PRINTABLE:a=C3=\r\n=A9=\r\n b= \r\nBEGIN:VCARD",
                "NOTE:aé bBEGIN:VCARD",
            ),
            (
                "NOTE;QUOTED-PRINTABLE:a=0D=0AEND:VCARD=0AX-MORE:1=0D",
                "NOTE:a\\nEND:VCARD\\nX-MORE:1\\n",
            ),
            (
                "X-ANDROID-CUSTOM;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:v/nick;=4A=C3=B6;1;;;",
                "X-ANDROID-CUSTOM:v/nick;Jö;1;;;",
            ),
            ("X-FOO;X-P=1:a\\n;b,c", "X-FOO;X-P=1:a\\n;b,c"),
            ("ORG:A, B\\; C;Dept", "ORG:A\\, B\\; C;Dept"),
            (
                "URL:http://example.test/?a=1,2;3",
                "URL:http://example.test/?a=1,2;3",
            ),
            ("BDAY:19850412", "BDAY:19850412"),
            ("BDAY:--0412", "BDAY;X-APPLE-OMIT-YEAR=1604:1604-04-12"),
            (
                "PHOTO;VALUE=URL;GIF:http://x.test/a",
                "PHOTO;TYPE=GIF;VALUE=uri:http://x.test/a",
            ),
        ],
    );
    let photo = "PHOTO;ENCODING=BASE64;JPEG:/9j/4AAQSkZJRgAB\r\n AQEASABI\r\nAAD/2wBD\r\n\r\nTZ:1";
    let lines = converted("2.1", &format!("UID:1\r\nFN:Ada\r\nN:Ada\r\n{photo}\r\n"));
    let expected = [format!("PHOTO;TYPE=JPEG;ENCODING=b:{JPEG}"), "TZ:1".into()];
    assert_eq!(lines[3..], expected);
    let read = |version: &str, line: &str| {
        let file = card(version, &format!("FN:Ada\r\n{line}\r\n"));
        fields(&only(file.as_bytes()).unwrap().source)
    };
    assert!(read("2.1", photo).has_photo && read("4.0", &pairs_photo()).has_photo);
    assert_eq!(read("4.0", "BDAY:--0412").birthday.unwrap(), "--04-12");
    assert_eq!(read("4.0", "TEL;VALUE=uri:tel:+1").phones[0].value, "+1");
}

fn pairs_photo() -> String {
    format!("PHOTO:data:image/jpeg;base64,{JPEG}")
}

#[test]
fn text_in_a_character_set_is_read_or_the_card_is_left_out() {
    let latin =
        b"BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=ISO-8859-1:M\xfcller;J\xf6rg\r\nEND:VCARD\r\n";
    let ready = only(latin).unwrap();
    assert_eq!(ready.filled, Some(Filled::Name));
    let read = fields(&ready.source);
    assert_eq!((&*read.name, &*read.last_name), ("Jörg Müller", "Müller"));
    let quoted = card("2.1", "FN;CHARSET=Shift_JIS;QUOTED-PRINTABLE:=8E=52\r\n");
    assert_eq!(fields(&only(quoted.as_bytes()).unwrap().source).name, "山");

    let mut wrong =
        vec![b"BEGIN:VCARD\r\nVERSION:3.0\r\nFN:J\xf6rg\r\nN:J\r\nEND:VCARD\r\n".to_vec()];
    for line in [
        "FN;CHARSET=X-UNKNOWN:Ada",
        "FN;CHARSET=UTF-7:Ada",
        "FN;CHARSET=US-ASCII;QUOTED-PRINTABLE:=C3=A9",
        "FN;CHARSET=UTF-8;QUOTED-PRINTABLE:=C3",
        "FN;QUOTED-PRINTABLE:=ZZ",
        "FN;QUOTED-PRINTABLE:=C",
        "FN;ENCODING=X-OTHER:Ada",
    ] {
        wrong.push(card("2.1", &format!("{line}\r\n")).into_bytes());
    }
    for version in ["3.0", "4.0"] {
        for line in [
            "FN;CHARSET=X-UNKNOWN:Ada",
            "FN;CHARSET=\"UTF-7\":Ada",
            "F\r\n N;X=\"a:b\";CHAR\r\n SET=X-UNKNOWN:Ada",
            "FN;CHARSET=US-ASCII:J\u{f6}rg",
        ] {
            wrong.push(card(version, &format!("UID:1\r\nN:Ada\r\n{line}\r\n")).into_bytes());
        }
        let file = card(version, "UID:1\r\nFN;CHARSET=utf-8:J\u{f6}rg\r\nN:J\r\n");
        let ready = only(file.as_bytes()).unwrap();
        assert_eq!(fields(&ready.source).name, "J\u{f6}rg");
    }
    for file in wrong {
        let text = String::from_utf8_lossy(&file);
        assert_eq!(only(&file).unwrap_err(), LeftOut::Characters, "{text}");
    }
}

#[test]
fn a_card_in_3_0_keeps_its_lines() {
    for card in [PHONE_A, PHONE_B, OLD_APP] {
        let unix = card.replace("\r\n", "\n");
        let blank = format!(
            "\u{feff}noise\r\n{}",
            card.replace("\r\nEND", "\r\n\r\nEND")
        );
        for file in [card, &unix, unix.trim_end(), &blank] {
            let ready = only(file.as_bytes()).unwrap();
            assert_eq!(ready.source, card);
            assert_eq!((ready.converted, ready.filled), (false, None));
        }
        let source = only(card.as_bytes()).unwrap().source;
        assert!(matches!(source, std::borrow::Cow::Borrowed(_)));
        assert!(same_lines(card, &unix));
        assert!(!same_lines(card, &card.replace("FN:", "FN:x")));
    }
    let folded = PHONE_A.replace("\r\nFN:", "\r\nF\r\n N:");
    assert!(same_lines(PHONE_A, &folded));
}

#[test]
fn fills_a_missing_name_and_says_so() {
    for (lines, name, from) in [
        (
            "N:Example;Ada;Mary;Dr.;\r\n",
            "Dr. Ada Mary Example",
            Filled::Name,
        ),
        (
            "FN:\r\nN:;;;;\r\nORG:Example\\, Works;Dept\r\n",
            "Example, Works",
            Filled::Company,
        ),
        (
            "item1.EMAIL:ada@example.test\r\nTEL:1\r\n",
            "ada@example.test",
            Filled::Email,
        ),
        ("TEL:+1 202\r\n", "+1 202", Filled::Phone),
        ("FN:Ada\\; Example\r\n", "Ada; Example", Filled::Name),
    ] {
        for version in ["2.1", "3.0", "4.0"] {
            let lines = if version == "2.1" {
                lines.replace("\\,", ",")
            } else {
                lines.into()
            };
            let file = card(version, &lines);
            let ready = only(file.as_bytes()).unwrap();
            assert_eq!(ready.filled, Some(from), "{lines}");
            assert_eq!(fields(&ready.source).name, name);
        }
    }
    let file = card("3.0", "FN:Ada Example\r\n");
    assert_eq!(
        fields(&only(file.as_bytes()).unwrap().source).first_name,
        "Ada Example"
    );
    let file = card("3.0", "NOTE:Nobody\r\n");
    assert_eq!(only(file.as_bytes()), Err(LeftOut::NoName));
}

/// `QWNtZQ==` is "Acme" in base64.
#[test]
fn only_text_that_can_be_read_becomes_a_name() {
    for version in ["3.0", "4.0"] {
        for lines in [
            "ORG;ENCODING=b:QWNtZQ==\r\n",
            "EMAIL;ENCODING=b:QWNtZQ==\r\n",
            "TEL;ENCODING=b:QWNtZQ==\r\n",
            "N;ENCODING=b:QWNtZQ==\r\n",
            "UID:1\r\nFN:\\n\r\nN:;;;;\r\n",
        ] {
            let file = card(version, lines);
            assert_eq!(only(file.as_bytes()), Err(LeftOut::NoName), "{lines}");
        }
        for (lines, name, from) in [
            (
                "ORG;ENCODING=b:QWNtZQ==\r\nTEL;VALUE=uri:tel:+1202\r\n",
                "+1202",
                Filled::Phone,
            ),
            (
                "UID:1\r\nFN: \\n\r\nN:;;;;\r\nEMAIL:\\n\r\nEMAIL:ada@example.test\r\n",
                "ada@example.test",
                Filled::Email,
            ),
        ] {
            let file = card(version, lines);
            let ready = only(file.as_bytes()).unwrap();
            assert_eq!(ready.filled, Some(from), "{lines}");
            assert_eq!(fields(&ready.source).name, name);
        }
        let file = card(version, "FN;ENCODING=b:QWNtZQ==\r\n");
        let source = only(file.as_bytes()).unwrap().source;
        assert!(source.contains("FN;ENCODING=b:QWNtZQ==\r\n"));
        assert_eq!(fields(&source).first_name, "");
    }
}

#[test]
fn a_folded_version_is_read() {
    for (version, folded) in [
        ("3.0", "VERSION:3.\r\n 0"),
        ("3.0", "VERS\r\n\tION:3.0"),
        ("4.0", "VERSION:\r\n 4.0"),
        ("2.1", "VERSION:2\n .1"),
    ] {
        let file = card(version, "FN:Ada\r\n").replace(&format!("VERSION:{version}"), folded);
        let ready = only(file.as_bytes()).unwrap();
        assert_eq!(ready.converted, version != "3.0", "{folded}");
        assert_eq!(fields(&ready.source).name, "Ada");
    }
}

#[test]
fn a_folded_begin_or_end_is_read() {
    for version in ["2.1", "3.0", "4.0"] {
        let whole = card(version, "FN:Ada\r\n");
        let expected = only(whole.as_bytes()).unwrap();
        for (line, folded) in [
            ("BEGIN:VCARD", "BEGIN:VC\r\n ARD"),
            ("BEGIN:VCARD", "b\n\tegin:\n vcard"),
            ("END:VCARD", "END:VC\r\n ARD"),
            ("END:VCARD", "E\n\tND:VCAR\n D"),
        ] {
            let file = whole.replace(line, folded);
            let two = format!("END:V\r\n\r\n BEGIN:VCARD\r\n{file}{whole}");
            let found: Vec<_> = cards(two.as_bytes()).collect();
            assert_eq!(found.len(), 2, "{folded}");
            assert_eq!(found[0].line, 4);
            assert_eq!(found[0].card.as_ref(), Ok(&expected), "{folded}");
            assert_eq!(found[1].card.as_ref(), Ok(&expected), "{folded}");
        }
    }
    // The next card begins although this one has no end.
    let file = format!(
        "BEGIN:VCARD\r\nFN:Open\r\n{}",
        card("3.0", "FN:Ada\r\n").replace("BEGIN:", "BEGIN\r\n :")
    );
    let found: Vec<_> = cards(file.as_bytes()).collect();
    assert_eq!(found[0].card, Err(LeftOut::Unfinished));
    assert_eq!((found[1].line, found[1].card.is_ok()), (3, true));
}

#[test]
fn a_report_has_the_name_that_is_stored() {
    for (version, lines, name) in [
        (
            "2.1",
            "FN;CHARSET=Shift_JIS;QUOTED-PRINTABLE:=8E=52\r\n",
            "\u{5c71}",
        ),
        ("4.0", "ORG:Example\r\n", "Example"),
    ] {
        let file = card(version, lines);
        let found = cards(file.as_bytes()).next().unwrap();
        assert_eq!(found.name().as_deref(), Some(name));
        assert_eq!(fields(&found.card.unwrap().source).name, name);
    }
}

#[test]
fn a_report_has_the_whole_name_up_to_its_limit() {
    let named = |version: &str, lines: &str| {
        let file = card(version, lines);
        cards(file.as_bytes()).next().unwrap().name()
    };
    let short = |c: &str| Some(format!("{}…", c.repeat(99)));
    for (version, lines, name) in [
        ("3.0", "FN:Ada\r\n  Exam\r\n\tple\r\n", "Ada Example"),
        ("4.0", "F\n N:Ada\n  Example\n", "Ada Example"),
        // 2.1 breaks a line before a space that belongs to the text.
        ("2.1", "FN:Ada\r\n Example\r\n", "Ada Example"),
        ("3.0", "N:Exam\r\n ple;Ada\r\n", "Ada Example"),
    ] {
        assert_eq!(named(version, lines).as_deref(), Some(name), "{lines}");
    }
    let exact = "é".repeat(100);
    assert_eq!(named("3.0", &format!("FN:{exact}\r\n")), Some(exact));
    assert_eq!(
        named("3.0", &format!("FN:{}\r\n", "a".repeat(101))),
        short("a")
    );
    // Wherever the part that is read ends within a character.
    for before in ["", "X", "XY", "XYZ"] {
        let lines = format!("FN;A={before}:{}\r\n", "𝄞".repeat(2048));
        assert_eq!(named("3.0", &lines), short("𝄞"));
        let lines = format!("FN;A={before}:{}\r\n", "𝄞𝄞\r\n ".repeat(1024));
        assert_eq!(named("3.0", &lines), short("𝄞"));
    }
    let broken = [b"BEGIN:VCARD\nFN:".as_slice(), b"Ada\xc3", b"\nEND:VCARD\n"].concat();
    assert_eq!(cards(&broken).next().unwrap().name(), None);
}

/// The largest photo that Stube accepts, as base64 in lines of 75 characters.
fn largest_photo(fold: &str) -> (String, String) {
    let mut bytes = b"\xff\xd8\xff\xe0".to_vec();
    bytes.resize(MAX_PHOTO_BYTES, 0x5a);
    let data = STANDARD.encode(bytes);
    let mut folded = String::new();
    for at in (0..data.len()).step_by(75) {
        folded.push_str(fold);
        folded.push_str(&data[at..data.len().min(at + 75)]);
    }
    (data, folded)
}

#[test]
fn the_folds_of_a_photo_are_not_lines() {
    for (version, property, fold) in [
        ("3.0", "PHOTO;ENCODING=b;TYPE=JPEG:", "\r\n "),
        ("4.0", "PHOTO:data:image/jpeg;base64,", "\r\n "),
        ("2.1", "PHOTO;JPEG;ENCODING=BASE64:", "\r\n "),
        ("2.1", "PHOTO;JPEG;ENCODING=BASE64:", "\r\n"),
    ] {
        let (data, folded) = largest_photo(fold);
        let file = card(version, &format!("{property}{folded}\r\n\r\nFN:Ada\r\n"));
        assert!(file.lines().count() > MAX_CARD_LINES);
        let found = cards(file.as_bytes()).next().unwrap();
        assert_eq!(found.name().as_deref(), Some("Ada"));
        let source = found.card.unwrap().source;
        assert!(fields(&source).has_photo, "{version}");
        assert!(
            source
                .replace("\r\n ", "")
                .contains(&format!(":{data}\r\n"))
        );
        assert_eq!(only(source.as_bytes()).unwrap().source, source);
    }
}

#[test]
fn a_prepared_card_can_be_read_again() {
    for version in ["2.1", "3.0", "4.0"] {
        // What is there besides: the ends, the version, the name, an identifier and N.
        for (more, fits) in [(MAX_CARD_LINES - 6, true), (MAX_CARD_LINES - 5, false)] {
            let file = card(version, &format!("FN:Ada\r\n{}", "X:1\r\n".repeat(more)));
            assert!(file.lines().count() <= MAX_CARD_LINES);
            let ready = only(file.as_bytes());
            assert_eq!(
                ready.as_ref().err(),
                (!fits).then_some(&LeftOut::TooManyLines)
            );
            if let Ok(ready) = ready {
                assert_eq!(only(ready.source.as_bytes()).unwrap().source, ready.source);
            }
        }
    }
}

#[test]
fn the_next_card_is_not_part_of_an_unfinished_one() {
    let open = format!("BEGIN:VCARD\r\n{}", "X:1\r\n".repeat(MAX_CARD_LINES - 1));
    let file = open + &card("3.0", "FN:Ada\r\n");
    let found: Vec<_> = cards(file.as_bytes()).collect();
    assert_eq!(found[0].card, Err(LeftOut::Unfinished));
    assert_eq!(
        (found[1].line, found[1].card.is_ok()),
        (MAX_CARD_LINES + 1, true)
    );
}

#[test]
fn a_card_without_uid_gets_the_same_one_every_time() {
    let uid = |file: &str| {
        let ready = only(file.as_bytes()).unwrap();
        Card::parse(&ready.source).unwrap().uid().to_owned()
    };
    for version in ["2.1", "3.0", "4.0"] {
        let file = card(version, "FN:Ada\r\nUID:\r\n");
        assert_eq!(uid(&file), uid(&file.replace("\r\n", "\n")));
        assert_ne!(uid(&file), uid(&file.replace("Ada", "Ben")));
    }
}

#[test]
fn says_why_a_card_is_left_out() {
    let agent = "FN:Ada\r\nAGENT:\r\nBEGIN:VCARD\r\nVERSION:2.1\r\nFN:Ben\r\nEND:VCARD\r\n";
    let (large, lines) = (large(), "X:1\r\n".repeat(MAX_CARD_LINES));
    let file = [
        card("5.0", "FN:Version\r\n"),
        card("3.0", "FN:Line\r\nN:x\r\nno colon\r\n"),
        card("4.0", "FN:Line\r\nno colon\r\n"),
        card("2.1", "FN:Line\r\nno colon\r\n"),
        card("2.1", agent),
        card("3.0", &format!("FN:Large\r\n{large}")),
        card("3.0", &format!("N:Lines;Many\r\n{lines}")),
        "BEGIN:VCARD\r\nVERSION:2.1\r\nFN;QUOTED-PRINTABLE:Open=\r\nEND:VCARD\r\n".into(),
        card("3.0", "FN:Good\r\n"),
        "BEGIN:VCARD\r\nFN:Last\r\n".into(),
    ]
    .concat();
    let found: Vec<_> = cards(file.as_bytes())
        .map(|found| (found.name().unwrap_or_default(), found.card.err()))
        .collect();
    let why = |name: &str, why| (name.to_owned(), Some(why));
    assert_eq!(
        found,
        [
            why("Version", LeftOut::Version),
            why("Line", LeftOut::Unreadable),
            why("Line", LeftOut::Unreadable),
            why("Line", LeftOut::Unreadable),
            why("Ada", LeftOut::Nested),
            why("Large", LeftOut::TooLarge),
            why("Many Lines", LeftOut::TooManyLines),
            why("", LeftOut::Unfinished),
            ("Good".to_owned(), None),
            why("Last", LeftOut::Unfinished),
        ]
    );
    let lines: Vec<_> = cards(file.as_bytes())
        .take(3)
        .map(|found| found.line)
        .collect();
    assert_eq!(lines, [1, 5, 11]);
    assert_eq!(cards(b"a,b\r\n1,2\r\n").count(), 0);
}

fn large() -> String {
    format!("NOTE:{}\r\n", "a".repeat(MAX_CARD_BYTES))
}

#[test]
fn bounds_cards_lines_and_time() {
    let mib = 1024 * 1024;
    let short = |version, lines: &str| card(version, &lines.repeat(mib / lines.len() - 20));
    let hostile: [String; 14] = [
        short("2.1", "X:\n").repeat(8),
        short("3.0", "FN:\n").repeat(8),
        short("4.0", "TEL:1\n").repeat(8),
        short("2.1", "PHOTO;BASE64:\n\n").repeat(8),
        "BEGIN:VCARD\n".repeat(8 * mib / 12),
        card("3.0", "").repeat(4 * mib / 40),
        card("4.0", &format!("FN:{}", "\r\n ".repeat(4 * mib / 3))),
        card(
            "2.1",
            &format!("FN;QUOTED-PRINTABLE:{}\r\n", "=\r\n".repeat(4 * mib / 3)),
        ),
        card(
            "2.1",
            &format!("FN;QUOTED-PRINTABLE:{}\r\n", "=0A".repeat(mib / 3 - 50)),
        ),
        card("4.0", &format!("FN{}:x\r\n", ";\"".repeat(mib / 2 - 50))),
        card(
            "2.1",
            &format!(
                "FN:x\r\n{}\r\n",
                "AGENT:\r\nBEGIN:VCARD\r\n".repeat(mib / 8)
            ),
        ),
        card(
            "2.1",
            &format!("FN;CHARSET=ISO-8859-1:{}\r\n", ";".repeat(mib - 100)),
        ),
        "END:VC\n BEGIN:VC\n".repeat(mib / 4),
        card(
            "3.0",
            &format!(
                "FN{}:{}\r\n",
                ";CHARSET=UTF-8".repeat(mib / 32),
                "a".repeat(mib / 2 - 100)
            ),
        ),
    ];
    for (at, file) in hostile.iter().enumerate() {
        let started = Instant::now();
        for found in cards(file.as_bytes()) {
            let _ = found.name();
            if let Ok(ready) = found.card {
                assert!(ready.source.len() <= MAX_CARD_BYTES);
            }
        }
        // A debug build of a slow machine. Work that grows with the square takes minutes.
        assert!(started.elapsed() < Duration::from_secs(20), "{at}");
    }
}

/// Small changes at places that a fixed sequence chooses.
#[test]
fn any_input_is_read_without_a_panic_and_only_once_converted() {
    let quoted =
        "FN;CHARSET=UTF-8;QUOTED-PRINTABLE:=C3=A9=\r\n;a\r\nPHOTO;BASE64;GIF:AA\r\n AA\r\n\r\n";
    let new = format!(
        "FN:Ada\r\nTEL;VALUE=uri:tel:+1;ext=2\r\nBDAY:--0412\r\n{}\r\n",
        pairs_photo()
    );
    let samples = [
        PHONE_A.to_owned(),
        PHONE_B.to_owned(),
        card("2.1", quoted),
        card("4.0", &new),
    ];
    let pieces: [&[u8]; 16] = [
        b"\r\n",
        b"\n",
        b" ",
        b"=",
        b":",
        b";",
        b"\\",
        b"\"",
        b",",
        b"\xff",
        b"\xc3",
        b"\0",
        b"--",
        b"BEGIN:VCARD\r\n",
        b"END:VCARD\r\n",
        b";QUOTED-PRINTABLE",
    ];
    let mut state = 7_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % below
    };
    let mut stored = 0;
    for round in 0..20_000 {
        let mut file = samples[round % samples.len()].clone().into_bytes();
        for _ in 0..=next(4) {
            let at = next(file.len());
            let end = (at + next(6)).min(file.len());
            file.splice(at..end, pieces[next(pieces.len())].iter().copied());
        }
        for found in cards(&file) {
            let _ = found.name();
            let Ok(ready) = found.card else { continue };
            stored += 1;
            let again = only(ready.source.as_bytes()).unwrap();
            assert_eq!(again.source, ready.source);
            assert_eq!((again.converted, again.filled), (false, None));
        }
    }
    assert!(stored > 1_000, "{stored}");
}
