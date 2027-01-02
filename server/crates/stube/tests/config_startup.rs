//! Startup with an invalid configuration.

#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]

use std::net::TcpListener;
use std::process::Command;

#[test]
fn invalid_config_exits_nonzero_without_binding() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("stube.toml");
    std::fs::write(&file, "[server]\nlisen = \"127.0.0.1:8080\"\n").unwrap();
    // Held for the whole run: a server that binds before validating fails
    // with "address in use" (exit 1) instead of serving forever.
    let held = TcpListener::bind("127.0.0.1:0").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_stube"))
        .arg("--config")
        .arg(&file)
        .env_clear()
        .env(
            "STUBE_SERVER__LISTEN",
            held.local_addr().unwrap().to_string(),
        )
        .current_dir(dir.path())
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("server.lisen"), "{stderr}");
    assert!(stderr.contains(file.to_str().unwrap()), "{stderr}");
}

#[test]
fn unknown_jobs_queue_exits_nonzero_without_binding() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("stube.toml");
    std::fs::write(&file, "[jobs.queues.mI]\nrun_in = \"worker\"\n").unwrap();
    let held = TcpListener::bind("127.0.0.1:0").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_stube"))
        .arg("--config")
        .arg(&file)
        .env_clear()
        .env(
            "STUBE_DATABASE__URL",
            "postgres://stube@localhost/stube_never_used",
        )
        .env(
            "STUBE_SERVER__LISTEN",
            held.local_addr().unwrap().to_string(),
        )
        .current_dir(dir.path())
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("jobs.queues.mI"), "{stderr}");
}

/// Runs `stube` with `args` on `config` and a database it must never reach; its exit
/// code and standard error.
fn refused(args: &[&str], config: &str) -> (Option<i32>, String) {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("stube.toml");
    std::fs::write(&file, config).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_stube"))
        .args(args)
        .arg("--config")
        .arg(&file)
        .env_clear()
        .env(
            "STUBE_DATABASE__URL",
            "postgres://stube@localhost/stube_never_used",
        )
        .env("STUBE_SERVER__LISTEN", "127.0.0.1:0")
        .current_dir(dir.path())
        .output()
        .unwrap();
    // Both streams: the worker reports this one through its log.
    let output_text = [output.stdout, output.stderr].concat();
    (
        output.status.code(),
        String::from_utf8_lossy(&output_text).into_owned(),
    )
}

#[test]
fn the_queues_of_the_server_cannot_be_moved_to_a_worker() {
    for queue in ["core-uploads", "core-modules"] {
        let section = format!("jobs.queues.{queue}");
        let (code, output) = refused(&[], &format!("[{section}]\nrun_in = \"worker\"\n"));

        assert_eq!(code, Some(2), "{output}");
        assert!(output.contains(&format!("{section}.run_in")), "{output}");
    }
}

#[test]
fn a_worker_refuses_the_queues_of_the_server() {
    for queue in ["core-uploads", "core-modules"] {
        let (code, output) = refused(&["worker", "--queues", &format!("default,{queue}")], "");

        assert_eq!(code, Some(1), "{output}");
        let refusal = format!("a worker cannot run the queue `{queue}`");
        assert!(output.contains(&refusal), "{output}");
    }
}

#[test]
fn an_old_purge_setting_is_ignored_with_a_warning() {
    for value in ["0", "65536", "\"soon\"", "[1, 2]"] {
        let config = format!(
            "[identity]\nhousehold_purge_after_days = {value}\n[database]\nconnect_timeout = \"1s\"\n"
        );
        let (code, output) = refused(&[], &config);
        assert_eq!(code, Some(1), "{value}: {output}");
        let ok = !output.contains("invalid configuration")
            && output.matches("has no effect and can be removed").count() == 1;
        assert!(ok, "{value}: {output}");
    }
}
