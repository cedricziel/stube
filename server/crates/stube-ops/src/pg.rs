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

pub(super) async fn dump(url: &Url, snapshot: &str, output: std::fs::File) -> Result<()> {
    let (mut cmd, _file) = client("pg_dump", url)?;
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

/// The name of the trigram index on search titles (search migration 6). The server builds
/// it at start, where the extension can be created, so a restore never loads it: the
/// index needs the `pg_trgm` operator class, which a schema-filtered dump leaves out and a
/// fresh database, or a role that may not create extensions, does not have.
const TRIGRAM_INDEX: &str = "search_documents_title_trgm";

/// `toc` without the entry that creates [`TRIGRAM_INDEX`]. Anything else, including a list
/// from a dump made before that index existed, comes back as it was.
fn without_trigram_index(toc: &str) -> String {
    let mut kept = String::with_capacity(toc.len());
    for line in toc.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words
            .windows(3)
            .any(|window| window == ["INDEX", "core", TRIGRAM_INDEX])
        {
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

/// The dump's table of contents without the trigram index, as a file `pg_restore` reads
/// with `--use-list`.
async fn restore_list(path: &std::path::Path) -> Result<NamedTempFile> {
    let mut cmd = Command::new("pg_restore");
    cmd.env_clear()
        .arg("--list")
        .arg("--")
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
    let toc = String::from_utf8(output.stdout).map_err(|_| super::damaged(path))?;
    let mut file = NamedTempFile::new()?;
    file.write_all(without_trigram_index(&toc).as_bytes())?;
    file.flush()?;
    Ok(file)
}

pub(super) async fn restore(url: &Url, path: &std::path::Path) -> Result<()> {
    let list = restore_list(path).await?;
    let (mut cmd, _file) = client("pg_restore", url)?;
    cmd.args([
        "--no-owner",
        "--no-privileges",
        "--exit-on-error",
        "--single-transaction",
        "--dbname",
        url.path().trim_start_matches('/'),
        "--use-list",
    ])
    .arg(list.path())
    .arg("--")
    .arg(path);
    execute(cmd, Error::Database).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const TOC: &str = "\
;
; Archive created at 2026-12-26 07:00:00 UTC
3280; 1259 16631 TABLE core search_documents stube
3427; 1259 22611 INDEX core search_documents_title_trgm stube
3428; 1259 22612 INDEX core search_documents_refold stube
3429; 1259 22613 INDEX core search_documents_title_trgm_other stube
";

    #[test]
    fn the_trigram_index_is_left_out_of_a_restore_and_nothing_else() {
        let kept = without_trigram_index(TOC);

        assert!(!kept.contains(" search_documents_title_trgm "), "{kept}");
        assert_eq!(kept.lines().count(), TOC.lines().count() - 1);
        for kept_line in [
            "TABLE core search_documents",
            "search_documents_refold",
            "title_trgm_other",
        ] {
            assert!(kept.contains(kept_line), "{kept}");
        }
    }

    #[test]
    fn a_list_from_before_the_trigram_index_is_unchanged() {
        let old = "3280; 1259 16631 TABLE core search_documents stube\n";

        assert_eq!(without_trigram_index(old), old);
    }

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
