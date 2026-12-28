use super::*;

#[test]
fn finds_each_logical_line_and_its_bytes() {
    let source = "BEGIN:VEVENT\r\nSUMMARY;LANGUAGE=de;X-A=\"a;b:c\":Arzt\r\n  um 9\r\n\t:30\r\n\r\nEND:VEVENT";
    let all: Vec<_> = lines(source).collect();
    assert_eq!(
        all.iter().map(Line::name).collect::<Vec<_>>(),
        ["BEGIN", "SUMMARY", "END"]
    );
    let summary = &all[1];
    assert_eq!(summary.value(), Some("Arzt um 9:30"));
    assert_eq!(
        summary.params().collect::<Vec<_>>(),
        [("LANGUAGE", "de"), ("X-A", "a;b:c")]
    );
    assert_eq!(
        &source[summary.range.clone()],
        "SUMMARY;LANGUAGE=de;X-A=\"a;b:c\":Arzt\r\n  um 9\r\n\t:30\r\n"
    );
    assert_eq!(&source[all[2].range.clone()], "END:VEVENT");
}

#[test]
fn reads_lines_without_a_value_and_other_line_ends() {
    let all: Vec<_> = lines("A\nB;C\nD;E=\"open:1\n F:2").collect();
    let read: Vec<_> = all.iter().map(|l| (l.name(), l.value())).collect();
    assert_eq!(read, [("A", None), ("B", None), ("D", None)]);
    assert_eq!(all[1].params().collect::<Vec<_>>(), [("C", "")]);
    assert_eq!(lines("").count(), 0);
    let quoted = lines("\"x:y\".NOTE;Z=1:hi").next().unwrap();
    assert_eq!(
        (quoted.name(), quoted.value()),
        ("\"x:y\".NOTE", Some("hi"))
    );
    assert_eq!(quoted.params().collect::<Vec<_>>(), [("Z", "1")]);
}

#[test]
fn folds_without_splitting_a_character() {
    let line = format!("SUMMARY:{}", "ä🎂x".repeat(60));
    let folded = fold(&line);
    assert!(folded.ends_with("\r\n"));
    assert!(folded.split("\r\n").all(|part| part.len() <= 75));
    let read: Vec<_> = lines(&folded).collect();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].text, line);
    assert_eq!(fold("UID:1"), "UID:1\r\n");
}

#[test]
fn escapes_text_and_reads_it_back() {
    let text = "Bread, milk; a \\ and\nthen: home";
    let written = r"Bread\, milk\; a \\ and\nthen: home";
    assert_eq!(escape(text), written);
    assert_eq!(unescape(written), text);
    assert_eq!(escape("one\r\ntwo"), r"one\ntwo");
    assert_eq!(unescape(r"http\://a.test"), "http://a.test");
    // Others write a capital N, and leave commas and unknown pairs as they are.
    assert_eq!(unescape(r"a\Nb, c\x\"), "a\nb, c\\x\\");
}
