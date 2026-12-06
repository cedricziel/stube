//! Runs a worker process in-process.

use stube::server::{self, Loaded};
use tokio::sync::oneshot;

use super::inprocess::Running;

/// Runs a worker process for `queues` in-process.
pub(crate) fn work(loaded: Loaded, queues: &[&str]) -> Running {
    let (stop, stopped) = oneshot::channel();
    let queues = queues.iter().map(|q| (*q).to_owned()).collect();
    let task = tokio::spawn(server::work(loaded, queues, None, async move {
        let _ = stopped.await;
    }));
    Running {
        stop: Some(stop),
        task,
    }
}

