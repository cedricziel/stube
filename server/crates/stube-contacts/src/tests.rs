use super::Card;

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
        CARD.replace("unchanged", &"x".repeat(65536)),
    ] {
        assert!(Card::parse(&invalid).is_none());
    }
}

#[test]
fn quoted_parameter_does_not_change_identity() {
    let source = CARD.replace("UID:shop", r#"UID;X-SOURCE="urn:example":shop"#);
    assert_eq!(Card::parse(&source).as_ref().map(Card::uid), Some("shop"));
}
