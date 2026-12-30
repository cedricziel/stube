//! Schema `m_files` (files tasks 4.1 to 4.3): the startup policy check accepts it, a
//! household sees only its own rows in all five tables, the row constraints hold and
//! managed siblings are unique by name key while live.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{begin, household, migrated, space};
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, invariants};
use stube_sdk::HouseholdId;
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

const TABLES: [&str; 6] = [
    "m_files.spaces",
    "m_files.nodes",
    "m_files.mounts",
    "m_files.dav_props",
    "m_files.dav_locks",
    "m_files.missing_nodes",
];

/// The mount of every external row in these tests.
const MOUNT: Uuid = Uuid::from_u128(1);

/// The columns of one node row that the tests vary.
struct Node<'a> {
    kind: &'a str,
    name: &'a str,
    origin: &'a str,
    blob: Option<Vec<u8>>,
    ext_path: Option<&'a str>,
    trashed: bool,
}

impl Node<'_> {
    fn file(name: &str) -> Node<'_> {
        Node {
            kind: "file",
            name,
            origin: "managed",
            blob: Some(vec![7; 32]),
            ext_path: None,
            trashed: false,
        }
    }

    fn external(path: &str) -> Node<'_> {
        Node {
            origin: "external",
            blob: None,
            ext_path: Some(path),
            ..Node::file("a.txt")
        }
    }
}

/// Inserts `node` below `parent` in `space`; returns its id or the database error.
async fn insert(
    tx: &mut HouseholdTx,
    space: Uuid,
    parent: Uuid,
    node: Node<'_>,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, ext_path, trashed_at, mount_id) VALUES (core.current_household(), $1, \
         $2, $3, $4, $5, lower($5), $6, $7, $8, CASE WHEN $9 THEN now() END, \
         CASE WHEN $6 = 'external' THEN $10::uuid END)",
    )
    .bind(id)
    .bind(node.kind)
    .bind(space)
    .bind(parent)
    .bind(node.name)
    .bind(node.origin)
    .bind(node.blob)
    .bind(node.ext_path)
    .bind(node.trashed)
    .bind(MOUNT)
    .execute(tx.conn())
    .await
    .map(|_| id)
}

/// One row in each of the tables, in `household`'s own transaction.
async fn fill(db: &Db, household: HouseholdId) {
    let mut tx = begin(db, household).await;
    let (space, root) = space(&mut tx).await;
    let file = insert(&mut tx, space, root, Node::file("a.txt"))
        .await
        .unwrap();
    for statement in [
        "INSERT INTO m_files.mounts (household_id, id, config_id, folder_id, state, created_by) \
         VALUES (core.current_household(), $1, 'media', $1, 'scanning', $1)",
        "INSERT INTO m_files.missing_nodes (household_id, id, mount_id, kind, parent_id, \
         ext_path, size, version, content_version, created_at) \
         VALUES (core.current_household(), gen_random_uuid(), $1, 'file', $1, 'b.txt', 1, 1, 1, \
         now())",
        "INSERT INTO m_files.dav_props (household_id, node_id, namespace, name, value) \
         VALUES (core.current_household(), $1, 'urn:x', 'color', 'red')",
        "INSERT INTO m_files.dav_locks (household_id, token, node_id, depth_infinity, \
         account_id, expires_at) \
         VALUES (core.current_household(), gen_random_uuid(), $1, false, $1, now())",
    ] {
        sqlx::query(statement)
            .bind(file)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// A migrated database, a transaction of a new household and a space in it.
async fn fixture() -> (TestDb, HouseholdTx, Uuid, Uuid) {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let mut tx = begin(test_db.db(), h).await;
    let (space, root) = space(&mut tx).await;
    (test_db, tx, space, root)
}

fn constraint(error: &sqlx::Error) -> Option<String> {
    error.as_database_error().and_then(|e| {
        e.constraint()
            .map(str::to_owned)
            .or_else(|| e.code().map(String::from))
    })
}

#[tokio::test]
async fn files_rows_of_other_household_are_invisible() {
    let test_db = migrated().await;
    let db = test_db.db();
    invariants::check_schema(db).await.unwrap();
    let a = household(db, "A").await;
    let b = household(db, "B").await;
    fill(db, a).await;
    fill(db, b).await;

    for me in [a, b] {
        let mut tx = begin(db, me).await;
        for table in TABLES {
            // `table` comes from the constant list above.
            let seen: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT DISTINCT household_id FROM {table}"
            )))
            .fetch_all(tx.conn())
            .await
            .unwrap();
            assert_eq!(seen, [me.uuid()], "{table}");
        }
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn managed_file_without_blob_is_rejected() {
    let (_db, mut tx, space, root) = fixture().await;

    let node = Node {
        blob: None,
        ..Node::file("a.txt")
    };
    let error = insert(&mut tx, space, root, node).await.unwrap_err();

    assert_eq!(
        constraint(&error).as_deref(),
        Some("nodes_managed_file_blob")
    );
}

#[tokio::test]
async fn external_row_without_path_is_rejected() {
    let (_db, mut tx, space, root) = fixture().await;

    let node = Node {
        ext_path: None,
        ..Node::external("a.txt")
    };
    let error = insert(&mut tx, space, root, node).await.unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("nodes_external_path"));
}

#[tokio::test]
async fn trashed_external_row_is_rejected() {
    let (_db, mut tx, space, root) = fixture().await;

    let node = Node {
        trashed: true,
        ..Node::external("a.txt")
    };
    let error = insert(&mut tx, space, root, node).await.unwrap_err();

    assert_eq!(
        constraint(&error).as_deref(),
        Some("nodes_external_not_trashed")
    );
}

#[tokio::test]
async fn parent_in_other_household_is_rejected_by_fk() {
    let test_db = migrated().await;
    let db = test_db.db();
    let a = household(db, "A").await;
    let b = household(db, "B").await;
    let mut tx = begin(db, a).await;
    let (_, a_root) = space(&mut tx).await;
    tx.commit().await.unwrap();

    let mut tx = begin(db, b).await;
    let (b_space, _) = space(&mut tx).await;
    let error = insert(&mut tx, b_space, a_root, Node::file("a.txt"))
        .await
        .unwrap_err();

    assert_eq!(
        constraint(&error).as_deref(),
        Some("nodes_household_id_parent_id_fkey")
    );
}

#[tokio::test]
async fn live_siblings_with_same_name_key_conflict() {
    let (_db, mut tx, space, root) = fixture().await;
    insert(&mut tx, space, root, Node::file("Report.pdf"))
        .await
        .unwrap();

    let error = insert(&mut tx, space, root, Node::file("REPORT.PDF"))
        .await
        .unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("nodes_name"));
}

#[tokio::test]
async fn trashed_sibling_does_not_block_name() {
    let (_db, mut tx, space, root) = fixture().await;
    let trashed = Node {
        trashed: true,
        ..Node::file("a.txt")
    };
    insert(&mut tx, space, root, trashed).await.unwrap();

    insert(&mut tx, space, root, Node::file("a.txt"))
        .await
        .unwrap();
    // External rows are unique by path, not by name.
    insert(&mut tx, space, root, Node::external("x/a.txt"))
        .await
        .unwrap();
    insert(&mut tx, space, root, Node::external("y/a.txt"))
        .await
        .unwrap();
}

#[tokio::test]
async fn mount_folder_name_conflicts_with_managed_sibling() {
    let (_db, mut tx, space, root) = fixture().await;
    let mount_folder = Node {
        kind: "folder",
        ..Node::external("")
    };
    insert(&mut tx, space, root, mount_folder).await.unwrap();

    let error = insert(&mut tx, space, root, Node::file("A.TXT"))
        .await
        .unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("nodes_name"));
}

#[tokio::test]
async fn external_row_without_mount_is_rejected() {
    let (_db, mut tx, space, root) = fixture().await;

    let error = sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, ext_path) VALUES (core.current_household(), gen_random_uuid(), 'file', $1, $2, \
         'a', 'a', 'external', 'a')",
    )
    .bind(space)
    .bind(root)
    .execute(tx.conn())
    .await
    .unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("nodes_external_mount"));
}

#[tokio::test]
async fn external_name_longer_than_255_bytes_is_stored() {
    let (_db, mut tx, space, root) = fixture().await;
    // A 255 UTF-16 unit host name can be 765 bytes of UTF-8 (design D4).
    let name = "\u{e9}".repeat(150);

    let node = Node {
        name: &name,
        ..Node::external("a.txt")
    };
    insert(&mut tx, space, root, node).await.unwrap();

    // Managed names keep the limit.
    let node = Node {
        name: &name,
        ..Node::file("a.txt")
    };
    let error = insert(&mut tx, space, root, node).await.unwrap_err();
    assert_eq!(constraint(&error).as_deref(), Some("nodes_name_length"));
}

#[tokio::test]
async fn external_duplicate_path_is_rejected() {
    let (_db, mut tx, space, root) = fixture().await;
    insert(&mut tx, space, root, Node::external("a.txt"))
        .await
        .unwrap();

    let error = insert(&mut tx, space, root, Node::external("a.txt"))
        .await
        .unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("nodes_ext"));
}

#[tokio::test]
async fn second_home_for_account_is_rejected() {
    let (_db, mut tx, _space, _root) = fixture().await;
    let account = Uuid::now_v7();
    let home = "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, \
                root_id) VALUES (core.current_household(), $1, 'home', $2, '', '', $3)";
    sqlx::query(home)
        .bind(Uuid::now_v7())
        .bind(account)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();

    let error = sqlx::query(home)
        .bind(Uuid::now_v7())
        .bind(account)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("spaces_home"));
}

#[tokio::test]
async fn shared_space_name_is_case_insensitively_unique() {
    let (_db, mut tx, _space, _root) = fixture().await;
    let shared = "INSERT INTO m_files.spaces (household_id, id, kind, name, name_key, root_id) \
                  VALUES (core.current_household(), $1, 'shared', $2, $3, $4)";
    sqlx::query(shared)
        .bind(Uuid::now_v7())
        .bind("Family")
        .bind("family")
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();

    let error = sqlx::query(shared)
        .bind(Uuid::now_v7())
        .bind("family")
        .bind("family")
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("spaces_shared_name"));
}

#[tokio::test]
async fn folder_with_blob_is_rejected() {
    let (_db, mut tx, space, root) = fixture().await;

    let node = Node {
        kind: "folder",
        ..Node::file("a")
    };
    let error = insert(&mut tx, space, root, node).await.unwrap_err();

    assert_eq!(constraint(&error).as_deref(), Some("nodes_folder_no_blob"));
}

#[tokio::test]
async fn write_with_another_households_id_is_rejected() {
    let test_db = migrated().await;
    let db = test_db.db();
    let other = household(db, "B").await;
    let (_db, mut tx, space, root) = fixture().await;

    let error = sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash) VALUES ($1, gen_random_uuid(), 'file', $2, $3, 'a.txt', 'a.txt', \
         'managed', $4)",
    )
    .bind(other.uuid())
    .bind(space)
    .bind(root)
    .bind(vec![7_u8; 32])
    .execute(tx.conn())
    .await
    .unwrap_err();

    assert!(error.to_string().contains("row-level security"), "{error}");
}

/// The upgrade adds history to a database in use without touching its rows.
#[tokio::test]
async fn note_versions_migrate_a_database_in_use() {
    let db = TestDb::new().await.unwrap();
    let sources = |files| {
        [
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            MigrationSource::module(stube_files::MODULE_ID, files),
        ]
    };
    // By name, so that renumbering the migration changes nothing here.
    let new = stube_files::MIGRATIONS
        .iter()
        .position(|m| m.name == "note_versions")
        .unwrap();
    migrate(db.db(), &sources(&stube_files::MIGRATIONS[..new]))
        .await
        .unwrap();
    let h = household(db.db(), "A").await;
    let mut tx = begin(db.db(), h).await;
    let (space, root) = space(&mut tx).await;
    let id = insert(&mut tx, space, root, Node::file("plan.md"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m_files.scan_text (household_id, blob_hash, status, reader_version, text)
         VALUES ($1, $2, 'read', 1, 'Zaunpfosten')",
    )
    .bind(h.uuid())
    .bind(vec![7_u8; 32])
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    migrate(db.db(), &sources(stube_files::MIGRATIONS))
        .await
        .unwrap();

    let mut tx = begin(db.db(), h).await;
    let row: (Option<Uuid>, i64) = sqlx::query_as(
        "SELECT content_modified_by, (SELECT count(*) FROM m_files.note_versions)
         FROM m_files.nodes WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(row, (None, 0));
    let scan: String = sqlx::query_scalar("SELECT text FROM m_files.scan_text")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(scan, "Zaunpfosten");
}
