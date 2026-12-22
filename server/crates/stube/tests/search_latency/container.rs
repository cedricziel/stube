//! Starting, reading and removing the harness's own PostgreSQL containers (task 2.7, proof
//! and timing steps). Only the outer tests use this, and only on a host with Docker.
//!
//! Every container is removed by its own id when its guard drops; nothing is ever removed by
//! name pattern, label or sweep.

use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use crate::docker::{Kind, run_args};

/// What one `docker` call printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Output {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// The `docker` command line, replaceable in tests.
pub(crate) trait Docker: Send + Sync {
    /// Runs `docker <args>`; an error is a failed start or a non-zero exit, never a secret.
    fn run(&self, args: &[String]) -> Result<Output, String>;
}

/// The real `docker` binary.
#[derive(Debug)]
pub(crate) struct Cli;

impl Docker for Cli {
    fn run(&self, args: &[String]) -> Result<Output, String> {
        let output = Command::new("docker")
            .args(args)
            .output()
            .map_err(|error| format!("cannot run docker: {error}"))?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let printed = Output {
            stdout: text(&output.stdout),
            stderr: text(&output.stderr),
        };
        if output.status.success() {
            Ok(printed)
        } else {
            let verb = args.first().map_or("", String::as_str);
            Err(format!("docker {verb} failed: {}", printed.stderr.trim()))
        }
    }
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

/// A running container, removed by id on drop.
pub(crate) struct Container {
    docker: Arc<dyn Docker>,
    id: String,
}

impl std::fmt::Debug for Container {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Container")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The container id `docker run --detach` prints on stdout: 64 lowercase hex digits (the
/// pull progress it prints on stderr is not part of it).
fn container_id(stdout: &str) -> Result<String, String> {
    let id = stdout.trim();
    if id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(id.to_owned())
    } else {
        Err("docker run did not print a container id".to_owned())
    }
}

/// The published loopback port in `docker port` output such as
/// `127.0.0.1:49153` (one line per binding).
fn published_port(output: &str) -> Result<u16, String> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("127.0.0.1:"))
        .find_map(|port| port.parse().ok())
        .ok_or_else(|| "no loopback port is published".to_owned())
}

impl Container {
    /// Starts a container of `kind` for `nonce` from `image`. If the start fails nothing is
    /// removed, because nothing of ours exists.
    pub(crate) fn start(
        docker: Arc<dyn Docker>,
        kind: Kind,
        nonce: &str,
        image: &str,
    ) -> Result<Self, String> {
        let printed = docker.run(&run_args(kind, nonce, image))?;
        let id = container_id(&printed.stdout)?;
        Ok(Self { docker, id })
    }

    /// The loopback port Docker chose for 5432.
    pub(crate) fn port(&self) -> Result<u16, String> {
        let printed = self.docker.run(&args(&["port", &self.id, "5432/tcp"]))?;
        published_port(&printed.stdout)
    }

    /// Waits until `pg_isready` succeeds twice in a row (the image's first start restarts
    /// the server once), asking the TCP loopback because the init-time server listens only on
    /// the unix socket, polling `attempts` times at most, `interval` apart.
    pub(crate) fn wait_ready(&self, attempts: u32, interval: Duration) -> Result<(), String> {
        let mut streak = 0;
        for _ in 0..attempts {
            let ready = self
                .docker
                .run(&args(&[
                    "exec",
                    &self.id,
                    "pg_isready",
                    "-h",
                    "127.0.0.1",
                    "-U",
                    "postgres",
                ]))
                .is_ok();
            streak = if ready { streak + 1 } else { 0 };
            if streak == 2 {
                return Ok(());
            }
            std::thread::sleep(interval);
        }
        Err("the database did not become ready".to_owned())
    }

    /// The server log, which PostgreSQL writes to stderr: both streams, in that order.
    pub(crate) fn logs(&self) -> Result<String, String> {
        let printed = self.docker.run(&args(&["logs", &self.id]))?;
        Ok(format!("{}{}", printed.stderr, printed.stdout))
    }

    /// The id of the image the container runs, a `sha256:` digest.
    pub(crate) fn image_digest(&self) -> Result<String, String> {
        let printed = self
            .docker
            .run(&args(&["inspect", "--format", "{{.Image}}", &self.id]))?;
        let digest = printed.stdout.trim().to_owned();
        if digest.starts_with("sha256:") && digest.len() == "sha256:".len() + 64 {
            Ok(digest)
        } else {
            Err("docker inspect did not print an image digest".to_owned())
        }
    }

    /// The admin URL of `database` on this container (the image's own default credentials).
    pub(crate) fn url(&self, database: &str) -> Result<String, String> {
        Ok(format!(
            "postgres://postgres:postgres@127.0.0.1:{}/{database}",
            self.port()?
        ))
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        let _ = self
            .docker
            .run(&args(&["rm", "--force", "--volumes", &self.id]));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// Records every call and answers from a script by the first argument.
    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<Vec<String>>>,
        ready: Mutex<Vec<bool>>,
        fail_run: bool,
    }

    impl Docker for Fake {
        fn run(&self, args: &[String]) -> Result<Output, String> {
            self.calls.lock().unwrap().push(args.to_vec());
            let out = |stdout: &str, stderr: &str| {
                Ok(Output {
                    stdout: stdout.to_owned(),
                    stderr: stderr.to_owned(),
                })
            };
            match args[0].as_str() {
                "run" if self.fail_run => Err("docker run failed: no daemon".to_owned()),
                "run" => out(&format!("{ID}\n"), "Unable to find image locally\n"),
                "port" => out("0.0.0.0:49153\n127.0.0.1:49153\n[::]:49153\n", ""),
                "exec" => {
                    let mut ready = self.ready.lock().unwrap();
                    if ready.is_empty() || ready.remove(0) {
                        out("accepting connections", "")
                    } else {
                        Err("docker exec failed".to_owned())
                    }
                }
                "logs" => out("stdout line\n", "stderr line\n"),
                "inspect" => out(&format!("sha256:{}\n", "e".repeat(64)), ""),
                _ => out("", ""),
            }
        }
    }

    fn started(fake: &Arc<Fake>) -> Container {
        Container::start(fake.clone(), Kind::Timing, "n1", "pgvector/pgvector:test").unwrap()
    }

    fn called(fake: &Fake) -> Vec<String> {
        fake.calls
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.join(" "))
            .collect()
    }

    #[test]
    fn a_container_starts_with_the_harness_arguments_and_is_removed_by_its_own_id() {
        let fake = Arc::new(Fake::default());

        drop(started(&fake));

        let calls = called(&fake);
        assert!(
            calls[0].starts_with("run --detach --rm --name stube-latency-timing-n1"),
            "{}",
            calls[0]
        );
        assert_eq!(calls[1], format!("rm --force --volumes {ID}"));
        assert_eq!(calls.len(), 2, "no sweep, no other removal");
    }

    #[test]
    fn a_failed_start_removes_nothing() {
        let fake = Arc::new(Fake {
            fail_run: true,
            ..Fake::default()
        });

        let error = Container::start(fake.clone(), Kind::Proof, "n1", "img").unwrap_err();

        assert!(error.contains("no daemon"), "{error}");
        assert_eq!(called(&fake).len(), 1, "only the failed run");
    }

    #[test]
    fn pull_progress_on_stderr_is_not_the_id() {
        assert_eq!(container_id(&format!("{ID}\n")), Ok(ID.to_owned()));
        assert!(container_id("Unable to find image\n").is_err());
        assert!(container_id(&ID.to_uppercase()).is_err());
        assert!(container_id("").is_err());
    }

    #[test]
    fn the_loopback_binding_gives_the_port() {
        let fake = Arc::new(Fake::default());
        let container = started(&fake);

        assert_eq!(container.port(), Ok(49153));
        assert_eq!(
            container.url("db1").unwrap(),
            "postgres://postgres:postgres@127.0.0.1:49153/db1"
        );
        assert!(
            published_port("0.0.0.0:1\n").is_err(),
            "only a loopback binding counts"
        );
    }

    #[test]
    fn readiness_needs_two_successes_in_a_row() {
        let fake = Arc::new(Fake::default());
        *fake.ready.lock().unwrap() = vec![true, false, true, true];
        let container = started(&fake);

        assert_eq!(container.wait_ready(10, Duration::ZERO), Ok(()));
        let execs = called(&fake)
            .iter()
            .filter(|c| c.starts_with("exec"))
            .count();
        assert_eq!(execs, 4, "the streak restarted after the failure");

        *fake.ready.lock().unwrap() = vec![true, false, true, false, true, false];
        assert!(container.wait_ready(6, Duration::ZERO).is_err());
    }

    #[test]
    fn logs_hold_both_streams_and_the_digest_is_a_sha256() {
        let fake = Arc::new(Fake::default());
        let container = started(&fake);

        assert_eq!(container.logs().unwrap(), "stderr line\nstdout line\n");
        assert_eq!(
            container.image_digest().unwrap(),
            format!("sha256:{}", "e".repeat(64))
        );
    }
}
