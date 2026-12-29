//! `stube-document-text <file>`: writes the text of an office document as JSON to standard
//! output (change `files-open-known-types`, design D4). The file is hostile until proven
//! otherwise, so this program runs only inside the sandbox launcher, and says nothing about the
//! file on standard error.

use std::io::Write as _;
use std::process::ExitCode;

/// The file has no text this program can read: another type, protected or broken.
const NO_TEXT: u8 = 3;

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        return ExitCode::from(2);
    };
    let read = std::fs::File::open(path)
        .ok()
        .and_then(|file| stube_document_text::read(std::io::BufReader::new(file)).ok());
    let Some(document) = read else {
        return ExitCode::from(NO_TEXT);
    };
    let written = serde_json::to_vec(&document)
        .is_ok_and(|json| std::io::stdout().lock().write_all(&json).is_ok());
    if written {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
