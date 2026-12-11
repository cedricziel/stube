//! Plain HTTP helpers for tests that talk to a server over TCP.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// A port nothing listens on.
pub(crate) fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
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
#[expect(
    dead_code,
    reason = "Shared integration-test targets use different subsets of the network helpers."
)]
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
