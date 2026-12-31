//! No code for the Watch reaches the log. Alone in its process, as `device_log` is.

pub mod common;

use common::log::Log;
use common::watch::Home;

#[tokio::test]
async fn no_code_reaches_the_log() {
    let log = Log::default();
    let _guard = log.capture();
    let home = Home::new().await;
    let (used, unused) = (home.code().await, home.code().await);
    let watch = home.signed_in(&home.redeem(&used).await).await;
    home.redeem(&used).await;

    let log = log.text();
    assert!(log.contains("Hub signed a client in"));
    for secret in [&used, &unused, &watch.access, &watch.refresh] {
        assert!(!log.contains(secret.as_str()));
    }
}
