//! Search REST route behavior (search-and-activity task 10.1).

#![expect(
    clippy::unwrap_used,
    reason = "integration assertions unwrap only after asserting endpoint status"
)]

#[path = "parity/mod.rs"]
mod fixture;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

mod http {
    mod tests {
        use super::super::fixture::{
            Fixture, ReindexGate, SearchNotes, SearchNotesWithGate, SearchSharedNotes,
            SearchSharedSummaryNotes, SearchSummaryNotes, SearchWrongTypeNotes, UNAVAILABLE_NOTE,
        };
        use serde_json::{Value, json};
        use std::sync::Arc;
        use stube_sdk::db::sqlx;
        use stube_sdk::time::OffsetDateTime;
        use stube_sdk::{GlobalId, time};

        fn user(f: &Fixture) -> String {
            f.token("user", "core:read demo:read demo:write", "/api", f.home)
        }

        fn activity_time(seconds_ago: i64) -> OffsetDateTime {
            OffsetDateTime::now_utc() - time::Duration::seconds(seconds_ago)
        }

        fn activity_object(item: &Value) -> GlobalId {
            item["id"].as_str().unwrap().parse().unwrap()
        }

        /// The refold job reindexes a household that holds rows of an older index version, and
        /// that sweep deletes rows no module lists; a seeded note must not look old to it.
        #[tokio::test(flavor = "multi_thread")]
        async fn a_seeded_note_is_in_the_current_index_version() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            f.seed_search_note("Invoice", "household invoice text")
                .await;
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "search.test"),
            )
            .await
            .unwrap();

            let old: i64 =
                sqlx::query_scalar("SELECT count(*) FROM core.search_documents WHERE fold < $1")
                    .bind(stube_search::INDEX_FOLD)
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();

            assert_eq!(old, 0);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn search_returns_visible_items() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            f.seed_search_note("Invoice", "household invoice text")
                .await;
            let token = f.token("user", "core:read notes:read", "/api", f.home);

            let response = f.rest(&token, "GET", "/api/v1/search?query=invoice", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.body["items"].as_array().unwrap().len(), 1);
            assert_eq!(response.body["items"][0]["title"], "Search note");
            assert!(
                response.body["items"][0]["snippet"]
                    .as_str()
                    .unwrap()
                    .contains("invoice")
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn text_file_is_found_by_content() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            assert_eq!(spaces.status, 200, "{}", spaces.text);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            create_markdown(&f, &token, root, "recipes.md", "Grandma's lasagne recipe");

            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
            let indexed = loop {
                let mut tx = f.db().instance_tx().await.unwrap();
                let indexed = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM core.search_documents d \
                     WHERE d.household_id = $1 AND d.kind = 'files/file' \
                       AND d.title = 'recipes.md')",
                )
                .bind(f.home)
                .fetch_one(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
                if indexed || tokio::time::Instant::now() >= deadline {
                    break indexed;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            };
            assert!(
                indexed,
                "the uploaded text file was never submitted to core search"
            );
            let response = f.rest(&token, "GET", "/api/v1/search?query=lasagne", None);
            assert_eq!(response.status, 200, "{}", response.text);
            assert!(
                response.body["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| item["title"] == "recipes.md")),
                "content search did not return the uploaded file: {}",
                response.text
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_share_and_its_revocation_reach_the_outbox() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            assert_eq!(spaces.status, 200, "{}", spaces.text);
            let root = spaces.body["items"][0]["root"].as_str().unwrap().to_owned();
            let share = serde_json::json!({
                "object": root,
                "subject": format!("stube:core:household:{}", f.home.uuid()),
                "audience": "members",
                "role": "viewer",
            });

            let made = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/shares",
                Some(share),
                "share-outbox",
            );
            assert_eq!(made.status, 201, "{}", made.text);
            let id = made.body["id"].as_str().unwrap().to_owned();
            let revoked = f.rest_with_idempotency(
                &token,
                "DELETE",
                &format!("/api/v1/shares/{id}"),
                None,
                "revoke-outbox",
            );
            assert_eq!(revoked.status, 204, "{}", revoked.text);

            let mut tx = f.db().instance_tx().await.unwrap();
            let events: Vec<(String, String, Value)> = sqlx::query_as(
                "SELECT type, subject, envelope->'data' FROM core.events \
                 WHERE type LIKE 'dev.stube.core.share.%' ORDER BY type",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let types: Vec<&str> = events.iter().map(|event| event.0.as_str()).collect();
            assert_eq!(
                types,
                [
                    "dev.stube.core.share.created",
                    "dev.stube.core.share.deleted"
                ]
            );
            assert!(events.iter().all(|event| event.1 == id), "{events:?}");
            assert_eq!(events[0].2["object"], root.as_str());
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn invisible_file_never_appears_in_search() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let id = create_markdown(&f, &token, root, "private.md", "secret phrase");
            wait_for_document(&f, "files/file", id, true, "created").await;

            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "DELETE FROM core.authz_tuples WHERE household_id = $1 AND object_id = $2 \
                 AND object_type = 'files/file' AND relation = 'parent'",
            )
            .bind(f.home)
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let response = f.rest(&token, "GET", "/api/v1/search?query=secret", None);
            assert_eq!(response.status, 200, "{}", response.text);
            assert!(
                !response.body["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"] == format!("stube:files:file:{id}")),
                "an invisible file appeared in search: {}",
                response.text
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn trashed_subtree_leaves_search() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let folder = f.rest(
                &token,
                "POST",
                "/api/files/v1/folders",
                Some(json!({"parent": root, "name": "secret folder"})),
            );
            assert_eq!(folder.status, 201, "{}", folder.text);
            let folder_id = folder.body["id"].as_str().unwrap();
            let folder_uuid = folder_id.rsplit(':').next().unwrap();
            let id = create_markdown(&f, &token, folder_id, "inside.md", "buried phrase");
            wait_for_document(&f, "files/file", id, true, "created").await;

            let trashed = f.rest(
                &token,
                "DELETE",
                &format!("/api/files/v1/nodes/{folder_uuid}"),
                None,
            );
            assert_eq!(trashed.status, 204, "{}", trashed.text);
            wait_for_document(&f, "files/file", id, false, "trashed").await;
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn hosts_in_one_process_index_their_own_files() {
            let first = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let second = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (first_token, first_root) = files_session(&first);
            let (second_token, second_root) = files_session(&second);

            let alpha = create_markdown(
                &first,
                &first_token,
                &first_root,
                "alpha.md",
                "alpine zebra",
            );
            let beta = create_markdown(
                &second,
                &second_token,
                &second_root,
                "beta.md",
                "boreal walrus",
            );
            wait_for_document(&first, "files/file", alpha, true, "created").await;
            wait_for_document(&second, "files/file", beta, true, "created").await;
            wait_for_hit(&first, &first_token, "zebra", "alpha.md").await;
            wait_for_hit(&second, &second_token, "walrus", "beta.md").await;

            // The host that started first goes away; the other keeps indexing.
            first.stop().await;
            let gamma = create_markdown(
                &second,
                &second_token,
                &second_root,
                "gamma.md",
                "gentle ibex",
            );
            wait_for_document(&second, "files/file", gamma, true, "created").await;
            wait_for_hit(&second, &second_token, "ibex", "gamma.md").await;
            second.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn text_file_with_a_nul_character_is_found_by_name_and_content() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);

            // A UTF-16 text file read as UTF-8 carries a NUL after every letter.
            let german = create_markdown(
                &f,
                &token,
                &root,
                "Entwurf Mietvertrag.txt",
                "K\0a\0u\0t\0i\0o\0n\0",
            );
            let english = create_markdown(
                &f,
                &token,
                &root,
                "Contract Rent.txt",
                "d\0e\0p\0o\0s\0i\0t\0",
            );
            wait_for_document(&f, "files/file", german, true, "created").await;
            wait_for_document(&f, "files/file", english, true, "created").await;

            for (word, id) in [
                ("entwurf", german),
                ("kaution", german),
                ("contract", english),
                ("deposit", english),
            ] {
                let files = f.rest(
                    &token,
                    "GET",
                    &format!("/api/files/v1/search?q={word}"),
                    None,
                );
                assert_eq!(files.status, 200, "{word}: {}", files.text);
                assert_eq!(
                    files.body["items"][0]["id"],
                    format!("stube:files:file:{id}"),
                    "Files search for {word}: {}",
                    files.text
                );
                let global = f.rest(&token, "GET", &format!("/api/v1/search?query={word}"), None);
                assert_eq!(global.status, 200, "{word}: {}", global.text);
                assert_eq!(
                    global.body["items"][0]["id"],
                    format!("stube:files:file:{id}"),
                    "global search for {word}: {}",
                    global.text
                );
            }
            // A query with a NUL is a query, not a server error.
            let nul_query = f.rest(&token, "GET", "/api/v1/search?query=entwurf%00", None);
            assert_eq!(nul_query.status, 200, "{}", nul_query.text);
            assert_eq!(nul_query.body["items"].as_array().map(Vec::len), Some(1));
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_household_with_nothing_old_gets_no_automatic_reindex() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let id = create_markdown(&f, &token, &root, "Notiz.txt", "Hinweis");
            wait_for_document(&f, "files/file", id, true, "created").await;
            promote_admin(&f, f.home).await;
            let manager = f.token("user", "core:write core:admin", "/api", f.home);

            // The refold job comes due while the household is new, as at a five-minute mark.
            let job = enqueue_refold(&f).await;
            wait_for_job_succeeded(&f, job).await;

            assert_eq!(search_run_count(&f, f.home).await, 0);
            let started = f.rest(&manager, "POST", "/api/v1/search/reindex", Some(json!({})));
            assert_eq!(started.status, 202, "{}", started.text);
            assert_eq!(search_run_count(&f, f.home).await, 1);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn files_that_never_got_indexed_come_back_without_a_manual_reindex() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let id = create_markdown(
                &f,
                &token,
                &root,
                "Entwurf Mietvertrag.txt",
                "K\0a\0u\0t\0i\0o\0n\0",
            );
            wait_for_document(&f, "files/file", id, true, "created").await;
            // What an instance upgraded from before the NUL fix holds: the file, and no
            // search document, because its submission failed ten times.
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query("DELETE FROM core.search_documents WHERE object_id = $1")
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(hit_ids(&f, &token, "kaution"), Vec::<String>::new());
            // And a document indexed the old way (`fold = 1`), which is what makes the
            // refold job reindex the household.
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "search.test"),
            )
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 SELECT $1, gen_random_uuid(), 'files/file', 1, 'Notiz.txt', 'Hinweis', \
                        'simple', '{}', now(), now(), generation, \
                        to_tsvector('simple', 'Notiz.txt Hinweis') \
                 FROM core.search_settings WHERE household_id = core.current_household()",
            )
            .bind(f.home)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            enqueue_refold(&f).await;

            wait_for_document(&f, "files/file", id, true, "reindexed after the upgrade").await;
            let expected = vec![format!("stube:files:file:{id}")];
            assert_eq!(hit_ids(&f, &token, "kaution"), expected);
            assert_eq!(hit_ids(&f, &token, "entwurf"), expected);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        /// The recurring refold job coming due, as it does within five minutes of an
        /// upgrade: one is enqueued beside the household's last index job.
        async fn enqueue_refold(f: &Fixture) -> uuid::Uuid {
            let job = uuid::Uuid::now_v7();
            let mut tx = f.db().instance_tx().await.unwrap();
            let queue: String = sqlx::query_scalar(
                "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, \
                                        priority, vstart, state, max_attempts) \
                 SELECT $2, household_id, 'default', 'core.search-refold', module, '{}', \
                        priority, vstart, 'pending', max_attempts \
                 FROM core.jobs WHERE household_id = $1 AND kind = 'core.search-index' \
                 ORDER BY created_at DESC LIMIT 1 \
                 RETURNING queue",
            )
            .bind(f.home)
            .bind(job)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            sqlx::query("SELECT pg_notify('core_jobs', $1)")
                .bind(queue)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            job
        }

        /// Enqueues the job that starts the reindexes of source versions that rose, as the
        /// scheduler would.
        #[cfg(feature = "files")]
        async fn enqueue_versions_job(f: &Fixture) -> uuid::Uuid {
            let job = uuid::Uuid::now_v7();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
                 VALUES ($2, $1, 'default', 'core.search-versions', 'core', '{}', 'pending')",
            )
            .bind(f.home)
            .bind(job)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query("SELECT pg_notify('core_jobs', 'default')")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            job
        }

        #[cfg(feature = "files")]
        async fn wait_for_job_succeeded(f: &Fixture, job: uuid::Uuid) {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let mut tx = f.db().instance_tx().await.unwrap();
                let state: String =
                    sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = $1")
                        .bind(job)
                        .fetch_one(tx.conn())
                        .await
                        .unwrap();
                tx.commit().await.unwrap();
                if state == "succeeded" {
                    return;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "the refold job is still {state}"
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }

        #[cfg(feature = "files")]
        /// The ids of the hits of `query` in Files search and in global search, in the
        /// order each returns them; the two must agree.
        fn hit_ids(f: &Fixture, token: &str, query: &str) -> Vec<String> {
            let encoded: String = query
                .bytes()
                .map(|byte| {
                    if byte.is_ascii_alphanumeric() {
                        char::from(byte).to_string()
                    } else {
                        format!("%{byte:02X}")
                    }
                })
                .collect();
            let ids = |path: String| -> Vec<String> {
                let response = f.rest(token, "GET", &path, None);
                assert_eq!(response.status, 200, "{path}: {}", response.text);
                response.body["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| item["id"].as_str().unwrap().to_owned())
                    .collect()
            };
            let files = ids(format!("/api/files/v1/search?q={encoded}"));
            let global = ids(format!("/api/v1/search?query={encoded}"));
            assert_eq!(
                files, global,
                "Files and global search differ for {query:?}"
            );
            files
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_german_family_finds_names_by_any_spelling() {
            // No search language is set: the household matches German and English together.
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let create = |name: &str| {
                let id = create_markdown(&f, &token, &root, name, "");
                (name.to_owned(), format!("stube:files:file:{id}"), id)
            };
            let bill = create("Müller Rechnung.pdf");
            let greetings = create("Grüße aus Italien.txt");
            let recipe = create("Rezept Käse.md");
            let houses = create("Haeuser.jpg");
            let tax = create("Steuern 2026.pdf");
            let plan = create("House plan.txt");
            for (name, _, id) in [&bill, &greetings, &recipe, &houses, &tax, &plan] {
                wait_for_document(&f, "files/file", *id, true, name).await;
            }
            let id = |entry: &(String, String, uuid::Uuid)| entry.1.clone();

            for (query, expected) in [
                ("Rechnungen", &bill),
                ("Mueller", &bill),
                ("muller", &bill),
                ("gruesse", &greetings),
                ("grusse", &greetings),
                ("Kaese", &recipe),
                ("Käse", &recipe),
                ("Häuser", &houses),
                ("Haeuser", &houses),
                ("Steuer", &tax),
                ("houses", &plan),
                // Typed so far.
                ("Mue", &bill),
                ("Haeu", &houses),
            ] {
                assert!(
                    hit_ids(&f, &token, query).contains(&id(expected)),
                    "search for {query:?} should find {}",
                    expected.0
                );
            }
            f.stop().await;
        }

        /// Waits until no Files index job of the household is waiting or running.
        #[cfg(feature = "files")]
        async fn wait_until_files_index_is_idle(f: &Fixture) {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
            loop {
                let mut tx = f.db().instance_tx().await.unwrap();
                let open: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM core.jobs WHERE household_id = $1 \
                       AND kind = 'files.search-index' AND state IN ('pending', 'running')",
                )
                .bind(f.home)
                .fetch_one(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
                if open == 0 {
                    return;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "Files index jobs stayed open"
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }

        /// A search document for `id`, as a version of Files from before helper files were
        /// skipped left it.
        #[cfg(feature = "files")]
        async fn index_helper_document(f: &Fixture, id: uuid::Uuid, title: &str) {
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "search.test"),
            )
            .await
            .unwrap();
            // The removal Files queued when it skipped the file left a tombstone; an
            // older server never wrote it.
            sqlx::query("DELETE FROM core.search_tombstones WHERE object_id = $1")
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv, fold) \
                 VALUES ($1, $2, 'files/file', 1, $4, '', 'simple', '{}', now(), now(), 1, \
                         core.search_tsv3('simple', $4, ''), $3)",
            )
            .bind(f.home)
            .bind(id)
            .bind(stube_search::INDEX_FOLD)
            .bind(title)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        #[cfg(feature = "files")]
        fn rename_node(f: &Fixture, token: &str, id: uuid::Uuid, name: &str) {
            let node = f.rest(token, "GET", &format!("/api/files/v1/nodes/{id}"), None);
            assert_eq!(node.status, 200, "{}", node.text);
            let etag = node.headers["etag"].clone();
            let renamed = f.rest_with_headers(
                token,
                "PATCH",
                &format!("/api/files/v1/nodes/{id}"),
                &[("If-Match", etag)],
                Some(&json!({ "name": name }).to_string()),
            );
            assert_eq!(renamed.status, 200, "{}", renamed.text);
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn mac_helper_files_are_not_search_results() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let contract = create_markdown(&f, &token, &root, "Mietvertrag.txt", "");
            let companion = create_markdown(&f, &token, &root, "._Mietvertrag.txt", "");
            let finder = create_markdown(&f, &token, &root, ".DS_Store", "");
            let dotfile = create_markdown(&f, &token, &root, ".gitignore.txt", "");
            let draft = create_markdown(&f, &token, &root, "._Entwurf.txt", "");
            let note = create_markdown(&f, &token, &root, "Notiz.txt", "");
            for (name, id) in [
                ("Mietvertrag", contract),
                (".gitignore", dotfile),
                ("Notiz", note),
            ] {
                wait_for_document(&f, "files/file", id, true, name).await;
            }
            wait_until_files_index_is_idle(&f).await;
            let id = |id: uuid::Uuid| format!("stube:files:file:{id}");

            // The companion and the Finder file are no results, the real file is, once.
            assert_eq!(hit_ids(&f, &token, "Mietvertrag"), [id(contract)]);
            assert_eq!(hit_ids(&f, &token, "DS_Store"), Vec::<String>::new());
            for helper in [companion, finder, draft] {
                assert!(!document_exists(&f, "files/file", helper).await);
            }
            // Another dotfile stays searchable.
            assert_eq!(hit_ids(&f, &token, "gitignore"), [id(dotfile)]);

            // A helper renamed to a name of its own is found, a file renamed to a helper
            // name is not.
            rename_node(&f, &token, draft, "Entwurf.txt");
            wait_for_document(&f, "files/file", draft, true, "renamed to a normal name").await;
            assert_eq!(hit_ids(&f, &token, "Entwurf"), [id(draft)]);
            rename_node(&f, &token, note, "._Notiz.txt");
            wait_for_document(&f, "files/file", note, false, "renamed to a helper name").await;
            assert_eq!(hit_ids(&f, &token, "Notiz"), Vec::<String>::new());
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_reindex_drops_indexed_helper_files() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let contract = create_markdown(&f, &token, &root, "Mietvertrag.txt", "");
            let companion = create_markdown(&f, &token, &root, "._Mietvertrag.txt", "");
            wait_for_document(&f, "files/file", contract, true, "created").await;
            wait_until_files_index_is_idle(&f).await;
            index_helper_document(&f, companion, "._Mietvertrag.txt").await;
            promote_admin(&f, f.home).await;
            let manager = f.token("user", "core:write core:admin", "/api", f.home);

            let started = f.rest(&manager, "POST", "/api/v1/search/reindex", Some(json!({})));
            assert_eq!(started.status, 202, "{}", started.text);
            wait_for_document(&f, "files/file", companion, false, "reindexed").await;

            assert!(document_exists(&f, "files/file", contract).await);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn indexed_helper_files_go_when_files_raises_its_version_without_anyone_acting() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let contract = create_markdown(&f, &token, &root, "Mietvertrag.txt", "");
            let companion = create_markdown(&f, &token, &root, "._Mietvertrag.txt", "");
            wait_for_document(&f, "files/file", contract, true, "created").await;
            wait_until_files_index_is_idle(&f).await;
            // The household as it was before the upgrade: the companion indexed, and no
            // version recorded for Files.
            index_helper_document(&f, companion, "._Mietvertrag.txt").await;
            let mut core = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "search.test"),
            )
            .await
            .unwrap();
            sqlx::query("DELETE FROM core.search_source_versions WHERE kind LIKE 'files/%'")
                .execute(core.conn())
                .await
                .unwrap();
            core.commit().await.unwrap();
            assert!(document_exists(&f, "files/file", companion).await);

            // The job comes due; nobody starts a reindex.
            let job = enqueue_versions_job(&f).await;
            wait_for_job_succeeded(&f, job).await;
            wait_for_document(&f, "files/file", companion, false, "version raised").await;
            assert!(document_exists(&f, "files/file", contract).await);
            assert_eq!(
                hit_ids(&f, &token, "Mietvertrag"),
                [format!("stube:files:file:{contract}")]
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn near_titles_come_after_word_hits() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let create = |name: &str| {
                let id = create_markdown(&f, &token, &root, name, "");
                (name.to_owned(), format!("stube:files:file:{id}"), id)
            };
            let word = create("Vertrag.pdf");
            let compound = create("Mietvertrag.pdf");
            let other = create("Urlaub.jpg");
            for (name, _, id) in [&word, &compound, &other] {
                wait_for_document(&f, "files/file", *id, true, name).await;
            }

            // The word first, then the compound; the unrelated name never.
            assert_eq!(
                hit_ids(&f, &token, "vertrag"),
                [word.1.clone(), compound.1.clone()]
            );
            // A slipped key reaches the title; the same through the quotes does not.
            assert_eq!(
                hit_ids(&f, &token, "Mietvertag"),
                std::slice::from_ref(&compound.1)
            );
            assert_eq!(hit_ids(&f, &token, "\"Mietvertag\""), Vec::<String>::new());
            // The facet counts cover what is shown.
            let response = f.rest(
                &token,
                "GET",
                "/api/v1/search?query=vertrag&facets=kind",
                None,
            );
            assert_eq!(response.status, 200, "{}", response.text);
            let counted: u64 = response.body["facets"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|facet| facet["key"] == "kind")
                .flat_map(|facet| facet["values"].as_array().unwrap())
                .map(|value| value["count"].as_u64().unwrap())
                .sum();
            assert_eq!(counted, 2, "{}", response.text);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_similar_title_is_left_out_when_a_title_contains_the_query() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let contract = create_markdown(&f, &token, &root, "Mietvertrag.pdf", "");
            let talk = create_markdown(&f, &token, &root, "Vortrag.pdf", "");
            for (name, id) in [("Mietvertrag", contract), ("Vortrag", talk)] {
                wait_for_document(&f, "files/file", id, true, name).await;
            }

            // No word hit, one title that contains the query: that title alone, not the
            // one that is merely similar.
            assert_eq!(
                hit_ids(&f, &token, "vertrag"),
                [format!("stube:files:file:{contract}")]
            );
            // Nothing contains the slip, so the similar title is looked for.
            assert_eq!(
                hit_ids(&f, &token, "Mietvertag"),
                [format!("stube:files:file:{contract}")]
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_year_does_not_make_a_short_word_a_misspelling() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let photo = create_markdown(&f, &token, &root, "Marienplatz 2026.jpg", "");
            let bill = create_markdown(&f, &token, &root, "Rechnung 2026.pdf", "");
            for (name, id) in [("Marienplatz 2026", photo), ("Rechnung 2026", bill)] {
                wait_for_document(&f, "files/file", id, true, name).await;
            }

            // `März 2026` shares only the start of a word with one title and the year with
            // the other: neither is a guess worth showing.
            assert_eq!(hit_ids(&f, &token, "März 2026"), Vec::<String>::new());
            assert_eq!(
                hit_ids(&f, &token, "Rechnug 2026"),
                [format!("stube:files:file:{bill}")]
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn enough_word_hits_add_nothing() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let mut words = Vec::new();
            for number in 1..=5 {
                let name = format!("Vertrag {number}.pdf");
                let id = create_markdown(&f, &token, &root, &name, "");
                wait_for_document(&f, "files/file", id, true, &name).await;
                words.push(format!("stube:files:file:{id}"));
            }
            let compound = create_markdown(&f, &token, &root, "Mietvertrag.pdf", "");
            wait_for_document(&f, "files/file", compound, true, "Mietvertrag.pdf").await;

            let mut found = hit_ids(&f, &token, "vertrag");

            found.sort();
            words.sort();
            assert_eq!(found, words);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_near_title_the_caller_may_not_see_is_not_found() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let visible = f.seed_search_note("Mietvertrag Wohnung", "").await;
            // Indexed, but nobody holds a `viewer` tuple on it.
            let hidden = uuid::Uuid::now_v7();
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "search.test"),
            )
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv, fold) \
                 VALUES ($1, $2, 'notes/note', 1, 'Mietvertrag Geheim', '', 'simple', '{}', \
                         now(), now(), 1, core.search_tsv3('simple', 'Mietvertrag Geheim', ''), $3)",
            )
            .bind(f.home)
            .bind(hidden)
            .bind(stube_search::INDEX_FOLD)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let token = f.token("user", "core:read notes:read", "/api", f.home);

            let response = f.rest(&token, "GET", "/api/v1/search?query=Mietvertag", None);

            assert_eq!(response.status, 200, "{}", response.text);
            let ids: Vec<&str> = response.body["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(ids, [visible.to_string()]);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn words_of_a_file_name_are_found_across_separators() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let create = |name: &str| {
                let id = create_markdown(&f, &token, &root, name, "");
                (name.to_owned(), format!("stube:files:file:{id}"), id)
            };
            let contract = create("Mietvertrag.txt");
            let notes = create("Grüße & Notiz.txt");
            let bill = create("Stromrechnung.pdf.txt");
            let bill_pdf = create("Stromrechnung.pdf");
            let tax = create("steuer_2026-final.txt");
            let renamed = create("renamed.bin");
            // Newer than `contract`, so only the name can put `contract` first.
            let copy = create("Mietvertrag.txt.bak");
            for (name, _, id) in [&contract, &notes, &bill, &bill_pdf, &tax, &renamed, &copy] {
                wait_for_document(&f, "files/file", *id, true, name).await;
            }
            let id = |entry: &(String, String, uuid::Uuid)| entry.1.clone();
            let sorted = |mut ids: Vec<String>| {
                ids.sort();
                ids
            };

            // A word of the name, without the extension and across `.`, `_`, `-`, `&`.
            for (query, expected) in [
                ("Mietvertrag", vec![id(&contract), id(&copy)]),
                ("Notiz", vec![id(&notes)]),
                ("Stromrechnung", vec![id(&bill), id(&bill_pdf)]),
                ("steuer", vec![id(&tax)]),
                ("2026", vec![id(&tax)]),
                ("final", vec![id(&tax)]),
                ("renamed", vec![id(&renamed)]),
                ("steuer-2026", vec![id(&tax)]),
            ] {
                assert_eq!(
                    sorted(hit_ids(&f, &token, query)),
                    sorted(expected),
                    "search for {query:?}"
                );
            }
            // The full name keeps working and ranks first.
            assert_eq!(
                hit_ids(&f, &token, "Mietvertrag.txt"),
                [id(&contract), id(&copy)]
            );
            assert_eq!(
                hit_ids(&f, &token, "Stromrechnung.pdf"),
                [id(&bill_pdf), id(&bill)]
            );
            assert_eq!(hit_ids(&f, &token, "steuer_2026-final.txt"), [id(&tax)]);
            // Quoted text and `-word` exclusion treat separators like the index does.
            for (query, expected) in [
                ("\"steuer 2026\"", vec![id(&tax)]),
                ("\"steuer_2026\"", vec![id(&tax)]),
                ("\"2026 steuer\"", vec![]),
                ("steuer -final", vec![]),
                ("steuer -nothing", vec![id(&tax)]),
                ("Stromrechnung -pdf.txt", vec![id(&bill_pdf)]),
                ("Stromrechnung -txt", vec![id(&bill_pdf)]),
            ] {
                assert_eq!(
                    sorted(hit_ids(&f, &token, query)),
                    sorted(expected),
                    "search for {query:?}"
                );
            }
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn the_beginning_of_the_last_word_finds_a_file() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let folder = create_folder(&f, &token, &root, "Wohnung");
            let contract = create_markdown(&f, &token, &folder, "Mietvertrag.txt", "");
            let bill = create_markdown(&f, &token, &folder, "Stromrechnung.txt", "");
            let outside = create_markdown(&f, &token, &root, "Mietspiegel.txt", "");
            for (name, id) in [
                ("Mietvertrag", contract),
                ("Stromrechnung", bill),
                ("Mietspiegel", outside),
            ] {
                wait_for_document(&f, "files/file", id, true, name).await;
            }
            let id = |id: uuid::Uuid| format!("stube:files:file:{id}");
            let sorted = |mut ids: Vec<String>| {
                ids.sort();
                ids
            };

            // Typing a name: from three characters on the last word is a prefix.
            for (query, expected) in [
                ("mietver", vec![id(contract)]),
                ("Miet", vec![id(contract), id(outside)]),
                ("mie", vec![id(contract), id(outside)]),
                ("txt mietver", vec![id(contract)]),
                ("mi", vec![]),
                // A finished word is no prefix: with no word hit at all, the title that
                // contains it comes, and the one that only starts alike does not. Query syntax,
                // a quoted word and an excluded word are neither prefixes nor near titles.
                ("mietver ", vec![id(contract)]),
                ("\"mietver\"", vec![]),
                ("txt -miet", vec![id(contract), id(bill), id(outside)]),
                // Whatever is typed is a query, never an error.
                ("miet:*", vec![]),
                ("miet & | ! \\ ' \"", vec![]),
            ] {
                assert_eq!(
                    sorted(hit_ids(&f, &token, query)),
                    sorted(expected),
                    "search for {query:?}"
                );
            }

            // Below a folder, Files search gives the same answer as the whole household.
            let response = f.rest(
                &token,
                "GET",
                &format!("/api/files/v1/search?q=mietver&folder={folder}"),
                None,
            );
            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.body["items"].as_array().unwrap().len(), 1);
            assert_eq!(response.body["items"][0]["id"], id(contract));

            // The facet counts agree with the results.
            let response = f.rest(&token, "GET", "/api/v1/search?query=miet&facets=kind", None);
            assert_eq!(response.status, 200, "{}", response.text);
            let hits = response.body["items"].as_array().unwrap().len() as u64;
            let counted: u64 = response.body["facets"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|facet| facet["key"] == "kind")
                .flat_map(|facet| facet["values"].as_array().unwrap())
                .map(|value| value["count"].as_u64().unwrap())
                .sum();
            assert_eq!((hits, counted), (2, 2), "{}", response.text);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn empty_text_file_is_searchable_by_title() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);

            let id = create_markdown(&f, &token, &root, "quokka notes.md", "");

            wait_for_document(&f, "files/file", id, true, "created").await;
            wait_for_hit(&f, &token, "quokka", "quokka notes.md").await;
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn nested_folders_leave_and_return_with_their_ancestor() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let tree = create_nested_tree(&f, &token, &root);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true, "created").await;
            }

            trash(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, false, "trashed").await;
            }

            restore(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true, "restored").await;
            }
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn individually_trashed_descendant_stays_out_after_ancestor_restore() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let tree = create_nested_tree(&f, &token, &root);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true, "created").await;
            }
            trash(&f, &token, tree.c);
            wait_for_document(&f, "files/folder", tree.c, false, "trashed").await;
            wait_for_document(&f, "files/file", tree.c_file, false, "trashed").await;

            trash(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, false, "trashed").await;
            }
            restore(&f, &token, tree.a);

            for (kind, id) in [
                ("files/folder", tree.a),
                ("files/folder", tree.b),
                ("files/file", tree.a_file),
                ("files/file", tree.b_file),
            ] {
                wait_for_document(&f, kind, id, true, "restored").await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(750)).await;
            assert!(!document_exists(&f, "files/folder", tree.c).await);
            assert!(!document_exists(&f, "files/file", tree.c_file).await);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn index_job_waits_for_a_folder_version_bump_in_flight() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let tree = create_nested_tree(&f, &token, &root);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true, "created").await;
            }
            trash(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, false, "trashed").await;
            }
            // The restore without its events: `c` is live again, but only the bump below
            // will queue it for search.
            let mut step = files_tx(&f).await;
            sqlx::query(
                "UPDATE m_files.nodes SET trashed_at = NULL, trashed_by = NULL, \
                        trash_parent_id = NULL, trash_name = NULL \
                 WHERE household_id = core.current_household() AND id = $1",
            )
            .bind(tree.a)
            .execute(step.conn())
            .await
            .unwrap();
            step.commit().await.unwrap();

            // What `subtree::step` does to `c`: bump its version and, in the same open
            // transaction, find the node's index job already pending (a no-op enqueue).
            let mut step = files_tx(&f).await;
            let bumped: i64 = sqlx::query_scalar(
                "UPDATE m_files.nodes SET version = version + 1 \
                 WHERE household_id = core.current_household() AND id = $1 RETURNING version",
            )
            .bind(tree.c)
            .fetch_one(step.conn())
            .await
            .unwrap();
            let job = queue_index_job(&f, tree.c).await;
            wait_until_index_job_read_or_blocked(&f, job).await;
            step.commit().await.unwrap();

            wait_for_document(&f, "files/folder", tree.c, true, "restored").await;
            // A Files document spans 1,024 revisions per node version (the words of a PDF or a
            // scan change at the same version); a folder has none, so it sits at the first.
            assert_eq!(document_revision(&f, tree.c).await, Some(bumped * 1024));
            f.stop().await;
        }

        #[cfg(feature = "files")]
        /// A transaction of the Files module in the fixture's household.
        async fn files_tx(f: &Fixture) -> stube_sdk::scope::HouseholdTx {
            use stube_sdk::scope::{TxScope, TxSource};
            stube_db::ModuleTxSource::new(f.db().clone(), "files")
                .unwrap()
                .begin(&TxScope::for_job(f.home, "files.test"))
                .await
                .unwrap()
        }

        #[cfg(feature = "files")]
        /// Makes the job that indexed node `id` last pending again, as a dedup'd enqueue
        /// leaves it, and wakes the claim loop.
        async fn queue_index_job(f: &Fixture, id: uuid::Uuid) -> uuid::Uuid {
            let mut tx = f.db().instance_tx().await.unwrap();
            let (job, queue): (uuid::Uuid, String) = sqlx::query_as(
                "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, \
                                        priority, vstart, state, max_attempts, dedup_key) \
                 SELECT $3, household_id, queue, kind, module, payload, priority, vstart, \
                        'pending', max_attempts, dedup_key \
                 FROM core.jobs \
                 WHERE household_id = $1 AND kind = 'files.index' AND dedup_key = $2 \
                 ORDER BY created_at DESC LIMIT 1 \
                 RETURNING id, queue",
            )
            .bind(f.home)
            .bind(format!("node:{id}"))
            .bind(uuid::Uuid::now_v7())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            sqlx::query("SELECT pg_notify('core_jobs', $1)")
                .bind(queue)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            job
        }

        #[cfg(feature = "files")]
        /// Waits until the job has either run to the end (it read the node without waiting)
        /// or sits on a lock of the node table (it waits for the open transaction).
        async fn wait_until_index_job_read_or_blocked(f: &Fixture, job: uuid::Uuid) {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let mut tx = f.db().instance_tx().await.unwrap();
                let (state, blocked): (String, bool) = sqlx::query_as(
                    "SELECT (SELECT state::text FROM core.jobs WHERE id = $1), \
                            EXISTS (SELECT 1 FROM pg_stat_activity \
                                    WHERE datname = current_database() \
                                      AND wait_event_type = 'Lock' \
                                      AND query LIKE '%m_files.nodes%')",
                )
                .bind(job)
                .fetch_one(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
                if state == "succeeded" || (state == "running" && blocked) {
                    return;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "index job {job} stayed {state}"
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }

        #[cfg(feature = "files")]
        async fn document_revision(f: &Fixture, id: uuid::Uuid) -> Option<i64> {
            let mut tx = f.db().instance_tx().await.unwrap();
            let revision = sqlx::query_scalar(
                "SELECT revision FROM core.search_documents \
                 WHERE household_id = $1 AND object_id = $2",
            )
            .bind(f.home)
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            revision
        }

        #[cfg(feature = "files")]
        /// Folders `a` > `b` > `c`, each holding one markdown file.
        struct Tree {
            a: uuid::Uuid,
            b: uuid::Uuid,
            c: uuid::Uuid,
            a_file: uuid::Uuid,
            b_file: uuid::Uuid,
            c_file: uuid::Uuid,
        }

        #[cfg(feature = "files")]
        impl Tree {
            fn all(&self) -> [(&'static str, uuid::Uuid); 6] {
                [
                    ("files/folder", self.a),
                    ("files/folder", self.b),
                    ("files/folder", self.c),
                    ("files/file", self.a_file),
                    ("files/file", self.b_file),
                    ("files/file", self.c_file),
                ]
            }
        }

        #[cfg(feature = "files")]
        fn create_nested_tree(f: &Fixture, token: &str, root: &str) -> Tree {
            let a_global = create_folder(f, token, root, "a");
            let b_global = create_folder(f, token, &a_global, "b");
            let c_global = create_folder(f, token, &b_global, "c");
            Tree {
                a: local_id(&a_global),
                b: local_id(&b_global),
                c: local_id(&c_global),
                a_file: create_markdown(f, token, &a_global, "one.md", "first"),
                b_file: create_markdown(f, token, &b_global, "two.md", "second"),
                c_file: create_markdown(f, token, &c_global, "three.md", "third"),
            }
        }

        #[cfg(feature = "files")]
        fn trash(f: &Fixture, token: &str, id: uuid::Uuid) {
            let response = f.rest(token, "DELETE", &format!("/api/files/v1/nodes/{id}"), None);
            assert_eq!(response.status, 204, "{}", response.text);
        }

        #[cfg(feature = "files")]
        fn restore(f: &Fixture, token: &str, id: uuid::Uuid) {
            let response = f.rest_with_idempotency(
                token,
                "POST",
                &format!("/api/files/v1/trash/{id}/restore"),
                Some(json!({})),
                &format!("restore-{id}"),
            );
            assert_eq!(response.status, 200, "{}", response.text);
        }

        #[cfg(feature = "files")]
        /// A token that reads and writes Files, and the root of the first space.
        fn files_session(f: &Fixture) -> (String, String) {
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            assert_eq!(spaces.status, 200, "{}", spaces.text);
            let root = spaces.body["items"][0]["root"].as_str().unwrap().to_owned();
            (token, root)
        }

        #[cfg(feature = "files")]
        async fn document_exists(f: &Fixture, kind: &str, id: uuid::Uuid) -> bool {
            let mut tx = f.db().instance_tx().await.unwrap();
            let exists = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM core.search_documents WHERE household_id = $1 \
                 AND kind = $2 AND object_id = $3)",
            )
            .bind(f.home)
            .bind(kind)
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            exists
        }

        #[cfg(feature = "files")]
        /// Waits for the document to appear or vanish; `phase` names the step of the test for
        /// the failure message, which also says where the update stalled.
        async fn wait_for_document(
            f: &Fixture,
            kind: &str,
            id: uuid::Uuid,
            present: bool,
            phase: &str,
        ) {
            // Long, because an open transaction of any other test on the server delays events (#1355).
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(40);
            while document_exists(f, kind, id).await != present {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "{kind} {id} never became {} ({phase}); {}",
                    if present { "indexed" } else { "unindexed" },
                    index_diagnostics(f, id).await
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }

        #[cfg(feature = "files")]
        /// Where the search update of node `id` stands: its `files.index` jobs, the event lane
        /// feeding them, the queued submission and the indexed revision. No payloads.
        async fn index_diagnostics(f: &Fixture, id: uuid::Uuid) -> String {
            let mut tx = f.db().instance_tx().await.unwrap();
            let jobs: Vec<(String, i32, Option<String>)> = sqlx::query_as(
                "SELECT state::text, attempt, error_code FROM core.jobs \
                 WHERE household_id = $1 AND kind = 'files.index' AND dedup_key = $2 \
                 ORDER BY created_at",
            )
            .bind(f.home)
            .bind(format!("node:{id}"))
            .fetch_all(tx.conn())
            .await
            .unwrap();
            let lanes: Vec<(i64, i64, i32, f64, Option<String>)> = sqlx::query_as(
                "SELECT position, target, attempt, \
                        extract(epoch FROM next_attempt_at - now())::float8, error_code \
                 FROM core.event_lanes WHERE household_id = $1 AND subscriber = $2",
            )
            .bind(f.home)
            .bind("files.search-index")
            .fetch_all(tx.conn())
            .await
            .unwrap();
            let queued: Option<(String, i64, f64)> = sqlx::query_as(
                "SELECT op::text, revision, extract(epoch FROM now() - queued_at)::float8 \
                 FROM core.search_pending WHERE household_id = $1 AND object_id = $2",
            )
            .bind(f.home)
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            let indexed: Option<i64> = sqlx::query_scalar(
                "SELECT revision FROM core.search_documents \
                 WHERE household_id = $1 AND object_id = $2",
            )
            .bind(f.home)
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let jobs: Vec<String> = jobs
                .into_iter()
                .map(|(state, attempt, code)| format!("{state}/attempt {attempt}/{code:?}"))
                .collect();
            let lanes: Vec<String> = lanes
                .into_iter()
                .map(|(position, target, attempt, next, code)| {
                    format!(
                        "position {position} of {target}, attempt {attempt}, next in {next:.1}s, \
                         error {code:?}"
                    )
                })
                .collect();
            format!(
                "files.index jobs [{}]; files.search-index lane [{}]; queued {queued:?} \
                 (op, revision, age s); indexed revision {indexed:?}",
                jobs.join(", "),
                lanes.join(", ")
            )
        }

        #[cfg(feature = "files")]
        async fn wait_for_hit(f: &Fixture, token: &str, query: &str, title: &str) {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let response = f.rest(token, "GET", &format!("/api/v1/search?query={query}"), None);
                assert_eq!(response.status, 200, "{}", response.text);
                if response.body["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| item["title"] == title))
                {
                    return;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "search for {query:?} never returned {title:?}: {}",
                    response.text
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn search_below_folder_returns_only_descendants() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let inside = create_folder(&f, &token, root, "inside");
            let outside = create_folder(&f, &token, root, "outside");
            let inside_file = create_markdown(&f, &token, &inside, "inside.md", "tax form");
            create_markdown(&f, &token, &outside, "outside.md", "tax form");
            wait_for_document(&f, "files/file", inside_file, true, "created").await;

            let response = f.rest(
                &token,
                "GET",
                &format!("/api/files/v1/search?q=tax&folder={inside}"),
                None,
            );
            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.body["items"].as_array().unwrap().len(), 1);
            assert_eq!(
                response.body["items"][0]["id"],
                format!("stube:files:file:{inside_file}")
            );
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn search_below_invisible_folder_is_not_found() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let folder = create_folder(&f, &token, root, "private");
            let folder_id = folder.rsplit(':').next().unwrap();
            let visible_search = f.rest(&token, "GET", "/api/files/v1/search?q=secret", None);
            assert_eq!(visible_search.status, 200, "{}", visible_search.text);
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "DELETE FROM core.authz_tuples WHERE household_id = $1 AND object_type = 'files/folder' \
                 AND object_id = $2 AND relation = 'parent'",
            )
            .bind(f.home)
            .bind(uuid::Uuid::parse_str(folder_id).unwrap())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let response = f.rest(
                &token,
                "GET",
                &format!("/api/files/v1/search?q=secret&folder={folder}"),
                None,
            );
            assert_eq!(response.status, 404, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:not-found");
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn search_below_trashed_folder_is_not_found_while_its_view_tuple_survives() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let outer = create_folder(&f, &token, root, "outer");
            let inner = create_folder(&f, &token, &outer, "inner");
            let file = create_markdown(&f, &token, &inner, "kept.md", "archived tax form");
            wait_for_document(&f, "files/file", file, true, "created").await;
            let outer_uuid = outer.rsplit(':').next().unwrap();
            let inner_uuid = uuid::Uuid::parse_str(inner.rsplit(':').next().unwrap()).unwrap();

            let trashed = f.rest(
                &token,
                "DELETE",
                &format!("/api/files/v1/nodes/{outer_uuid}"),
                None,
            );
            assert_eq!(trashed.status, 204, "{}", trashed.text);

            let mut tx = f.db().instance_tx().await.unwrap();
            let surviving: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM core.authz_tuples WHERE household_id = $1 \
                 AND object_type = 'files/folder' AND object_id = $2 AND relation = 'parent'",
            )
            .bind(f.home)
            .bind(inner_uuid)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(
                surviving, 1,
                "trashing must leave the folder's tuples alone"
            );

            for folder in [&outer, &inner] {
                let response = f.rest(
                    &token,
                    "GET",
                    &format!("/api/files/v1/search?q=tax&folder={folder}"),
                    None,
                );
                assert_eq!(response.status, 404, "{folder}: {}", response.text);
                assert_eq!(response.problem(), "urn:stube:problem:not-found");
            }
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn search_never_reveals_invisible_ancestor_names_or_ids() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let trips = create_folder(&f, &token, root, "Trips");
            let shared = create_folder(&f, &token, &trips, "2026");
            let file = create_markdown(&f, &token, &shared, "receipt.md", "quarterly receipt");
            wait_for_document(&f, "files/file", file, true, "created").await;
            let trips_uuid = trips.rsplit(':').next().unwrap();
            let shared_uuid = uuid::Uuid::parse_str(shared.rsplit(':').next().unwrap()).unwrap();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "DELETE FROM core.authz_tuples WHERE household_id = $1 AND object_type = 'files/folder' \
                 AND object_id = $2 AND relation = 'owner'",
            )
            .bind(f.home)
            .bind(uuid::Uuid::parse_str(root.rsplit(':').next().unwrap()).unwrap())
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.authz_tuples \
                 (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
                 VALUES ($1, $2, 'files/folder', $3, 'viewer', 'core/account', $4, now())",
            )
            .bind(uuid::Uuid::now_v7())
            .bind(f.home)
            .bind(shared_uuid)
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let response = f.rest(&token, "GET", "/api/files/v1/search?q=quarterly", None);
            assert_eq!(response.status, 200, "{}", response.text);
            let body = response.body.to_string();
            assert!(body.contains(&format!("stube:files:file:{file}")), "{body}");
            assert!(!body.contains("Trips"), "{body}");
            assert!(!body.contains(trips_uuid), "{body}");
            f.stop().await;
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn a_hit_is_placed_from_the_folders_the_person_may_view_and_a_trashed_one_is_gone() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let trips = create_folder(&f, &token, &root, "Trips");
            let shared = create_folder(&f, &token, &trips, "2026");
            let kept = create_markdown(
                &f,
                &token,
                &shared,
                "Entwurf.md",
                "die Kaution beträgt zwei Monate",
            );
            let gone = create_markdown(&f, &token, &shared, "Kaution alt.md", "alter Entwurf");
            for (name, id) in [("kept", kept), ("gone", gone)] {
                wait_for_document(&f, "files/file", id, true, name).await;
            }
            let trashed = f.rest(
                &token,
                "DELETE",
                &format!("/api/files/v1/nodes/{gone}"),
                None,
            );
            assert_eq!(trashed.status, 204, "{}", trashed.text);

            // A hit found only by its text carries the text, with the marks around the words.
            let response = f.rest(&token, "GET", "/api/files/v1/search?q=Kaution", None);
            assert_eq!(response.status, 200, "{}", response.text);
            let items = response.body["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{}", response.text);
            assert_eq!(items[0]["title"], "Entwurf.md");
            assert!(
                items[0]["snippet"]
                    .as_str()
                    .unwrap()
                    .contains("<b>Kaution</b>"),
                "{}",
                response.text
            );
            // The trashed file is no hit, and its place is not found.
            let path = f.rest(
                &token,
                "GET",
                &format!("/api/files/v1/nodes/{gone}/path"),
                None,
            );
            assert_eq!(path.status, 404, "{}", path.text);

            // The owner sees the whole chain, down to the file itself.
            let path = f.rest(
                &token,
                "GET",
                &format!("/api/files/v1/nodes/{kept}/path"),
                None,
            );
            assert_eq!(path.status, 200, "{}", path.text);
            let names = |body: &Value| -> Vec<String> {
                body["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| item["name"].as_str().unwrap().to_owned())
                    .collect()
            };
            assert_eq!(names(&path.body), ["Home", "Trips", "2026", "Entwurf.md"]);

            // A person who may view only `2026` gets a chain that starts there.
            let trips_uuid = trips.rsplit(':').next().unwrap();
            let shared_uuid = uuid::Uuid::parse_str(shared.rsplit(':').next().unwrap()).unwrap();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "DELETE FROM core.authz_tuples WHERE household_id = $1 AND object_type = 'files/folder' \
                 AND object_id = $2 AND relation = 'owner'",
            )
            .bind(f.home)
            .bind(uuid::Uuid::parse_str(root.rsplit(':').next().unwrap()).unwrap())
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.authz_tuples \
                 (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
                 VALUES ($1, $2, 'files/folder', $3, 'viewer', 'core/account', $4, now())",
            )
            .bind(uuid::Uuid::now_v7())
            .bind(f.home)
            .bind(shared_uuid)
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let path = f.rest(
                &token,
                "GET",
                &format!("/api/files/v1/nodes/{kept}/path"),
                None,
            );
            assert_eq!(path.status, 200, "{}", path.text);
            assert_eq!(names(&path.body), ["2026", "Entwurf.md"]);
            assert!(!path.text.contains("Trips"), "{}", path.text);
            assert!(!path.text.contains(trips_uuid), "{}", path.text);
            f.stop().await;
        }

        #[cfg(feature = "files")]
        /// Seeds `hits` matching documents outside the `scope` folder and returns the
        /// `truncated` flag of a search scoped to it. Nothing matches inside the folder, so
        /// the flag reports only whether the scan budget was reached.
        async fn scoped_scan_truncated(hits: usize) -> bool {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let token = f.token(
                "user",
                "core:read core:write files:read files:write",
                "/api",
                f.home,
            );
            let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
            let root = spaces.body["items"][0]["root"].as_str().unwrap();
            let space_id =
                uuid::Uuid::parse_str(spaces.body["items"][0]["id"].as_str().unwrap()).unwrap();
            let folder = create_folder(&f, &token, root, "scope");
            let root_uuid = uuid::Uuid::parse_str(root.rsplit(':').next().unwrap()).unwrap();
            let folder_uuid = uuid::Uuid::parse_str(folder.rsplit(':').next().unwrap()).unwrap();
            let node_ids: Vec<_> = (0..hits).map(|_| uuid::Uuid::now_v7()).collect();
            let tuple_ids: Vec<_> = (0..node_ids.len()).map(|_| uuid::Uuid::now_v7()).collect();
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "search.test"),
            )
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO m_files.nodes \
                 (household_id, id, kind, space_id, parent_id, name, name_key, origin, size, version, content_version) \
                 SELECT $1, id, 'folder', $2, $3, 'outside-' || ord, 'outside-' || ord, 'managed', 0, 1, 1 \
                 FROM unnest($4::uuid[]) WITH ORDINALITY AS rows(id, ord)",
            )
            .bind(f.home)
            .bind(space_id)
            .bind(root_uuid)
            .bind(&node_ids)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.authz_tuples \
                 (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
                 SELECT tuple_id, $1, 'files/folder', object_id, 'viewer', 'core/account', $2, now() \
                 FROM unnest($3::uuid[], $4::uuid[]) AS rows(object_id, tuple_id)",
            )
            .bind(f.home)
            .bind(f.account)
            .bind(&node_ids)
            .bind(&tuple_ids)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, created_at, updated_at, generation, tsv, fold) \
                 SELECT $1, id, 'files/folder', 1, 'outside-' || ord, '', 'simple'::regconfig, now(), now(), 1, \
                        to_tsvector('simple', 'overflowtoken'), $3 \
                 FROM unnest($2::uuid[]) WITH ORDINALITY AS rows(id, ord)",
            )
            .bind(f.home)
            .bind(&node_ids)
            .bind(stube_search::INDEX_FOLD)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let response = f.rest(
                &token,
                "GET",
                &format!(
                    "/api/files/v1/search?q=overflowtoken&folder=stube:files:folder:{folder_uuid}"
                ),
                None,
            );
            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(
                response.body["items"].as_array().unwrap().len(),
                0,
                "{}",
                response.text
            );
            let truncated = response.body["truncated"].as_bool().unwrap();
            f.stop().await;
            truncated
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn bounded_scan_marks_page_truncated() {
            assert!(scoped_scan_truncated(250).await);
        }

        #[cfg(feature = "files")]
        #[tokio::test(flavor = "multi_thread")]
        async fn scan_below_the_budget_is_not_truncated() {
            assert!(!scoped_scan_truncated(199).await);
        }

        #[cfg(feature = "files")]
        /// Reaching the budget is reported even when the hits were exhausted: the core gives no
        /// way to tell exactly 200 matches from more, so `truncated` means "may be incomplete".
        #[tokio::test(flavor = "multi_thread")]
        async fn scan_at_the_budget_is_truncated() {
            assert!(scoped_scan_truncated(200).await);
            assert!(scoped_scan_truncated(201).await);
        }

        #[cfg(feature = "files")]
        /// The uuid part of a `module:kind:uuid` global id.
        fn local_id(global: &str) -> uuid::Uuid {
            uuid::Uuid::parse_str(global.rsplit(':').next().unwrap()).unwrap()
        }

        #[cfg(feature = "files")]
        fn create_folder(f: &Fixture, token: &str, parent: &str, name: &str) -> String {
            let folder = f.rest(
                token,
                "POST",
                "/api/files/v1/folders",
                Some(json!({"parent": parent, "name": name})),
            );
            assert_eq!(folder.status, 201, "{}", folder.text);
            folder.body["id"].as_str().unwrap().to_owned()
        }

        #[cfg(feature = "files")]
        fn create_markdown(
            f: &Fixture,
            token: &str,
            parent: &str,
            name: &str,
            content: &str,
        ) -> uuid::Uuid {
            let upload = f.rest_with_headers(
                token,
                "POST",
                "/api/v1/uploads",
                &[
                    ("Upload-Complete", "?1".to_owned()),
                    ("Upload-Length", content.len().to_string()),
                    ("Content-Type", "text/markdown".to_owned()),
                ],
                Some(content),
            );
            assert_eq!(upload.status, 201, "{}", upload.text);
            let file = f.rest_with_idempotency(
                token,
                "POST",
                "/api/files/v1/files",
                Some(json!({"parent": parent, "name": name, "blob": upload.body["blake3"]})),
                &format!("search-{}", uuid::Uuid::now_v7()),
            );
            assert_eq!(file.status, 201, "{}", file.text);
            uuid::Uuid::parse_str(
                file.body["id"]
                    .as_str()
                    .unwrap()
                    .rsplit(':')
                    .next()
                    .unwrap(),
            )
            .unwrap()
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn search_unauthenticated_is_401_problem() {
            let f = Fixture::new().await;

            let response = f.rest("invalid", "GET", "/api/v1/search", None);

            assert_eq!(response.status, 401, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:unauthenticated");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_unauthenticated_is_401_problem() {
            let f = Fixture::new().await;

            let response = f.rest("invalid", "GET", "/api/v1/activity", None);

            assert_eq!(response.status, 401, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:unauthenticated");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_feed_is_ordered_collection_page() {
            let f = Fixture::new().await;
            let item = super::super::fixture::create_item(&f, &user(&f), "Activity item");
            let object = activity_object(&item);
            f.seed_activity("Create", &object, activity_time(60)).await;
            f.seed_activity("Update", &object, activity_time(0)).await;

            let response = f.rest(&user(&f), "GET", "/api/v1/activity?limit=1", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(
                response.headers["content-type"],
                "application/activity+json"
            );
            assert_eq!(
                response.body["@context"][0],
                "https://www.w3.org/ns/activitystreams"
            );
            assert_eq!(response.body["type"], "OrderedCollectionPage");
            assert_eq!(
                response.body["partOf"],
                format!("http://{}/api/v1/activity", f.addr)
            );
            assert_eq!(response.body["orderedItems"].as_array().unwrap().len(), 1);
            assert_eq!(response.body["orderedItems"][0]["type"], "Update");
            assert!(response.body["next_cursor"].as_str().is_some());
            assert!(response.body["next"].as_str().unwrap().contains("cursor="));
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_hidden_scan_cursor_reaches_older_visible_activity_opaquely() {
            let f = Fixture::new().await;
            let item = super::super::fixture::create_item(&f, &user(&f), "Older visible activity");
            let object = activity_object(&item);
            f.seed_hidden_photo_activities(20_000).await;
            f.seed_activity("Create", &object, activity_time(50_000))
                .await;

            let first = f.rest(&user(&f), "GET", "/api/v1/activity?limit=1", None);

            assert_eq!(first.status, 200, "{}", first.text);
            assert_eq!(first.body["orderedItems"], json!([]));
            let cursor = first.body["next_cursor"].as_str().unwrap();
            assert!(!cursor.contains("00000000-0000-7000-8000-000000020000"));
            assert!(first.body["next"].as_str().unwrap().contains("cursor="));
            assert!(
                !first.body["next"]
                    .as_str()
                    .unwrap()
                    .contains("00000000-0000-7000-8000-000000020000")
            );

            let second = f.rest(
                &user(&f),
                "GET",
                &format!("/api/v1/activity?limit=1&cursor={cursor}"),
                None,
            );

            assert_eq!(second.status, 200, "{}", second.text);
            assert_eq!(second.body["orderedItems"].as_array().unwrap().len(), 1);
            assert_eq!(
                second.body["orderedItems"][0]["object"]["id"],
                object.to_string()
            );
            assert!(second.body["next"].is_null());
            assert!(second.body["next_cursor"].is_null());
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_withheld_burst_at_maximum_carry_follows_the_next_url() {
            let f = Fixture::new().await;
            let item = super::super::fixture::create_item(&f, &user(&f), "Burst object");
            let object = activity_object(&item);
            let newest = OffsetDateTime::now_utc() - time::Duration::hours(1);
            // 999 members, 19,001 hidden rows, then the member that fills the group.
            for index in 0..999_i64 {
                f.seed_activity("Create", &object, newest - time::Duration::seconds(index))
                    .await;
            }
            f.seed_dense_hidden_photo_activities(newest - time::Duration::seconds(998), 19_001)
                .await;
            f.seed_activity("Create", &object, newest - time::Duration::seconds(1_020))
                .await;

            let first = f.rest(&user(&f), "GET", "/api/v1/activity?limit=20", None);

            assert_eq!(first.status, 200, "{}", first.text);
            assert_eq!(first.body["orderedItems"], json!([]), "the burst waits");
            let next = first.body["next"].as_str().unwrap();
            let target = next.strip_prefix(&format!("http://{}", f.addr)).unwrap();
            assert!(
                target.len() < 32 * 1024,
                "a maximum carry keeps the request target under 32 KiB, got {}",
                target.len()
            );

            let second = f.rest(&user(&f), "GET", target, None);

            assert_eq!(second.status, 200, "{}", second.text);
            let items = second.body["orderedItems"].as_array().unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["object"]["totalItems"], 1_000);
            assert!(second.body["next"].is_null());
            f.stop().await;
        }

        /// A Delete burst whose origin the caller may view, over objects the resolver
        /// either describes (as if they still existed) or cannot read at all.
        async fn delete_burst(f: &Fixture, deleted: &[GlobalId]) -> GlobalId {
            let origin = f.seed_search_note("Folder", "visible origin").await;
            let now = OffsetDateTime::now_utc();
            for (index, object) in deleted.iter().enumerate() {
                f.seed_delete_activity_from(
                    object,
                    &origin,
                    now - time::Duration::seconds(i64::try_from(index).unwrap()),
                )
                .await;
            }
            origin
        }

        fn notes_user(f: &Fixture) -> String {
            f.token("user", "core:read notes:read", "/api", f.home)
        }

        fn note(uuid: uuid::Uuid) -> GlobalId {
            GlobalId::from_parts("notes", "note", uuid).unwrap()
        }

        fn assert_id_only_tombstones(items: &Value, expected: &[GlobalId]) {
            let items = items.as_array().unwrap();
            assert_eq!(items.len(), expected.len(), "{items:?}");
            for (item, id) in items.iter().zip(expected) {
                assert_eq!(item, &json!({"type": "Tombstone", "id": id.to_string()}));
            }
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_delete_burst_samples_are_id_only_tombstones() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let deleted = [note(uuid::Uuid::now_v7()), note(uuid::Uuid::now_v7())];
            let origin = delete_burst(&f, &deleted).await;

            let response = f.rest(&notes_user(&f), "GET", "/api/v1/activity", None);

            assert_eq!(response.status, 200, "{}", response.text);
            let entry = &response.body["orderedItems"][0];
            assert_eq!(entry["object"]["type"], "Collection");
            assert_eq!(entry["object"]["totalItems"], 2);
            assert_id_only_tombstones(
                &entry["object"]["items"],
                &[deleted[0].clone(), deleted[1].clone()],
            );
            assert_eq!(entry["origin"]["id"], origin.to_string());
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_delete_burst_ignores_an_unavailable_deleted_target() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let deleted = [note(uuid::Uuid::now_v7()), note(UNAVAILABLE_NOTE)];
            delete_burst(&f, &deleted).await;

            let response = f.rest(&notes_user(&f), "GET", "/api/v1/activity", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_id_only_tombstones(
                &response.body["orderedItems"][0]["object"]["items"],
                &[deleted[0].clone(), deleted[1].clone()],
            );
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_single_delete_ignores_an_unavailable_deleted_target() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let deleted = [note(UNAVAILABLE_NOTE)];
            delete_burst(&f, &deleted).await;

            let response = f.rest(&notes_user(&f), "GET", "/api/v1/activity", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(
                response.body["orderedItems"][0]["object"],
                json!({"type": "Tombstone", "id": deleted[0].to_string()})
            );
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_exhausted_hidden_scan_has_no_continuation() {
            let f = Fixture::new().await;
            f.seed_hidden_photo_activities(20_000).await;

            let response = f.rest(&user(&f), "GET", "/api/v1/activity?limit=1", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.body["orderedItems"], json!([]));
            assert!(response.body["next"].is_null());
            assert!(response.body["next_cursor"].is_null());
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn activity_cursor_of_other_user_is_invalid_cursor_problem() {
            let f = Fixture::new().await;
            let item = super::super::fixture::create_item(&f, &user(&f), "Activity item");
            let object = activity_object(&item);
            f.seed_activity("Create", &object, activity_time(60)).await;
            f.seed_activity("Update", &object, activity_time(0)).await;
            let response = f.rest(&user(&f), "GET", "/api/v1/activity?limit=1", None);
            assert_eq!(response.status, 200, "{}", response.text);
            let cursor = response.body["next_cursor"].as_str().unwrap();
            let other = f.other_member_token("core:read demo:read", "/api").await;

            let response = f.rest(
                &other,
                "GET",
                &format!("/api/v1/activity?limit=1&cursor={cursor}"),
                None,
            );

            assert_eq!(response.status, 400, "{}", response.text);
            assert_eq!(
                response.problem(),
                "urn:stube:problem:search:invalid-cursor"
            );
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn link_principal_settings_is_403_problem() {
            let f = Fixture::new().await;
            let link_uuid = uuid::Uuid::now_v7();
            let link_id = GlobalId::from_parts("core", "link", link_uuid).unwrap();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.share_links \
                   (id, household_id, object_type, object_id, relation, token_hash, \
                    expires_at, created_by) \
                 VALUES ($1, $2, 'notes/note', $3, 'viewer', $4, now() + interval '1 hour', $5)",
            )
            .bind(link_uuid)
            .bind(f.home)
            .bind(uuid::Uuid::now_v7())
            .bind(vec![1_u8; 32])
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let token = f.link_token(&link_id);
            let response = f.rest(&token, "GET", "/api/v1/search/settings", None);

            assert_eq!(response.status, 403, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:forbidden");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn put_settings_member_is_403_problem() {
            let f = Fixture::new().await;
            let token = f.token("user", "core:read core:write core:admin", "/api", f.home);

            let response = f.rest(
                &token,
                "PUT",
                "/api/v1/search/settings",
                Some(json!({"language": "english"})),
            );

            assert_eq!(response.status, 403, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:forbidden");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn put_settings_replays_same_idempotency_key() {
            let f = Fixture::new().await;
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query("UPDATE core.memberships SET role = 'admin' WHERE household_id = $1 AND account_id = $2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
            tx.commit().await.unwrap();
            let token = f.token("user", "core:read core:write core:admin", "/api", f.home);
            let body = json!({"language": "english"});

            let first = f.rest_with_idempotency(
                &token,
                "PUT",
                "/api/v1/search/settings",
                Some(body.clone()),
                "same-settings-write",
            );
            let generation_after_first = search_generation(&f).await;
            let second = f.rest_with_idempotency(
                &token,
                "PUT",
                "/api/v1/search/settings",
                Some(body),
                "same-settings-write",
            );

            assert_eq!(first.status, 200, "{}", first.text);
            assert_eq!(second.status, 200, "{}", second.text);
            assert_eq!(second.body, first.body);
            assert_eq!(search_generation(&f).await, generation_after_first);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn reindex_member_is_403_problem() {
            let f = Fixture::new().await;
            let token = f.token("user", "core:write core:admin", "/api", f.home);

            let response = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/search/reindex",
                Some(json!({})),
                "member-reindex-request",
            );

            assert_eq!(response.status, 403, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:forbidden");
            f.stop().await;
        }

        #[cfg(all(feature = "files", feature = "music"))]
        #[tokio::test(flavor = "multi_thread")]
        async fn invalid_music_sort_is_a_validation_problem() {
            let f = Fixture::with_modules(vec![
                Box::new(stube_files::Files::default()),
                Box::new(stube_music::Music::default()),
            ])
            .await;
            let token = f.token("user", "core:read music:read", "/api", f.home);

            for path in [
                "/api/music/v1/tracks?sort=loudness",
                "/api/music/v1/albums?sort=loudness",
            ] {
                let response = f.rest(&token, "GET", path, None);

                assert_eq!(response.status, 400, "{path}: {}", response.text);
                assert_eq!(response.headers["content-type"], "application/problem+json");
                assert_eq!(response.problem(), "urn:stube:problem:validation");
                assert_eq!(response.body["errors"][0]["pointer"], "/sort");
            }
            f.stop().await;
        }

        #[cfg(all(feature = "files", feature = "music"))]
        #[tokio::test(flavor = "multi_thread")]
        async fn rescan_by_member_is_forbidden() {
            let f = Fixture::with_modules_and_env(
                vec![
                    Box::new(stube_files::Files::default()),
                    Box::new(stube_music::Music::default()),
                ],
                &[("STUBE_JOBS__QUEUES__MEDIA__RUN_IN", "worker")],
            )
            .await;
            let token = f.token("user", "core:read music:write", "/api", f.home);
            let before = music_rescan_count(&f).await;

            let response = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(json!({})),
                "member-music-rescan",
            );

            let after = music_rescan_count(&f).await;
            assert_eq!(response.status, 403, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:forbidden");
            assert_eq!(after, before, "forbidden request must not enqueue a rescan");
            f.stop().await;
        }

        #[cfg(all(feature = "files", feature = "music"))]
        #[tokio::test(flavor = "multi_thread")]
        async fn rescan_retry_reauthorizes_after_manage_revocation() {
            let f = Fixture::with_modules_and_env(
                vec![
                    Box::new(stube_files::Files::default()),
                    Box::new(stube_music::Music::default()),
                ],
                &[("STUBE_JOBS__QUEUES__MEDIA__RUN_IN", "worker")],
            )
            .await;
            promote_admin(&f, f.home).await;
            let token = f.token("user", "core:read music:write", "/api", f.home);
            let body = json!({});

            let first = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(body.clone()),
                "same-music-rescan-request",
            );

            assert_eq!(first.status, 202, "{}", first.text);
            assert!(!first.idempotency_replayed());
            let first_job = first.body["job"].as_str().unwrap().to_owned();
            mark_music_rescan_succeeded(&f, &first_job).await;

            let second = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(body.clone()),
                "same-music-rescan-request",
            );

            assert_eq!(second.status, 202, "{}", second.text);
            assert_eq!(second.body["job"], first_job);
            assert_eq!(second.headers["idempotency-replayed"], "true");
            assert_eq!(music_rescan_count(&f).await, 1);

            let manager = stube_sdk::AccountId::new();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
                 VALUES ($1, 'person', $2, 'Manager', now())",
            )
            .bind(manager)
            .bind(format!("manager-{}", manager.uuid().simple()))
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
                 VALUES ($1, $2, 'owner', now())",
            )
            .bind(f.home)
            .bind(manager)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            stube_identity::accounts::Accounts::new(f.db().clone())
                .change_role(f.home, manager, f.account, stube_sdk::Role::Member)
                .await
                .unwrap();
            let mut tx = f.db().instance_tx().await.unwrap();
            let role: String = sqlx::query_scalar(
                "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
            )
            .bind(f.home)
            .bind(f.account)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(role, "member", "the membership change must be live");

            let denied_replay = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(body),
                "same-music-rescan-request",
            );

            assert_eq!(denied_replay.status, 403, "{}", denied_replay.text);
            assert_eq!(denied_replay.problem(), "urn:stube:problem:forbidden");
            assert!(!denied_replay.headers.contains_key("idempotency-replayed"));
            assert!(!denied_replay.text.contains(&first_job));
            assert_eq!(music_rescan_count(&f).await, 1);
            f.stop().await;
        }

        #[cfg(all(feature = "files", feature = "music"))]
        #[tokio::test(flavor = "multi_thread")]
        async fn rescan_rolls_back_enqueue_when_replay_storage_fails() {
            use sha2::{Digest, Sha256};

            let f = Fixture::with_modules_and_env(
                vec![
                    Box::new(stube_files::Files::default()),
                    Box::new(stube_music::Music::default()),
                ],
                &[("STUBE_JOBS__QUEUES__MEDIA__RUN_IN", "worker")],
            )
            .await;
            promote_admin(&f, f.home).await;
            let token = f.token("user", "core:read music:write", "/api", f.home);
            let key = "music-rescan-replay-write-failure";
            let mut key_hash = String::with_capacity(64);
            for byte in Sha256::digest(key.as_bytes()) {
                use std::fmt::Write as _;
                write!(&mut key_hash, "{byte:02x}").unwrap();
            }
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "CREATE FUNCTION core.fail_idempotency_completion() RETURNS trigger \
                 LANGUAGE plpgsql AS $$ BEGIN \
                   IF NEW.state = 'completed' AND NEW.key_hash = decode(TG_ARGV[0], 'hex') THEN \
                     RAISE EXCEPTION 'injected replay-record failure'; \
                   END IF; RETURN NEW; END; $$",
            )
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "CREATE TRIGGER fail_one_idempotency_completion BEFORE UPDATE \
                 ON core.idempotency_keys FOR EACH ROW EXECUTE FUNCTION \
                 core.fail_idempotency_completion('{key_hash}')"
            )))
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let first = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(json!({})),
                key,
            );

            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query("DROP TRIGGER fail_one_idempotency_completion ON core.idempotency_keys")
                .execute(tx.conn())
                .await
                .unwrap();
            sqlx::query("DROP FUNCTION core.fail_idempotency_completion()")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();

            assert_eq!(first.status, 500, "{}", first.text);
            assert_eq!(music_rescan_count(&f).await, 0);

            let retry = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(json!({})),
                key,
            );
            assert_eq!(retry.status, 202, "{}", retry.text);
            assert_eq!(music_rescan_count(&f).await, 1);
            let retry_job = retry.body["job"].as_str().unwrap().to_owned();
            mark_music_rescan_succeeded(&f, &retry_job).await;

            let replay = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(json!({})),
                key,
            );
            assert_eq!(replay.status, 202, "{}", replay.text);
            assert_eq!(replay.body, retry.body);
            assert_eq!(music_rescan_count(&f).await, 1);

            let unkeyed = f.rest(
                &token,
                "POST",
                "/api/music/v1/library/rescan",
                Some(json!({})),
            );
            assert_eq!(unkeyed.status, 202, "{}", unkeyed.text);
            assert_eq!(music_rescan_count(&f).await, 2);
            assert_ne!(unkeyed.body["job"], retry.body["job"]);
            f.stop().await;
        }

        #[cfg(all(feature = "files", feature = "music"))]
        async fn mark_music_rescan_succeeded(f: &Fixture, job: &str) {
            let job_id = job.parse::<GlobalId>().unwrap().uuid();
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "music.test"),
            )
            .await
            .unwrap();
            let moved = sqlx::query(
                "UPDATE core.jobs SET state = 'succeeded', finished_at = now() \
                 WHERE household_id = $1 AND id = $2 AND kind = 'music.rescan'",
            )
            .bind(f.home)
            .bind(job_id)
            .execute(tx.conn())
            .await
            .unwrap();
            assert_eq!(moved.rows_affected(), 1, "the job must leave pending");
            tx.commit().await.unwrap();
        }

        #[cfg(all(feature = "files", feature = "music"))]
        async fn music_rescan_count(f: &Fixture) -> i64 {
            let mut tx = stube_sdk::scope::TxSource::begin(
                &stube_db::ModuleTxSource::core(f.db().clone()),
                &stube_sdk::TxScope::for_job(f.home, "music.test"),
            )
            .await
            .unwrap();
            let count = sqlx::query_scalar(
                "SELECT count(*) FROM core.jobs \
                 WHERE household_id = $1 AND kind = 'music.rescan'",
            )
            .bind(f.home)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            count
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn reindex_replays_same_idempotency_key() {
            let f = Fixture::new().await;
            promote_admin(&f, f.home).await;
            let token = f.token("user", "core:write core:admin", "/api", f.home);

            let first = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/search/reindex",
                Some(json!({})),
                "same-reindex-request",
            );
            let second = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/search/reindex",
                Some(json!({})),
                "same-reindex-request",
            );

            assert_eq!(first.status, 202, "{}", first.text);
            assert_eq!(second.status, 202, "{}", second.text);
            assert_eq!(second.body["id"], first.body["id"]);
            assert_eq!(search_run_count(&f, f.home).await, 1);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn concurrent_reindex_is_reindex_in_progress_problem() {
            let (module, gate) = SearchNotesWithGate::new();
            let f = Fixture::with_modules(vec![Box::new(module)]).await;
            promote_admin(&f, f.home).await;
            let token = f.token("user", "core:write core:admin", "/api", f.home);
            let release = ReleaseReindexOnDrop(Arc::clone(&gate));
            let first = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/search/reindex",
                Some(json!({})),
                "first-reindex-request",
            );
            tokio::time::timeout(std::time::Duration::from_secs(5), gate.wait_until_running())
                .await
                .expect("first reindex should reach its blocked source");
            let second = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/search/reindex",
                Some(json!({})),
                "second-reindex-request",
            );
            drop(release);

            assert_eq!(first.status, 202, "{}", first.text);
            assert_eq!(second.status, 409, "{}", second.text);
            assert_eq!(
                second.problem(),
                "urn:stube:problem:search:reindex-in-progress"
            );
            f.stop().await;
        }

        struct ReleaseReindexOnDrop(Arc<ReindexGate>);

        impl Drop for ReleaseReindexOnDrop {
            fn drop(&mut self) {
                self.0.release();
            }
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn get_run_member_is_403_problem() {
            let f = Fixture::new().await;
            promote_admin(&f, f.home).await;
            let admin = f.token("user", "core:write core:admin", "/api", f.home);
            let started = f.rest_with_idempotency(
                &admin,
                "POST",
                "/api/v1/search/reindex",
                Some(json!({})),
                "get-run-member-request",
            );
            assert_eq!(started.status, 202, "{}", started.text);
            let id = started.body["id"].as_str().unwrap();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "UPDATE core.memberships SET role = 'member' \
                 WHERE household_id = $1 AND account_id = $2",
            )
            .bind(f.home)
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let member = f.token("user", "core:read core:admin", "/api", f.home);

            let response = f.rest(
                &member,
                "GET",
                &format!("/api/v1/search/reindex/{id}"),
                None,
            );

            assert_eq!(response.status, 403, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:forbidden");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn run_of_other_household_is_404_problem() {
            use stube_sdk::AccountId;
            use stube_sdk::scope::{TxScope, TxSource as _};

            let f = Fixture::new().await;
            promote_admin(&f, f.home).await;
            let foreign_id = uuid::Uuid::now_v7();
            let local_id = uuid::Uuid::now_v7();
            for (household, id) in [(f.home, local_id), (f.other, foreign_id)] {
                let mut tx = stube_db::ModuleTxSource::core(f.db().clone())
                    .begin(&TxScope::for_job(household, "test"))
                    .await
                    .unwrap();
                sqlx::query(
                    "INSERT INTO core.search_settings (household_id) VALUES ($1) \
                     ON CONFLICT (household_id) DO NOTHING",
                )
                .bind(household)
                .execute(tx.conn())
                .await
                .unwrap();
                sqlx::query(
                    "INSERT INTO core.search_reindex_runs \
                     (id, household_id, generation, state, requested_by) \
                     VALUES ($1, $2, 1, 'queued', $3)",
                )
                .bind(id)
                .bind(household)
                .bind(AccountId::new().uuid())
                .execute(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
            }
            let admin = f.token("user", "core:read core:admin", "/api", f.home);

            let local = f.rest(
                &admin,
                "GET",
                &format!("/api/v1/search/reindex/{local_id}"),
                None,
            );
            assert_eq!(local.status, 200, "{}", local.text);

            let response = f.rest(
                &admin,
                "GET",
                &format!("/api/v1/search/reindex/{foreign_id}"),
                None,
            );

            assert_eq!(response.status, 404, "{}", response.text);
            assert_eq!(response.problem(), "urn:stube:problem:not-found");
            f.stop().await;
        }

        async fn promote_admin(fixture: &Fixture, household: stube_sdk::HouseholdId) {
            let mut tx = fixture.db().instance_tx().await.unwrap();
            sqlx::query(
                "UPDATE core.memberships SET role = 'admin' \
                 WHERE household_id = $1 AND account_id = $2",
            )
            .bind(household)
            .bind(fixture.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn search_run_count(fixture: &Fixture, household: stube_sdk::HouseholdId) -> i64 {
            let mut tx = fixture.db().instance_tx().await.unwrap();
            let count = sqlx::query_scalar(
                "SELECT count(*) FROM core.search_reindex_runs WHERE household_id = $1",
            )
            .bind(household)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            count
        }

        async fn search_generation(fixture: &Fixture) -> i64 {
            let mut tx = fixture.db().instance_tx().await.unwrap();
            let generation = sqlx::query_scalar(
                "SELECT generation FROM core.search_settings WHERE household_id = $1",
            )
            .bind(fixture.home)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            generation
        }

        /// A fixture whose only searchable type has summaries and no resolver, with one
        /// note the caller may view.
        async fn summarized() -> (Fixture, GlobalId) {
            let f = Fixture::with_modules(vec![Box::new(SearchSummaryNotes)]).await;
            let id = f
                .seed_search_note("Invoice", "household invoice text")
                .await;
            (f, id)
        }

        fn note_token(f: &Fixture) -> String {
            f.token(
                "user",
                "core:read core:write notes:read notes:write",
                "/api",
                f.home,
            )
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn summaries_do_not_enable_objects_resolve() {
            let (f, id) = summarized().await;
            let ids = json!({"ids": [id.to_string()]});

            let search = f.rest(&note_token(&f), "GET", "/api/v1/search?query=invoice", None);
            let rest = f.rest(
                &note_token(&f),
                "POST",
                "/api/v1/objects/resolve",
                Some(ids.clone()),
            );
            let mcp_token = f.token("agent", "core:read notes:read", "/mcp", f.home);
            let mcp = f.mcp_call(&mcp_token, "core_resolve", &ids);

            assert_eq!(search.status, 200, "{}", search.text);
            assert_eq!(search.body["items"][0]["title"], "Summarized note");
            assert_eq!(rest.status, 200, "{}", rest.text);
            assert_eq!(rest.body["items"], json!([]));
            assert_eq!(rest.body["not_found"], json!([id.to_string()]));
            assert_eq!(mcp.structured()["items"], json!([]));
            assert_eq!(mcp.structured()["not_found"], json!([id.to_string()]));
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn summaries_do_not_enable_share_or_link_creation() {
            let (f, id) = summarized().await;
            let token = note_token(&f);
            let other = format!("stube:core:account:{}", uuid::Uuid::now_v7());

            let share = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/shares",
                Some(json!({"object": id.to_string(), "subject": other, "role": "viewer"})),
                "share",
            );
            let link = f.rest_with_idempotency(
                &token,
                "POST",
                "/api/v1/share-links",
                Some(json!({"object": id.to_string(), "role": "viewer"})),
                "link",
            );

            for response in [&share, &link] {
                assert_eq!(response.status, 404, "{}", response.text);
                assert_eq!(response.body["type"], "urn:stube:problem:not-found");
            }
            f.stop().await;
        }

        /// Promotes the fixture account to `admin`, seeds a live share link to `id` and returns
        /// a token that may list the household's links.
        async fn admin_token_with_link_to(f: &Fixture, id: &GlobalId) -> String {
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "UPDATE core.memberships SET role = 'admin' \
                  WHERE household_id = $1 AND account_id = $2",
            )
            .bind(f.home)
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.share_links \
                   (id, household_id, object_type, object_id, relation, token_hash, \
                    expires_at, created_by) \
                 VALUES ($1, $2, $3, $4, 'viewer', $5, now() + interval '1 day', $6)",
            )
            .bind(uuid::Uuid::now_v7())
            .bind(f.home)
            .bind(format!("{}/{}", id.module(), id.type_name()))
            .bind(id.uuid())
            .bind(uuid::Uuid::now_v7().as_bytes().to_vec())
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            f.token(
                "user",
                "core:read core:write core:admin notes:read notes:write",
                "/api",
                f.home,
            )
        }

        /// Control for the listings below: with a resolver the same share and link rows are
        /// listed, so their absence there is the resolver-only rule, not a row the listing
        /// would drop anyway (the type has a share role, so the share row is eligible).
        #[tokio::test(flavor = "multi_thread")]
        async fn share_and_link_listings_show_a_resolver_rendered_object() {
            let f = Fixture::with_modules(vec![Box::new(SearchSharedNotes)]).await;
            let id = f
                .seed_search_note("Invoice", "household invoice text")
                .await;
            let token = admin_token_with_link_to(&f, &id).await;

            let shares = f.rest(&token, "GET", "/api/v1/shares?subject=me", None);
            let links = f.rest(&token, "GET", "/api/v1/share-links", None);

            assert_eq!(shares.status, 200, "{}", shares.text);
            assert_eq!(shares.body["items"][0]["object"]["id"], id.to_string());
            assert_eq!(links.status, 200, "{}", links.text);
            assert_eq!(links.body["items"][0]["object"]["id"], id.to_string());
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn summaries_do_not_enter_share_link_listings_or_activity() {
            let f = Fixture::with_modules(vec![Box::new(SearchSharedSummaryNotes)]).await;
            let id = f
                .seed_search_note("Invoice", "household invoice text")
                .await;
            let token = admin_token_with_link_to(&f, &id).await;
            f.seed_activity("Create", &id, activity_time(0)).await;

            let shares = f.rest(&token, "GET", "/api/v1/shares?subject=me", None);
            let links = f.rest(&token, "GET", "/api/v1/share-links", None);
            let activity = f.rest(&token, "GET", "/api/v1/activity", None);

            assert_eq!(shares.status, 200, "{}", shares.text);
            assert_eq!(shares.body["items"], json!([]));
            assert_eq!(links.status, 200, "{}", links.text);
            assert_eq!(links.body["items"], json!([]));
            assert_eq!(activity.status, 200, "{}", activity.text);
            let object = &activity.body["orderedItems"][0]["object"];
            assert_eq!(object["id"], id.to_string());
            assert!(object.get("name").is_none(), "{object}");
            assert!(object.get("stube:summary").is_none(), "{object}");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn rest_and_core_search_render_the_same_summaries() {
            let (f, _) = summarized().await;
            let api_token = f.token("user", "core:read notes:read", "/api", f.home);
            let mcp_token = f.token("agent", "core:read notes:read", "/mcp", f.home);

            let mut rest = f.rest(&api_token, "GET", "/api/v1/search?query=invoice", None);
            let mcp = f.mcp_call(&mcp_token, "core_search", &json!({"query": "invoice"}));

            assert_eq!(rest.status, 200, "{}", rest.text);
            assert_eq!(mcp.status, 200, "{}", mcp.text);
            let mut mcp_body = mcp.structured().clone();
            // Transport JSON rounds an f32 score to its shortest spelling.
            for body in [&mut rest.body, &mut mcp_body] {
                for item in body["items"].as_array_mut().unwrap() {
                    item.as_object_mut().unwrap().remove("score");
                }
            }
            assert_eq!(mcp_body, rest.body);
            assert_eq!(rest.body["items"][0]["title"], "Summarized note");
            assert_eq!(rest.body["items"][0]["updated_at"], "1970-01-01T00:00:00Z");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn summary_naming_a_wrong_type_never_reaches_rest_or_mcp() {
            let f = Fixture::with_modules(vec![Box::new(SearchWrongTypeNotes)]).await;
            f.seed_search_note("Invoice", "household invoice text")
                .await;
            let api_token = f.token("user", "core:read notes:read", "/api", f.home);
            let mcp_token = f.token("agent", "core:read notes:read", "/mcp", f.home);

            let rest = f.rest(&api_token, "GET", "/api/v1/search?query=invoice", None);
            let mcp = f.mcp_call(&mcp_token, "core_search", &json!({"query": "invoice"}));

            assert_eq!(rest.status, 200, "{}", rest.text);
            assert_eq!(rest.body["items"], json!([]));
            assert_eq!(mcp.status, 200, "{}", mcp.text);
            assert_eq!(mcp.structured()["items"], json!([]));
            f.stop().await;
        }
    }
}

mod discovery {
    mod tests {
        use super::super::fixture::{Fixture, SearchNotes, SearchNotesWithEmbedder};

        #[tokio::test(flavor = "multi_thread")]
        async fn lists_semantic_spaces_with_embedder() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotesWithEmbedder)]).await;

            let response = f.rest("invalid", "GET", "/.well-known/stube", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(response.body["search"]["full_text"], true);
            assert!(
                response.body["search"]["languages"]
                    .as_array()
                    .unwrap()
                    .contains(&serde_json::json!("english"))
            );
            assert_eq!(
                response.body["search"]["semantic_spaces"],
                serde_json::json!([{"name": "clip-vit-b32", "dimension": 768}])
            );
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn semantic_spaces_empty_without_embedder() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;

            let response = f.rest("invalid", "GET", "/.well-known/stube", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert_eq!(
                response.body["search"]["semantic_spaces"],
                serde_json::json!([])
            );
            f.stop().await;
        }
    }
}
