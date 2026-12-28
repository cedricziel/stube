//! Reading scanned PDFs (files-search-scans). The `real_` tests run the real `pdftoppm` and
//! `tesseract` through the real sandbox launcher on synthetic scans (`testdata/pdf/make.py`).

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests fail by panicking"
)]

pub mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{begin, capture, household, migrated};
use stube_files::FilesConfig;
use stube_files::page_reader::{Page, ReadPage as _, SandboxReader};
use stube_files::scan_text::{self, Scanned, Status};

const LETTER: &[u8] = include_bytes!("../testdata/pdf/scan-letter.pdf");
const SIDEWAYS: &[u8] = include_bytes!("../testdata/pdf/scan-sideways.pdf");
const ENGLISH: &[u8] = include_bytes!("../testdata/pdf/scan-english.pdf");

/// Reads page `page` of `pdf` in a fresh directory; returns it with that directory.
async fn read_page(reader: &SandboxReader, pdf: &[u8], page: u32) -> (Page, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.pdf");
    std::fs::write(&input, pdf).unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let never = || -> stube_sdk::BoxFuture<'static, ()> { Box::pin(std::future::pending()) };
    let read = reader.read(&input, &work, page, &never).await;
    (read, dir)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_is_held_per_household_and_hash() {
    const HASH: [u8; 32] = [7; 32];
    let db = migrated().await;
    let (a, b) = (household(db.db(), "A").await, household(db.db(), "B").await);
    let scanned = |text: &str, step| {
        Some(Scanned {
            text: text.to_owned(),
            step,
        })
    };

    let mut tx = begin(db.db(), a).await;
    let store = scan_text::store(&mut tx, &HASH, Status::Read, "Zaunpfosten", 1).await;
    assert!(store.unwrap());
    tx.commit().await.unwrap();

    // The same scan in another household has no row, and its own row changes nothing here.
    let mut tx = begin(db.db(), b).await;
    assert_eq!(scan_text::scanned(&mut tx, &HASH).await.unwrap(), None);
    let store = scan_text::store(&mut tx, &HASH, Status::Failed, "", 1).await;
    assert!(!store.unwrap(), "no words, nothing to index");
    assert_eq!(
        scan_text::scanned(&mut tx, &HASH).await.unwrap(),
        scanned("", 0)
    );
    tx.commit().await.unwrap();

    let mut tx = begin(db.db(), a).await;
    let same = scan_text::store(&mut tx, &HASH, Status::Read, "Zaunpfosten", 2).await;
    assert!(!same.unwrap(), "the same words are no change");
    assert_eq!(
        scan_text::scanned(&mut tx, &HASH).await.unwrap(),
        scanned("Zaunpfosten", 1)
    );
    let other = scan_text::store(&mut tx, &HASH, Status::Partial, "Hecke", 2).await;
    assert!(other.unwrap());
    assert_eq!(
        scan_text::scanned(&mut tx, &HASH).await.unwrap(),
        scanned("Hecke", 2)
    );
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn nothing_of_the_page_reaches_the_log() {
    let mut config = FilesConfig::default();
    config.sandbox_runner_path =
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-launcher.sh"));
    config.pdftoppm_path = Some("/bin/sh".into());
    config.tesseract_path = Some("/bin/sh".into());
    let reader = SandboxReader::from_config(&config).unwrap();
    let (log, _guard) = capture();
    let (page, _dir) = read_page(&reader, LETTER, 1).await;
    assert_eq!(page, Page::Skipped);
    let log = log.text();
    assert!(log.contains("page-text"), "the failure is logged: {log}");
    assert!(
        !log.contains("Zaunpfosten") && !log.contains("4711"),
        "{log}"
    );
}

// The tests below need a Linux kernel with Landlock, `stube-photos-sandbox` (point
// `STUBE_PHOTOS_SANDBOX` at it), poppler and Tesseract with German data: the server image's
// packages. `deploy/tests/decoder_tests.sh` runs them.

fn real() -> SandboxReader {
    let mut config = FilesConfig::default();
    config.pdftoppm_path = std::env::var_os("STUBE_TEST_PDFTOPPM").map(Into::into);
    config.tesseract_path = std::env::var_os("STUBE_TEST_TESSERACT").map(Into::into);
    SandboxReader::from_config(&config)
        .expect("the sandbox launcher, pdftoppm and tesseract are installed")
}

/// The words of page 1 of `pdf`.
async fn words(pdf: &[u8]) -> String {
    let (page, _dir) = read_page(&real(), pdf, 1).await;
    let Page::Text(text) = page else {
        panic!("the page was not read: {page:?}");
    };
    String::from_utf8(text).unwrap()
}

fn assert_has(text: &str, words: &[&str]) {
    for word in words {
        assert!(text.contains(word), "{word} missing in {text}");
    }
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_scanned_page_gives_its_printed_word() {
    assert_has(
        &words(LETTER).await,
        &["Zaunpfosten", "überweisen", "Zählernummer", "Grüßen"],
    );
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_sideways_page_is_read() {
    assert_has(&words(SIDEWAYS).await, &["Zaunpfosten", "überweisen"]);
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_an_english_page_is_read() {
    assert_has(
        &words(ENGLISH).await,
        &["orchard", "allotment", "contribution"],
    );
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_page_past_the_end_is_the_end() {
    let (page, _dir) = read_page(&real(), LETTER, 2).await;
    assert_eq!(page, Page::End);
}

/// A one-page PDF of `side` points square whose only content is a grey image of `pixels`
/// square pixels, stored as `data`, with `filter` naming how it is encoded.
fn scan_of(side: u32, pixels: u32, filter: &str, data: &[u8]) -> Vec<u8> {
    let content = format!("q {side} 0 0 {side} 0 0 cm /Im1 Do Q");
    let mut out = b"%PDF-1.4\n".to_vec();
    let objects: [Vec<u8>; 5] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {side} {side}] /Contents 4 0 R \
             /Resources << /XObject << /Im1 5 0 R >> >> >>"
        )
        .into_bytes(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        )
        .into_bytes(),
        [
            format!(
                "<< /Type /XObject /Subtype /Image /Width {pixels} /Height {pixels} \
                 /ColorSpace /DeviceGray /BitsPerComponent 8 {filter}\
                 /Length {} >>\nstream\n",
                data.len()
            )
            .as_bytes(),
            data,
            b"\nendstream",
        ]
        .concat(),
    ];
    let mut offsets = Vec::new();
    for (n, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_huge_page_is_bounded() {
    // 200 inches square with 400 million pixels, in 6 MB (run length: 128 equal bytes in 2).
    let mut data = [129_u8, 0xff].repeat(20_000 * 20_000 / 128);
    data.push(128); // end of data
    let pdf = scan_of(14_400, 20_000, "/Filter /RunLengthDecode ", &data);
    let started = Instant::now();
    let (page, dir) = read_page(&real(), &pdf, 1).await;
    assert!(matches!(page, Page::Text(_) | Page::Skipped), "{page:?}");
    assert!(started.elapsed() < Duration::from_secs(85));
    let bitmap = std::fs::metadata(dir.path().join("work/page.pgm")).map_or(0, |m| m.len());
    assert!(bitmap <= 3508 * 3508 + 32, "{bitmap}");
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_noise_page_is_stopped_or_empty() {
    let mut state = 4711_u64;
    let data: Vec<u8> = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()[0]
    })
    .take(1500 * 1500)
    .collect();
    let (page, _dir) = read_page(&real(), &scan_of(595, 1500, "", &data), 1).await;
    match page {
        Page::Skipped => {}
        Page::Text(text) => {
            let text = String::from_utf8_lossy(&text);
            assert!(text.len() < 2_000, "{text}");
        }
        other => panic!("{other:?}"),
    }
}
