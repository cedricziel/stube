//! Identity wired into the server: migrations, the first-run setup token and
//! the pages.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/net.rs"]
mod net;

use std::process::{Command, Stdio};
use std::time::Duration;

use net::{closed_port, get, wait_for};
use stube_db::testing::TestDb;

/// Kills the server when dropped, also when an assertion fails.
struct Killed(std::process::Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn setup_page_reachable_on_fresh_start() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let dir = tempfile::TempDir::new().unwrap();
    let _server = Killed(
        Command::new(env!("CARGO_BIN_EXE_stube"))
            .current_dir(dir.path())
            .env_clear()
            .env("STUBE_SERVER__LISTEN", &addr)
            .env("STUBE_SERVER__DATA_DIR", dir.path().join("data"))
            .env("STUBE_DATABASE__URL", db.url())
            .env("STUBE_OBSERVABILITY__ADMIN_ENABLED", "false")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });
    let token_file = dir.path().join("data").join("setup-token");
    let token = std::fs::read_to_string(&token_file).unwrap();
    let token = token.trim();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&token_file).unwrap().permissions()
        ) & 0o777,
        0o600
    );

    let setup = get(&addr, &format!("/setup?token={token}")).unwrap();
    assert_eq!(status(&setup), "200", "{setup}");
    assert!(setup.contains("Set up Stube"), "{setup}");
    assert!(
        setup
            .to_ascii_lowercase()
            .contains("frame-ancestors 'none'"),
        "{setup}"
    );
    let wrong = get(&addr, "/setup?token=wrong").unwrap();
    assert_eq!(status(&wrong), "404", "{wrong}");
    let login = get(&addr, "/login").unwrap();
    assert_eq!(status(&login), "200", "{login}");
    // Other paths keep the core's problem answers.
    let missing = get(&addr, "/does-not-exist").unwrap();
    assert!(missing.contains("application/problem+json"), "{missing}");
}
