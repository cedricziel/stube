//! The per-household text rows behind PDF search (files-search-pdf-text D1).

pub mod common;

use common::{begin, file_with_content, folder, household, migrated, space};
use stube_files::content_text::{self, Status, Versions};

const HASH: [u8; 32] = [7; 32];

fn pdf(version: i16) -> Versions {
    Versions {
        pdf: Some(version),
        ..Versions::CURRENT
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_is_held_per_household_and_hash() {
    let db = migrated().await;
    let (a, b) = (household(db.db(), "A").await, household(db.db(), "B").await);

    let mut tx = begin(db.db(), a).await;
    content_text::store(&mut tx, &HASH, Status::Text, "Zaunpfosten im Garten")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The same file in another household has no row: nothing is shared, so nothing is seen.
    let mut tx = begin(db.db(), b).await;
    assert_eq!(content_text::text(&mut tx, &HASH).await.unwrap(), None);
    content_text::store(&mut tx, &HASH, Status::NoText, "")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin(db.db(), a).await;
    assert_eq!(
        content_text::text(&mut tx, &HASH)
            .await
            .unwrap()
            .map(|s| s.text)
            .as_deref(),
        Some("Zaunpfosten im Garten")
    );
    // A second store of the same content replaces the row.
    content_text::store(&mut tx, &HASH, Status::Text, "Hecke")
        .await
        .unwrap();
    assert_eq!(
        content_text::text(&mut tx, &HASH)
            .await
            .unwrap()
            .map(|s| s.text)
            .as_deref(),
        Some("Hecke")
    );
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_files_without_a_current_row_are_pending_and_unheld_rows_are_swept() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let mut tx = begin(db.db(), h).await;
    let (space, root) = space(&mut tx).await;
    let dir = folder(&mut tx, space, root, "Belege").await;
    let pdf = Some("application/pdf");
    let known = [1_u8; 32];
    let fresh = [2_u8; 32];
    file_with_content(&mut tx, space, dir, "a.pdf", &known, pdf, 10).await;
    let live = file_with_content(&mut tx, space, dir, "b.pdf", &fresh, pdf, 10).await;
    file_with_content(
        &mut tx,
        space,
        dir,
        "c.txt",
        &[3; 32],
        Some("text/plain"),
        10,
    )
    .await;
    file_with_content(&mut tx, space, dir, "empty.pdf", &[4; 32], pdf, 0).await;
    file_with_content(
        &mut tx,
        space,
        dir,
        "huge.pdf",
        &[5; 32],
        pdf,
        101 * 1024 * 1024,
    )
    .await;
    content_text::store(&mut tx, &known, Status::Text, "x")
        .await
        .unwrap();
    content_text::store(&mut tx, &[9; 32], Status::Text, "orphan")
        .await
        .unwrap();

    let pending = content_text::pending(&mut tx, 20).await.unwrap();
    assert_eq!(
        pending
            .iter()
            .map(|p| p.blob_hash.clone())
            .collect::<Vec<_>>(),
        vec![fresh.to_vec()],
        "only the PDF without a row; not text, not empty, not over 100 MiB"
    );
    assert_eq!(
        content_text::holders(&mut tx, &fresh).await.unwrap(),
        vec![(
            live,
            content_text::holders(&mut tx, &fresh).await.unwrap()[0].1
        )]
    );

    assert_eq!(content_text::sweep(&mut tx, 100).await.unwrap(), 1);
    assert_eq!(content_text::text(&mut tx, &[9; 32]).await.unwrap(), None);
    assert!(content_text::text(&mut tx, &known).await.unwrap().is_some());
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deferred_file_keeps_its_old_words_and_comes_back_after_its_time() {
    let db = migrated().await;
    let home = household(db.db(), "A").await;
    let mut tx = begin(db.db(), home).await;
    let (space, root) = space(&mut tx).await;
    let dir = folder(&mut tx, space, root, "Belege").await;
    file_with_content(
        &mut tx,
        space,
        dir,
        "a.pdf",
        &HASH,
        Some("application/pdf"),
        10,
    )
    .await;
    content_text::store_at(&mut tx, &HASH, Status::Text, "alte Worte", 1)
        .await
        .unwrap();
    assert_eq!(
        content_text::pending_at(&mut tx, 10, pdf(1)).await.unwrap(),
        []
    );

    // A raised version makes it pending; deferring keeps the old words and hides it for now.
    assert_eq!(
        content_text::pending_at(&mut tx, 10, pdf(2))
            .await
            .unwrap()
            .len(),
        1
    );
    content_text::defer(&mut tx, &HASH, 2, std::time::Duration::from_secs(3600))
        .await
        .unwrap();
    assert_eq!(
        content_text::pending_at(&mut tx, 10, pdf(2)).await.unwrap(),
        []
    );
    assert_eq!(
        content_text::text(&mut tx, &HASH)
            .await
            .unwrap()
            .unwrap()
            .text,
        "alte Worte"
    );

    // Once its time has come it is pending again, and storing a result clears the wait.
    content_text::defer(&mut tx, &HASH, 2, std::time::Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(
        content_text::pending_at(&mut tx, 10, pdf(2))
            .await
            .unwrap()
            .len(),
        1
    );
    content_text::store_at(&mut tx, &HASH, Status::Text, "neue Worte", 2)
        .await
        .unwrap();
    assert_eq!(
        content_text::pending_at(&mut tx, 10, pdf(2)).await.unwrap(),
        []
    );
    tx.commit().await.unwrap();
}

/// The query and the route agree on what an office document is.
#[tokio::test(flavor = "multi_thread")]
async fn an_office_document_is_known_by_its_type_or_its_name() {
    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let mut tx = begin(db.db(), h).await;
    let (space, root) = space(&mut tx).await;
    let odt = "Application/VND.oasis.opendocument.text ; version=1";
    for (at, (name, media, size, office)) in [
        ("letter", Some(DOCX), 10, true),
        ("b", Some(odt), 10, true),
        ("Letter.DOCX", None, 10, true),
        ("Letter.odt", Some("application/octet-stream"), 10, true),
        ("Large.docx", None, 50 * 1024 * 1024 + 1, false),
        (".docx", None, 10, false),
        ("Letter.docx.zip", Some("application/zip"), 10, false),
        ("docx", None, 10, false),
        ("Table.xlsx", None, 10, true),
        ("Table.ods", None, 10, true),
        ("Trip.PPTX", None, 10, true),
        ("Trip.odp", None, 10, true),
        ("Table.xls", None, 10, false),
        ("Table.csv", Some("application/vnd.ms-excel"), 10, false),
    ]
    .into_iter()
    .enumerate()
    {
        let hash = [u8::try_from(at).unwrap() + 1; 32];
        file_with_content(&mut tx, space, root, name, &hash, media, size).await;
        let found = content_text::pending(&mut tx, 20).await.unwrap();
        let found = found.iter().find(|file| file.blob_hash == hash);
        assert_eq!(
            found.map(|file| file.office),
            office.then_some(true),
            "{name}"
        );
    }
    let none = Versions {
        office: None,
        ..Versions::CURRENT
    };
    assert_eq!(
        content_text::pending_at(&mut tx, 20, none).await.unwrap(),
        []
    );
    tx.commit().await.unwrap();
}
