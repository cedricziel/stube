//! `GET /api/v1/notifications` behind the gateway (notifications-and-outbound tasks
//! 17.1 and 17.2).

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

mod http {
    mod tests {
        use serde_json::{Value, json};
        use stube_db::ModuleTxSource;
        use stube_sdk::db::sqlx;
        use stube_sdk::scope::{TxScope, TxSource as _};
        use stube_sdk::{GlobalId, HouseholdId};
        use uuid::Uuid;

        use stube_testkit::demo::Demo;

        use super::super::parity::{Fixture, SearchNotes};

        const PATH: &str = "/api/v1/notifications";

        async fn fixture() -> Fixture {
            Fixture::with_modules(vec![Box::new(SearchNotes)]).await
        }

        fn user(f: &Fixture, household: HouseholdId) -> String {
            f.token("user", "core:read notes:read", "/api", household)
        }

        fn list(f: &Fixture, query: &str) -> Value {
            let reply = f.rest(&user(f, f.home), "GET", &format!("{PATH}{query}"), None);
            assert_eq!(reply.status, 200, "{}", reply.text);
            reply.body
        }

        fn ids(page: &Value) -> Vec<String> {
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap().to_owned())
                .collect()
        }

        fn global(id: Uuid) -> String {
            format!("stube:core:notification:{id}")
        }

        async fn notice(f: &Fixture, subject: Option<&GlobalId>) -> String {
            global(f.seed_notification(f.account, "notes.new", subject).await)
        }

        async fn execute(f: &Fixture, household: HouseholdId, sql: &'static str, id: Uuid) {
            let mut tx = ModuleTxSource::core(f.db().clone())
                .begin(&TxScope::for_job(household, "notify.test"))
                .await
                .unwrap();
            sqlx::query(sql).bind(id).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        }

        /// Runs `sql` with the fixture account bound to `$1`, past row-level security.
        async fn on_account(f: &Fixture, sql: &'static str) {
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(sql)
                .bind(f.account.uuid())
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn member_lists_only_own_notifications() {
            let f = fixture().await;
            let older = notice(&f, None).await;
            let other = f.new_member().await;
            f.seed_notification(other, "notes.new", None).await;
            let newer = notice(&f, None).await;

            let page = list(&f, "");

            assert_eq!(ids(&page), [newer, older]);
            assert_eq!(page["unread_count"], 2);
            assert!(page.get("next_cursor").is_none(), "{page}");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn other_household_notifications_are_excluded() {
            let f = fixture().await;
            f.join_other().await;
            notice(&f, None).await;

            let reply = f.rest(&user(&f, f.other), "GET", PATH, None);

            assert_eq!(reply.status, 200, "{}", reply.text);
            assert_eq!(reply.body["items"], json!([]));
            assert_eq!(reply.body["unread_count"], 0);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn former_member_actor_has_no_name() {
            let f = fixture().await;
            let actor = f.new_member().await;
            let id = f.seed_notification(f.account, "notes.new", None).await;
            let mut tx = ModuleTxSource::core(f.db().clone())
                .begin(&TxScope::for_job(f.home, "notify.test"))
                .await
                .unwrap();
            sqlx::query("UPDATE core.notifications SET actor = $1 WHERE id = $2")
                .bind(actor.uuid())
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let actor_id = format!("stube:core:account:{}", actor.uuid());
            assert_eq!(
                list(&f, "")["items"][0]["actor"],
                json!({"id": actor_id, "name": "Other"})
            );
            execute(
                &f,
                f.home,
                "DELETE FROM core.memberships WHERE account_id = $1",
                actor.uuid(),
            )
            .await;

            let page = list(&f, "");

            assert_eq!(page["items"][0]["actor"], json!({"id": actor_id}));
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn cursor_of_other_caller_is_validation_problem() {
            let f = fixture().await;
            notice(&f, None).await;
            notice(&f, None).await;
            let cursor = list(&f, "?limit=1")["next_cursor"]
                .as_str()
                .unwrap()
                .to_owned();
            let other = f
                .other_member_agent_token("core:read notes:read", "/api")
                .await;

            let reply = f.rest(
                &other,
                "GET",
                &format!("{PATH}?limit=1&cursor={cursor}"),
                None,
            );

            assert_eq!(reply.status, 400, "{}", reply.text);
            assert_eq!(reply.problem(), "urn:stube:problem:validation");
            assert_eq!(reply.body["errors"][0]["pointer"], "/cursor");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn share_link_principal_is_403_forbidden() {
            let f = fixture().await;
            let link_uuid = Uuid::now_v7();
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.share_links \
                   (id, household_id, object_type, object_id, relation, token_hash, \
                    expires_at, created_by) \
                 VALUES ($1, $2, 'notes/note', $3, 'viewer', $4, now() + interval '1 hour', $5)",
            )
            .bind(link_uuid)
            .bind(f.home)
            .bind(Uuid::now_v7())
            .bind(vec![1_u8; 32])
            .bind(f.account)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let link = GlobalId::from_parts("core", "link", link_uuid).unwrap();

            let reply = f.rest(
                &f.link_token_with_scope(&link, "core:read"),
                "GET",
                PATH,
                None,
            );

            assert_eq!(reply.status, 403, "{}", reply.text);
            assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn instance_admin_token_is_household_required() {
            let f = fixture().await;
            on_account(
                &f,
                "UPDATE core.accounts SET instance_admin = true WHERE id = $1",
            )
            .await;

            let reply = f.rest(
                &f.instance_token("core:read instance:admin"),
                "GET",
                PATH,
                None,
            );

            assert_eq!(reply.status, 403, "{}", reply.text);
            assert_eq!(reply.problem(), "urn:stube:problem:household-required");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn unauthenticated_is_401_problem() {
            let f = fixture().await;

            let reply = f.rest_anonymous("GET", PATH, None);

            assert_eq!(reply.status, 401, "{}", reply.text);
            assert_eq!(reply.problem(), "urn:stube:problem:unauthenticated");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn unshared_subject_hides_an_earlier_item_its_title_and_its_count() {
            let f = fixture().await;
            let note = f.seed_search_note("Private", "body").await;
            let id = notice(&f, Some(&note)).await;
            let before = list(&f, "");
            assert_eq!(ids(&before), [id]);
            assert_eq!(before["items"][0]["subject"]["title"], "Search note");

            f.unshare_note(&note).await;
            let page = list(&f, "");

            assert_eq!(page, json!({"items": [], "unread_count": 0}));
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn reshared_subject_shows_the_item_again() {
            let f = fixture().await;
            let note = f.seed_search_note("Private", "body").await;
            let id = notice(&f, Some(&note)).await;
            f.unshare_note(&note).await;
            assert_eq!(ids(&list(&f, "")), Vec::<String>::new());

            f.share_note(&note).await;
            let page = list(&f, "");

            assert_eq!(ids(&page), [id]);
            assert_eq!(page["unread_count"], 1);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn disabled_module_hides_its_items() {
            let f = fixture().await;
            let note = f.seed_search_note("Private", "body").await;
            notice(&f, Some(&note)).await;
            notice(&f, None).await;
            let core = global(f.seed_notification(f.account, "core.test", None).await);
            on_account(
                &f,
                "UPDATE core.memberships SET role = 'owner' WHERE account_id = $1",
            )
            .await;
            let owner = f.token("user", "core:read core:write core:admin", "/api", f.home);
            let off = f.rest(
                &owner,
                "PUT",
                "/api/v1/household/modules/notes",
                Some(json!({"enabled": false})),
            );
            assert_eq!(off.status, 200, "{}", off.text);

            let page = list(&f, "");

            assert_eq!(ids(&page), [core]);
            assert_eq!(page["unread_count"], 1);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn hidden_rows_neither_shorten_a_page_nor_leave_a_cursor() {
            let f = fixture().await;
            let hidden = f.seed_search_note("Hidden", "body").await;
            f.unshare_note(&hidden).await;
            notice(&f, Some(&hidden)).await;
            let older = notice(&f, None).await;
            notice(&f, Some(&hidden)).await;
            let newer = notice(&f, None).await;

            let first = list(&f, "?limit=1");
            assert_eq!(ids(&first), [newer]);
            let cursor = first["next_cursor"].as_str().unwrap();
            let second = list(&f, &format!("?limit=1&cursor={cursor}"));

            assert_eq!(ids(&second), [older]);
            assert!(second.get("next_cursor").is_none(), "{second}");
            assert_eq!(second["unread_count"], 2);
            f.stop().await;
        }

        /// Notes and demo notices: the two modules of the scope tests.
        async fn two_modules() -> Fixture {
            Fixture::with_modules(vec![Box::new(SearchNotes), Box::new(Demo::new())]).await
        }

        /// The ids and the count a token holding `scopes` gets, the same over REST and MCP.
        fn listed(f: &Fixture, scopes: &str) -> (Vec<String>, Value) {
            let rest = f.rest(&f.token("user", scopes, "/api", f.home), "GET", PATH, None);
            assert_eq!(rest.status, 200, "{}", rest.text);
            let agent = f.token("agent", scopes, "/mcp", f.home);
            let mcp = f.mcp_call(&agent, "core_list_notifications", &json!({}));
            assert_eq!(mcp.status, 200, "{}", mcp.text);
            assert_eq!(ids(mcp.structured()), ids(&rest.body), "{scopes}");
            assert_eq!(mcp.structured()["unread_count"], rest.body["unread_count"]);
            (ids(&rest.body), rest.body["unread_count"].clone())
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_token_sees_only_the_modules_it_may_read() {
            let f = two_modules().await;
            let note = f.seed_search_note("Private", "body").await;
            let demo = global(f.seed_notification(f.account, "demo.new", None).await);
            let notes = notice(&f, Some(&note)).await;

            assert_eq!(listed(&f, "core:read"), (vec![], json!(0)));
            assert_eq!(
                listed(&f, "core:read notes:read"),
                (vec![notes.clone()], json!(1))
            );
            assert_eq!(
                listed(&f, "core:read demo:write"),
                (vec![demo.clone()], json!(1)),
                "write counts as read"
            );
            assert_eq!(
                listed(&f, "core:read demo:read notes:read"),
                (vec![notes, demo], json!(2))
            );
            let narrow = f.token("user", "core:read demo:read", "/api", f.home);
            let page = f.rest(&narrow, "GET", &format!("{PATH}?limit=1"), None);
            assert!(page.body.get("next_cursor").is_none(), "{}", page.text);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_subject_of_another_module_needs_read_for_both() {
            let f = two_modules().await;
            let note = f.seed_search_note("Private", "body").await;
            let id = global(
                f.seed_notification(f.account, "demo.new", Some(&note))
                    .await,
            );

            assert_eq!(listed(&f, "core:read demo:read"), (vec![], json!(0)));
            assert_eq!(listed(&f, "core:read notes:read"), (vec![], json!(0)));
            assert_eq!(
                listed(&f, "core:read demo:read notes:read"),
                (vec![id], json!(1))
            );
            f.stop().await;
        }

        fn writer(f: &Fixture) -> String {
            f.token("user", "core:read core:write notes:read", "/api", f.home)
        }

        fn mark(f: &Fixture, body: Value) -> Value {
            let reply = f.rest(&writer(f), "POST", &format!("{PATH}/read"), Some(body));
            assert_eq!(reply.status, 200, "{}", reply.text);
            reply.body
        }

        fn dismiss(f: &Fixture, token: &str, id: &str) -> u16 {
            let reply = f.rest(token, "DELETE", &format!("{PATH}/{id}"), None);
            if reply.status == 404 {
                assert_eq!(reply.problem(), "urn:stube:problem:not-found");
            }
            reply.status
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn mark_selected_returns_updated_and_unread_count() {
            let f = fixture().await;
            let mut ids = Vec::new();
            for _ in 0..5 {
                ids.push(notice(&f, None).await);
            }

            let marked = mark(&f, json!({"ids": [ids[0], ids[1]]}));

            assert_eq!(marked, json!({"updated": 2, "unread_count": 3}));
            assert_eq!(
                mark(&f, json!({"ids": [ids[0]]})),
                json!({"updated": 0, "unread_count": 3})
            );
            assert_eq!(
                mark(&f, json!({"before": ids[2]})),
                json!({"updated": 1, "unread_count": 2})
            );
            assert_eq!(
                mark(&f, json!({"all": true})),
                json!({"updated": 2, "unread_count": 0})
            );
            assert!(list(&f, "")["items"][0]["read_at"].is_string());
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn someone_elses_id_is_skipped() {
            let f = fixture().await;
            let other = f.new_member().await;
            let theirs = global(f.seed_notification(other, "notes.new", None).await);

            let marked = mark(&f, json!({"ids": [theirs]}));

            assert_eq!(marked, json!({"updated": 0, "unread_count": 0}));
            assert_eq!(mark(&f, json!({"before": theirs}))["updated"], 0);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn hidden_item_is_skipped_and_its_dismissal_is_404() {
            let f = fixture().await;
            let note = f.seed_search_note("Private", "body").await;
            let id = notice(&f, Some(&note)).await;
            let narrow = f.token("user", "core:read core:write", "/api", f.home);
            let reply = f.rest(
                &narrow,
                "POST",
                &format!("{PATH}/read"),
                Some(json!({"all": true})),
            );
            assert_eq!(reply.body["updated"], 0, "{}", reply.text);
            assert_eq!(dismiss(&f, &narrow, &id), 404, "a module not granted");
            f.unshare_note(&note).await;

            assert_eq!(mark(&f, json!({"ids": [id]}))["updated"], 0);
            assert_eq!(mark(&f, json!({"all": true}))["updated"], 0);
            assert_eq!(dismiss(&f, &writer(&f), &id), 404);
            f.share_note(&note).await;
            assert_eq!(list(&f, "")["unread_count"], 1, "kept, and still unread");
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn two_selectors_is_validation_problem() {
            let f = fixture().await;
            let id = notice(&f, None).await;
            let many: Vec<&String> = std::iter::repeat_n(&id, 101).collect();

            for body in [
                json!({"ids": [id], "all": true}),
                json!({}),
                json!({"all": false}),
                json!({"ids": many}),
                json!({"ids": ["nonsense"]}),
            ] {
                let reply = f.rest(&writer(&f), "POST", &format!("{PATH}/read"), Some(body));

                assert_eq!(reply.status, 400, "{}", reply.text);
                assert_eq!(reply.problem(), "urn:stube:problem:validation");
            }
            assert_eq!(list(&f, "")["unread_count"], 1);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn dismissing_another_members_notification_is_404() {
            let f = fixture().await;
            let other = f.new_member().await;
            let theirs = global(f.seed_notification(other, "notes.new", None).await);
            let mine = notice(&f, None).await;

            assert_eq!(dismiss(&f, &writer(&f), &theirs), 404);
            assert_eq!(dismiss(&f, &writer(&f), "nonsense"), 404);
            assert_eq!(dismiss(&f, &writer(&f), &mine), 204);
            assert_eq!(dismiss(&f, &writer(&f), &mine), 404);
            assert_eq!(list(&f, ""), json!({"items": [], "unread_count": 0}));
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn clients_are_told_that_the_server_notifies() {
            let f = fixture().await;
            let reader = user(&f, f.home);

            let found = f.rest(&reader, "GET", "/.well-known/stube", None);
            let manifest = f.rest(&reader, "GET", "/api/v1/ui/manifest", None);

            assert_eq!(found.body["notifications"], json!({"href": PATH}));
            assert_eq!(manifest.status, 200, "{}", manifest.text);
            assert_eq!(manifest.body["features"]["notifications"], true);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn the_writes_declare_a_refused_request() {
            let f = fixture().await;
            let document = f.rest(&user(&f, f.home), "GET", "/api/openapi.json", None);

            for (path, method) in [
                (format!("{PATH}/read"), "post"),
                (format!("{PATH}/preferences"), "patch"),
            ] {
                let declared = &document.body["paths"][&path][method]["responses"]["400"];
                let problem = &declared["content"]["application/problem+json"]["schema"]["$ref"];
                assert_eq!(problem, "#/components/schemas/Problem", "{path}");
            }
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn marking_and_dismissing_need_the_write_scope() {
            let f = fixture().await;
            let id = notice(&f, None).await;
            let reader = user(&f, f.home);

            for reply in [
                f.rest(
                    &reader,
                    "POST",
                    &format!("{PATH}/read"),
                    Some(json!({"all": true})),
                ),
                f.rest(&reader, "DELETE", &format!("{PATH}/{id}"), None),
            ] {
                assert_eq!(reply.status, 403, "{}", reply.text);
                assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
            }
            assert_eq!(list(&f, "")["unread_count"], 1);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_change_that_cannot_store_its_replay_changes_nothing() {
            let f = fixture().await;
            let id = notice(&f, None).await;
            f.refuse_replay_records().await;
            let writer = writer(&f);

            for (method, path, body, key) in [
                (
                    "POST",
                    format!("{PATH}/read"),
                    Some(json!({"all": true})),
                    "read-2",
                ),
                ("DELETE", format!("{PATH}/{id}"), None, "dismiss-2"),
            ] {
                let reply = f.rest_with_idempotency(&writer, method, &path, body, key);

                assert_eq!(reply.status, 500, "{method}: {}", reply.text);
                assert_eq!(list(&f, "")["unread_count"], 1, "{method}");
            }
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_retried_mark_replays_and_marks_nothing_newer() {
            let f = fixture().await;
            notice(&f, None).await;
            let writer = writer(&f);
            let all = || {
                let path = format!("{PATH}/read");
                f.rest_with_idempotency(
                    &writer,
                    "POST",
                    &path,
                    Some(json!({"all": true})),
                    "read-1",
                )
            };
            let first = all();
            assert_eq!(first.status, 200, "{}", first.text);
            notice(&f, None).await;

            let retried = all();

            assert_eq!(retried.body, first.body, "{}", retried.text);
            assert_eq!(list(&f, "")["unread_count"], 1);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn retried_dismissal_replays_204() {
            let f = fixture().await;
            let id = notice(&f, None).await;
            let path = format!("{PATH}/{id}");

            for attempt in 0..2 {
                let reply =
                    f.rest_with_idempotency(&writer(&f), "DELETE", &path, None, "dismiss-1");
                assert_eq!(reply.status, 204, "{attempt}: {}", reply.text);
            }
            f.stop().await;
        }
    }

    mod prefs {
        mod tests {
            use serde_json::{Value, json};

            use super::super::super::parity::Fixture;
            use super::super::super::senders::{PREFS, fixture, patch, read, token};

            fn category(id: &str, title: &str, in_app: bool, source: &str) -> Value {
                json!({"id": id, "title": title, "channels": {"in_app": in_app}, "source": source})
            }

            fn defaults() -> Value {
                json!({"categories": [
                    category("albums", "Albums", true, "default"),
                    category("digests", "Digests", false, "default"),
                ]})
            }

            fn patched(f: &Fixture, body: Value) -> Value {
                let reply = patch(f, f.home, body);
                assert_eq!(reply.status, 200, "{}", reply.text);
                reply.body
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn defaults_for_a_new_member() {
                let f = fixture().await;

                assert_eq!(read(&f, f.home), defaults());
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn a_token_without_the_scope_is_denied() {
                let f = fixture().await;
                let writes_nothing = token(&f, f.home, "core:read");
                let reads_nothing = token(&f, f.home, "notes:read");
                let off = json!({"categories": {"albums": {"in_app": false}}});

                for reply in [
                    f.rest(&reads_nothing, "GET", PREFS, None),
                    f.rest(&writes_nothing, "PATCH", PREFS, Some(off)),
                ] {
                    assert_eq!(reply.status, 403, "{}", reply.text);
                    assert_eq!(reply.problem(), "urn:stube:problem:forbidden");
                }
                assert_eq!(read(&f, f.home), defaults());
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn a_retried_patch_replays_and_does_not_apply_again() {
                let f = fixture().await;
                let writer = token(&f, f.home, "core:read core:write");
                let keyed = |in_app: bool, key: &str| {
                    let body = json!({"categories": {"albums": {"in_app": in_app}}});
                    f.rest_with_idempotency(&writer, "PATCH", PREFS, Some(body), key)
                };
                let first = keyed(false, "prefs-1");
                assert_eq!(first.status, 200, "{}", first.text);
                assert_eq!(keyed(true, "prefs-2").status, 200);

                let retried = keyed(false, "prefs-1");

                assert_eq!(retried.status, 200, "{}", retried.text);
                assert_eq!(retried.body, first.body);
                assert_eq!(
                    read(&f, f.home)["categories"][0]["channels"]["in_app"],
                    true
                );
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn a_patch_that_cannot_store_its_replay_changes_nothing() {
                let f = fixture().await;
                f.refuse_replay_records().await;
                let writer = token(&f, f.home, "core:read core:write");
                let off = json!({"categories": {"albums": {"in_app": false}}});

                let reply = f.rest_with_idempotency(&writer, "PATCH", PREFS, Some(off), "prefs-3");

                assert_eq!(reply.status, 500, "{}", reply.text);
                assert_eq!(read(&f, f.home), defaults());
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn patch_turns_off_a_category() {
                let f = fixture().await;
                let expected = json!({"categories": [
                    category("albums", "Albums", false, "user"),
                    category("digests", "Digests", false, "default"),
                ]});

                let answer = patched(&f, json!({"categories": {"albums": {"in_app": false}}}));

                assert_eq!(answer, expected);
                assert_eq!(read(&f, f.home), expected);
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn a_channel_that_does_not_exist_is_a_validation_problem() {
                let f = fixture().await;
                for (body, pointer) in [
                    (
                        json!({"categories": {"albums": {"in_app": false, "email": true}}}),
                        "/categories/albums/email",
                    ),
                    (
                        json!({"categories": {"albums": {"in_app": false}, "nope": null}}),
                        "/categories/nope",
                    ),
                    (json!({"push_preview": false}), "/push_preview"),
                    (
                        json!({"categories": {"albums": {"in_app": "no"}}}),
                        "/categories/albums/in_app",
                    ),
                    (
                        json!({"categories": {"albums": true}}),
                        "/categories/albums",
                    ),
                    (json!({"categories": []}), "/categories"),
                    (json!([]), ""),
                ] {
                    let reply = patch(&f, f.home, body);

                    assert_eq!(reply.status, 400, "{}", reply.text);
                    assert_eq!(reply.problem(), "urn:stube:problem:validation");
                    assert_eq!(
                        reply.body["errors"][0]["pointer"], pointer,
                        "{}",
                        reply.text
                    );
                }
                assert_eq!(read(&f, f.home), defaults());
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn null_restores_the_default() {
                let f = fixture().await;
                for reset in [
                    json!({"categories": {"albums": {"in_app": null}}}),
                    json!({"categories": {"albums": null}}),
                    json!({"categories": null}),
                ] {
                    patched(&f, json!({"categories": {"albums": {"in_app": false}}}));

                    assert_eq!(patched(&f, reset), defaults());
                }
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn preferences_are_per_household() {
                let f = fixture().await;
                f.join_other().await;
                patched(&f, json!({"categories": {"albums": {"in_app": false}}}));

                assert_eq!(read(&f, f.other), defaults());
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn patch_never_touches_another_accounts_row() {
                let f = fixture().await;
                let other = f.new_member().await;
                let theirs = f.token_for(other, "user", "core:read core:write", "/api");
                let off = json!({"categories": {"albums": {"in_app": false}}});
                let reply = f.rest(&theirs, "PATCH", PREFS, Some(off));
                assert_eq!(reply.status, 200, "{}", reply.text);

                patched(&f, json!({"categories": {"albums": {"in_app": true}}}));

                let unchanged = f.rest(&theirs, "GET", PREFS, None);
                assert_eq!(unchanged.body["categories"][0]["channels"]["in_app"], false);
                f.stop().await;
            }

            #[tokio::test(flavor = "multi_thread")]
            async fn module_disabled_hides_its_categories() {
                let f = fixture().await;
                patched(&f, json!({"categories": {"albums": {"in_app": false}}}));
                let switch = |enabled: bool| {
                    let reply = f.rest(
                        &token(&f, f.home, "core:read core:write core:admin"),
                        "PUT",
                        "/api/v1/household/modules/alpha",
                        Some(json!({"enabled": enabled})),
                    );
                    assert_eq!(reply.status, 200, "{}", reply.text);
                };
                f.own_home().await;

                switch(false);

                assert_eq!(
                    read(&f, f.home),
                    json!({"categories": [category("digests", "Digests", false, "default")]})
                );
                let reply = patch(&f, f.home, json!({"categories": {"albums": null}}));
                assert_eq!(reply.status, 400, "{}", reply.text);
                switch(true);
                assert_eq!(read(&f, f.home)["categories"][0]["source"], "user", "kept");
                f.stop().await;
            }
        }
    }
}

/// Two modules that send, and the preference requests.
mod senders {
    use serde_json::Value;
    use stube_sdk::notify::{Channels, NotificationKind, Sentence};
    use stube_sdk::{Capability, Contributions, HouseholdId, Manifest, Module, ModuleError};

    use super::parity::{Fixture, Reply};

    pub(super) const PREFS: &str = "/api/v1/notifications/preferences";

    struct Sends(&'static str, &'static str, &'static str, bool);

    impl Module for Sends {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Notify])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            let channels = if self.3 {
                Channels::in_app()
            } else {
                Channels::none()
            };
            let german = if self.1 == "albums" {
                "Alben"
            } else {
                "Übersichten"
            };
            c.add(
                NotificationKind::new(format!("{}.news", self.0), self.1, self.2)
                    .default_channels(channels)
                    .category_in("de", german)
                    .sentence(
                        Sentence::new("Something happened")
                            .in_language("de", "Etwas ist passiert")
                            .in_language("de-x-formal", "Für Sie ist etwas passiert"),
                    ),
            );
            Ok(())
        }
    }

    pub(super) async fn fixture() -> Fixture {
        Fixture::with_modules(vec![
            Box::new(Sends("alpha", "albums", "Albums", true)),
            Box::new(Sends("beta", "digests", "Digests", false)),
        ])
        .await
    }

    pub(super) fn token(f: &Fixture, household: HouseholdId, scopes: &str) -> String {
        f.token("user", scopes, "/api", household)
    }

    pub(super) fn read(f: &Fixture, household: HouseholdId) -> Value {
        let reply = f.rest(&token(f, household, "core:read"), "GET", PREFS, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        reply.body
    }

    pub(super) fn patch(f: &Fixture, household: HouseholdId, body: Value) -> Reply {
        let writer = token(f, household, "core:read core:write");
        f.rest(&writer, "PATCH", PREFS, Some(body))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn notices_and_switches_are_read_in_the_readers_language() {
        let f = fixture().await;
        f.seed_notification(f.account, "alpha.news", None).await;
        let reader = token(&f, f.home, "core:read alpha:read");
        let title = |accept: &str| {
            let reply = f.rest_in(&reader, "/api/v1/notifications", accept);
            assert_eq!(reply.status, 200, "{}", reply.text);
            reply.body["items"][0]["title"].clone()
        };
        let category = |accept: &str| {
            let reply = f.rest_in(&reader, PREFS, accept);
            assert_eq!(reply.status, 200, "{}", reply.text);
            reply.body["categories"][0]["title"].clone()
        };

        assert_eq!(title("de-AT,de;q=0.9,en;q=0.8"), "Etwas ist passiert");
        assert_eq!(category("de-AT"), "Alben");
        assert_eq!(title("fr, en;q=0.5, de;q=0.7"), "Etwas ist passiert");
        assert_eq!(title("fr"), "Something happened");
        assert_eq!(read(&f, f.home)["categories"][0]["title"], "Albums");

        // The account's choice comes before what the device asks for.
        for (chosen, said) in [
            ("de-x-formal", "Für Sie ist etwas passiert"),
            ("en", "Something happened"),
        ] {
            let mut tx = f.db().instance_tx().await.unwrap();
            stube_sdk::db::sqlx::query("UPDATE core.accounts SET language = $1 WHERE id = $2")
                .bind(chosen)
                .bind(f.account.uuid())
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(title("de"), said, "{chosen}");
        }
        f.stop().await;
    }
}

mod export {
    mod tests {
        use std::io::Read as _;
        use std::time::Duration;

        use serde_json::{Value, json};

        use super::super::senders::{fixture, patch, token};

        #[tokio::test(flavor = "multi_thread")]
        async fn export_lists_overrides_without_titles() {
            let f = fixture().await;
            f.own_home().await;
            let other = f.new_member().await;
            let theirs = f.token_for(other, "user", "core:read core:write", "/api");
            let off = json!({"categories": {"albums": {"in_app": false}}});
            assert_eq!(patch(&f, f.home, off).status, 200);
            let on = json!({"categories": {"digests": {"in_app": true}}});
            let reply = f.rest(
                &theirs,
                "PATCH",
                "/api/v1/notifications/preferences",
                Some(on),
            );
            assert_eq!(reply.status, 200, "{}", reply.text);
            f.seed_notification(f.account, "alpha.news", None).await;
            let owner = token(&f, f.home, "core:read core:write core:admin");

            let files = |scope: &str| {
                let started = f.rest(
                    &owner,
                    "POST",
                    "/api/v1/exports",
                    Some(json!({"scope": scope})),
                );
                assert_eq!(started.status, 202, "{}", started.text);
                let path = format!("/api/v1/exports/{}", started.body["id"].as_str().unwrap());
                for _ in 0..300 {
                    let status = f.rest(&owner, "GET", &path, None);
                    assert_ne!(status.body["status"], "failed", "{}", status.text);
                    if let Some(download) = status.body["download"].as_str() {
                        return f.rest(&owner, "GET", download, None).bytes;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                panic!("the export never completed");
            };
            let overrides = |bytes: Vec<u8>| -> Value {
                let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
                let mut text = String::new();
                zip.by_name("core/notification-preferences.json")
                    .unwrap()
                    .read_to_string(&mut text)
                    .unwrap();
                assert!(!text.contains("title"), "{text}");
                serde_json::from_str(&text).unwrap()
            };
            let entry = |account: stube_sdk::AccountId, category: &str, in_app: bool| {
                json!({
                    "account": account.to_string(),
                    "categories": {category: {"in_app": in_app}},
                })
            };

            let mine = entry(f.account, "albums", false);
            let mut both = [mine.clone(), entry(other, "digests", true)];
            both.sort_by_key(|entry| entry["account"].as_str().map(str::to_owned));
            assert_eq!(overrides(files("household")), json!(both));
            assert_eq!(overrides(files("account")), json!([mine]));
            f.stop().await;
        }
    }
}

mod lifecycle {
    mod wiring {
        use std::time::Duration;

        use stube_sdk::GlobalId;
        use stube_sdk::db::sqlx;
        use stube_sdk::events::NewEvent;

        use super::super::parity::{Fixture, SearchNotes};

        async fn publish(f: &Fixture, type_: &str, subject: &GlobalId) {
            let mut tx = f.db().instance_tx().await.unwrap();
            stube_jobs::events::publish_instance(
                &mut tx,
                f.home,
                NewEvent::new(type_, subject.clone(), "{}".to_owned()),
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// Waits until `left` notifications remain.
        async fn remaining(f: &Fixture, left: i64) -> bool {
            for _ in 0..200 {
                let mut tx = f.db().instance_tx().await.unwrap();
                let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.notifications")
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                if count == left {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            false
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn the_events_reach_the_inbox() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let note = f.seed_search_note("Private", "body").await;
            let other = f.new_member().await;
            f.seed_notification(f.account, "notes.new", Some(&note))
                .await;
            f.seed_notification(f.account, "notes.new", None).await;
            f.seed_notification(other, "notes.new", None).await;
            let id = |kind: &str, uuid| GlobalId::from_parts("core", kind, uuid).unwrap();

            publish(&f, "dev.stube.notes.note.deleted", &note).await;
            assert!(remaining(&f, 2).await, "about a deleted note");
            let mut tx = f.db().instance_tx().await.unwrap();
            sqlx::query("DELETE FROM core.memberships WHERE account_id = $1")
                .bind(other.uuid())
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            publish(
                &f,
                "dev.stube.core.membership.removed",
                &id("account", other.uuid()),
            )
            .await;
            assert!(remaining(&f, 1).await, "of a former member");
            publish(
                &f,
                "dev.stube.core.household.deleted",
                &id("household", f.home.uuid()),
            )
            .await;
            assert!(remaining(&f, 0).await, "of a deleted household");
            f.stop().await;
        }
    }
}
