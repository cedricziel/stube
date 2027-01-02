//! `stube admin recovery-link`: the way back in from a shell on the server host.

#[path = "common/admin_cli.rs"]
mod admin_cli;

use admin_cli::admin;
use stube_db::testing::TestDb;

#[tokio::test]
async fn an_unknown_name_prints_no_link() {
    let test_db = TestDb::new().await.unwrap();
    stube_db::migrate::migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_identity::migrations()],
    )
    .await
    .unwrap();

    let output = admin(test_db.url(), &["recovery-link", "nobody"]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no active person"), "{stderr}");
}

#[test]
fn a_missing_name_shows_the_usage() {
    let output = admin("postgres://stube@127.0.0.1:1/stube", &["recovery-link"]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("usage: stube admin"), "{stderr}");
}
