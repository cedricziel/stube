//! Startup with an invalid configuration.

use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Runs the command, killing it after 20 s.
fn output_within_timeout(command: &mut Command) -> std::io::Result<Output> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait()?.is_none() {
        if Instant::now() > deadline {
            child.kill()?;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.wait_with_output()
}

#[test]
fn invalid_config_exits_nonzero_without_binding() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("stube.toml");
    std::fs::write(&file, "[server]\nlisen = \"127.0.0.1:8080\"\n").unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let output = output_within_timeout(
        Command::new(env!("CARGO_BIN_EXE_stube"))
            .arg("--config")
            .arg(&file)
            .env_clear()
            .env("STUBE_SERVER__LISTEN", format!("127.0.0.1:{port}"))
            .current_dir(dir.path()),
    )
    .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("server.lisen"), "{stderr}");
    assert!(stderr.contains(file.to_str().unwrap()), "{stderr}");
    assert!(!stderr.contains("listening"), "{stderr}");
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
}
