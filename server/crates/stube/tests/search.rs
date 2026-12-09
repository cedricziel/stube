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
        use super::super::fixture::{Fixture, SearchNotes};
        use serde_json::json;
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
