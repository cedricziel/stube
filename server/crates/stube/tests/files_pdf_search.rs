//! Finding a PDF by the words in it, through the real server (files-search-pdf-text): the words
//! come from the stored text of the file, and only people who may view the file find them.
//! The job that reads PDFs needs the Linux sandbox and runs in the Files tests; here the text
//! is stored as that job stores it, and the search, the sharing and the households are real.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/files_search.rs"]
mod files_search;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use files_search::{
    SCOPES, SENTENCE, files_tx, find, fixture, index_again, member_token, none, root_of, share,
    upload_pdf, wait_for_hit, wait_for_name_document,
};
use parity::Fixture;
use stube_files::content_text::{self, Status};
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx;
use uuid::Uuid;

/// Stores `text` as the words of file `id`, and asks for its document to be built again, as
/// the PDF job does after it has read a file.
async fn store_words(f: &Fixture, home: HouseholdId, id: Uuid, text: &str) {
    let mut tx = files_tx(f, home).await;
    let (hash, version): (Vec<u8>, i64) = sqlx::query_as(
        "SELECT blob_hash, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    content_text::store(&mut tx, &hash, Status::Text, text)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    index_again(f, home, id, version).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_and_a_sharee_find_it_and_a_third_member_does_not() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let (sharee, third) = (f.new_member().await, f.new_member().await);
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    wait_for_name_document(&f, &owner, "Gartenrechnung.pdf", id).await;
    assert_eq!(
        find(&f, &owner, "Zaunpfosten"),
        none(),
        "the words are not there before they are read"
    );

    store_words(&f, f.home, id, SENTENCE).await;
    share(&f, f.account, id, sharee, true).await;

    let hit = wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    assert!(
        hit["snippet"].as_str().unwrap().contains("Zaunpfosten"),
        "{hit}"
    );
    let seen = wait_for_hit(&f, &member_token(&f, sharee), "Zaunpfosten", id).await;
    assert!(seen["snippet"].as_str().unwrap().contains("Zaunpfosten"));
    assert_eq!(find(&f, &member_token(&f, third), "Zaunpfosten"), none());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_the_share_hides_the_file_and_its_sentence_at_once() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let sharee = f.new_member().await;
    let id = upload_pdf(&f, &owner, &root, "Steuer.pdf");
    store_words(
        &f,
        f.home,
        id,
        "Die Nachzahlung Einkommensteuer betraegt 120 Euro.",
    )
    .await;
    share(&f, f.account, id, sharee, true).await;
    wait_for_hit(&f, &member_token(&f, sharee), "Nachzahlung", id).await;

    share(&f, f.account, id, sharee, false).await;

    // No reindex in between: the core checks `view` when the query runs.
    assert_eq!(find(&f, &member_token(&f, sharee), "Nachzahlung"), none());
    assert_eq!(find(&f, &member_token(&f, sharee), "Steuer"), none());
    wait_for_hit(&f, &owner, "Nachzahlung", id).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_households_copy_of_the_same_file_is_not_found() {
    let f = fixture().await;
    f.join_other().await;
    let mine = f.token("user", SCOPES, "/api", f.home);
    let theirs = f.token("user", SCOPES, "/api", f.other);
    let (my_root, their_root) = (root_of(&f, &mine), root_of(&f, &theirs));
    let id = upload_pdf(&f, &mine, &my_root, "Gleich.pdf");
    let copy = upload_pdf(&f, &theirs, &their_root, "Gleich.pdf");
    wait_for_name_document(&f, &mine, "Gleich.pdf", id).await;
    wait_for_name_document(&f, &theirs, "Gleich.pdf", copy).await;

    store_words(&f, f.home, id, SENTENCE).await;

    wait_for_hit(&f, &mine, "Zaunpfosten", id).await;
    // The other household holds the same bytes and has read nothing yet: no words, no hit,
    // and nothing of this household's text.
    assert_eq!(find(&f, &theirs, "Zaunpfosten"), none());
    f.stop().await;
}
