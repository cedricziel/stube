//! Runs the server in-process, for tests that bring their own modules or routes.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::Router;
use stube::config::Sources;
use stube::server::{self, Loaded};
use stube_db::testing::TestDb;
use tempfile::TempDir;
use tokio::sync::oneshot;

use super::net::wait_for;

/// Sources with `env`, a fresh working directory and data directory.
pub(crate) fn sources(env: &[(&str, String)], dir: &TempDir) -> Sources {
    let mut vars: BTreeMap<String, String> = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    // Parallel servers would all claim the default admin port.
    vars.entry("STUBE_OBSERVABILITY__ADMIN_ENABLED".into())
        .or_insert_with(|| "false".into());
    vars.insert(
        "STUBE_SERVER__DATA_DIR".into(),
        dir.path().join("data").display().to_string(),
    );
    Sources {
        config_arg: None,
        env: vars,
        cwd: dir.path().to_path_buf(),
    }
}

/// A running in-process server.
pub(crate) struct Running {
    pub(crate) stop: Option<oneshot::Sender<()>>,
    pub(crate) task: tokio::task::JoinHandle<Result<(), server::ServeError>>,
}

impl Running {
    pub(crate) async fn shutdown(mut self) -> Result<(), server::ServeError> {
        let _ = self.stop.take().unwrap().send(());
        self.task.await.unwrap()
    }
}

pub(crate) fn serve(loaded: Loaded, routes: Router) -> Running {
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(server::serve(loaded, routes, async move {
        let _ = stopped.await;
    }));
    Running {
        stop: Some(stop),
        task,
    }
}

pub(crate) fn base_env(db: &TestDb, addr: &str) -> Vec<(&'static str, String)> {
    vec![
        ("STUBE_SERVER__LISTEN", addr.to_owned()),
        ("STUBE_DATABASE__URL", db.url().to_owned()),
    ]
}

pub(crate) async fn wait_ready(addr: &str) {
    let addr = addr.to_owned();
    tokio::task::spawn_blocking(move || {
        wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
            r.starts_with("HTTP/1.1 200")
        })
    })
    .await
    .unwrap();
}
