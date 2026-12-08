//! Startup with an invalid configuration.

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
