//! Object resolvers (files task 16.1, design D17).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{begin, context, file_with_content, home, household, linked_folder, member, migrated};
use stube_sdk::{GlobalId, ObjectResolver, TxScope};
use uuid::Uuid;

fn gid(kind: &str, id: Uuid) -> GlobalId {
    GlobalId::from_parts("files", kind, id).unwrap()
}

#[tokio::test]
async fn resolve_pdf_returns_title_mime_and_deep_link() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let id = file_with_content(
            &mut tx,
            space,
            root,
            "report.pdf",
            &[7; 32],
            Some("application/pdf"),
            42,
        )
        .await;
        tx.commit().await.unwrap();
        id
    };
    let scope = TxScope::from_principal(&alice).unwrap();

    let summaries = stube_files::resolvers::FileResolver
        .resolve(&ctx, &scope, &[gid("file", file)])
        .await
        .unwrap();

    assert_eq!(summaries.len(), 1);
    let summary = &summaries[0];
    assert_eq!(summary.title, "report.pdf");
    assert_eq!(summary.r#type, "files/file");
    assert_eq!(summary.mime.as_deref(), Some("application/pdf"));
    assert_eq!(
        summary.deep_link,
        format!("/files/file/stube:files:file:{file}")
    );
    assert_eq!(summary.icon, "file-text");
    assert_eq!(summary.subtitle.as_deref(), Some("Home"));
}

#[tokio::test]
async fn resolve_folder_matches_copied_link() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    let folder = linked_folder(&mut tx, &alice, space, root, "Reports").await;
    tx.commit().await.unwrap();

    let scope = TxScope::from_principal(&alice).unwrap();
    let summaries = stube_files::resolvers::FolderResolver
        .resolve(&ctx, &scope, &[gid("folder", folder)])
        .await
        .unwrap();

    assert_eq!(summaries.len(), 1);
    assert_eq!(
        summaries[0].deep_link,
        format!("/files/folder/stube:files:folder:{folder}")
    );
}

#[tokio::test]
async fn resolve_trashed_node_is_not_found() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, file) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Old").await;
        let file = file_with_content(
            &mut tx,
            space,
            folder,
            "inside.txt",
            &[1; 32],
            Some("text/plain"),
            1,
        )
        .await;
        tx.commit().await.unwrap();
        (folder, file)
    };
    {
        let mut tx = begin(db.db(), h).await;
        sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
            .bind(folder)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let scope = TxScope::from_principal(&alice).unwrap();

    let summaries = stube_files::resolvers::FileResolver
        .resolve(&ctx, &scope, &[gid("file", file)])
        .await
        .unwrap();

    assert!(summaries.is_empty(), "a trashed node has no summary");
}

#[tokio::test]
async fn resolve_guest_does_not_learn_an_invisible_space_name() {
    use common::{account_of, grant};
    use stube_sdk::authz::{ObjectRef, SubjectRef};

    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let guest = member(db.db(), h, "guest").await;
    let ctx = context(db.db());
    let (space, root, file) = {
        let mut tx = begin(db.db(), h).await;
        let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
        sqlx::query(
            "INSERT INTO m_files.spaces (household_id, id, kind, name, name_key, root_id) \
             VALUES (core.current_household(), $1, 'shared', 'Family', 'family', $2)",
        )
        .bind(space)
        .bind(root)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
             VALUES (core.current_household(), $1, 'folder', $2, 'Family', 'family', 'managed')",
        )
        .bind(root)
        .bind(space)
        .execute(tx.conn())
        .await
        .unwrap();
        // A members-only space root: the guest cannot view it.
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", root),
                "viewer",
                SubjectRef::new("core/household", h.uuid()).with_relation("edit"),
            )],
        )
        .await;
        let file = common::linked_file(&mut tx, &alice, space, root, "report.pdf").await;
        // The guest is granted view on the file alone.
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/file", file),
                "viewer",
                account_of(&guest),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (space, root, file)
    };
    let _ = (space, root);
    let scope = TxScope::from_principal(&guest).unwrap();

    let summaries = stube_files::resolvers::FileResolver
        .resolve(&ctx, &scope, &[gid("file", file)])
        .await
        .unwrap();

    assert_eq!(summaries.len(), 1);
    assert_eq!(
        summaries[0].subtitle, None,
        "the invisible space's name must not leak"
    );
}

/// `created_by` and `modified_by` of a managed node, and whether Alice reads that somebody
/// else added or changed it.
#[tokio::test]
async fn somebody_elses_file_is_marked() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let me = Some(alice.account_id().unwrap().uuid());
    let other = Some(Uuid::now_v7());
    let mut tx = begin(db.db(), h).await;
    let mut files = Vec::new();
    for (n, (created_by, modified_by, by_others)) in [
        (me, None, false),
        (me, me, false),
        (other, None, true),
        (me, other, true),
        // Sent in through a link, by someone without an account.
        (None, None, true),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("{n}.txt");
        let id = file_with_content(&mut tx, space, root, &name, &[1; 32], None, 1).await;
        sqlx::query("UPDATE m_files.nodes SET created_by = $2, modified_by = $3 WHERE id = $1")
            .bind(id)
            .bind(created_by)
            .bind(modified_by)
            .execute(tx.conn())
            .await
            .unwrap();
        files.push((gid("file", id), by_others));
    }
    tx.commit().await.unwrap();
    let ids: Vec<GlobalId> = files.iter().map(|(id, _)| id.clone()).collect();

    let summaries = stube_files::resolvers::FileResolver
        .resolve(&ctx, &TxScope::from_principal(&alice).unwrap(), &ids)
        .await
        .unwrap();

    let marked: Vec<_> = summaries.into_iter().map(|s| (s.id, s.by_others)).collect();
    assert_eq!(marked, files);
}
