//! Plain HTTP helpers for tests that talk to a server over TCP.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A port nothing listens on, for a server to bind later. It comes from below the
/// ephemeral range (32768 up on Linux), so no outgoing connection takes it in between,
/// and it is not handed out twice by one test process.
pub(crate) fn closed_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // Another test process running at the same time starts elsewhere.
    let start = std::process::id().wrapping_mul(127);
    loop {
        let offset = start.wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed)) % 20_000;
        let port = 10_000 + u16::try_from(offset).unwrap();
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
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
