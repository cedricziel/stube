//! What a member finds of items whose collection decides who sees them (search-everywhere
//! group 2): never another member's, and no trace of them.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

mod books;

use books::{BOOK, CARD, Library, NOTE, document};
use stube_sdk::jobs::JobOutcome;
use stube_sdk::principal::Role;
use stube_sdk::search::{IndexDocument, Search, SearchMode, SearchPage, SearchQuery};
use stube_sdk::{GlobalId, HouseholdTx, Principal};

const WORD: &str = "Zaunpfosten";
const NOTHING: [GlobalId; 0] = [];

fn query(text: &str, mode: Option<SearchMode>, types: &[&str]) -> SearchQuery {
    let mut query = SearchQuery::new(text);
    query.mode = mode;
    query.types = types.iter().map(|name| (*name).to_owned()).collect();
    query.facets = vec!["title".to_owned()];
    query
}

/// Ways to ask that take every path: words, a part of a word, a slip, meaning, both, and no
/// words at all. Once over all types, where the core checks hits afterwards, and once over
/// types whose visible objects it lists first.
fn ways_to_ask() -> Vec<SearchQuery> {
    let mut ways = Vec::new();
    for types in [&[][..], &[BOOK, CARD][..]] {
        for (text, mode) in [
            (WORD, Some(SearchMode::Lexical)),
            ("pfosten", Some(SearchMode::Lexical)),
            ("Zaunpfsten", Some(SearchMode::Lexical)),
            (WORD, Some(SearchMode::Semantic)),
            (WORD, None),
            ("", None),
        ] {
            ways.push(query(text, mode, types));
        }
    }
    ways
}

async fn answers(library: &Library, who: &Principal) -> Vec<SearchPage> {
    let mut pages = Vec::new();
    for query in ways_to_ask() {
        pages.push(library.page(who, &query).await);
    }
    pages
}

#[tokio::test]
async fn another_members_items_take_no_place_in_the_window() {
    let library = Library::open(&["books/shelf"]).await;
    let anna = library.person(Role::Member).await;
    let bert = library.person(Role::Owner).await;
    let shelf = library.collection(&anna, "books/shelf").await;
    // More than the 500 matches that a query looks at, all newer than Bert's.
    let hers = (0..600).map(|age| document(BOOK, WORD, age).audience(shelf.clone()));
    let note = document(NOTE, WORD, 10_000);
    let his = note.id.clone();
    library.put(hers.chain([note])).await;

    for query in ways_to_ask().into_iter().filter(|way| way.types.is_empty()) {
        let page = library.page(&bert, &query).await;
        let found: Vec<_> = page.items.iter().map(|hit| &hit.id).collect();
        assert_eq!(found, [&his], "{query:?}");
        assert_eq!(page.next_cursor, None, "{query:?}");
    }
    assert_eq!(library.found(&anna, WORD).await.len(), 20);
}

#[tokio::test]
async fn facets_snippets_near_titles_and_browse_leave_them_out() {
    let library = Library::open(&["books/shelf"]).await;
    let anna = library.person(Role::Member).await;
    let bert = library.person(Role::Owner).await;
    let shelf = library.collection(&anna, "books/shelf").await;
    let card = document(CARD, "Briefmarken", 50);
    library.give(&bert, CARD, &[card.id.uuid()]).await;
    library.put([document(NOTE, "Einkauf", 40), card]).await;
    let before = answers(&library, &bert).await;

    let book = document(BOOK, WORD, 1).audience(shelf);
    let hers = book.id.clone();
    library.put([book]).await;

    assert_eq!(answers(&library, &bert).await, before);
    for (query, page) in ways_to_ask().iter().zip(answers(&library, &anna).await) {
        let hit = page.items.iter().find(|hit| hit.id == hers);
        let hit = hit.unwrap_or_else(|| panic!("Anna does not find her book by {query:?}"));
        assert!(hit.snippet.contains("body says"), "{query:?}: {hit:?}");
        let counted = page.facets[0]
            .values
            .iter()
            .any(|count| count.value == WORD);
        assert!(counted, "{query:?}: {:?}", page.facets);
    }
}

#[tokio::test]
async fn page_and_cursor_are_the_same_with_and_without_hidden_items() {
    /// Every page of `query`, two results at a time.
    async fn walk(library: &Library, who: &Principal, mut query: SearchQuery) -> Vec<SearchPage> {
        query.limit = Some(2);
        let mut pages = Vec::new();
        loop {
            let page = library.page(who, &query).await;
            query.cursor.clone_from(&page.next_cursor);
            pages.push(page);
            if query.cursor.is_none() {
                return pages;
            }
        }
    }
    let library = Library::open(&["books/shelf"]).await;
    let anna = library.person(Role::Member).await;
    let bert = library.person(Role::Member).await;
    let shelf = library.collection(&anna, "books/shelf").await;
    let cards: Vec<_> = (0..5).map(|n| document(CARD, WORD, n * 10)).collect();
    let ids: Vec<_> = cards.iter().map(|card| card.id.uuid()).collect();
    library.give(&bert, CARD, &ids).await;
    library
        .put(cards.into_iter().chain([document(NOTE, WORD, 25)]))
        .await;
    let mut before = Vec::new();
    for query in ways_to_ask() {
        before.push(walk(&library, &bert, query).await);
    }
    assert_eq!(before[0].len(), 3);

    // Between, before and after his in every order.
    let hers = (0..60).map(|age| document(BOOK, WORD, age).audience(shelf.clone()));
    library.put(hers).await;

    for (query, before) in ways_to_ask().into_iter().zip(before) {
        let after = walk(&library, &bert, query.clone()).await;
        assert_eq!(after, before, "{query:?}");
    }
}

#[tokio::test]
async fn an_unknown_collection_type_is_skipped_and_later_items_are_indexed() {
    let mut library = Library::open(&["books/shelf"]).await;
    let anna = library.person(Role::Member).await;
    let shelf = library.collection(&anna, "books/shelf").await;
    let added = library.collection(&anna, "books/box").await;
    let first = document(BOOK, WORD, 3).audience(shelf.clone());
    let mut moved = first.clone().audience(added.clone());
    moved.revision = 2;
    library.put([first.clone()]).await;

    // One save writes to an added collection and to the private one, and moves an older item.
    let unknown = document(BOOK, WORD, 2).audience(added);
    let private = document(BOOK, WORD, 1).audience(shelf);
    let saved = [unknown, moved, private.clone()];
    library.save(saved.clone()).await;
    assert_eq!(library.found(&anna, WORD).await, NOTHING);
    assert_eq!(library.drain().await, JobOutcome::Done);
    assert_eq!(library.rows().await["waiting"], 0);
    let only = std::slice::from_ref(&private.id);
    assert_eq!(library.found(&anna, WORD).await, only);

    // A run that read the item before the move comes too late to bring it back.
    let mut tx = library.begin().await;
    library.search.submit(&mut tx, first, true).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(library.drain().await, JobOutcome::Done);
    assert_eq!(library.found(&anna, WORD).await, only);

    // Once the source names the type, a run indexes the items as they are.
    library.upgrade(&["books/shelf", "books/box"]);
    let mut tx = library.begin().await;
    for document in saved {
        library
            .search
            .submit(&mut tx, document, true)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(library.drain().await, JobOutcome::Done);
    assert_eq!(library.found(&anna, WORD).await.len(), 3);
}

#[tokio::test]
async fn a_document_without_its_audience_is_found_by_nobody() {
    let mut library = Library::open(&["books/card"]).await;
    let anna = library.person(Role::Member).await;
    let shelf = library.collection(&anna, "books/card").await;
    library.put([document(BOOK, WORD, 1).audience(shelf)]).await;
    assert_eq!(library.found(&anna, WORD).await.len(), 1);

    // The source names other types now: nothing it indexed before counts for them.
    library.upgrade(&["books/shelf"]);
    assert_eq!(library.found(&anna, WORD).await, NOTHING);

    // A row that lost its collection matches no rule at all.
    library.upgrade(&["books/card"]);
    let mut tx = library.begin().await;
    sqlx::query("UPDATE core.search_documents SET audience_kind = NULL, audience_id = NULL")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(library.found(&anna, WORD).await, NOTHING);
}

/// Anna with a shelf that the household owner Bert cannot see, and one of Bert's.
async fn two_shelves() -> (Library, [Principal; 2], [GlobalId; 2]) {
    let library = Library::open(&["books/shelf"]).await;
    let anna = library.person(Role::Member).await;
    let bert = library.person(Role::Owner).await;
    let hers = library.collection(&anna, "books/shelf").await;
    let his = library.collection(&bert, "books/shelf").await;
    (library, [anna, bert], [hers, his])
}

/// The rows of a search that holds nothing at all.
async fn assert_empty(library: &Library) {
    let left: Vec<_> = library.rows().await.into_iter().collect();
    assert!(left.iter().all(|(_, count)| *count == 0), "{left:?}");
}

/// `document` at `revision` in `collection`.
fn moved(document: &IndexDocument, revision: i64, collection: &GlobalId) -> IndexDocument {
    let mut moved = document.clone().audience(collection.clone());
    moved.revision = revision;
    moved
}

#[tokio::test]
async fn a_removed_item_is_gone_when_the_transaction_ends() {
    let (library, [anna, _], [shelf, _]) = two_shelves().await;
    let [indexed, waiting] = [1, 2].map(|age| document(BOOK, WORD, age).audience(shelf.clone()));
    library.put([indexed.clone()]).await;
    library.save([waiting.clone()]).await;

    let mut tx = library.begin().await;
    for document in [&indexed, &waiting] {
        library
            .search
            .remove(&mut tx, &document.id, 1)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();
    assert_eq!(library.found(&anna, WORD).await.len(), 1);

    let mut tx = library.begin().await;
    for document in [&indexed, &waiting] {
        library
            .search
            .remove(&mut tx, &document.id, 1)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(library.found(&anna, WORD).await, NOTHING);
    let rows = library.rows().await;
    assert_eq!(
        (rows["documents"], rows["vectors"], rows["waiting words"]),
        (0, 0, 0)
    );

    // A run that read the items before comes too late.
    library.put([indexed, waiting]).await;
    assert_empty(&library).await;
}

/// Runs `change` while a drain has written the waiting entries and not committed yet.
async fn during_a_drain<F>(library: &Library, change: F)
where
    F: AsyncFnOnce(&Library, &mut HouseholdTx),
{
    // The drain writes the document first and its vectors after that, where this holds it.
    let mut gate = library.begin().await;
    sqlx::query("LOCK TABLE core.search_embeddings IN SHARE MODE")
        .execute(gate.conn())
        .await
        .unwrap();
    let writer = async {
        library.until_blocked(1).await;
        let mut tx = library.begin().await;
        change(library, &mut tx).await;
        tx.commit().await.unwrap();
    };
    let open = async {
        // The change waits for the drain, which waits for the gate.
        library.until_blocked(2).await;
        gate.commit().await.unwrap();
    };
    let (outcome, (), ()) = tokio::join!(library.drain(), writer, open);
    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(library.drain().await, JobOutcome::Done);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_document_being_written_is_removed_too() {
    let (library, _, [shelf, _]) = two_shelves().await;
    let book = document(BOOK, WORD, 1).audience(shelf.clone());
    library.save([book.clone()]).await;
    during_a_drain(&library, async |library, tx| {
        library.search.remove(tx, &book.id, 1).await.unwrap();
    })
    .await;
    assert_empty(&library).await;

    let book = document(BOOK, WORD, 1).audience(shelf.clone());
    library.save([book]).await;
    during_a_drain(&library, async |library, tx| {
        library.search.remove_audience(tx, &shelf).await.unwrap();
    })
    .await;
    assert_empty(&library).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_document_waiting_with_the_old_audience_does_not_return() {
    let (library, [anna, bert], [hers, his]) = two_shelves().await;
    let shared = document(BOOK, WORD, 1).audience(his.clone());
    let private = moved(&shared, 2, &hers);
    library.save([shared.clone()]).await;
    during_a_drain(&library, async |library, tx| {
        library.search.index(tx, private).await.unwrap();
    })
    .await;
    assert_eq!(library.found(&bert, WORD).await, NOTHING);
    assert_eq!(
        library.found(&anna, WORD).await,
        std::slice::from_ref(&shared.id)
    );

    // An older entry that arrives after the move changes nothing.
    library.put([shared]).await;
    assert_eq!(library.found(&bert, WORD).await, NOTHING);
    assert_eq!(library.found(&anna, WORD).await.len(), 1);
}

#[tokio::test]
async fn a_new_audience_hides_the_old_document_at_once() {
    let (library, [anna, bert], [hers, his]) = two_shelves().await;
    let book = document(BOOK, WORD, 1).audience(his.clone());
    library.put([book.clone()]).await;
    assert_eq!(library.found(&bert, WORD).await.len(), 1);

    library.save([moved(&book, 2, &hers)]).await;
    for who in [&anna, &bert] {
        assert_eq!(library.found(who, WORD).await, NOTHING);
    }
    assert_eq!(library.rows().await["vectors"], 0);
    assert_eq!(library.drain().await, JobOutcome::Done);
    assert_eq!(
        library.found(&anna, WORD).await,
        std::slice::from_ref(&book.id)
    );
    assert_eq!(library.found(&bert, WORD).await, NOTHING);

    // Another change of the same item leaves it findable until the queue has run.
    library.save([moved(&book, 3, &hers)]).await;
    assert_eq!(library.found(&anna, WORD).await.len(), 1);
}

#[tokio::test]
async fn a_removed_collection_leaves_nothing_waiting() {
    let (library, [anna, bert], [hers, his]) = two_shelves().await;
    let kept = document(BOOK, WORD, 9).audience(his);
    let books = [1, 2].map(|age| document(BOOK, WORD, age).audience(hers.clone()));
    library.put([kept.clone(), books[0].clone()]).await;
    library.save([books[1].clone()]).await;

    library.remove_collection(&hers).await;

    assert_eq!(library.found(&anna, WORD).await, NOTHING);
    let rows = library.rows().await;
    assert_eq!(
        (rows["documents"], rows["vectors"], rows["waiting"]),
        (1, 1, 0)
    );
    assert_eq!(library.found(&bert, WORD).await, [kept.id]);
}

#[tokio::test]
async fn a_reindex_does_not_bring_back_a_removed_collection() {
    let (library, [anna, _], [shelf, _]) = two_shelves().await;
    let book = document(BOOK, WORD, 1).audience(shelf.clone());
    library.put([book.clone()]).await;
    library.remove_collection(&shelf).await;

    let mut tx = library.begin().await;
    library.search.submit(&mut tx, book, true).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(library.drain().await, JobOutcome::Done);
    assert_empty(&library).await;
    assert_eq!(library.found(&anna, WORD).await, NOTHING);
}

#[tokio::test]
async fn a_restored_collection_is_indexed_again() {
    let (library, [anna, bert], [shelf, _]) = two_shelves().await;
    let book = document(BOOK, WORD, 1).audience(shelf.clone());
    library.put([book.clone()]).await;
    library.remove_collection(&shelf).await;

    let mut tx = library.begin().await;
    library
        .search
        .restore_audience(&mut tx, &shelf)
        .await
        .unwrap();
    library.search.index(&mut tx, book.clone()).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(library.drain().await, JobOutcome::Done);

    assert_eq!(library.found(&anna, WORD).await, [book.id]);
    assert_eq!(library.found(&bert, WORD).await, NOTHING);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_item_saved_while_its_collection_goes_is_not_indexed() {
    let (library, _, [shelf, _]) = two_shelves().await;
    let mut removing = library.begin().await;
    library
        .search
        .remove_audience(&mut removing, &shelf)
        .await
        .unwrap();
    let late = document(BOOK, WORD, 1).audience(shelf.clone());
    let commit = async {
        library.until_blocked(1).await;
        removing.commit().await.unwrap();
    };
    tokio::join!(library.save([late]), commit);
    assert_eq!(library.drain().await, JobOutcome::Done);
    assert_empty(&library).await;
}

#[tokio::test]
async fn no_vector_outlives_its_document() {
    let (library, [anna, _], [shelf, _]) = two_shelves().await;
    let books = [1, 2, 3].map(|age| document(BOOK, WORD, age).audience(shelf.clone()));
    library.put(books.clone()).await;
    assert_eq!(library.rows().await["vectors"], 3);

    // Written again without a vector.
    let mut plain = moved(&books[0], 2, &shelf);
    plain.embeddings.clear();
    library.put([plain]).await;
    assert_eq!(library.rows().await["vectors"], 2);
    let mut by_meaning = query("anything", Some(SearchMode::Semantic), &[]);
    by_meaning.facets.clear();
    assert_eq!(library.page(&anna, &by_meaning).await.items.len(), 2);

    let mut tx = library.begin().await;
    library
        .search
        .remove(&mut tx, &books[1].id, 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(library.rows().await["vectors"], 1);

    library.remove_collection(&shelf).await;
    assert_eq!(library.rows().await["vectors"], 0);
}
