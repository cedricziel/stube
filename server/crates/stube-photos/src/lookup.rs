#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::Jti;
    use stube_sdk::{HouseholdId, Principal};
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::http::tests::{account, asset, gateway_app, live_photo};
    use crate::test_support::{begin, engine, household, member, migrated};

    type Response = (http::StatusCode, serde_json::Value);

    /// The 64 hex digits of one repeated byte.
    fn hash(byte: u8) -> String {
        format!("{byte:02x}").repeat(32)
    }

    async fn lookup_as(app: &axum::Router, bearer: Option<&str>, body: &str) -> Response {
        let mut request = http::Request::builder()
            .method(http::Method::POST)
            .uri("/api/photos/v1/assets/lookup")
            .header(http::header::CONTENT_TYPE, "application/json");
        if let Some(bearer) = bearer {
            request = request.header(http::header::AUTHORIZATION, format!("Bearer {bearer}"));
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
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, value)
    }

    async fn lookup(app: &axum::Router, hashes: &[String]) -> Response {
        lookup_as(
            app,
            Some("timeline-test"),
            &serde_json::json!({ "blake3": hashes }).to_string(),
        )
        .await
    }

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    /// An asset `owner` can see in the library, whose content hash is `blake3`.
    async fn hashed(db: &stube_db::Db, home: HouseholdId, owner: &Principal, blake3: &str) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = asset(&mut tx, owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        set_hash(db, home, id, blake3).await;
        id
    }

    async fn set_hash(db: &stube_db::Db, home: HouseholdId, id: Uuid, blake3: &str) {
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET content_blake3 = decode($2, 'hex') WHERE id = $1")
            .bind(id)
            .bind(blake3)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn sql(db: &stube_db::Db, home: HouseholdId, id: Uuid, statement: &'static str) {
        let mut tx = begin(db, home).await;
        sqlx::query(statement)
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn grant(
        db: &stube_db::Db,
        home: HouseholdId,
        actor: &Principal,
        tuples: Vec<(ObjectRef, &str, SubjectRef)>,
    ) {
        let mut tx = begin(db, home).await;
        let writes: Vec<_> = tuples
            .into_iter()
            .map(|(object, relation, subject)| {
                TupleWrite::permanent(TupleKey::new(object, relation, subject))
            })
            .collect();
        engine().write(&mut tx, actor, &writes, &[]).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn lookup_maps_visible_blake3_only() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup visible").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let backed_up = hashed(db.db(), home, &mine, &hash(0xa1)).await;
        hashed(db.db(), home, &admin, &hash(0xb2)).await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(
            &app,
            &[
                hash(0xa1).to_uppercase(),
                hash(0xb2).to_uppercase(),
                hash(0xc3),
                hash(0xa1),
            ],
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0xa1): global(backed_up) } })
        );
    }

    #[tokio::test]
    async fn lookup_empty_list_is_empty_map() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup empty").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {} }));
    }

    #[tokio::test]
    async fn lookup_over_1000_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup many").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);
        let many =
            |count: usize| -> Vec<String> { (0..count).map(|n| format!("{n:064x}")).collect() };

        let (status, body) = lookup(&app, &many(1000)).await;
        assert_eq!(status, http::StatusCode::OK, "1000 is allowed: {body}");

        let (status, body) = lookup(&app, &many(1001)).await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:validation");
    }

    #[tokio::test]
    async fn lookup_malformed_hash_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup malformed").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);

        let (status, body) =
            lookup(&app, &[hash(1), "abc".to_owned(), "zz".repeat(32), hash(2)]).await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:validation");
        let pointers: Vec<_> = body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["pointer"].as_str().unwrap())
            .collect();
        assert_eq!(pointers, ["/blake3/1", "/blake3/2"]);

        for raw in [
            "{}",
            r#"{"blake3": "nope"}"#,
            r#"{"blake3": [1]}"#,
            "not json",
        ] {
            let (status, body) = lookup_as(&app, Some("timeline-test"), raw).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{raw}: {body}");
            assert_eq!(body["type"], "urn:stube:problem:validation", "{raw}");
        }
    }

    #[tokio::test]
    async fn lookup_ignores_album_only_access() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup album").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let in_album = hashed(db.db(), home, &admin, &hash(0xd1)).await;
        let shared = hashed(db.db(), home, &admin, &hash(0xd2)).await;
        let album = Uuid::now_v7();
        grant(
            db.db(),
            home,
            &admin,
            vec![
                (
                    ObjectRef::new("photos/album", album),
                    "owner",
                    account(&admin),
                ),
                (
                    ObjectRef::new("photos/album", album),
                    "viewer",
                    account(&mine),
                ),
                (
                    ObjectRef::new("photos/asset", in_album),
                    "in_album",
                    SubjectRef::new("photos/album", album),
                ),
                (
                    ObjectRef::new("photos/asset", shared),
                    "viewer",
                    account(&mine),
                ),
            ],
        )
        .await;
        let mut tx = begin(db.db(), home).await;
        for id in [in_album, shared] {
            let object = ObjectRef::new("photos/asset", id);
            assert!(
                engine()
                    .check(&mut tx, &mine, "view", &object)
                    .await
                    .unwrap()
            );
            assert!(
                !engine()
                    .check(&mut tx, &mine, "library", &object)
                    .await
                    .unwrap()
            );
        }
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0xd1), hash(0xd2)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {} }));
    }

    #[tokio::test]
    async fn lookup_omits_trashed_clip_and_hidden() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup omitted").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let kept = hashed(db.db(), home, &mine, &hash(0xe0)).await;
        let trashed = hashed(db.db(), home, &mine, &hash(0xe1)).await;
        sql(
            db.db(),
            home,
            trashed,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;
        let (_, clip, _) = live_photo(db.db(), home, &mine).await;
        set_hash(db.db(), home, clip, &hash(0xe2)).await;
        let hidden = hashed(db.db(), home, &mine, &hash(0xe3)).await;
        let hidden_elsewhere = hashed(db.db(), home, &mine, &hash(0xe4)).await;
        let mut tx = begin(db.db(), home).await;
        for (id, who) in [(hidden, &mine), (hidden_elsewhere, &admin)] {
            sqlx::query(
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 hidden) VALUES (core.current_household(), $1, $2, true)",
            )
            .bind(id)
            .bind(who.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &(0xe0..=0xe4).map(hash).collect::<Vec<_>>()).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": {
                hash(0xe0): global(kept),
                hash(0xe4): global(hidden_elsewhere),
            } })
        );
    }

    #[tokio::test]
    async fn lookup_duplicate_content_returns_oldest_visible() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup duplicates").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let same = hash(0xf0);
        let not_mine = hashed(db.db(), home, &admin, &same).await;
        let first = hashed(db.db(), home, &mine, &same).await;
        let second = hashed(db.db(), home, &mine, &same).await;
        assert!(not_mine < first && first < second);
        let app = gateway_app(db.db(), mine);

        let (_, body) = lookup(&app, std::slice::from_ref(&same)).await;
        assert_eq!(body["found"][&same], global(first));

        sql(
            db.db(),
            home,
            first,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;
        let (_, body) = lookup(&app, std::slice::from_ref(&same)).await;
        assert_eq!(body["found"][&same], global(second));
    }

    #[tokio::test]
    async fn lookup_other_household_is_absent() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup home").await;
        let elsewhere = household(db.db(), "Lookup elsewhere").await;
        let mine = member(db.db(), home, "member").await;
        let stranger = member(db.db(), elsewhere, "owner").await;
        hashed(db.db(), elsewhere, &stranger, &hash(0x77)).await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0x77)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {} }));
    }

    #[tokio::test]
    async fn lookup_link_principal_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup link").await;
        let owner = member(db.db(), home, "owner").await;
        let id = hashed(db.db(), home, &owner, &hash(0x55)).await;
        let link = Uuid::now_v7();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(id)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        grant(
            db.db(),
            home,
            &owner,
            vec![(
                ObjectRef::new("photos/asset", id),
                "viewer",
                SubjectRef::new("core/link", link),
            )],
        )
        .await;
        let principal = Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", link).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );
        let app = gateway_app(db.db(), principal);

        let (status, body) = lookup(&app, &[hash(0x55)]).await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn lookup_anonymous_is_401_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup anonymous").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup_as(&app, None, r#"{"blake3": []}"#).await;

        assert_eq!(status, http::StatusCode::UNAUTHORIZED, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:unauthenticated");
    }

    #[test]
    fn lookup_route_is_a_read_post_in_the_contract() {
        let routes = crate::http::routes();
        let route = routes
            .iter()
            .find(|route| route.path == "/assets/lookup")
            .expect("the lookup route exists");

        assert_eq!(route.method, http::Method::POST);
        assert_eq!(route.meta.scope, stube_sdk::route::ScopeLevel::Read);
        assert_eq!(route.meta.idempotency, stube_sdk::IdempotencyMode::None);
        let operation = serde_json::to_value(&route.op).unwrap();
        assert_eq!(operation["operationId"], "lookupAssets");
        assert_eq!(
            operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/PhotosLookupRequest"
        );
        assert!(route.components.schemas.contains_key("PhotosLookupResult"));
        for status in ["200", "400", "403"] {
            assert!(
                operation["responses"][status].is_object(),
                "documents {status}"
            );
        }
    }
}
