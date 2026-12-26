//! The guide `docs/files-search.md` names what a person can rely on.

use std::path::Path;

fn guide() -> std::io::Result<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/files-search.md");
    std::fs::read_to_string(path)
}

#[test]
fn the_guide_says_what_is_read_what_is_not_and_who_finds_it() -> std::io::Result<()> {
    let text = guide()?;
    assert!(text.contains("All sample content in this guide is synthetic."));
    for sentence in [
        "Only the text layer is read.",
        "Only the first 200 pages of a PDF are read, and only the first 256 KiB of its text is kept.",
        "A PDF over 100 MiB is not read.",
        "`not-pdf` (the content is not a PDF, whatever the name says)",
        "A PDF over 100 MiB is never given to the reader, so it is not counted at all.",
        "**Scans and photographs of paper.**",
        "**Protected PDFs.**",
        "found as `Nebenkostenabrechnung` and also by `Nebenkosten` and `abrechnung`",
        "Ending a share hides the file and its sentence from that person at once.",
        "is tried again after about an hour, behind the files that were never tried",
        "is not read again until it changes",
        "They are not counted in your household's storage figure.",
        "the server's log never holds a document's text or name",
    ] {
        assert!(text.contains(sentence), "the guide lost: {sentence}");
    }
    Ok(())
}
