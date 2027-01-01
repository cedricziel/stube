//! Object resolvers (files task 16.1, design D17).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{
    account_of, begin, context, file_with_content, grant, home, household, linked_file,
    linked_folder, member, migrated,
};
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::{
    GlobalId, HouseholdId, HouseholdTx, ModuleCtx, ObjectResolver, ObjectSummary, Principal,
    SharedSpace, TxScope,
};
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
    assert_eq!(summary.icon, "file-pdf");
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
        let file = linked_file(&mut tx, &alice, space, root, "report.pdf").await;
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

/// The subtitle `who` reads for the node `id`.
async fn subtitle(ctx: &ModuleCtx, who: &Principal, kind: &str, id: Uuid) -> Option<String> {
    seen(ctx, who, kind, id).await.subtitle
}

/// Whether the path `who` reads for the node `id` starts in their own space.
async fn own(ctx: &ModuleCtx, who: &Principal, kind: &str, id: Uuid) -> bool {
    seen(ctx, who, kind, id).await.in_own_space
}

async fn seen(ctx: &ModuleCtx, who: &Principal, kind: &str, id: Uuid) -> ObjectSummary {
    let scope = TxScope::from_principal(who).unwrap();
    let ids = [gid(kind, id)];
    let mut found = match kind {
        "file" => stube_files::resolvers::FileResolver.resolve(ctx, &scope, &ids),
        "folder" => stube_files::resolvers::FolderResolver.resolve(ctx, &scope, &ids),
        _ => stube_files::resolvers::MountResolver.resolve(ctx, &scope, &ids),
    }
    .await
    .unwrap();
    assert_eq!(found.len(), 1, "{kind} {id} resolves");
    found.remove(0)
}

/// Alice's `Home/Contracts/Flat/2026/lease.pdf`.
struct Nested {
    db: TestDb,
    ctx: ModuleCtx,
    household: HouseholdId,
    alice: Principal,
    bob: Principal,
    space: Uuid,
    root: Uuid,
    contracts: Uuid,
    flat: Uuid,
    year: Uuid,
    lease: Uuid,
}

async fn nested() -> Nested {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    let contracts = linked_folder(&mut tx, &alice, space, root, "Contracts").await;
    let flat = linked_folder(&mut tx, &alice, space, contracts, "Flat").await;
    let year = linked_folder(&mut tx, &alice, space, flat, "2026").await;
    let lease = linked_file(&mut tx, &alice, space, year, "lease.pdf").await;
    tx.commit().await.unwrap();
    Nested {
        db,
        ctx,
        household: h,
        alice,
        bob,
        space,
        root,
        contracts,
        flat,
        year,
        lease,
    }
}

impl Nested {
    async fn share_with_bob(&self, kind: &str, id: Uuid) {
        let mut tx = begin(self.db.db(), self.household).await;
        grant(
            &mut tx,
            &self.alice,
            vec![(
                ObjectRef::new(format!("files/{kind}"), id),
                "viewer",
                account_of(&self.bob),
            )],
        )
        .await;
        tx.commit().await.unwrap();
    }
}

/// A shared space called `name` that every member may view: its id and its root.
async fn shared_space(tx: &mut HouseholdTx, n: &Nested, name: &str) -> (Uuid, Uuid) {
    let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_files.spaces (household_id, id, kind, name, name_key, root_id) \
         VALUES (core.current_household(), $1, 'shared', $2, lower($2), $3)",
    )
    .bind(space)
    .bind(name)
    .bind(root)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
         VALUES (core.current_household(), $1, 'folder', $2, $3, lower($3), 'managed')",
    )
    .bind(root)
    .bind(space)
    .bind(name)
    .execute(tx.conn())
    .await
    .unwrap();
    grant(
        tx,
        &n.alice,
        vec![(
            ObjectRef::new("files/folder", root),
            "viewer",
            SubjectRef::new("core/household", n.household.uuid()).with_relation("edit"),
        )],
    )
    .await;
    (space, root)
}

#[tokio::test]
async fn an_own_file_three_folders_deep_shows_its_whole_path() {
    let n = nested().await;

    assert_eq!(
        subtitle(&n.ctx, &n.alice, "file", n.lease).await.as_deref(),
        Some("Home › Contracts › Flat › 2026")
    );
    assert_eq!(
        subtitle(&n.ctx, &n.alice, "folder", n.flat)
            .await
            .as_deref(),
        Some("Home › Contracts")
    );
    assert_eq!(
        subtitle(&n.ctx, &n.alice, "folder", n.root)
            .await
            .as_deref(),
        Some("Home")
    );
}

#[tokio::test]
async fn in_a_shared_folder_no_name_above_the_share_shows() {
    let n = nested().await;
    n.share_with_bob("folder", n.flat).await;

    assert_eq!(
        subtitle(&n.ctx, &n.bob, "file", n.lease).await.as_deref(),
        Some("Flat › 2026")
    );
    assert_eq!(subtitle(&n.ctx, &n.bob, "folder", n.flat).await, None);
}

#[tokio::test]
async fn only_the_own_space_of_the_caller_is_marked() {
    let n = nested().await;
    for (kind, id) in [("file", n.lease), ("folder", n.flat), ("folder", n.root)] {
        assert!(own(&n.ctx, &n.alice, kind, id).await, "{kind} {id}");
    }

    n.share_with_bob("folder", n.flat).await;
    assert!(!own(&n.ctx, &n.bob, "file", n.lease).await);

    // All of Alice's space is shared: the path starts at its root, but not in Bob's space.
    n.share_with_bob("folder", n.root).await;
    assert_eq!(
        subtitle(&n.ctx, &n.bob, "file", n.lease).await.as_deref(),
        Some("Shared files › Contracts › Flat › 2026")
    );
    for (kind, id) in [("file", n.lease), ("folder", n.root)] {
        assert!(!own(&n.ctx, &n.bob, kind, id).await, "{kind} {id}");
    }
}

#[tokio::test]
async fn somebody_elses_space_says_whose_it_is_and_how_far_down() {
    let n = nested().await;
    n.share_with_bob("folder", n.root).await;
    let alice = n.alice.account_id();

    let lease = seen(&n.ctx, &n.bob, "file", n.lease).await;
    let folders = ["Contracts", "Flat", "2026"].map(str::to_owned).to_vec();
    assert_eq!(lease.shared_space, Some(SharedSpace::new(alice, folders)));
    let contracts = seen(&n.ctx, &n.bob, "folder", n.contracts).await;
    assert_eq!(
        contracts.shared_space,
        Some(SharedSpace::new(alice, Vec::new()))
    );
    assert_eq!(contracts.subtitle.as_deref(), Some("Shared files"));

    let whole = seen(&n.ctx, &n.bob, "folder", n.root).await;
    assert_eq!(whole.shared_space, Some(SharedSpace::itself(alice)));
    assert_eq!(whole.title, "Shared files");
    assert_eq!(whole.subtitle, None);

    for (kind, id) in [("file", n.lease), ("folder", n.root)] {
        assert_eq!(seen(&n.ctx, &n.alice, kind, id).await.shared_space, None);
    }
}

#[tokio::test]
async fn a_space_nobody_owns_any_more_names_nobody() {
    let n = nested().await;
    n.share_with_bob("folder", n.root).await;
    let mut tx = begin(n.db.db(), n.household).await;
    sqlx::query("UPDATE m_files.spaces SET orphaned_from = account_id, account_id = NULL, name = 'Home of Alice' WHERE id = $1")
        .bind(n.space)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let whole = seen(&n.ctx, &n.bob, "folder", n.root).await;
    assert_eq!(whole.shared_space, Some(SharedSpace::itself(None)));
    assert_eq!(whole.title, "Shared files");
}

#[tokio::test]
async fn a_shared_space_named_home_is_not_the_own_space() {
    let n = nested().await;
    let file = {
        let mut tx = begin(n.db.db(), n.household).await;
        let (space, root) = shared_space(&mut tx, &n, "Home").await;
        let file = linked_file(&mut tx, &n.alice, space, root, "plan.pdf").await;
        tx.commit().await.unwrap();
        file
    };

    for who in [&n.alice, &n.bob] {
        let seen = seen(&n.ctx, who, "file", file).await;
        assert_eq!(seen.subtitle.as_deref(), Some("Home"));
        assert!(!seen.in_own_space);
    }
}

#[tokio::test]
async fn a_single_shared_file_has_no_subtitle() {
    let n = nested().await;
    n.share_with_bob("file", n.lease).await;

    assert_eq!(subtitle(&n.ctx, &n.bob, "file", n.lease).await, None);
}

#[tokio::test]
async fn hits_resolved_together_keep_their_own_paths() {
    let n = nested().await;
    n.share_with_bob("folder", n.year).await;
    let other = {
        let mut tx = begin(n.db.db(), n.household).await;
        let other = linked_file(&mut tx, &n.alice, n.space, n.contracts, "other.pdf").await;
        tx.commit().await.unwrap();
        other
    };
    n.share_with_bob("file", other).await;

    let found = stube_files::resolvers::FileResolver
        .resolve(
            &n.ctx,
            &TxScope::from_principal(&n.bob).unwrap(),
            &[gid("file", other), gid("file", n.lease)],
        )
        .await
        .unwrap();

    let subtitles: Vec<_> = found.into_iter().map(|s| (s.id, s.subtitle)).collect();
    assert_eq!(
        subtitles,
        [
            (gid("file", other), None),
            (gid("file", n.lease), Some("2026".to_owned())),
        ]
    );
}

#[tokio::test]
async fn a_file_below_a_trashed_folder_does_not_resolve() {
    let n = nested().await;
    let mut tx = begin(n.db.db(), n.household).await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(n.contracts)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let found = stube_files::resolvers::FileResolver
        .resolve(
            &n.ctx,
            &TxScope::from_principal(&n.alice).unwrap(),
            &[gid("file", n.lease)],
        )
        .await
        .unwrap();

    assert_eq!(found, []);
}

#[tokio::test]
async fn a_mount_and_its_files_show_no_name_above_a_share() {
    let n = nested().await;
    let mount = Uuid::now_v7();
    let (folder, track) = {
        let mut tx = begin(n.db.db(), n.household).await;
        let folder = linked_folder(&mut tx, &n.alice, n.space, n.year, "Media").await;
        let track = linked_file(&mut tx, &n.alice, n.space, folder, "song.flac").await;
        sqlx::query(
            "INSERT INTO m_files.mounts (household_id, id, config_id, folder_id, state, \
             created_by) VALUES (core.current_household(), $1, 'host-media', $2, 'ready', $3)",
        )
        .bind(mount)
        .bind(folder)
        .bind(n.alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (folder, track)
    };

    assert_eq!(
        subtitle(&n.ctx, &n.alice, "mount", mount).await.as_deref(),
        Some("Home › Contracts › Flat › 2026")
    );
    assert_eq!(
        subtitle(&n.ctx, &n.alice, "file", track).await.as_deref(),
        Some("Home › Contracts › Flat › 2026 › Media")
    );

    n.share_with_bob("folder", folder).await;
    // Neither the folders above nor the name the host configured the mount under.
    assert_eq!(subtitle(&n.ctx, &n.bob, "mount", mount).await, None);
    assert_eq!(
        subtitle(&n.ctx, &n.bob, "file", track).await.as_deref(),
        Some("Media")
    );
}

#[tokio::test]
async fn a_group_space_is_named_only_to_who_may_view_its_root() {
    let n = nested().await;
    let guest = member(n.db.db(), n.household, "guest").await;
    let file = {
        let mut tx = begin(n.db.db(), n.household).await;
        let (space, root) = shared_space(&mut tx, &n, "Family").await;
        let taxes = linked_folder(&mut tx, &n.alice, space, root, "Taxes").await;
        let deep = linked_folder(&mut tx, &n.alice, space, taxes, "2025").await;
        let file = linked_file(&mut tx, &n.alice, space, deep, "return.pdf").await;
        grant(
            &mut tx,
            &n.alice,
            vec![(
                ObjectRef::new("files/folder", deep),
                "viewer",
                account_of(&guest),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        file
    };

    assert_eq!(
        subtitle(&n.ctx, &n.alice, "file", file).await.as_deref(),
        Some("Family › Taxes › 2025")
    );
    assert_eq!(
        subtitle(&n.ctx, &guest, "file", file).await.as_deref(),
        Some("2025")
    );
}
