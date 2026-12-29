//! What the reader gives for ordinary and for hostile documents. Every document is made here.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::fmt::Write as _;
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
    let drawing = RELS.replace("word/document", "visio/document");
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
            ("_rels/.rels", drawing.as_bytes()),
            ("visio/document.xml", b"<t>x</t>"),
        ]),
        // A workbook without the list of its sheets.
        pack(&[
            ("_rels/.rels", workbook.as_bytes()),
            (
                "xl/workbook.xml",
                br#"<sheets><sheet name="A" r:id="r1"/></sheets>"#,
            ),
        ]),
        pack(&[("content.xml", b"\x01\x02 not xml, as in a protected file")]),
        pack(&[(
            "content.xml",
            b"<office:drawing><text:p>1</text:p></office:drawing>",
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

/// A package with the main part `main`, the parts it names (`r1`, `r2`, …) and others.
fn package(
    main: (&str, &str),
    named: &[(&str, &str)],
    others: &[(&str, &str)],
) -> Result<Document, NoText> {
    let (folder, file) = main.0.split_once('/').unwrap();
    let rels = RELS.replace("word/document.xml", main.0);
    let kind = if folder == "xl" { "worksheet" } else { "slide" };
    let mut links = String::from("<Relationships>");
    for (at, (name, _)) in (1..).zip(named) {
        write!(
            links,
            r#"<Relationship Id="r{at}" Type="x/{kind}" Target="{name}"/>"#
        )
        .unwrap();
    }
    links.push_str("</Relationships>");
    let paths: Vec<(String, &str)> = named
        .iter()
        .chain(others)
        .map(|(name, content)| (format!("{folder}/{name}"), *content))
        .collect();
    let links_path = format!("{folder}/_rels/{file}.rels");
    let mut parts = vec![
        ("_rels/.rels", rels.as_bytes()),
        (main.0, main.1.as_bytes()),
        (links_path.as_str(), links.as_bytes()),
    ];
    parts.extend(
        paths
            .iter()
            .map(|(name, content)| (name.as_str(), content.as_bytes())),
    );
    read(pack(&parts))
}

fn xlsx(workbook: &str, sheets: &[&str], others: &[(&str, &str)]) -> Result<Document, NoText> {
    let names = ["worksheets/a.xml", "worksheets/b.xml", "worksheets/c.xml"];
    let sheets: Vec<(&str, String)> = names
        .into_iter()
        .zip(sheets)
        .map(|(name, rows)| {
            (
                name,
                format!("<worksheet><sheetData>{rows}</sheetData></worksheet>"),
            )
        })
        .collect();
    let pairs: Vec<(&str, &str)> = sheets
        .iter()
        .map(|(name, sheet)| (*name, sheet.as_str()))
        .collect();
    let workbook = format!(r#"<workbook xmlns:r="r">{workbook}</workbook>"#);
    package(("xl/workbook.xml", &workbook), &pairs, others)
}

fn ods(styles: &str, tables: &str) -> Result<Document, NoText> {
    let content = format!(
        "<d><office:automatic-styles>{styles}</office:automatic-styles><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></d>"
    );
    read(pack(&[("content.xml", content.as_bytes())]))
}

#[test]
fn each_sheet_keeps_its_name_and_values() {
    let expected = [
        heading(1, "Household"),
        table(&[&["Item", "", "Cost"], &["Rent", "", "84.2"], &["", "Total"]]),
        heading(1, "Garden & more"),
        table(&[&["Seeds"]]),
    ];
    // The sheets are listed in another order than their parts, and one is hidden.
    let document = xlsx(
        r#"<sheets><sheet name="Household" sheetId="7" r:id="r2"/><sheet name="Secret" sheetId="8" state="veryHidden" r:id="r3"/><sheet name="Garden &amp; more" sheetId="9" r:id="r1"/></sheets>"#,
        &[
            r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Seeds</t></is></c></row>"#,
            r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" s="1"/><c r="C1" t="s"><v>1</v></c><c r="D1"/></row>
            <row r="2"/><row r="4"><c r="A4" t="s"><v>2</v></c><c r="C4"><v>84.200000000000003</v></c></row>
            <row r="5"><c r="B5" t="s"><v>3</v></c><c r="C5" t="s"><v>99</v></c></row>"#,
            r#"<row><c t="str"><v>hidden</v></c></row>"#,
        ],
        &[(
            "sharedStrings.xml",
            "<sst><si><t>Item</t></si><si><r><t>Co</t></r><r><t>st</t></r><rPh><t>x</t></rPh></si><si><t>Rent</t></si><si><t>Total</t></si></sst>",
        )],
    );
    assert_eq!(
        document.unwrap(),
        Document {
            blocks: expected.to_vec(),
            truncated: false
        }
    );

    // Every sheet of this program is filled up with empty rows and cells.
    let cell = |text: &str| format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>");
    let rest = r#"<table:table-cell table:number-columns-repeated="16000"/>"#;
    let document = ods(
        r#"<number:date-style><number:text>.</number:text></number:date-style><style:style style:name="ta2"><style:table-properties table:display="false"/></style:style>"#,
        &format!(
            r#"<table:content-validations><table:help-message><text:p>Pick one</text:p></table:help-message></table:content-validations>
            <table:table table:name="Household" table:style-name="ta1"><table:table-row>{}<table:table-cell/>{}{rest}</table:table-row>
            <table:table-row table:number-rows-repeated="2">{rest}</table:table-row>
            <table:table-row>{}<table:covered-table-cell/>{}{rest}</table:table-row>
            <table:table-row><table:table-cell/>{}</table:table-row>
            <table:table-row table:number-rows-repeated="1048000">{rest}</table:table-row></table:table>
            <table:table table:name="Secret" table:style-name="ta2"><table:table-row>{}</table:table-row></table:table>
            <table:table table:name="Garden &amp; more"><table:table-row>{}</table:table-row></table:table>"#,
            cell("Item"),
            cell("Cost"),
            cell("Rent"),
            cell("84.2"),
            cell("Total"),
            cell("hidden"),
            cell("Seeds"),
        ),
    );
    assert_eq!(
        document.unwrap(),
        Document {
            blocks: expected.to_vec(),
            truncated: false
        }
    );
}

#[test]
fn a_formula_shows_its_stored_value() {
    let one = r#"<sheets><sheet name="A" sheetId="1" r:id="r1"/></sheets>"#;
    let document = xlsx(
        one,
        &[
            r#"<row><c><f>SUM(A1:A9)</f><v>12.5</v></c><c t="str"><f>A1&amp;"x"</f><v>12x</v></c><c t="b"><v>1</v></c><c t="e"><f>1/0</f><v>#DIV/0!</v></c><c><f>NOW()</f></c></row>"#,
        ],
        &[],
    );
    assert_eq!(
        document.unwrap().blocks,
        [
            heading(1, "A"),
            table(&[&["12.5", "12x", "TRUE", "#DIV/0!"]])
        ]
    );
    let document = ods(
        "",
        r#"<table:table table:name="A"><table:table-row><table:table-cell table:formula="of:=SUM([.A1:.A9])" office:value="12.5"><text:p>12,50 €</text:p></table:table-cell></table:table-row></table:table>"#,
    );
    assert_eq!(
        document.unwrap().blocks,
        [heading(1, "A"), table(&[&["12,50 €"]])]
    );
}

#[test]
fn a_date_is_a_date_and_not_its_number() {
    let styles = r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="[$-407]d/\ mmm\ yy;@"/><numFmt numFmtId="165" formatCode="[h]:mm"/><numFmt numFmtId="166" formatCode="0.00&quot; days&quot;"/><numFmt numFmtId="167" formatCode="[Red]0.0%"/></numFmts>
        <cellStyleXfs><xf numFmtId="14"/></cellStyleXfs>
        <cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="20"/><xf numFmtId="22"/><xf numFmtId="165"/><xf numFmtId="166"/><xf numFmtId="167"/></cellXfs></styleSheet>"#;
    let row = |cells: &[(usize, &str)]| -> String {
        let mut row = String::from("<row>");
        for (style, value) in cells {
            write!(row, r#"<c s="{style}"><v>{value}</v></c>"#).unwrap();
        }
        row + "</row>"
    };
    let rows = row(&[
        (0, "46385"),
        (1, "46385"),
        (2, "60"),
        (2, "1"),
        (3, "46385.604166666664"),
        (4, "46385.604166666664"),
        (5, "1.5"),
        (3, "0.0001"),
        (6, "3"),
        (7, "0.07"),
    ]) + &row(&[
        (1, "-1"),
        (1, "1e300"),
        (1, "x"),
        (99, "0.30000000000000004"),
    ]);
    let sheets = r#"<sheets><sheet name="A" sheetId="1" r:id="r1"/></sheets>"#;
    let document = xlsx(sheets, &[&rows], &[("styles.xml", styles)]);
    assert_eq!(
        document.unwrap().blocks[1],
        table(&[
            &[
                "46385",
                "2026-12-29",
                "1900-02-28",
                "1900-01-01",
                "14:30",
                "2026-12-29 14:30",
                "36:00",
                "00:00:09",
                "3",
                "7%"
            ],
            &["-1", "1e300", "x", "0.3"],
        ])
    );
    // Some workbooks count from 1904.
    let document = xlsx(
        &format!(r#"<workbookPr date1904="1"/>{sheets}"#),
        &[&row(&[(1, "44923")])],
        &[("styles.xml", styles)],
    );
    assert_eq!(document.unwrap().blocks[1], table(&[&["2026-12-29"]]));
}

#[test]
fn slides_are_read_in_order() {
    let shape = |kind: &str, body: &str| {
        format!(
            "<p:sp><p:nvSpPr><p:nvPr>{kind}</p:nvPr></p:nvSpPr><p:txBody>{body}</p:txBody></p:sp>"
        )
    };
    let line = |text: &str| format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>");
    let first = shape(
        r#"<p:ph type="ctrTitle"/>"#,
        "<a:p><a:r><a:t>Class</a:t></a:r><a:br/><a:r><a:t>trip</a:t></a:r></a:p>",
    ) + &shape(
        r#"<p:ph type="subTitle" idx="1"/>"#,
        &line("Parents' evening"),
    ) + &shape(r#"<p:ph type="sldNum" idx="4"/>"#, &line("1"));
    let second = shape(r#"<p:ph type="title"/>"#, &line("Bring"))
        + &shape(
            r#"<p:ph idx="1"/>"#,
            &(line("Boots")
                + r#"<a:p><a:pPr lvl="1"/><a:r><a:t>Socks</a:t></a:r></a:p><a:p><a:pPr><a:buNone/></a:pPr><a:r><a:t>Thanks</a:t></a:r></a:p>"#),
        )
        + &format!(
            "<a:tbl><a:tr><a:tc><a:txBody>{}</a:txBody></a:tc><a:tc><a:txBody>{}</a:txBody></a:tc></a:tr></a:tbl>",
            line("Bus"),
            line("12 €")
        );
    let expected = [
        heading(1, "Class\ntrip"),
        paragraph("Parents' evening"),
        heading(1, "Bring"),
        item(1, "Boots"),
        item(2, "Socks"),
        paragraph("Thanks"),
        table(&[&["Bus", "12 €"]]),
    ];
    let document = package(
        (
            "ppt/presentation.xml",
            r#"<p:presentation xmlns:r="r"><p:sldIdLst><p:sldId id="300" r:id="r2"/><p:sldId id="256" r:id="r1"/></p:sldIdLst></p:presentation>"#,
        ),
        &[
            ("slides/slide1.xml", &format!("<p:sld>{second}</p:sld>")),
            ("slides/slide2.xml", &format!("<p:sld>{first}</p:sld>")),
        ],
        &[("notesSlides/notesSlide1.xml", &line("Do not say this"))],
    );
    assert_eq!(
        document.unwrap(),
        Document {
            blocks: expected.to_vec(),
            truncated: false
        }
    );

    let frame = |class: &str, body: &str| {
        format!(
            r#"<draw:frame presentation:class="{class}"><draw:text-box>{body}</draw:text-box></draw:frame>"#
        )
    };
    let slides = [
        frame("title", "<text:p>Class<text:line-break/>trip</text:p>")
            + &frame("subtitle", "<text:p>Parents' evening</text:p>"),
        frame("title", "<text:p>Bring</text:p>")
            + &frame("outline", "<text:list><text:list-item><text:p>Boots</text:p><text:list><text:list-item><text:p>Socks</text:p></text:list-item></text:list></text:list-item></text:list><text:p>Thanks</text:p>")
            + "<draw:frame><table:table><table:table-row><table:table-cell><text:p>Bus</text:p></table:table-cell><table:table-cell><text:p>12 €</text:p></table:table-cell></table:table-row></table:table></draw:frame>",
    ]
    .map(|slide| format!("<draw:page>{slide}<presentation:notes><draw:frame><text:p>Do not say this</text:p></draw:frame></presentation:notes></draw:page>"))
    .concat();
    let content = format!("<d><office:presentation>{slides}</office:presentation></d>");
    let document = read(pack(&[("content.xml", content.as_bytes())]));
    assert_eq!(
        document.unwrap(),
        Document {
            blocks: expected.to_vec(),
            truncated: false
        }
    );
}

#[test]
fn a_huge_sheet_is_cut_and_says_so() {
    let one = r#"<sheets><sheet name="A" sheetId="1" r:id="r1"/></sheets>"#;
    let long = "é".repeat(500_000);
    let shared = format!("<sst><si><t>{long}</t></si></sst>");
    let filled = "<row><c><v>1</v></c><c><v>2</v></c></row>".repeat(200_000);
    let far = r#"<row><c r="XFD1"><v>1</v></c></row>"#.repeat(1_000);
    let same = r#"<c t="s"><v>0</v></c>"#.repeat(100);
    for document in [
        xlsx(one, &[&filled], &[]).unwrap(),
        // Few bytes in the file, many in the answer.
        xlsx(one, &[&far], &[]).unwrap(),
        xlsx(one, &[&format!("<row>{same}</row>")], &[("sharedStrings.xml", &shared)]).unwrap(),
        ods("", r#"<table:table table:name="A"><table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384"><text:p>1</text:p></table:table-cell></table:table-row></table:table>"#).unwrap(),
    ] {
        assert!(document.truncated);
        assert_eq!(document.blocks[0], heading(1, "A"));
        assert_eq!(document.blocks.len(), 2);
        let json = serde_json::to_vec(&document).unwrap().len();
        assert!((MAX_OUTPUT / 2..=MAX_OUTPUT).contains(&json), "{json}");
    }
    // An impossible place is no place.
    for place in ["XFE1", "ZZZZZZZZZZZZZZ1", "1", "Ä1"] {
        let row = format!(r#"<row><c r="{place}"><v>1</v></c></row>"#);
        assert_eq!(
            xlsx(one, &[&row], &[]).unwrap().blocks[1],
            table(&[&["1"]]),
            "{place}"
        );
    }
}

#[test]
fn a_sheet_or_slide_elsewhere_is_not_loaded() {
    let workbook = r#"<workbook><sheets><sheet name="A" r:id="r1"/><sheet name="B" r:id="r2"/></sheets></workbook>"#;
    let links = r#"<Relationships><Relationship Id="r1" Type="x/worksheet" Target="https://evil.example/a.xml" TargetMode="External"/><Relationship Id="r2" Type="x/worksheet" Target="/xl/b.xml"/></Relationships>"#;
    let document = read(pack(&[
        (
            "_rels/.rels",
            RELS.replace("word/document", "xl/workbook").as_bytes(),
        ),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", links.as_bytes()),
        (
            "xl/b.xml",
            b"<worksheet><row><c><v>1</v></c></row></worksheet>",
        ),
    ]));
    assert_eq!(
        document.unwrap().blocks,
        [heading(1, "B"), table(&[&["1"]])]
    );
}

#[test]
fn a_hidden_slide_is_left_out() {
    let slide = |show: &str, text: &str| {
        format!(
            "<p:sld{show}><p:sp><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:sld>"
        )
    };
    let document = package(
        (
            "ppt/presentation.xml",
            r#"<p:presentation><p:sldId id="1" r:id="r1"/><p:sldId id="2" r:id="r2"/><p:sldId id="3" r:id="r3"/></p:presentation>"#,
        ),
        &[
            ("slides/a.xml", &slide(r#" show="0""#, "Surprise party")),
            ("slides/b.xml", &slide(r#" show="false""#, "Presents")),
            ("slides/c.xml", &slide(r#" show="1""#, "Bring")),
        ],
        &[],
    );
    assert_eq!(document.unwrap().blocks, [paragraph("Bring")]);

    let content = r#"<d><office:automatic-styles><style:style style:name="dp2" style:family="drawing-page"><style:drawing-page-properties presentation:visibility="hidden"/></style:style></office:automatic-styles><office:presentation>
        <draw:page draw:style-name="dp2"><draw:frame><text:p>Surprise party</text:p><table:table><table:table-row><table:table-cell><text:p>12</text:p></table:table-cell></table:table-row></table:table></draw:frame></draw:page>
        <draw:page draw:style-name="dp1"><draw:frame><text:p>Bring</text:p></draw:frame></draw:page></office:presentation></d>"#;
    let document = read(pack(&[("content.xml", content.as_bytes())]));
    assert_eq!(document.unwrap().blocks, [paragraph("Bring")]);
}

#[test]
fn only_one_alternative_is_read() {
    let line = |text: &str| format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>");
    let either = |choices: &[&str], fallback: &str| {
        let choices = choices.join("</mc:Choice><mc:Choice>");
        format!(
            "<mc:AlternateContent><mc:Choice>{choices}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"
        )
    };
    let old = format!(
        "<mc:AlternateContent><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        line("only old")
    );
    let inner = either(&[&line("inner"), &line("inner again")], &line("inner old"));
    let body = either(
        &[
            &(inner.clone() + &line("outer")),
            &(inner + &line("outer again")),
        ],
        &line("outer old"),
    ) + &old
        + &line("end");
    let expected = ["inner", "outer", "only old", "end"].map(paragraph);
    assert_eq!(docx(&body).unwrap().blocks, expected);
    let slides = package(
        (
            "ppt/presentation.xml",
            r#"<p:presentation><p:sldId id="1" r:id="r1"/></p:presentation>"#,
        ),
        &[("slides/a.xml", &format!("<p:sld>{body}</p:sld>"))],
        &[],
    );
    assert_eq!(slides.unwrap().blocks, expected);
}

#[test]
fn the_title_field_is_text_and_a_pictures_title_is_not() {
    let document = odt(
        r#"<text:h text:outline-level="1"><text:title>Class trip</text:title></text:h><text:p><draw:frame><svg:title>A bus</svg:title><svg:desc>It is red</svg:desc></draw:frame>About <text:title>Class trip</text:title>.</text:p>"#,
    );
    assert_eq!(
        document.unwrap().blocks,
        [heading(1, "Class trip"), paragraph("About Class trip.")]
    );
}

#[test]
fn a_covered_cell_keeps_its_place() {
    let cell = |text: &str| format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>");
    let covered = |times: u32| {
        format!(r#"<table:covered-table-cell table:number-columns-repeated="{times}"/>"#)
    };
    let rows = |end: &str| {
        format!(
            r#"<table:table table:name="A"><table:table-row>{}{}{}{end}</table:table-row><table:table-row>{}{}</table:table-row></table:table>"#,
            cell("A"),
            covered(2),
            cell("B"),
            covered(1),
            cell("C"),
        )
    };
    let expected = table(&[&["A", "", "", "B"], &["", "C"]]);
    assert_eq!(
        odt(&rows("")).unwrap().blocks,
        std::slice::from_ref(&expected)
    );
    // What is empty at the end of a sheet's row is not there, however often.
    let sheet = ods("", &rows(&covered(4_000_000_000))).unwrap();
    assert!(!sheet.truncated);
    assert_eq!(sheet.blocks, [heading(1, "A"), expected]);
    // In a text it counts up to the limit.
    let document = odt(&rows(&covered(4_000_000_000))).unwrap();
    assert!(document.truncated);
    assert!(serde_json::to_vec(&document).unwrap().len() <= MAX_OUTPUT);
}

#[test]
fn many_spaces_stay_or_the_text_is_cut() {
    let spaced = |count: u64| odt(&format!(r#"<text:p>A<text:s text:c="{count}"/>B</text:p>"#));
    let document = spaced(101).unwrap();
    assert!(!document.truncated);
    assert_eq!(
        document.blocks,
        [paragraph(&format!("A{}B", " ".repeat(101)))]
    );
    let document = spaced(u64::MAX).unwrap();
    assert!(document.truncated);
    assert_eq!(document.blocks, [paragraph("A")]);
    // Outside a paragraph they are no text and take no time.
    let document = odt(&format!(
        r#"<text:s text:c="{}"/><text:p>B</text:p>"#,
        u64::MAX
    ));
    assert_eq!(document.unwrap().blocks, [paragraph("B")]);
}

#[test]
fn a_style_says_how_deep_an_item_is() {
    let styles = r#"<w:styles xmlns:w="w"><w:style w:styleId="Deep"><w:pPr><w:numPr><w:ilvl w:val="2"/><w:numId w:val="4"/></w:numPr></w:pPr></w:style>
        <w:style w:styleId="Mine"><w:basedOn w:val="Deep"/></w:style></w:styles>"#;
    let line = |style: &str, own: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{own}</w:pPr><w:r><w:t>x</w:t></w:r></w:p>"#
        )
    };
    let body = line("Deep", "")
        + &line("Mine", "")
        + &line("Mine", r#"<w:numPr><w:ilvl w:val="0"/></w:numPr>"#)
        + &line("Mine", r#"<w:numPr><w:numId w:val="0"/></w:numPr>"#);
    let document = format!("<w:document><w:body>{body}</w:body></w:document>");
    let document = read(pack(&[
        ("_rels/.rels", RELS.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/document.xml", document.as_bytes()),
    ]));
    assert_eq!(
        document.unwrap().blocks,
        [item(3, "x"), item(3, "x"), item(1, "x"), paragraph("x")]
    );
}

#[test]
fn a_numbering_says_how_deep_the_items_of_a_style_are() {
    let style = |id: &str, own: &str| {
        format!(
            r#"<w:style w:styleId="{id}"><w:pPr><w:numPr>{own}<w:numId w:val="1"/></w:numPr></w:pPr></w:style>"#
        )
    };
    let styles = format!(
        r#"<w:styles>{}{}<w:style w:styleId="Mine"><w:basedOn w:val="L3"/></w:style></w:styles>"#,
        style("L3", ""),
        style("L2", r#"<w:ilvl w:val="1"/>"#),
    );
    // Another definition names the same style on another level.
    let numbering = r#"<w:numbering>
        <w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"/><w:lvl w:ilvl="2"><w:pStyle w:val="L3"/></w:lvl></w:abstractNum>
        <w:abstractNum w:abstractNumId="8"><w:lvl w:ilvl="5"><w:pStyle w:val="L3"/></w:lvl></w:abstractNum>
        <w:num w:numId="2"><w:abstractNumId w:val="8"/></w:num>
        <w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num>"#;
    let line = |style: &str, own: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{own}</w:pPr><w:r><w:t>x</w:t></w:r></w:p>"#
        )
    };
    let body = line("L3", "")
        + &line("Mine", "")
        + &line("L2", "")
        + &line("L3", r#"<w:numPr><w:ilvl w:val="0"/></w:numPr>"#);
    let document = format!("<w:document><w:body>{body}</w:body></w:document>");
    let with = |numbering: &str| {
        read(pack(&[
            ("_rels/.rels", RELS.as_bytes()),
            ("word/styles.xml", styles.as_bytes()),
            ("word/numbering.xml", numbering.as_bytes()),
            ("word/document.xml", document.as_bytes()),
        ]))
    };
    let levels = [item(3, "x"), item(3, "x"), item(2, "x"), item(1, "x")];
    let whole = with(&format!("{numbering}</w:numbering>")).unwrap();
    assert_eq!(whole.blocks, levels);
    // A numbering that breaks off takes no text with it.
    let broken = with(numbering).unwrap();
    assert!(!broken.truncated);
    assert_eq!(broken.blocks, levels);
    assert_eq!(with("<!DOCTYPE d><w:numbering/>"), Err(NoText));
}
