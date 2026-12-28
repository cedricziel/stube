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
}
