//! A member can stop a copy before publishing into a newly shared Home folder.

pub mod common;

use common::{
    account_of, app, begin, call, call_with, context, grant, home, household, linked_folder,
    member, migrated,
};
use http::{Method, StatusCode};
use serde_json::json;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use uuid::Uuid;

#[tokio::test]
async fn private_create_rest_replay() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_, root) = home(&ctx, &owner).await;
    let router = app(&db, ctx, owner, "token");
    let path = format!("/api/files/v1/nodes/{root}?private_home_only=true");
    let (status, headers, _) =
        call_with(router.clone(), Method::GET, &path, "token", None, &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["stube-private-home"], "true");
    let body = json!({"parent": format!("stube:files:folder:{root}"), "name":"Holiday", "private_home_only":true}).to_string();
    let create = || {
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/folders",
            "token",
            Some("\"trial\""),
            Some(&body),
        )
    };
    let invalid = body.replace("files:folder:", "files:file:");
    assert_eq!(
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/folders",
            "token",
            None,
            Some(&invalid)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let first = create().await;
    assert_eq!(first.0, StatusCode::CREATED, "{first:?}");
    assert_eq!(create().await, first);
}

#[tokio::test]
async fn shared_parent_blocks_resume() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let reader = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &owner).await;
    let mut tx = begin(db.db(), h).await;
    let parent = linked_folder(&mut tx, &owner, space, root, "Trip").await;
    grant(
        &mut tx,
        &owner,
        vec![(
            ObjectRef::new("files/folder", root),
            "viewer",
            account_of(&reader),
        )],
    )
    .await;
    tx.commit().await.unwrap();
    let router = app(&db, ctx, owner, "token");
    let path = format!("/api/files/v1/nodes/{parent}?private_home_only=true");
    let result = call(router, Method::GET, &path, "token", None, None).await;
    assert_eq!(result.0, StatusCode::FORBIDDEN);
    assert_eq!(result.1["type"], "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn share_during_copy_refuses_publish() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let reader = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &owner).await;
    let router = app(&db, ctx, owner.clone(), "token");
    let mut tx = begin(db.db(), h).await;
    let parent = linked_folder(&mut tx, &owner, space, root, "Trip").await;
    let group = Uuid::now_v7();
    grant(
        &mut tx,
        &owner,
        vec![(
            ObjectRef::new("files/folder", root),
            "viewer",
            SubjectRef::new("core/group", group).with_relation("member"),
        )],
    )
    .await;
    tx.commit().await.unwrap();

    let mut tx = begin(db.db(), h).await;
    grant(
        &mut tx,
        &owner,
        vec![(
            ObjectRef::new("core/group", group),
            "member",
            account_of(&reader),
        )],
    )
    .await;
    let mut body = json!({"parent": format!("stube:files:folder:{parent}"), "name":"Picture", "private_home_only":true});
    for endpoint in ["folders", "files"] {
        if endpoint == "files" {
            body["blob"] = json!("ab".repeat(32));
        }
        let route = format!("/api/files/v1/{endpoint}");
        let key = format!("\"{endpoint}\"");
        let encoded = body.to_string();
        let request = call(
            router.clone(),
            Method::POST,
            &route,
            "token",
            Some(&key),
            Some(&encoded),
        );
        tokio::pin!(request);
        if endpoint == "folders" {
            assert!(
                tokio::time::timeout(std::time::Duration::from_millis(150), &mut request)
                    .await
                    .is_err()
            );
            tx.commit().await.unwrap();
            tx = begin(db.db(), h).await;
        }
        let result = request.await;
        assert_eq!(result.0, StatusCode::FORBIDDEN, "{result:?}");
        assert_eq!(result.1["type"], "urn:stube:problem:forbidden");
    }
}

#[tokio::test]
async fn link_blocks_private_creation_but_ordinary_creation_still_works() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_, root) = home(&ctx, &owner).await;
    let link = Uuid::now_v7();
    let mut tx = begin(db.db(), h).await;
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
           token_hash, expires_at, created_by) \
         VALUES ($1, core.current_household(), 'files/folder', $2, 'viewer', $3, \
                 now() + interval '1 day', $1)",
    )
    .bind(link)
    .bind(root)
    .bind(link.as_bytes().as_slice())
    .execute(tx.conn())
    .await
    .unwrap();
    grant(
        &mut tx,
        &owner,
        vec![(
            ObjectRef::new("files/folder", root),
            "viewer",
            SubjectRef::new("core/link", link),
        )],
    )
    .await;
    tx.commit().await.unwrap();
    let router = app(&db, ctx, owner, "token");
    let mut body = json!({"parent": format!("stube:files:folder:{root}"), "name":"New", "private_home_only":true});
    for expected in [StatusCode::FORBIDDEN, StatusCode::CREATED] {
        let reply = call(
            router.clone(),
            Method::POST,
            "/api/files/v1/folders",
            "token",
            None,
            Some(&body.to_string()),
        )
        .await;
        assert_eq!(reply.0, expected, "{reply:?}");
        body.as_object_mut().unwrap().remove("private_home_only");
    }
}

#[tokio::test]
async fn move_locks_path_before_private_create_checks_readers() {
    use stube_sdk::db::sqlx;
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let reader = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &owner).await;
    let mut tx = begin(db.db(), h).await;
    let parent = linked_folder(&mut tx, &owner, space, root, "Trip").await;
    tx.commit().await.unwrap();

    let mut moving = begin(db.db(), h).await;
    sqlx::query("SELECT id FROM m_files.nodes WHERE id=$1 FOR UPDATE")
        .bind(parent)
        .execute(moving.conn())
        .await
        .unwrap();
    let router = app(&db, ctx, owner.clone(), "token");
    let request = tokio::spawn(async move {
        let body = json!({"parent": format!("stube:files:folder:{parent}"), "name":"New", "private_home_only":true});
        call(
            router,
            Method::POST,
            "/api/files/v1/folders",
            "token",
            None,
            Some(&body.to_string()),
        )
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert!(!request.is_finished());
    grant(
        &mut moving,
        &owner,
        vec![(
            ObjectRef::new("files/folder", parent),
            "viewer",
            account_of(&reader),
        )],
    )
    .await;
    moving.commit().await.unwrap();
    assert_eq!(request.await.unwrap().0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn private_create_never_adopts_an_unsettled_file() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &owner).await;
    let mut tx = begin(db.db(), h).await;
    let id = common::linked_file(&mut tx, &owner, space, root, "Pending").await;
    sqlx::query("UPDATE m_files.nodes SET size=0, media_type=NULL WHERE id=$1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let router = app(&db, ctx, owner, "token");
    let body = json!({"parent": format!("stube:files:folder:{root}"), "name":"Pending", "blob":"00".repeat(32),"private_home_only":true});
    let result = call(
        router,
        Method::POST,
        "/api/files/v1/files",
        "token",
        None,
        Some(&body.to_string()),
    )
    .await;
    assert_eq!(result.0, StatusCode::CONFLICT, "{result:?}");
    assert_eq!(result.1["type"], "urn:stube:problem:files:name-conflict");
}

#[tokio::test]
async fn guarded_upload_replays_with_expected_hash_and_time() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let storage = common::Storage::unlimited(db.db());
    let ctx = common::context_with(db.db(), storage.handle());
    let (_, root) = home(&ctx, &owner).await;
    let hash = storage.upload(&owner, b"synthetic picture", None).await;
    let router = app(&db, ctx, owner, "token");
    let body = json!({
        "parent": format!("stube:files:folder:{root}"),
        "name":"one.jpg", "blob":hash.to_string(),
        "private_home_only":true, "on_conflict":"fail", "modified_at":"2025-01-02T03:04:05Z"
    })
    .to_string();
    let create = || {
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/files",
            "token",
            Some("\"holiday-one\""),
            Some(&body),
        )
    };
    let invalid = body.replace("files:folder:", "files:file:");
    assert_eq!(
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/files",
            "token",
            None,
            Some(&invalid)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let first = create().await;
    assert_eq!(first.0, StatusCode::CREATED, "{first:?}");
    assert_eq!(first.1["blake3"], hash.to_string());
    assert_eq!(first.1["modified_at"], "2025-01-02T03:04:05Z");
    assert_eq!(create().await, first);
}

async fn unpublished_import_has_no_history(router: &axum::Router, id: Uuid, admin: &sqlx::PgPool) {
    let path = format!("/api/files/v1/files/{id}/versions");
    let (status, _) = call(router.clone(), Method::GET, &path, "token", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call_with(
        router.clone(),
        Method::POST,
        &format!("{path}/1/restore"),
        "token",
        Some("\"pending-restore\""),
        &[("if-match", "\"1\"")],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let pending = sqlx::query_scalar::<_, bool>(
        "SELECT guarded_version=0 AND content_version=1 AND NOT EXISTS
         (SELECT FROM m_files.previous_versions WHERE file_id=$1)
         FROM m_files.nodes WHERE id=$1",
    )
    .bind(id)
    .fetch_one(admin)
    .await;
    assert!(matches!(pending, Ok(true)), "{pending:?}");
}

#[tokio::test]
async fn interrupted_private_settlement() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let reader = member(db.db(), h, "member").await;
    let storage = common::Storage::unlimited(db.db());
    let ctx = common::context_with(db.db(), storage.handle());
    let (_, root) = home(&ctx, &owner).await;
    let hash = storage.upload(&owner, b"synthetic picture", None).await;
    let router = app(&db, ctx, owner.clone(), "token");
    let body = json!({"parent":format!("stube:files:folder:{root}"),"name":"one.jpg","blob":hash.to_string(),"private_home_only":true}).to_string();
    let create = |key| {
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/files",
            "token",
            Some(key),
            Some(&body),
        )
    };
    let admin = sqlx::PgPool::connect(db.admin_url()).await.unwrap();
    sqlx::query("ALTER TABLE m_files.nodes ADD CONSTRAINT pause_settlement CHECK (size = 0)")
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(
        create("\"first\"").await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    sqlx::query("ALTER TABLE m_files.nodes DROP CONSTRAINT pause_settlement")
        .execute(&admin)
        .await
        .unwrap();
    let mut tx = begin(db.db(), h).await;
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes WHERE name='one.jpg' AND size = 0 AND guarded_version=0",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    sqlx::query("UPDATE m_files.nodes SET version = version + 1 WHERE id=$1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(create("\"other\"").await.0, StatusCode::CONFLICT);
    let ordinary = body.replace("\"private_home_only\":true", "\"private_home_only\":false");
    assert_ne!(ordinary, body);
    assert_eq!(
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/files",
            "token",
            Some("\"ordinary\""),
            Some(&ordinary)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let recovered = create("\"first\"").await;
    assert_eq!(recovered.0, StatusCode::CREATED, "{recovered:?}");
    assert_eq!(recovered.1["id"], format!("stube:files:file:{id}"));
    assert_eq!(recovered.1["size"], 17);
    assert_eq!(create("\"first\"").await, recovered);
    // Before transaction-bound recovery the gateway saved the full response.
    sqlx::query("UPDATE core.idempotency_keys SET body=$1 WHERE status=201")
        .bind(serde_json::to_vec(&recovered.1).unwrap())
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(create("\"first\"").await, recovered);
    sqlx::query("UPDATE m_files.nodes SET version = version + 1 WHERE id=$1")
        .bind(id)
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(create("\"first\"").await.0, StatusCode::CONFLICT);
    let mut tx = begin(db.db(), h).await;
    grant(
        &mut tx,
        &owner,
        vec![(
            ObjectRef::new("files/folder", root),
            "viewer",
            account_of(&reader),
        )],
    )
    .await;
    tx.commit().await.unwrap();
    assert_eq!(create("\"first\"").await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn only_the_private_retry_can_publish_before_replacement() {
    let db = migrated().await;
    let h = household(db.db(), "Trial").await;
    let owner = member(db.db(), h, "member").await;
    let storage = common::Storage::unlimited(db.db());
    let ctx = common::context_with(db.db(), storage.handle());
    let (_, root) = home(&ctx, &owner).await;
    let hash = storage.upload(&owner, b"example", None).await;
    let next = storage.upload(&owner, b"replacement", None).await;
    let router = app(&db, ctx, owner, "token");
    let body = json!({
        "parent":format!("stube:files:folder:{root}"),"name":"trial.txt",
        "blob":hash.to_string(),"media_type":"text/csv","private_home_only":true
    })
    .to_string();
    let create = || {
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/files",
            "token",
            Some("\"create\""),
            Some(&body),
        )
    };
    let admin = sqlx::PgPool::connect(db.admin_url()).await.unwrap();
    sqlx::query("ALTER TABLE m_files.nodes ADD CONSTRAINT pause_settlement CHECK (size = 0)")
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(create().await.0, StatusCode::INTERNAL_SERVER_ERROR);
    sqlx::query("ALTER TABLE m_files.nodes DROP CONSTRAINT pause_settlement")
        .execute(&admin)
        .await
        .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes WHERE name='trial.txt' AND guarded_version=0",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    let path = format!("/api/files/v1/files/{id}/content");
    let payload = json!({"blob":next.to_string()}).to_string();
    let replace = || {
        call(
            router.clone(),
            Method::PUT,
            &path,
            "token",
            None,
            Some(&payload),
        )
    };
    assert_eq!(replace().await.0, StatusCode::NOT_FOUND);
    let ordinary = json!({"parent":format!("stube:files:folder:{root}"),"name":"trial.txt",
        "blob":next.to_string(),"on_conflict":"replace"})
    .to_string();
    assert_eq!(
        call(
            router.clone(),
            Method::POST,
            "/api/files/v1/files",
            "token",
            None,
            Some(&ordinary)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        common::send(
            router.clone(),
            Method::PUT,
            "/dav/files/home/trial.txt",
            "token",
            &[],
            Some(b"replacement")
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    unpublished_import_has_no_history(&router, id, &admin).await;
    assert_eq!(create().await.0, StatusCode::CREATED);
    let versions = format!("/api/files/v1/files/{id}/versions");
    let (status, history) = call(router.clone(), Method::GET, &versions, "token", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(history["previous"].is_null());
    assert_eq!(replace().await.0, StatusCode::OK);
    assert_eq!(create().await.0, StatusCode::CONFLICT);
    let previous: (i64, String) =
        sqlx::query_as("SELECT size,media_type FROM m_files.previous_versions WHERE file_id=$1")
            .bind(id)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(previous, (7, "text/csv".to_owned()));
}
