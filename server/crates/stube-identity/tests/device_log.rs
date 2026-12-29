//! No code of the device grant reaches the log. Alone in its process, because
//! `tracing` keeps for a whole process which lines nobody wants.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::io;
use std::sync::{Arc, Mutex};

use common::device::{Tv, poll};
use http::StatusCode;
use stube_identity::oauth::clients::TV_CLIENT_ID as TV;

/// What the server logs.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_code_reaches_the_log() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let tv = Tv::new().await;
    let codes = tv.start().await;
    poll(&tv.router, TV, &codes.device).await;
    tv.approve(&codes).await;
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(answer.status, StatusCode::OK);
    poll(&tv.router, TV, &codes.device).await;

    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("a device signed in"));
    let refresh = answer.str("refresh_token");
    let short = codes.user.replace('-', "");
    for secret in [&codes.device, &codes.user, &short, &refresh] {
        assert!(!log.contains(secret.as_str()));
    }
}
