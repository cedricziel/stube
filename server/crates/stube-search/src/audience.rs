//! Who finds the documents of a source with an audience (search-everywhere D1 and D2). Such
//! an object has no access rule of its own: its collection decides. The condition here is in
//! every statement of a query, so what a caller may not see is out before anything is ranked,
//! counted or cut to a page.

use std::collections::BTreeMap;

use stube_sdk::authz::{Authz, AuthzError};
use stube_sdk::{GlobalId, HouseholdId, HouseholdTx, Principal, Problem};
use uuid::Uuid;

/// The most collections of one type a caller may view and still search them.
const MAX_COLLECTIONS: usize = 1_000;

/// The condition on `core.search_documents d` that every query statement carries. `$ids` is
/// the pre-authorized object set or `NULL`, `$sources` and `$visible` are the fields of
/// [`Audiences`]. A document of a source with an audience that names no collection matches
/// neither arm, so a mistake shows it to nobody.
macro_rules! visible_to_caller {
    ($ids:literal, $sources:literal, $visible:literal) => {
        concat!(
            "((d.audience_id IS NULL AND d.kind <> ALL(",
            $sources,
            "::text[]) AND (",
            $ids,
            "::uuid[] IS NULL OR d.object_id = ANY(",
            $ids,
            "::uuid[]))) OR (cardinality(",
            $visible,
            "::text[]) > 0 AND d.kind || ' ' || d.audience_kind || ' ' || d.audience_id = ANY(",
            $visible,
            "::text[])))"
        )
    };
}
pub(crate) use visible_to_caller;

/// The collections whose documents one caller finds, as the statements bind them. The default
/// finds no document that has an audience.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Audiences {
    /// Every `<module>/<type>` whose source has an audience, also those the caller may not
    /// read at all.
    pub(crate) sources: Vec<String>,
    /// `<source type> <collection type> <collection id>` for each collection the caller may
    /// view.
    pub(crate) visible: Vec<String>,
}

impl Audiences {
    /// Asks the engine for the collections of each source in `declared` (its collection types
    /// by source type) that `permissions` lets the caller read and `types` asks for.
    ///
    /// A source is left out whole when the engine fails for one of its collection types, or
    /// answers "all" or more than [`MAX_COLLECTIONS`]: the answer then shows less, never more.
    ///
    /// # Errors
    ///
    /// The savepoint around a listing could not be set or undone: the transaction is unusable.
    pub(crate) async fn of(
        tx: &mut HouseholdTx,
        authz: &dyn Authz,
        principal: &Principal,
        permissions: &BTreeMap<String, String>,
        declared: &BTreeMap<String, Vec<String>>,
        types: &[String],
    ) -> Result<Self, Problem> {
        let mut audiences = Self {
            sources: declared.keys().cloned().collect(),
            visible: Vec::new(),
        };
        for (source, collections) in declared {
            let Some(permission) = permissions.get(source) else {
                continue;
            };
            if !types.is_empty() && !types.contains(source) {
                continue;
            }
            savepoint(tx, "SAVEPOINT stube_search_audience").await?;
            match visible_in(tx, authz, principal, permission, source, collections).await {
                Ok(visible) => {
                    savepoint(tx, "RELEASE SAVEPOINT stube_search_audience").await?;
                    audiences.visible.extend(visible);
                }
                Err(reason) => {
                    savepoint(tx, "ROLLBACK TO SAVEPOINT stube_search_audience").await?;
                    tracing::warn!(%source, reason, "search leaves a source out");
                }
            }
        }
        Ok(audiences)
    }

    /// Whether a statement constrained to `visible` can return nothing.
    pub(crate) fn finds_nothing(&self, visible: Option<&[Uuid]>) -> bool {
        self.visible.is_empty() && visible.is_some_and(<[_]>::is_empty)
    }
}

async fn savepoint(tx: &mut HouseholdTx, statement: &'static str) -> Result<(), Problem> {
    sqlx::query(statement)
        .execute(tx.conn())
        .await
        .map(|_| ())
        .map_err(|error| Problem::internal(&error))
}

/// The keys of the collections of `source`, or why they cannot be used. The reason carries no
/// identifier: it goes to the log.
async fn visible_in(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permission: &str,
    source: &str,
    collections: &[String],
) -> Result<Vec<String>, &'static str> {
    let mut visible = Vec::new();
    for collection in collections {
        let mut found = 0;
        let mut cursor = None;
        loop {
            let page = authz
                .list_objects(
                    tx,
                    principal,
                    permission,
                    collection,
                    cursor.as_deref(),
                    500,
                )
                .await
                .map_err(|error| match error {
                    AuthzError::Undeclared { .. } => "its collection type is not declared",
                    _ => "the collections could not be listed",
                })?;
            if page.all_objects {
                return Err("the caller may view every collection");
            }
            found += page.items.len();
            if found > MAX_COLLECTIONS {
                return Err("the caller may view too many collections");
            }
            visible.extend(
                page.items
                    .iter()
                    .map(|id| format!("{source} {collection} {id}")),
            );
            let Some(next) = page.next_cursor else {
                break;
            };
            cursor = Some(next);
        }
    }
    Ok(visible)
}

/// The name of the lock on a collection: shared while a transaction submits a document in it,
/// exclusive while one removes or restores it. So no document can slip in between the removal
/// and its commit.
pub(crate) fn lock(household: HouseholdId, collection: &GlobalId) -> String {
    format!("core.search-audience:{household}:{collection}")
}

/// Takes the lock on `collection`, after the shared lock on the household's queue, as a
/// submission does.
async fn hold(tx: &mut HouseholdTx, collection: &GlobalId) -> Result<(), sqlx::Error> {
    let household = tx.household();
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0)), \
                pg_advisory_xact_lock(hashtextextended($2, 0))",
    )
    .bind(format!("core.search-index:{household}"))
    .bind(lock(household, collection))
    .execute(tx.conn())
    .await
    .map(|_| ())
}

/// Deletes the documents of `collection`, their vectors and their waiting entries in the
/// caller's transaction, and leaves one tombstone that keeps later ones out.
///
/// The waiting entries go first: deleting one that a drain has claimed waits for that drain,
/// and the statement after it sees the document that the drain wrote.
pub(crate) async fn remove(tx: &mut HouseholdTx, collection: &GlobalId) -> Result<(), sqlx::Error> {
    hold(tx, collection).await?;
    let kind = format!("{}/{}", collection.module(), collection.type_name());
    // Revision -1 removes no document of the collection itself, should it have one.
    sqlx::query(
        "INSERT INTO core.search_tombstones (household_id, object_id, revision, kind, collection) \
         VALUES ($1, $2, -1, $3, true) \
         ON CONFLICT (household_id, object_id) DO UPDATE SET collection = true",
    )
    .bind(tx.household())
    .bind(collection.uuid())
    .bind(&kind)
    .execute(tx.conn())
    .await?;
    for statement in [
        "DELETE FROM core.search_pending \
         WHERE household_id = $1 AND audience_id = $2 AND audience_kind = $3",
        "DELETE FROM core.search_documents \
         WHERE household_id = $1 AND audience_id = $2 AND audience_kind = $3",
    ] {
        sqlx::query(statement)
            .bind(tx.household())
            .bind(collection.uuid())
            .bind(&kind)
            .execute(tx.conn())
            .await?;
    }
    Ok(())
}

/// Lets documents of `collection` in again.
pub(crate) async fn restore(
    tx: &mut HouseholdTx,
    collection: &GlobalId,
) -> Result<(), sqlx::Error> {
    hold(tx, collection).await?;
    sqlx::query(
        "UPDATE core.search_tombstones SET collection = false \
         WHERE household_id = $1 AND object_id = $2",
    )
    .bind(tx.household())
    .bind(collection.uuid())
    .execute(tx.conn())
    .await
    .map(|_| ())
}

/// Whether `collection` was removed and not restored.
pub(crate) async fn is_removed(
    tx: &mut HouseholdTx,
    collection: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.search_tombstones \
                        WHERE household_id = $1 AND object_id = $2 AND collection)",
    )
    .bind(tx.household())
    .bind(collection)
    .fetch_one(tx.conn())
    .await
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use stube_sdk::authz::ListedObjects;
    use uuid::Uuid;

    use super::{Audiences, MAX_COLLECTIONS};
    use crate::testing::Grants;

    #[tokio::test]
    async fn an_engine_error_shows_less_and_not_more() {
        let (_db, mut tx, principal) = crate::authz::tests::transaction().await;
        let one = |source: &str| (source.to_owned(), "view".to_owned());
        let permissions = BTreeMap::from([one("books/book"), one("notes/page")]);
        let declared = BTreeMap::from([
            (
                "books/book".to_owned(),
                vec!["books/shelf".to_owned(), "books/box".to_owned()],
            ),
            ("notes/page".to_owned(), vec!["notes/pad".to_owned()]),
            ("tasks/task".to_owned(), vec!["tasks/list".to_owned()]),
        ]);
        let page = |count: usize, next: Option<&str>| {
            let ids = (0..count).map(|_| Uuid::now_v7()).collect();
            ListedObjects::page(ids, next.map(str::to_owned))
        };
        let pad = page(1, None);
        let key = format!("notes/page notes/pad {}", pad.items[0]);
        let half = MAX_COLLECTIONS / 2;

        // The second type of the first source fails, answers "all", or is too long: that
        // source is out whole, and the next one is not touched by it.
        for answers in [
            None,
            Some(vec![ListedObjects::all()]),
            Some(vec![
                page(half, Some("a")),
                page(half, Some("b")),
                page(1, None),
            ]),
        ] {
            let authz = Grants::default();
            let shelf = page(2, None);
            if answers.is_none() {
                authz.fail_listing("books/box");
            }
            let answers = answers.unwrap_or_default();
            authz.listings([shelf].into_iter().chain(answers).chain([pad.clone()]));
            let audiences =
                Audiences::of(&mut tx, &authz, &principal, &permissions, &declared, &[])
                    .await
                    .unwrap();
            assert_eq!(audiences.visible, [key.as_str()]);
            assert_eq!(
                audiences.sources,
                ["books/book", "notes/page", "tasks/task"]
            );
        }

        // Exactly the most is fine, and the transaction still works after the failure.
        let authz = Grants::default();
        authz.listings([page(half, Some("a")), page(half, None), page(1, None)]);
        let only = ["books/book".to_owned()];
        let audiences = Audiences::of(&mut tx, &authz, &principal, &permissions, &declared, &only)
            .await
            .unwrap();
        assert_eq!(audiences.visible.len(), MAX_COLLECTIONS + 1);
        sqlx::query("SELECT 1").execute(tx.conn()).await.unwrap();
    }

    /// Files that never read documents for a caller: they write the index, count its rows or
    /// check what a run has to do.
    const NOT_A_QUERY: [&str; 7] = [
        "audience.rs",
        "index.rs",
        "purge.rs",
        "refold.rs",
        "reindex.rs",
        "versions.rs",
        "lib.rs",
    ];

    /// The part of a source file before its tests, without comments.
    fn code(text: &str) -> String {
        let code = text
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap_or_default();
        code.lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn every_statement_on_documents_names_the_audience() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut statements = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            // A module's folder may hold its tests only, or a statement there would escape.
            if path.is_dir() {
                for inner in std::fs::read_dir(&path).unwrap() {
                    assert_eq!(inner.unwrap().file_name(), "tests", "{}", path.display());
                }
                continue;
            }
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            let code = code(&std::fs::read_to_string(&path).unwrap());
            let reads = code.matches("FROM core.search_documents").count()
                + code.matches("JOIN core.search_documents").count();
            if reads == 0 || NOT_A_QUERY.contains(&name.as_str()) {
                continue;
            }
            // Each statement carries the condition after it names the table and before the
            // next one does.
            for (index, statement) in code.split("core.search_documents d").skip(1).enumerate() {
                assert!(
                    statement.contains("visible_to_caller!("),
                    "{name}: statement {index} on documents names no audience"
                );
                statements += 1;
            }
            assert_eq!(
                code.matches("core.search_documents d").count(),
                reads,
                "{name}: a statement does not call the table `d`"
            );
            assert_eq!(
                code.matches("visible_to_caller!(").count(),
                reads,
                "{name}: statements and conditions differ"
            );
        }
        // Words, near titles, browse, snippets, facets and meaning.
        assert_eq!(statements, 6);
        // The service builds no statement on documents for a query itself: what it reads there
        // is the revision that the queue compares.
        let service = code(&std::fs::read_to_string(format!("{dir}/index.rs")).unwrap());
        assert_eq!(service.matches("FROM core.search_documents").count(), 5);
    }
}
