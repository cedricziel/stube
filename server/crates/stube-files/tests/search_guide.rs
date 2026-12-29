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
        "Only the text layer is read this way.",
        "Only the first 200 pages of a PDF are read, and only the first 256 KiB of its text is kept.",
        "A PDF over 100 MiB is not read.",
        "`not-pdf` (the content is not a PDF, whatever the name says)",
        "A PDF over 100 MiB is never given to the reader, so it is not counted at all.",
        "**Photographs of paper.**",
        "German and English print is read.",
        "The server reads letters (DOCX, ODT), spreadsheets (XLSX, ODS) and presentations (PPTX, ODP).",
        "A document over 50 MiB is not read, and one document gets 10 seconds.",
        "A document with a password is found by its name only.",
        "Older DOC, XLS and PPT files are found by their names only.",
        "runs no macro and loads nothing that the document links to",
        "a crooked one of up to 7 degrees is straightened",
        "Only the first 30 pages of a scan are read.",
        "A PDF with any text layer counts as text, so a scan with a typed cover page is found by the cover page only.",
        "select it and open **Details**",
        "| Partly read. Search finds the words of some pages |",
        "Nothing leaves your server.",
        "one page at a time on one processor core",
        "An encrypted PDF is never read, even if it opens without a password",
        "the server deletes them in the background",
        "Words that were read already stay searchable",
        "choose **Read scans** and use the switch",
        "`stube_files_scan_text_total{status}`",
        "the words already read from scans are erased and leave search within minutes",
        "Backups made earlier still hold the words until they expire.",
        "`{\"read_scans\": false}` to `/api/v1/settings/files/household`",
        "**Protected PDFs.**",
        "found as `Nebenkostenabrechnung` and also by `Nebenkosten` and `abrechnung`",
        "Ending a share hides the file and its sentence from that person at once.",
        "is tried again after about an hour, behind the files that were never tried",
        "is not read again until it changes",
        "They are not counted in your household's storage figure.",
        "the server's log never holds a document's text or name",
        "An older version of Stube does not read the words of a PDF, and it refuses to start on a database that a newer version has already changed.",
        "followed by the older image",
    ] {
        assert!(text.contains(sentence), "the guide lost: {sentence}");
    }
    Ok(())
}

#[test]
fn the_backup_guide_says_the_way_back_is_the_copy_from_before_the_update() -> std::io::Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/operations/backup.md");
    let text = std::fs::read_to_string(path)?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for sentence in [
        "## Going back to an older version",
        "An older server refuses to start on a database that a newer one has already changed.",
        "Do not edit the database to make it start.",
        "With a backup destination, the update makes that copy for you.",
        "If you change `STUBE_IMAGE` and keep your old `compose.yaml`, the update goes on as before and makes no copy.",
        "The copy that counts is the one `up -d` makes: when the image changes, Compose stopped the old server before it started the step",
        "Compose files of a newer version run `stube upgrade`, which an older image does not have",
        "docker compose pull && docker compose run --rm --no-deps upgrade && docker compose up -d",
        "Keep the `&&`: a block pasted without it runs `up -d` even when the step failed.",
        "docker compose up -d --wait db && docker compose run --rm --no-deps upgrade && recover backup verify",
        "about 40 seconds for a library of 200,000 photos",
        "Plain `docker compose up -d` works too, but if the copy fails it can leave the server stopped",
        "the message \"unknown argument `upgrade`\"",
        "**Photos added after the copy may exist only on a phone**",
        "(#after-a-restore-phones-and-computers)",
        "Restore with the **newer** image",
        "Everything added after the copy is gone with it",
    ] {
        assert!(text.contains(sentence), "the backup guide lost: {sentence}");
    }
    assert!(
        !text.contains("schema_migrations"),
        "the guide must not tell anyone to edit the migration ledger by hand"
    );
    Ok(())
}
