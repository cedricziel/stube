//! Helpers for tests that run the server binary.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A port nothing listens on.
pub(crate) fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The server binary listening on `listen`, with a fresh data directory.
pub(crate) fn server(listen: &str, database_url: Option<&str>, connect_timeout: &str) -> Command {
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
pub(crate) fn get(addr: &str, path: &str) -> Option<String> {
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

/// Polls `path` until `accept` holds for a response, for up to `within`.
pub(crate) fn wait_for(
    addr: &str,
    path: &str,
    within: Duration,
    accept: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + within;
    loop {
        if let Some(response) = get(addr, path) {
            if accept(&response) {
                return response;
            }
            assert!(
                Instant::now() < deadline,
                "gave up waiting on {path}: {response}"
            );
        } else {
            assert!(Instant::now() < deadline, "server never answered {path}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Kills the server when dropped.
pub(crate) struct Killed(pub(crate) Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
