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
        use super::super::fixture::{Fixture, ReindexGate, SearchNotes, SearchNotesWithGate};
        use serde_json::json;
        use std::sync::Arc;
        use stube_sdk::db::sqlx;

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
            wait_for_index(&f, id).await;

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
            wait_for_index(&f, id).await;

            let trashed = f.rest(
                &token,
                "DELETE",
                &format!("/api/files/v1/nodes/{folder_uuid}"),
                None,
            );
            assert_eq!(trashed.status, 204, "{}", trashed.text);
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
            let gone = loop {
                let mut tx = f.db().instance_tx().await.unwrap();
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM core.search_documents WHERE household_id = $1 \
                     AND kind = 'files/file' AND object_id = $2)",
                )
                .bind(f.home)
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
                if !exists || tokio::time::Instant::now() >= deadline {
                    break !exists;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            };
            assert!(gone, "trashed file remained indexed");
            f.stop().await;
        }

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
            wait_for_document(&first, "files/file", alpha, true).await;
            wait_for_document(&second, "files/file", beta, true).await;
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
            wait_for_document(&second, "files/file", gamma, true).await;
            wait_for_hit(&second, &second_token, "ibex", "gamma.md").await;
            second.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn empty_text_file_is_searchable_by_title() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);

            let id = create_markdown(&f, &token, &root, "quokka notes.md", "");

            wait_for_document(&f, "files/file", id, true).await;
            wait_for_hit(&f, &token, "quokka", "quokka notes.md").await;
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn nested_folders_leave_and_return_with_their_ancestor() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let tree = create_nested_tree(&f, &token, &root);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true).await;
            }

            trash(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, false).await;
            }

            restore(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true).await;
            }
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn individually_trashed_descendant_stays_out_after_ancestor_restore() {
            let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
            let (token, root) = files_session(&f);
            let tree = create_nested_tree(&f, &token, &root);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, true).await;
            }
            trash(&f, &token, tree.c);
            wait_for_document(&f, "files/folder", tree.c, false).await;
            wait_for_document(&f, "files/file", tree.c_file, false).await;

            trash(&f, &token, tree.a);
            for (kind, id) in tree.all() {
                wait_for_document(&f, kind, id, false).await;
            }
            restore(&f, &token, tree.a);

            for (kind, id) in [
                ("files/folder", tree.a),
                ("files/folder", tree.b),
                ("files/file", tree.a_file),
                ("files/file", tree.b_file),
            ] {
                wait_for_document(&f, kind, id, true).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(750)).await;
            assert!(!document_exists(&f, "files/folder", tree.c).await);
            assert!(!document_exists(&f, "files/file", tree.c_file).await);
            f.stop().await;
        }

        /// Folders `a` > `b` > `c`, each holding one markdown file.
        struct Tree {
            a: uuid::Uuid,
            b: uuid::Uuid,
            c: uuid::Uuid,
            a_file: uuid::Uuid,
            b_file: uuid::Uuid,
            c_file: uuid::Uuid,
        }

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

        fn create_nested_tree(f: &Fixture, token: &str, root: &str) -> Tree {
            let (a, a_global) = create_folder(f, token, root, "a");
            let (b, b_global) = create_folder(f, token, &a_global, "b");
            let (c, c_global) = create_folder(f, token, &b_global, "c");
            Tree {
                a,
                b,
                c,
                a_file: create_markdown(f, token, &a_global, "one.md", "first"),
                b_file: create_markdown(f, token, &b_global, "two.md", "second"),
                c_file: create_markdown(f, token, &c_global, "three.md", "third"),
            }
        }

        fn create_folder(
            f: &Fixture,
            token: &str,
            parent: &str,
            name: &str,
        ) -> (uuid::Uuid, String) {
            let folder = f.rest(
                token,
                "POST",
                "/api/files/v1/folders",
                Some(json!({"parent": parent, "name": name})),
            );
            assert_eq!(folder.status, 201, "{}", folder.text);
            let global = folder.body["id"].as_str().unwrap().to_owned();
            let id = uuid::Uuid::parse_str(global.rsplit(':').next().unwrap()).unwrap();
            (id, global)
        }

        fn trash(f: &Fixture, token: &str, id: uuid::Uuid) {
            let response = f.rest(token, "DELETE", &format!("/api/files/v1/nodes/{id}"), None);
            assert_eq!(response.status, 204, "{}", response.text);
        }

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

        async fn wait_for_document(f: &Fixture, kind: &str, id: uuid::Uuid, present: bool) {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
            while document_exists(f, kind, id).await != present {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "{kind} {id} never became {}",
                    if present { "indexed" } else { "unindexed" }
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }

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
                &format!("search-{name}"),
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

        async fn wait_for_index(f: &Fixture, id: uuid::Uuid) {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let mut tx = f.db().instance_tx().await.unwrap();
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM core.search_documents WHERE household_id = $1 \
                     AND kind = 'files/file' AND object_id = $2)",
                )
                .bind(f.home)
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
                if exists {
                    return;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "file was never indexed"
                );
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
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
        async fn link_principal_settings_is_403_problem() {
            let f = Fixture::new().await;
            let link_uuid = uuid::Uuid::now_v7();
            let link_id = stube_sdk::GlobalId::from_parts("core", "link", link_uuid).unwrap();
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
