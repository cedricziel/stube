//! Helpers for tests that run the server binary.

pub(crate) mod net;
mod photos_tools;

pub(crate) use net::{closed_port, get, wait_for};

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// The server binary listening on `listen`, with a fresh data directory that lives as
/// long as the returned `TempDir`.
pub(crate) fn server(
    listen: &str,
    database_url: Option<&str>,
    connect_timeout: &str,
) -> (Command, TempDir) {
    let dir = TempDir::new().unwrap();
    let data_dir = dir.path();
    let mut command = Command::new(env!("CARGO_BIN_EXE_stube"));
    command
        .current_dir(data_dir)
        .env_clear()
        .envs(photos_tools::startup_env())
        .env("STUBE_SERVER__LISTEN", listen)
        .env("STUBE_SERVER__DATA_DIR", data_dir.join("data"))
        .env("STUBE_DATABASE__CONNECT_TIMEOUT", connect_timeout)
        .env("STUBE_OBSERVABILITY__LOG_FORMAT", "json")
        // Parallel servers would all claim the default admin port.
        .env("STUBE_OBSERVABILITY__ADMIN_ENABLED", "false");
    if let Some(url) = database_url {
        command.env("STUBE_DATABASE__URL", url);
    }
    (command, dir)
}

/// Starts the server in the background. Its output is discarded: an unread pipe would
/// fill up and block the server's logging.
pub(crate) fn spawn(listen: &str, database_url: Option<&str>, connect_timeout: &str) -> Killed {
    let (mut command, dir) = server(listen, database_url, connect_timeout);
    let child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    Killed {
        child,
        _data_dir: dir,
    }
}

/// Kills the server and removes its data directory when dropped.
pub(crate) struct Killed {
    pub(crate) child: Child,
    pub(crate) _data_dir: TempDir,
}

impl Killed {
    /// Sends SIGTERM and waits up to `within` for the process to exit.
    pub(crate) fn terminate(&mut self, within: Duration) -> Option<std::process::ExitStatus> {
        Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        let deadline = Instant::now() + within;
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
