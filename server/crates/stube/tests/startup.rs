//! Startup against an unreachable database: the listener answers first, and failures
//! name what to fix without leaking the database password.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

mod common;

use std::net::TcpListener;
use std::process::Output;
use std::time::Duration;

use common::{Killed, closed_port, get, server, spawn, wait_for};

#[test]
fn routes_return_not_ready_with_retry_after_during_startup() {
    let addr = format!("127.0.0.1:{}", closed_port());
    let url = format!("postgres://stube:secret@127.0.0.1:{}/stube", closed_port());
    let mut child = spawn(&addr, Some(&url), "60s");

    let health = wait_for(&addr, "/healthz", Duration::from_secs(30), |_| true);
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let discovery = get(&addr, "/.well-known/stube").unwrap();
    assert!(discovery.starts_with("HTTP/1.1 503"), "{discovery}");
    assert!(
        discovery.to_ascii_lowercase().contains("retry-after: 5"),
        "{discovery}"
    );
    assert!(
        discovery.contains("urn:stube:problem:not-ready"),
        "{discovery}"
    );

    // Shutdown does not wait for a startup that cannot finish.
    let status = child.terminate(Duration::from_secs(10));
    assert!(status.is_some_and(|s| s.success()), "{status:?}");
}

#[test]
fn missing_database_url_names_the_env_var() {
    let addr = format!("127.0.0.1:{}", closed_port());

    let (mut command, _dir) = server(&addr, None, "1s");
    let output = command.output().unwrap();

    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("STUBE_DATABASE__URL"), "{stderr}");
    assert!(TcpListener::bind(&addr).is_ok(), "the listener was bound");
}

#[test]
fn refused_connection_error_hides_password() {
    let addr = format!("127.0.0.1:{}", closed_port());
    let url = format!(
        "postgres://stube:hunter2-secret@127.0.0.1:{}/stube",
        closed_port()
    );

    let Output {
        status,
        stdout,
        stderr,
    } = server(&addr, Some(&url), "1s").0.output().unwrap();

    assert_eq!(status.code(), Some(1));
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    assert!(logs.contains("database"), "{logs}");
    assert!(logs.to_lowercase().contains("refused"), "{logs}");
    assert!(!logs.contains("hunter2"), "{logs}");
}

/// A restore that stopped before its last step still accepts old sync states.
#[test]
fn an_unfinished_restore_refuses_to_start() {
    let addr = format!("127.0.0.1:{}", closed_port());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let test_db = runtime.block_on(stube_db::testing::TestDb::new()).unwrap();
    runtime
        .block_on(async {
            stube_sdk::db::sqlx::query("CREATE SCHEMA stube_restore_incomplete")
                .execute(test_db.db().pool())
                .await
        })
        .unwrap();

    let Output {
        status,
        stdout,
        stderr,
    } = server(&addr, Some(test_db.url()), "30s")
        .0
        .output()
        .unwrap();

    assert!(!status.success(), "{status:?}");
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    assert!(
        logs.contains("restore into this database did not finish"),
        "{logs}"
    );
}

/// A restore only records the floor of the version numbers; the start applies it.
#[test]
fn a_start_raises_the_version_floor_a_restore_recorded() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let test_db = runtime.block_on(stube_db::testing::TestDb::new()).unwrap();
    let data = tempfile::TempDir::new().unwrap();
    let serve = || {
        let addr = format!("127.0.0.1:{}", closed_port());
        let (mut command, dir) = server(&addr, Some(test_db.url()), "30s");
        command.env("STUBE_SERVER__DATA_DIR", data.path());
        let mut child = command
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        wait_for(&addr, "/readyz", Duration::from_secs(60), |response| {
            response.starts_with("HTTP/1.1 200")
        });
        child.kill().unwrap();
        child.wait().unwrap();
        drop(dir);
    };
    let next = || {
        runtime
            .block_on(
                stube_sdk::db::sqlx::query_scalar::<_, i64>("SELECT core.next_version(0)")
                    .fetch_one(test_db.db().pool()),
            )
            .unwrap()
    };

    serve();
    assert_eq!(next(), 1);
    runtime.block_on(async {
        use stube_sdk::db::sqlx::{Connection, PgConnection};
        let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
        stube_db::versions::record_floor(&mut admin).await.unwrap();
    });
    serve();
    assert!(next() > 1_700_000_000_000_000);
}

/// A folder that holds the settings file must not take the whole server away: it starts,
/// and says which folder to change.
#[test]
fn a_mount_that_overlaps_the_servers_own_folders_does_not_stop_the_start() {
    let addr = format!("127.0.0.1:{}", closed_port());
    let test_db = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(stube_db::testing::TestDb::new())
        .unwrap();
    let data = tempfile::TempDir::new().unwrap();
    let logs = data.path().join("log");
    let (mut command, dir) = server(&addr, Some(test_db.url()), "30s");
    let folder = dir.path().canonicalize().unwrap();
    let config = folder.join("stube.toml");
    let mount = format!(
        "[modules.files.external_mounts.media]\npath = {:?}\nread_only = true\n",
        folder.to_str().unwrap()
    );
    std::fs::write(&config, mount).unwrap();
    let log = std::fs::File::create(&logs).unwrap();
    let child = command
        .arg("--config")
        .arg(&config)
        .env("STUBE_SERVER__DATA_DIR", data.path().join("data"))
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    let running = Killed {
        child,
        _data_dir: dir,
    };

    let ready = wait_for(&addr, "/readyz", Duration::from_secs(60), |response| {
        response.starts_with("HTTP/1.1 200")
    });
    drop(running);

    let logs = std::fs::read_to_string(&logs).unwrap();
    assert!(ready.starts_with("HTTP/1.1 200"), "{logs}");
    assert!(
        logs.contains("modules.files.external_mounts.media.path"),
        "{logs}"
    );
    assert!(logs.contains("Name another folder"), "{logs}");
}

/// The transcode cache lives in the module's scratch directory, so a cache above its
/// quota aborts startup naming the key (music design D17).
#[test]
fn transcode_cache_above_the_scratch_quota_fails_startup() {
    let addr = format!("127.0.0.1:{}", closed_port());
    let test_db = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(stube_db::testing::TestDb::new())
        .unwrap();
    let (mut command, _dir) = server(&addr, Some(test_db.url()), "30s");
    command.env("STUBE_MODULES__MUSIC__TRANSCODE_CACHE_BYTES", "8GiB");

    let Output {
        status,
        stdout,
        stderr,
    } = command.output().unwrap();

    assert!(!status.success(), "{status:?}");
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    assert!(
        logs.contains("modules.music.transcode_cache_bytes"),
        "{logs}"
    );
}
