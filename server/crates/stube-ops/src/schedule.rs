use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{Error, Result, root, snapshot, verify};

fn destination(dir: &Path) -> Result<()> {
    if !dir
        .join(".stube-backup")
        .symlink_metadata()
        .is_ok_and(|m| m.is_file())
    {
        return Err(Error::Destination);
    }
    Ok(())
}

fn complete(dir: &Path) -> Result<Vec<(OffsetDateTime, PathBuf)>> {
    if !dir.try_exists()? {
        return Ok(Vec::new());
    }
    let mut sets = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let path = entry.path();
        let Some(created) = verify::inventory(&path)
            .ok()
            .filter(|m| m.kind == "scheduled")
            .and_then(|m| OffsetDateTime::parse(&m.created_at, &Rfc3339).ok())
            .filter(|date| *date <= OffsetDateTime::now_utc())
        else {
            let _ = writeln!(
                io::stderr(),
                "ignoring damaged scheduled manifest in {}",
                path.display()
            );
            continue;
        };
        sets.push((created, path));
    }
    sets.sort_unstable();
    Ok(sets)
}

fn prune(dir: &Path, keep: usize) -> Result<()> {
    let sets = complete(dir)?;
    let remove = sets.len().saturating_sub(keep.max(1));
    for (_, path) in sets.into_iter().take(remove) {
        fs::remove_dir_all(path)?;
    }
    Ok(())
}

enum Last {
    /// A recent enough set, and how long until the next one is due.
    Recent(PathBuf, Duration),
    /// A backup is due; the newest set, if there is one.
    Due(Option<PathBuf>),
}

fn last(interval: Duration) -> Result<Last> {
    destination(&root())?;
    let Some((created, path)) = complete(&root().join("scheduled"))?.pop() else {
        return Ok(Last::Due(None));
    };
    let age = OffsetDateTime::now_utc() - created;
    if age.is_negative() {
        let what = format!("{} is dated in the future", path.display());
        return Err(Error::Integrity(what));
    }
    if age < interval {
        return Ok(Last::Recent(
            path,
            interval.saturating_sub(age.unsigned_abs()),
        ));
    }
    Ok(Last::Due(Some(path)))
}

/// A new set, complete only once it has been read back.
async fn verified(previous: Option<&Path>) -> Result<PathBuf> {
    let path = snapshot::create("scheduled", previous).await?;
    if let Err(error) = verify::inspect(&path).await {
        fs::remove_file(path.join("manifest.json"))?;
        return Err(error);
    }
    destination(&root())?;
    Ok(path)
}

async fn tick(interval: Duration, keep: usize) -> Result<(PathBuf, Duration)> {
    let started = Instant::now();
    let result = match last(interval) {
        Ok(Last::Recent(path, wait)) => return Ok((path, wait)),
        Ok(Last::Due(previous)) => verified(previous.as_deref()).await,
        Err(error) => Err(error),
    };
    snapshot::report(&result).await;
    let path = result?;
    let _ = writeln!(io::stderr(), "verified scheduled backup {}", path.display());
    prune(&root().join("scheduled"), keep)?;
    Ok((path, interval.saturating_sub(started.elapsed())))
}

fn backoff(failures: u32) -> Duration {
    Duration::from_secs((900u64 << failures.min(5)).min(6 * 3600))
}

fn heartbeat() -> PathBuf {
    std::env::temp_dir().join("backup-heartbeat")
}

fn fresh(elapsed: Duration) -> bool {
    elapsed < Duration::from_secs(120)
}

pub(super) fn health() -> Result<PathBuf> {
    let path = heartbeat();
    if path.metadata()?.modified()?.elapsed().is_ok_and(fresh) {
        Ok(path)
    } else {
        Err(Error::Destination)
    }
}

fn pulse(path: &Path) -> Result<()> {
    let dir = path.parent().ok_or(Error::Config)?;
    tempfile::NamedTempFile::new_in(dir)?
        .persist(path)
        .map_err(|e| Error::Storage(e.error))?;
    Ok(())
}

// Local filesystem calls can block the runtime thread. Stop reporting
// progress after the same day-long limit as the dump process.
async fn monitored(period: Duration, keep: usize) -> Result<(PathBuf, Duration)> {
    let (stop, done) = std::sync::mpsc::channel::<()>();
    let heartbeat_thread = std::thread::spawn(move || {
        for _ in 0..1440 {
            pulse(&heartbeat())?;
            if !matches!(
                done.recv_timeout(Duration::from_secs(60)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                break;
            }
        }
        Ok::<(), Error>(())
    });
    let result = tick(period, keep).await;
    drop(stop);
    heartbeat_thread.join().map_err(|_| Error::Destination)??;
    result
}

pub(super) async fn run(once: bool) -> Result<PathBuf> {
    let schedule = std::env::var("STUBE_BACKUP__SCHEDULE").unwrap_or_else(|_| "24h".into());
    let keep = std::env::var("STUBE_BACKUP__KEEP")
        .unwrap_or_else(|_| "7".into())
        .parse::<usize>()
        .map_err(|_| Error::Config)?;
    if keep == 0 {
        return Err(Error::Config);
    }
    let interval = match schedule.as_str() {
        "off" => None,
        s => Some(Duration::from_secs(
            s.strip_suffix('h')
                .and_then(|h| h.parse::<u64>().ok())
                .filter(|&n| n > 0)
                .and_then(|h| h.checked_mul(3600))
                .ok_or(Error::Config)?,
        )),
    };
    let mut retry = Instant::now();
    let mut failures = 0;
    loop {
        if let Some(period) = interval {
            if Instant::now() >= retry || (failures == 0 && destination(&root()).is_err()) {
                if once {
                    return tick(period, keep).await.map(|(path, _)| path);
                }
                match monitored(period, keep).await {
                    Ok((_, remaining)) => {
                        failures = 0;
                        retry = Instant::now().checked_add(remaining).ok_or(Error::Config)?;
                    }
                    Err(error) => {
                        let delay = backoff(failures);
                        failures = failures.saturating_add(1);
                        retry = Instant::now() + delay;
                        let why = match error {
                            Error::Full => format!(": {}", super::FULL),
                            Error::Running => ": another backup is running".to_owned(),
                            error => format!(
                                " ({error:?}); check PostgreSQL and reconnect the marked destination"
                            ),
                        };
                        let _ = writeln!(
                            io::stderr(),
                            "scheduled backup failed{why}. Retry in {} minutes or run docker compose restart backup",
                            delay.as_secs() / 60
                        );
                    }
                }
            }
        } else if once {
            return Ok(root());
        }
        if failures == 0 {
            pulse(&heartbeat())?;
        } else {
            let _ = fs::remove_file(heartbeat());
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_and_health_are_bounded() {
        assert_eq!(backoff(0).as_secs(), 900);
        assert_eq!(backoff(1).as_secs(), 1800);
        assert_eq!(backoff(50).as_secs(), 21600);
        assert!(!fresh(Duration::from_secs(120)));
    }

    #[test]
    fn retention_preserves_last_good_set_and_unrelated_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for day in 1..=4 {
            let path = dir.path().join(day.to_string());
            fs::create_dir(&path)?;
            let manifest = serde_json::json!({"format":1,"kind":"scheduled","status":"complete",
                "stube_version":"0.1.0","postgres_major":16,"applied_set_digest":"d".repeat(64),
                "created_at":format!("2026-01-0{day}T00:00:00Z"),
                "database":{"file":"database.dump","bytes":1,"sha256":"a".repeat(64)},
                "key":{"versions":[{"version":1,"fingerprint":"v1:1234567890abcdef"}]},
                "blobs":{"mode":"included","count":0,"bytes":u64::from(day == 4),"objects":[],"metadata":{"v1/README.txt":"b".repeat(64)}},
                "rows":{"core.blobs":0}});
            fs::write(path.join("manifest.json"), manifest.to_string())?;
            fs::write(path.join("database.dump"), b"x")?;
            if day != 3 {
                fs::create_dir_all(path.join("blobs/v1"))?;
                fs::write(path.join("blobs/v1/README.txt"), b"x")?;
            }
        }
        fs::create_dir_all(dir.path().join("broken/manifest.json"))?;
        assert_eq!(complete(dir.path())?.len(), 2);
        prune(dir.path(), 1)?;
        assert!(!dir.path().join("1").exists());
        assert!(dir.path().join("2").exists());
        assert!(dir.path().join("3").exists());
        assert!(dir.path().join("4").exists());
        Ok(())
    }
}
