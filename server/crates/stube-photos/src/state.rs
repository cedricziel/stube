//! Per-account `favourite` and `archived` for assets (photos design D5, task 11.2a): the
//! service `POST /assets/state` calls and that a later `photos_set_state` will call.

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::{Jti, PrincipalKind};
    use stube_sdk::{HouseholdId, Principal};
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::http::tests::{account, asset, gateway_app, gateway_app_idempotent, get_with_auth};
    use crate::test_support::{begin, engine, household, member, migrated};

    type Reply = (http::StatusCode, http::HeaderMap, serde_json::Value);

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    async fn post_with(app: &axum::Router, body: &str, key: Option<&str>) -> Reply {
        let mut request = http::Request::builder()
            .method(http::Method::POST)
            .uri("/api/photos/v1/assets/state")
            .header(http::header::CONTENT_TYPE, "application/json")
            .header(http::header::AUTHORIZATION, "Bearer timeline-test");
        if let Some(key) = key {
            request = request.header("idempotency-key", format!("\"{key}\""));
        }
        let response = app
            .clone()
            .oneshot(
                request
                    .body(axum::body::Body::from(body.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, headers, value)
    }

    async fn post(app: &axum::Router, body: serde_json::Value) -> Reply {
        post_with(app, &body.to_string(), None).await
    }

    /// The asset ids in July's bucket of `view` for the app's caller.
    async fn ids(app: &axum::Router, view: &str) -> Vec<String> {
        let (status, _, body) = get_with_auth(
            app,
            &format!("/api/photos/v1/timeline/buckets/2026-07?view={view}"),
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{view}: {body}");
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The etag of the bucket list of `view` for the app's caller.
    async fn etag(app: &axum::Router, view: &str) -> String {
        let (status, _, body) = get_with_auth(
            app,
            &format!("/api/photos/v1/timeline/buckets?view={view}"),
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{view}: {body}");
        body["etag"].as_str().unwrap().to_owned()
    }

    /// `(favourite, archived, hidden, version)` of the caller's row for `id`, if any.
    async fn row(
        db: &stube_db::Db,
        home: HouseholdId,
        who: &Principal,
        id: Uuid,
    ) -> Option<(bool, bool, bool, i64)> {
        let mut tx = begin(db, home).await;
        let found = sqlx::query_as(
            "SELECT favourite, archived, hidden, version FROM m_photos.asset_account_state \
             WHERE asset_id = $1 AND account_id = $2",
        )
        .bind(id)
        .bind(who.account_id().unwrap().uuid())
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        found
    }

    async fn sql(db: &stube_db::Db, home: HouseholdId, statement: &'static str, a: Uuid, b: Uuid) {
        let mut tx = begin(db, home).await;
        sqlx::query(statement)
            .bind(a)
            .bind(b)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn mine(db: &stube_db::Db, home: HouseholdId, owner: &Principal) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = asset(&mut tx, owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        id
    }

    async fn share_file(
        db: &stube_db::Db,
        home: HouseholdId,
        maker: &Principal,
        file: Uuid,
        friend: &Principal,
    ) {
        let mut tx = begin(db, home).await;
        engine()
            .write(
                &mut tx,
                maker,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", file),
                    "viewer",
                    account(friend),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A Live Photo pair made by `maker`: `(still, still_file, clip, clip_file)`.
    async fn pair(
        db: &stube_db::Db,
        home: HouseholdId,
        maker: &Principal,
    ) -> (Uuid, Uuid, Uuid, Uuid) {
        let (still_file, clip_file) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        let still = asset(&mut tx, maker, still_file, "2026-07-12 10:00:00").await;
        let clip = asset(&mut tx, maker, clip_file, "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        sql(
            db,
            home,
            "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/quicktime', \
             motion_of = $2 WHERE id = $1",
            clip,
            still,
        )
        .await;
        (still, still_file, clip, clip_file)
    }

    fn statuses(body: &serde_json::Value) -> Vec<(String, String)> {
        body["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|result| {
                (
                    result["id"].as_str().unwrap().to_owned(),
                    result["status"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn pointers(body: &serde_json::Value) -> Vec<String> {
        body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["pointer"].as_str().unwrap().to_owned())
            .collect()
    }

    #[tokio::test]
    async fn favourite_only_for_caller() {
        let db = migrated().await;
        let home = household(db.db(), "State caller").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let id = mine(db.db(), home, &alice).await;
        share_file(
            db.db(),
            home,
            &alice,
            file_of(db.db(), home, id).await,
            &bob,
        )
        .await;
        let (a, b) = (
            gateway_app(db.db(), alice.clone()),
            gateway_app(db.db(), bob.clone()),
        );

        let (status, _, body) = post(
            &a,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(ids(&a, "favourites").await, [global(id)]);
        assert!(ids(&b, "favourites").await.is_empty());
        assert_eq!(ids(&b, "timeline").await, [global(id)]);
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, false, false, 1))
        );
        assert_eq!(row(db.db(), home, &bob, id).await, None);
    }

    async fn file_of(db: &stube_db::Db, home: HouseholdId, id: Uuid) -> Uuid {
        let mut tx = begin(db, home).await;
        let file = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        file
    }

    #[tokio::test]
    async fn mixed_visibility_reports_not_found() {
        let db = migrated().await;
        let home = household(db.db(), "State mixed").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let visible = mine(db.db(), home, &bob).await;
        let private = mine(db.db(), home, &alice).await;
        let unknown = Uuid::now_v7();
        let app = gateway_app(db.db(), bob.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({
                "assets": [global(private), global(unknown), global(visible), global(private)],
                "favourite": true,
            }),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(private), "not-found".to_owned()),
                (global(unknown), "not-found".to_owned()),
                (global(visible), "updated".to_owned()),
            ]
        );
        assert_eq!(row(db.db(), home, &bob, private).await, None);
        assert_eq!(row(db.db(), home, &alice, private).await, None);
        assert_eq!(
            row(db.db(), home, &bob, visible).await,
            Some((true, false, false, 1))
        );
    }

    #[tokio::test]
    async fn trashed_withheld_clip_and_hidden_are_not_found() {
        let db = migrated().await;
        let home = household(db.db(), "State withheld").await;
        let alice = member(db.db(), home, "owner").await;
        let trashed = mine(db.db(), home, &alice).await;
        sql(
            db.db(),
            home,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1 AND $2 = $2",
            trashed,
            trashed,
        )
        .await;
        let hidden = mine(db.db(), home, &alice).await;
        sql(
            db.db(),
            home,
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             SELECT household_id, id, $2, true FROM m_photos.assets WHERE id = $1",
            hidden,
            alice.account_id().unwrap().uuid(),
        )
        .await;
        let (_, _, clip, _) = pair(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({
                "assets": [global(trashed), global(clip), global(hidden)],
                "favourite": true,
            }),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert!(
            statuses(&body)
                .iter()
                .all(|(_, status)| status == "not-found"),
            "{body}"
        );
        assert_eq!(row(db.db(), home, &alice, trashed).await, None);
        assert_eq!(row(db.db(), home, &alice, clip).await, None);
        assert_eq!(
            row(db.db(), home, &alice, hidden).await,
            Some((false, false, true, 1))
        );
    }

    #[tokio::test]
    async fn clip_only_viewer_can_favourite_clip() {
        let db = migrated().await;
        let home = household(db.db(), "State clip only").await;
        let owner = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let (still, _, clip, clip_file) = pair(db.db(), home, &owner).await;
        share_file(db.db(), home, &owner, clip_file, &friend).await;
        let app = gateway_app(db.db(), friend.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(clip), global(still)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(clip), "updated".to_owned()),
                (global(still), "not-found".to_owned()),
            ]
        );
        assert_eq!(
            row(db.db(), home, &friend, clip).await,
            Some((true, false, false, 1))
        );
        assert_eq!(row(db.db(), home, &friend, still).await, None);
    }

    #[tokio::test]
    async fn archive_moves_asset_out_of_timeline() {
        let db = migrated().await;
        let home = household(db.db(), "State archive").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        assert_eq!(ids(&app, "timeline").await, [global(id)]);

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "archived": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert!(ids(&app, "timeline").await.is_empty());
        assert_eq!(ids(&app, "archive").await, [global(id)]);
        let (_, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "archived": false}),
        )
        .await;
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(ids(&app, "timeline").await, [global(id)]);
    }

    fn link_principal(home: HouseholdId, object: Uuid) -> Principal {
        let _ = object;
        Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read", "photos:write"]
                .into_iter()
                .collect(),
        )
    }

    #[tokio::test]
    async fn link_principal_state_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "State link").await;
        let owner = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), link_principal(home, id));

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
        assert_eq!(row(db.db(), home, &owner, id).await, None);
    }

    #[tokio::test]
    async fn principal_without_account_state_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "State accountless").await;
        let owner = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &owner).await;
        let service = Principal::mint(
            PrincipalKind::Service,
            Jti::new("service"),
            ["core:read", "core:write", "photos:read", "photos:write"]
                .into_iter()
                .collect(),
        )
        .with_household_id(home);
        let app = gateway_app(db.db(), service);

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn retried_state_replays() {
        let db = migrated().await;
        stube_db::migrate::migrate(db.db(), &[stube_gateway::migrations()])
            .await
            .unwrap();
        let home = household(db.db(), "State replay").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let idempotency: Arc<dyn stube_sdk::Idempotency> = Arc::new(
            stube_gateway::PgIdempotency::new(
                db.db().clone(),
                Arc::new(stube_testkit::fakes::NoSealer),
            )
            .unwrap(),
        );
        let app = gateway_app_idempotent(db.db(), alice.clone(), false, idempotency);
        let body = serde_json::json!({"assets": [global(id)], "favourite": true}).to_string();

        let first = post_with(&app, &body, Some("retry-1")).await;
        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        sql(
            db.db(),
            home,
            "UPDATE m_photos.asset_account_state SET favourite = false WHERE asset_id = $1 AND $2 = $2",
            id,
            id,
        )
        .await;
        let again = post_with(&app, &body, Some("retry-1")).await;

        assert_eq!(again.0, http::StatusCode::OK);
        assert_eq!(again.2, first.2);
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(
            row(db.db(), home, &alice, id).await.map(|row| row.0),
            Some(false)
        );
    }

    #[tokio::test]
    async fn state_change_publishes_no_event() {
        // The test context declares no `events` capability, so a publish would fail the
        // request; the change still succeeds.
        let db = migrated().await;
        let home = household(db.db(), "State events").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice);

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
    }

    #[tokio::test]
    async fn state_change_moves_bucket_etag_for_caller_only() {
        let db = migrated().await;
        let home = household(db.db(), "State etag").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let id = mine(db.db(), home, &alice).await;
        share_file(
            db.db(),
            home,
            &alice,
            file_of(db.db(), home, id).await,
            &bob,
        )
        .await;
        let (a, b) = (
            gateway_app(db.db(), alice.clone()),
            gateway_app(db.db(), bob),
        );
        let (before_a, before_b) = (etag(&a, "timeline").await, etag(&b, "timeline").await);

        let (status, _, body) = post(
            &a,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_ne!(etag(&a, "timeline").await, before_a);
        assert_eq!(etag(&b, "timeline").await, before_b);
    }

    #[tokio::test]
    async fn unchanged_value_keeps_version() {
        let db = migrated().await;
        let home = household(db.db(), "State unchanged").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        let request = serde_json::json!({"assets": [global(id)], "favourite": true});
        post(&app, request.clone()).await;
        let before = etag(&app, "timeline").await;

        let (status, _, body) = post(&app, request).await;
        let (_, _, noop) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": false, "archived": false}),
        )
        .await;
        post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(statuses(&noop), [(global(id), "updated".to_owned())]);
        // false -> true again after the no-op above is one real change; the repeat was none.
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, false, false, 3))
        );
        assert_ne!(etag(&app, "timeline").await, before);
    }

    #[tokio::test]
    async fn validation_problems() {
        let db = migrated().await;
        let home = household(db.db(), "State validation").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice);
        let many: Vec<String> = (0..501).map(|_| global(Uuid::now_v7())).collect();
        let cases: [(serde_json::Value, &[&str]); 8] = [
            (
                serde_json::json!({"assets": many, "favourite": true}),
                &["/assets"],
            ),
            (
                serde_json::json!({"assets": [], "favourite": true}),
                &["/assets"],
            ),
            (serde_json::json!({"assets": [global(id)]}), &[""]),
            (
                serde_json::json!({"assets": [global(id)], "hidden": true}),
                &["/hidden"],
            ),
            (
                serde_json::json!({"assets": [global(id)], "favourite": true, "colour": 1}),
                &["/colour"],
            ),
            (
                serde_json::json!({"assets": [global(id), format!("stube:files:file:{}", Uuid::now_v7())], "favourite": true}),
                &["/assets/1"],
            ),
            (
                serde_json::json!({"assets": [global(id), "stube:photos:asset:nope", global(id), 7], "favourite": true}),
                &["/assets/1", "/assets/3"],
            ),
            (serde_json::json!({"assets": "x", "favourite": true}), &[""]),
        ];

        for (request, expected) in cases {
            let (status, _, body) = post(&app, request.clone()).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{request}: {body}");
            assert_eq!(body["type"], "urn:stube:problem:validation", "{request}");
            assert_eq!(pointers(&body), expected, "{request}: {body}");
        }
        let (status, _, body) = post_with(&app, "not json", None).await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
    }

    #[tokio::test]
    async fn other_household_assets_are_not_found() {
        let db = migrated().await;
        let one = household(db.db(), "State one").await;
        let two = household(db.db(), "State two").await;
        let alice = member(db.db(), one, "owner").await;
        let carol = member(db.db(), two, "owner").await;
        let theirs = mine(db.db(), two, &carol).await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(theirs)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(theirs), "not-found".to_owned())]);
        assert_eq!(row(db.db(), two, &carol, theirs).await, None);
    }
}
