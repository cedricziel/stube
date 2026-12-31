//! A claimed job runs its approved action under the member's live approval
//! (household-workflows 12c3), through the server's own worker.
#![cfg(all(feature = "tables", feature = "tasks"))]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "action_dispatch/setup.rs"]
mod setup;

use setup::{ACTION, Case, LABEL};
use stube_sdk::actions::ActionError;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_dispatch_writes_once_under_the_execution_key() {
    let case = Case::new().await;
    let job = case.enqueue(r#"{"twice":true}"#).await;
    case.release(job).await;
    assert_eq!(case.answer().await, Ok(()));
    assert_eq!(case.answer().await, Ok(()));
    let once = (vec![LABEL.to_owned()], vec![case.key().await]);
    assert_eq!(case.written().await, once);
    case.job_reaches(job, "succeeded").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn action_gets_no_scope_beyond_the_approval() {
    let case = Case::approving(ACTION, &["tasks:read"]).await;
    let job = case.enqueue("{}").await;
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::Forbidden));
    case.nothing_written().await;
}
