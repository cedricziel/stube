//! Startup against an unreachable database: the listener answers first, and failures
//! name what to fix without leaking the database password.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A port nothing listens on.
fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn server(listen: &str, database_url: Option<&str>, connect_timeout: &str) -> Command {
    let data_dir = tempfile::TempDir::new().unwrap().keep();
    let mut command = Command::new(env!("CARGO_BIN_EXE_stube"));
    command
        .current_dir(&data_dir)
        .env_clear()
        .env("STUBE_SERVER__LISTEN", listen)
        .env("STUBE_SERVER__DATA_DIR", data_dir.join("data"))
        .env("STUBE_DATABASE__CONNECT_TIMEOUT", connect_timeout)
        .env("STUBE_OBSERVABILITY__LOG_FORMAT", "json")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(url) = database_url {
        command.env("STUBE_DATABASE__URL", url);
    }
    command
}

/// One HTTP/1.1 GET; returns the raw response.
fn get(addr: &str, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect(addr).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    Some(response)
}

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn routes_return_not_ready_with_retry_after_during_startup() {
    let addr = format!("127.0.0.1:{}", closed_port());
    let url = format!("postgres://stube:secret@127.0.0.1:{}/stube", closed_port());
    let _child = Killed(server(&addr, Some(&url), "60s").spawn().unwrap());

    let deadline = Instant::now() + Duration::from_secs(30);
    let health = loop {
        if let Some(response) = get(&addr, "/healthz") {
            break response;
        }
        assert!(Instant::now() < deadline, "server never answered");
        std::thread::sleep(Duration::from_millis(50));
    };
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
}

#[test]
fn missing_database_url_names_the_env_var() {
    let addr = format!("127.0.0.1:{}", closed_port());

    let output = server(&addr, None, "1s").output().unwrap();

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
    } = server(&addr, Some(&url), "1s").output().unwrap();

    assert_eq!(status.code(), Some(1));
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    assert!(logs.contains("database"), "{logs}");
    assert!(!logs.contains("hunter2"), "{logs}");
}
