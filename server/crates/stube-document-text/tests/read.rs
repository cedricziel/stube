//! What the reader gives for ordinary and for hostile documents. Every document is made here.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::io::{Cursor, Write as _};

use stube_document_text::{Block, Document, MAX_ENTRIES, MAX_OUTPUT, NoText, read};
use zip::write::SimpleFileOptions;

const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
/// Styles of a German program: the identifiers are translated, the names are not.
const STYLES: &str = r#"<w:styles xmlns:w="w"><w:style w:styleId="Titel"><w:name w:val="Title"/></w:style><w:style w:styleId="berschrift1"><w:name w:val="heading 1"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style><w:style w:styleId="Eigene"><w:name w:val="Mine"/><w:basedOn w:val="berschrift1"/></w:style><w:style w:styleId="Liste"><w:name w:val="List Bullet"/><w:pPr><w:numPr><w:numId w:val="4"/></w:numPr></w:pPr></w:style></w:styles>"#;

fn pack(parts: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in parts {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap()
}

fn docx(body: &str) -> Result<Document, NoText> {
    let document = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#
    );
    read(pack(&[
        ("_rels/.rels", RELS.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
        ("word/document.xml", document.as_bytes()),
    ]))
}

fn odt(body: &str) -> Result<Document, NoText> {
    let content = format!(
        r#"<?xml version="1.0"?><office:document-content xmlns:office="o" xmlns:text="t" xmlns:table="b"><office:body><office:text>{body}</office:text></office:body></office:document-content>"#
    );
    read(pack(&[("content.xml", content.as_bytes())]))
}

fn heading(level: u8, text: &str) -> Block {
    Block::Heading {
        level,
        text: text.into(),
    }
}
fn paragraph(text: &str) -> Block {
    Block::Paragraph { text: text.into() }
}
fn item(level: u8, text: &str) -> Block {
    Block::Item {
        level,
        text: text.into(),
    }
}
fn table(rows: &[&[&str]]) -> Block {
    let rows = rows
        .iter()
        .map(|row| row.iter().map(|&cell| cell.to_owned()).collect());
    Block::Table {
        rows: rows.collect(),
    }
}

#[test]
fn reads_headings_paragraphs_and_lists() {
    let expected = |document: Document| {
        assert!(!document.truncated);
        assert_eq!(
            document.blocks,
            [
                heading(1, "Class trip"),
                paragraph("Dear parents & carers,\nwe leave on\tMonday."),
                item(1, "Boots"),
                item(2, "Socks"),
                table(&[&["Bus", "12 €"], &["Food", "8 €"]]),
                paragraph("Yours"),
            ]
        );
    };
    let list = |level: u8, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let cell = |text: &str| format!("<w:tc><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>");
    expected(docx(&format!(
        r#"<w:p><w:pPr><w:pStyle w:val="berschrift1"/></w:pPr><w:r><w:t>Class </w:t></w:r><w:r><w:t>trip</w:t></w:r></w:p>
        <w:p><w:pPr><w:tabs><w:tab w:val="left"/></w:tabs></w:pPr><w:r><w:t xml:space="preserve">Dear parents &amp; carers,</w:t><w:br/><w:t>we leave on</w:t><w:tab/><w:t>Monday&#46;</w:t></w:r></w:p>
        {}{}<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl><w:p/><w:p><w:r><w:t>Yours</w:t></w:r></w:p>"#,
        list(0, "Boots"), list(1, "Socks"), cell("Bus"), cell("12 €"), cell("Food"), cell("8 €"),
    )).unwrap());
    let cell = |text: &str| format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>");
    expected(odt(&format!(
        r#"<text:h text:outline-level="1">Class <text:span>trip</text:span></text:h>
        <text:p>Dear   parents
          &amp; carers,<text:line-break/>we leave on<text:tab/>Monday&#46;</text:p>
        <text:list><text:list-item><text:p>Boots</text:p><text:list><text:list-item><text:p>Socks</text:p></text:list-item></text:list></text:list-item></text:list>
        <table:table><table:table-row>{}{}</table:table-row><table:table-row>{}{}</table:table-row></table:table><text:p/><text:p>Yours</text:p>"#,
        cell("Bus"), cell("12 €"), cell("Food"), cell("8 €"),
    )).unwrap());
}

#[test]
fn a_style_says_what_a_paragraph_is() {
    let styled = |style: &str| {
        format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"#)
    };
    let document = docx(&["Titel", "Eigene", "Liste", "Unknown"].map(styled).concat()).unwrap();
    assert_eq!(
        document.blocks,
        [
            heading(1, "x"),
            heading(1, "x"),
            item(1, "x"),
            paragraph("x")
        ]
    );
}

#[test]
fn deleted_and_doubled_text_is_left_out() {
    let document = docx(
        r"<w:p><w:del><w:r><w:delText>old</w:delText></w:r></w:del><w:moveFrom><w:r><w:t>moved</w:t></w:r></w:moveFrom><w:r><w:instrText>PAGE</w:instrText><w:t>new</w:t></w:r></w:p>
        <w:p><w:r><mc:AlternateContent><mc:Choice><w:txbxContent><w:p><w:r><w:t>box</w:t></w:r></w:p></w:txbxContent></mc:Choice><mc:Fallback><w:txbxContent><w:p><w:r><w:t>box</w:t></w:r></w:p></w:txbxContent></mc:Fallback></mc:AlternateContent><w:t>beside</w:t></w:r></w:p>",
    );
    assert_eq!(
        document.unwrap().blocks,
        [paragraph("new"), paragraph("box"), paragraph("beside")]
    );
    let document = odt(
        "<text:tracked-changes><text:p>old</text:p></text:tracked-changes><text:p>new<office:annotation><text:p>a comment</text:p></office:annotation></text:p>",
    );
    assert_eq!(document.unwrap().blocks, [paragraph("new")]);
}

#[test]
fn an_earlier_format_of_a_tracked_change_does_not_count() {
    let changed = r#"<w:p><w:pPr><w:pStyle w:val="berschrift1"/><w:pPrChange><w:pPr><w:pStyle w:val="Liste"/></w:pPr></w:pPrChange></w:pPr><w:r><w:t>Bus</w:t></w:r></w:p>"#;
    assert_eq!(docx(changed).unwrap().blocks, [heading(1, "Bus")]);
}

#[test]
fn an_impossible_heading_level_is_body_text() {
    for level in ["9", "255", "-1", "x"] {
        let body = format!(
            r#"<w:p><w:pPr><w:outlineLvl w:val="{level}"/></w:pPr><w:r><w:t>Bus</w:t></w:r></w:p>"#
        );
        assert_eq!(docx(&body).unwrap().blocks, [paragraph("Bus")], "{level}");
    }
}

#[test]
fn a_zip_bomb_stops_at_the_limit() {
    // 200 MB of spaces pack to about 200 KB.
    let mut body = b"<d><office:text><text:p>first</text:p>".to_vec();
    body.resize(200_000_000, b' ');
    let bomb = pack(&[("content.xml", &body)]);
    assert!(bomb.get_ref().len() < 1_000_000);
    let document = read(bomb).unwrap();
    assert_eq!(
        document,
        Document {
            blocks: vec![paragraph("first")],
            truncated: true
        }
    );

    // The limit holds for all parts together.
    let mut styles = b"<w:styles>".to_vec();
    styles.resize(70_000_000, b' ');
    let bomb = pack(&[
        ("_rels/.rels", RELS.as_bytes()),
        ("word/styles.xml", &styles),
        ("word/document.xml", b"<p><t>x</t></p>"),
    ]);
    assert_eq!(read(bomb), Err(NoText));
}

#[test]
fn a_long_document_is_cut_and_says_so() {
    let long = "<text:p>word \"word\"</text:p>".repeat(100_000);
    for document in [
        odt(&long).unwrap(),
        odt(&format!("<text:p>{}</text:p>", "\"é".repeat(2_000_000))).unwrap(),
        odt(&format!(
            "<table:table><table:table-row>{}",
            "<table:table-cell><text:p>1</text:p></table:table-cell>".repeat(500_000)
        ))
        .unwrap(),
        odt(&format!("<text:p>{}</text:p>", "x".repeat(MAX_OUTPUT))).unwrap(),
        // Paragraphs in paragraphs, as text boxes put them, are all open at the end.
        odt(&"<text:p>x".repeat(500_000)).unwrap(),
        odt(r#"<table:table><table:table-row table:number-rows-repeated="4000000000"><table:table-cell table:number-columns-repeated="7"><text:p>"é</text:p></table:table-cell></table:table-row></table:table>"#).unwrap(),
    ] {
        assert!(document.truncated && !document.blocks.is_empty());
        let json = serde_json::to_vec(&document).unwrap().len();
        assert!(
            (MAX_OUTPUT / 2..=MAX_OUTPUT).contains(&json),
            "{json}"
        );
    }
}

#[test]
fn an_outside_link_is_not_followed() {
    let outside = r#"<Relationships><Relationship Type="x/officeDocument" Target="https://evil.example/word/document.xml" TargetMode="External"/></Relationships>"#;
    assert_eq!(
        read(pack(&[
            ("_rels/.rels", outside.as_bytes()),
            ("word/document.xml", b"<p><t>x</t></p>")
        ])),
        Err(NoText)
    );
    // A link and a linked picture stay words of the document, without their address.
    let document = docx(r#"<w:p><w:hyperlink r:id="rId9"><w:r><w:t>Our site</w:t></w:r></w:hyperlink><w:r><w:drawing><a:blip r:link="rId8"/></w:drawing></w:r></w:p>"#).unwrap();
    assert_eq!(document.blocks, [paragraph("Our site")]);
}

#[test]
fn a_document_type_declaration_is_refused() {
    for declaration in [
        r#"<!DOCTYPE d [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]>"#,
        r#"<!DOCTYPE d [<!ENTITY a SYSTEM "file:///etc/passwd">]>"#,
        r#"<!DOCTYPE d SYSTEM "https://evil.example/d.dtd">"#,
    ] {
        let content =
            format!("{declaration}<d><office:text><text:p>x&a;</text:p></office:text></d>");
        assert_eq!(
            read(pack(&[("content.xml", content.as_bytes())])),
            Err(NoText)
        );
    }
}

#[test]
fn another_protected_or_broken_file_has_no_text() {
    let workbook = RELS.replace("word/document", "xl/workbook");
    let many: Vec<(String, &[u8])> = (0..=MAX_ENTRIES)
        .map(|at| (format!("e{at}"), &b""[..]))
        .collect();
    let many: Vec<(&str, &[u8])> = many
        .iter()
        .map(|(name, content)| (name.as_str(), *content))
        .collect();
    for file in [
        Cursor::new(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1 a protected document".to_vec()),
        Cursor::new(Vec::new()),
        pack(&[
            ("_rels/.rels", workbook.as_bytes()),
            ("xl/workbook.xml", b"<t>x</t>"),
        ]),
        pack(&[("content.xml", b"\x01\x02 not xml, as in a protected file")]),
        pack(&[(
            "content.xml",
            b"<office:spreadsheet><text:p>1</text:p></office:spreadsheet>",
        )]),
        pack(&many),
    ] {
        assert_eq!(read(file), Err(NoText));
    }
}

#[test]
fn broken_xml_gives_what_was_read() {
    let content = b"<d><office:text><text:p>first</text:p><text:p>second</text:h>";
    let document = read(pack(&[("content.xml", content)])).unwrap();
    assert!(document.truncated);
    assert_eq!(document.blocks[0], paragraph("first"));

    let content = b"<d><office:text><text:p>first</text:p><text:p>second";
    let document = read(pack(&[("content.xml", content)])).unwrap();
    assert!(document.truncated);
    assert_eq!(document.blocks, [paragraph("first"), paragraph("second")]);
}

#[test]
fn a_repeated_row_or_cell_is_there_each_time() {
    let document = odt(
        r#"<table:table><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"><text:p>Free</text:p></table:table-cell><table:table-cell><text:p>Bus</text:p></table:table-cell></table:table-row></table:table>"#,
    );
    let row: &[&str] = &["Free", "Free", "Bus"];
    assert_eq!(document.unwrap().blocks, [table(&[row, row])]);
}

#[test]
fn a_numbered_paragraph_is_an_item() {
    let document = odt(
        r#"<text:numbered-paragraph text:level="2"><text:p>Boots</text:p></text:numbered-paragraph><text:p>Bye</text:p>"#,
    );
    assert_eq!(
        document.unwrap().blocks,
        [item(2, "Boots"), paragraph("Bye")]
    );
}

#[test]
fn a_footnote_is_left_out() {
    let document = odt(
        "<text:p>We leave<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>By bus.</text:p></text:note-body></text:note> on Monday.</text:p>",
    );
    assert_eq!(document.unwrap().blocks, [paragraph("We leave on Monday.")]);
}
