use std::io::Write;
use std::process::Stdio;

use tempfile::NamedTempFile;
use tokio::process::Command;
use url::Url;

use super::{Error, Result};

fn client(tool: &str, url: &Url) -> Result<(Command, NamedTempFile)> {
    let host = url.host_str().ok_or(Error::Config)?;
    let port = url.port().unwrap_or(5432);
    let db = url.path().trim_start_matches('/');
    let user = url.username();
    // Compose creates hex passwords. Reject escaped URLs instead of passing
    // different credentials to libpq and sqlx.
    let password = url.password().ok_or(Error::Config)?;
    if [host, db, user, password]
        .iter()
        .any(|s| s.is_empty() || s.contains(['%', ':', '\\', '*', '\n', '\r']))
    {
        return Err(Error::Config);
    }
    let mut file = NamedTempFile::new()?;
    writeln!(file, "{host}:{port}:{db}:{user}:{password}")?;
    let mut cmd = Command::new(tool);
    cmd.env_clear()
        .env("PGHOST", host)
        .env("PGPORT", port.to_string())
        .env("PGDATABASE", db)
        .env("PGUSER", user)
        .env("PGPASSFILE", file.path())
        .env("PGCONNECT_TIMEOUT", "10")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for key in ["PATH", "LD_LIBRARY_PATH"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    Ok((cmd, file))
}

pub(super) async fn dump(
    url: &Url,
    snapshot: &str,
    trigram: bool,
    output: std::fs::File,
) -> Result<()> {
    let (mut cmd, _file) = client("pg_dump", url)?;
    if trigram {
        // Schema filters omit extensions. Keep the operator class in its original
        // schema, but never try to comment on an administrator's existing extension.
        cmd.args(["--extension=pg_trgm", "--no-comments"]);
    }
    cmd.args([
        "--format=custom",
        "--no-owner",
        "--no-privileges",
        "--schema=core",
        "--schema=m_*",
        "--snapshot",
        snapshot,
    ])
    .stdout(output);
    execute(cmd, Error::Database).await
}

async fn execute(mut cmd: Command, rejected: Error) -> Result<()> {
    let status = tokio::time::timeout(time::Duration::DAY.unsigned_abs(), cmd.status())
        .await
        .map_err(|_| Error::Database)?
        .map_err(|_| Error::Database)?;
    if status.success() {
        Ok(())
    } else {
        Err(rejected)
    }
}

pub(super) async fn list(path: &std::path::Path) -> Result<()> {
    let mut cmd = Command::new("pg_restore");
    cmd.env_clear()
        .arg("--list")
        .arg("--")
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for key in ["PATH", "LD_LIBRARY_PATH"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    execute(cmd, super::damaged(path)).await
}

/// The dump's rows of `core.schema_migrations`, as the script that would load them.
pub(super) async fn migration_records(path: &std::path::Path) -> Result<String> {
    let mut cmd = Command::new("pg_restore");
    cmd.env_clear()
        .args([
            "--data-only",
            "--schema=core",
            "--table=schema_migrations",
            "--file=-",
            "--",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for key in ["PATH", "LD_LIBRARY_PATH"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    let output = tokio::time::timeout(time::Duration::HOUR.unsigned_abs(), cmd.output())
        .await
        .map_err(|_| super::damaged(path))?
        .map_err(|_| super::damaged(path))?;
    if !output.status.success() {
        return Err(super::damaged(path));
    }
    String::from_utf8(output.stdout).map_err(|_| super::damaged(path))
}

pub(super) async fn restore(url: &Url, path: &std::path::Path) -> Result<()> {
    let (mut cmd, _file) = client("pg_restore", url)?;
    cmd.args([
        "--no-owner",
        "--no-privileges",
        "--exit-on-error",
        "--single-transaction",
        "--dbname",
        url.path().trim_start_matches('/'),
        "--",
    ])
    .arg(path);
    execute(cmd, Error::Database).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn passfile_is_private_and_ephemeral() -> Result<()> {
        let url = Url::parse("postgres://reader:secret@db/stube").map_err(|_| Error::Config)?;
        let (cmd, file) = client("pg_dump", &url)?;
        let path = file.path().to_owned();
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        assert!(!format!("{cmd:?}").contains("secret"));
        assert_eq!(
            std::fs::read_to_string(&path)?,
            "db:5432:stube:reader:secret\n"
        );
        drop(file);
        assert!(!path.exists());
        Ok(())
    }
}
