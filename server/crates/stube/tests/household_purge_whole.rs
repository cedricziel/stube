//! A whole server deletes a household by its own schedule (household-deletion tasks 5.2):
//! the jobs, the events and the clean-ups run beside it and bring nothing back.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parity::Fixture;
use serde_json::json;
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx::{self, AssertSqlSafe, PgPool};

/// A stored file and an upload that is still open, the same in every household.
fn fill(f: &Fixture, household: HouseholdId) {
    let scopes = "core:read core:write files:read files:write";
    let token = f.web_token_in(household, f.account, scopes);
    let text = "the same recipe in both";
    let uploads = "/api/v1/uploads";
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", text.len().to_string()),
    ];
    let stored = f.rest_with_headers(&token, "POST", uploads, &headers, Some(text));
    assert_eq!(stored.status, 201, "{}", stored.text);
    let open = [("Upload-Complete", "?0".to_owned())];
    let opened = f.rest_with_headers(&token, "POST", uploads, &open, None);
    assert_eq!(opened.status, 201, "{}", opened.text);
    let headers = [
        ("Content-Type", "application/partial-upload".to_owned()),
        ("Upload-Offset", "0".to_owned()),
        ("Upload-Complete", "?0".to_owned()),
    ];
    let half = Some("half a recipe");
    let added = f.rest_with_headers(&token, "PATCH", &opened.headers["location"], &headers, half);
    assert_eq!(added.status, 204, "{}", added.text);
    let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
    let file = json!({
        "parent": spaces.body["items"][0]["root"], "name": "Recipe.md",
        "blob": stored.body["blake3"],
    });
    let path = "/api/files/v1/files";
    let made = f.rest_with_idempotency(&token, "POST", path, Some(file), "recipe");
    assert_eq!(made.status, 201, "{}", made.text);
}

/// The rows that name `household` in any column, by table.
async fn rows_naming(admin: &PgPool, household: HouseholdId) -> BTreeMap<String, Vec<String>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', schemaname, tablename) FROM pg_tables \
         WHERE schemaname = 'core' OR schemaname LIKE 'm\\_%'",
    )
    .fetch_all(admin)
    .await
    .unwrap();
    assert!(tables.len() > 100, "{}", tables.len());
    let mut found = BTreeMap::new();
    for table in tables {
        let sql = format!("SELECT t::text FROM {table} t WHERE strpos(t::text, $1) > 0");
        let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(household.uuid().to_string())
            .fetch_all(admin)
            .await
            .unwrap();
        if !rows.is_empty() {
            found.insert(table, rows);
        }
    }
    found
}

/// What a person has in `household`: the rows that no background work touches.
async fn belongings(admin: &PgPool, household: HouseholdId) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT t::text FROM m_files.nodes t WHERE household_id = $1 \
         UNION ALL SELECT t::text FROM m_files.spaces t WHERE household_id = $1 \
         UNION ALL SELECT t::text FROM core.memberships t WHERE household_id = $1 \
         UNION ALL SELECT t::text FROM core.households t WHERE id = $1 ORDER BY 1",
    )
    .bind(household)
    .fetch_all(admin)
    .await
    .unwrap()
}

fn files_in(folder: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_in(&path, found);
        } else {
            let bytes = std::fs::read(&path).unwrap();
            found.insert(path, bytes);
        }
    }
}

fn folders(f: &Fixture, household: HouseholdId) -> [PathBuf; 2] {
    ["blobs/v1", "staging"].map(|folder| {
        let folder = f.data_dir().join(folder);
        folder.join(household.uuid().to_string())
    })
}

fn files(f: &Fixture, household: HouseholdId) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for folder in folders(f, household) {
        files_in(&folder, &mut found);
    }
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_household_leaves_nothing() {
    let env = [("STUBE_MODULES__FILES__ENABLED", "true")];
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![Box::new(stube_files::Files::default())];
    let f = Fixture::with_modules_and_env(modules, &env).await;
    f.join_other().await;
    f.own_home().await;
    f.own(f.other).await;
    fill(&f, f.home);
    fill(&f, f.other);
    let admin = f.admin_pool().await;
    for folder in folders(&f, f.home) {
        assert!(folder.exists(), "{}", folder.display());
    }
    let other = (belongings(&admin, f.other).await, files(&f, f.other));

    let owner = f.web_token_in(f.home, f.account, "core:admin core:read core:write");
    let deleted = f.rest(&owner, "DELETE", "/api/v1/household", None);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    // 30 days later: finished jobs are old as well, and the hourly and daily runs are due.
    for sql in [
        "UPDATE core.households SET deleted_at = now() - interval '30 days', \
         tracked_since = now() - interval '30 days' WHERE deleted_at IS NOT NULL",
        "UPDATE core.jobs SET finished_at = finished_at - interval '30 days' \
         WHERE finished_at IS NOT NULL",
        "UPDATE core.job_schedules SET next_run_at = now() \
         WHERE name IN ('core.household-purge', 'core.prune')",
    ] {
        let changed = sqlx::query(sql).execute(&admin).await.unwrap();
        assert!(changed.rows_affected() > 0, "{sql}");
    }

    let started = Instant::now();
    loop {
        let left = rows_naming(&admin, f.home).await;
        if left.is_empty() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{left:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Background work that still had the household in hand would write in these seconds.
    for _ in 0..3 {
        assert_eq!(rows_naming(&admin, f.home).await, BTreeMap::new());
        for folder in folders(&f, f.home) {
            assert!(!folder.exists(), "{}", folder.display());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let after = (belongings(&admin, f.other).await, files(&f, f.other));
    assert_eq!(after, other);
    let person = f.web_token_in(f.other, f.account, "core:read files:read");
    let spaces = f.rest(&person, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    f.stop().await;
}
