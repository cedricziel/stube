//! No code of the device grant reaches the log. Alone in its process, because
//! `tracing` keeps for a whole process which lines nobody wants.

pub mod common;

use common::device::{Tv, poll};
use common::log::Log;
use http::StatusCode;
use stube_identity::oauth::clients::TV_CLIENT_ID as TV;

#[tokio::test]
async fn no_code_reaches_the_log() {
    let log = Log::default();
    let _guard = log.capture();
    let tv = Tv::new().await;
    let codes = tv.start().await;
    poll(&tv.router, TV, &codes.device).await;
    tv.approve(&codes).await;
    let answer = poll(&tv.router, TV, &codes.device).await;
    assert_eq!(answer.status, StatusCode::OK);
    poll(&tv.router, TV, &codes.device).await;

    let log = log.text();
    assert!(log.contains("a device signed in"));
    let refresh = answer.str("refresh_token");
    let short = codes.user.replace('-', "");
    for secret in [&codes.device, &codes.user, &short, &refresh] {
        assert!(!log.contains(secret.as_str()));
    }
}
