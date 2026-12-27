//! Offline Compose operations. No HTTP or MCP surface.
mod finish;
mod newer;
mod pg;
mod restore;
mod schedule;
mod snapshot;
mod upgrade;
mod verify;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Error>;

/// The newest migration a server has of each source, by the source's tracking key.
pub type KnownMigrations = BTreeMap<String, u32>;

#[derive(Debug)]
enum Error {
    Config,
    Destination,
    /// Another backup holds the destination's lock.
    Running,
    /// The destination has no room left for the backup.
    Full,
    Key,
    Busy(i64),
    Occupied,
    Database,
    Storage(io::Error),
    /// Names the file, table or record that is wrong.
    Integrity(String),
    /// A file of a set that this user may not open. Nothing is known about its content.
    Unreadable(String),
    Newer {
        made_by: String,
        migration: String,
    },
    /// An update step that stops, or reports, with this message.
    Upgrade(String),
    /// A database-only set is restored onto the file store it was made with.
    KeepFiles,
    /// `--keep-files` found no file store.
    NoFiles,
    /// The restore finished, but these files' content is not in the file store.
    Missing {
        count: usize,
        first: Vec<String>,
    },
}

/// What a person can do about [`Error::Full`].
const FULL: &str = "the backup destination is full, so no backup was made and no earlier \
                    backup was removed; free space there or choose another destination \
                    (STUBE_BACKUP_PATH)";

/// The file that is missing or not what the set records.
fn damaged(path: &Path) -> Error {
    Error::Integrity(path.display().to_string())
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

/// Dispatch the offline command, keeping database errors and secrets out of logs.
pub async fn run(args: &[OsString], known: &KnownMigrations) -> ExitCode {
    let args: Vec<_> = args
        .iter()
        .map(|a| a.to_str().unwrap_or_default())
        .collect();
    let result = match args.as_slice() {
        ["backup", "schedule"] => schedule::run(false).await.map(Some),
        ["backup", "schedule", "--once"] => schedule::run(true).await.map(Some),
        ["backup", "healthcheck"] => schedule::health().map(Some),
        ["restore", rest @ ..] => match restore_arguments(rest) {
            Some((set, key_file, keep_files)) => restore::restore(set, key_file, keep_files, known)
                .await
                .map(Some),
            None => Err(Error::Config),
        },
        ["backup", "verify", set] => verify::verify(set, false).await.map(Some),
        ["backup", "verify", set, "--deep"] => verify::verify(set, true).await.map(Some),
        ["backup", "create", "--with-blobs"] => {
            let result = snapshot::create("manual", None).await;
            snapshot::report(&result).await;
            result.map(Some)
        }
        ["upgrade"] => upgrade::run(known, false).await,
        ["upgrade", "--plan"] => upgrade::run(known, true).await,
        _ => Err(Error::Config),
    };
    match result {
        Ok(path) => {
            if let Some(path) = path {
                let _ = writeln!(io::stdout(), "{}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            let (code, message) = explain(error, &args);
            let _ = writeln!(io::stderr(), "stube: {message}");
            ExitCode::from(code)
        }
    }
}

/// The exit status and the words for a person, for an error of the command `args`.
fn explain(error: Error, args: &[&str]) -> (u8, String) {
    match error {
            Error::Full => (1, FULL.to_owned()),
            Error::Running => (1, "another backup is running on this destination".into()),
            Error::Destination => (1,"reconnect the backup destination with its .stube-backup marker and restart backup".into()),
            Error::Key => (2, "server.master_key_file missing or mismatched; supply the matching separate key with --key-file only on an empty target".into()),
            Error::Busy(n) => (2,format!("stop Stube and its workers before restore ({n} application sessions)")),
            Error::Occupied => (
                2,
                "this server already holds data, from an earlier restore try or because it \
                 is in use, so nothing was restored; your saved key is not the problem. To \
                 start over, restore onto new empty volumes; the backup is not changed"
                    .to_owned(),
            ),
            Error::Config if args.starts_with(&["backup", "verify"]) => (
                2,
                "check backup verify arguments and deep verification provisioning credentials, database host and port".to_owned(),
            ),
            Error::Config if args.first() == Some(&"upgrade") => (
                2,
                "check the backup login (backup.url in STUBE_OPS__SECRETS_DIR) and the \
                 database host; the update was not started by this command"
                    .to_owned(),
            ),
            Error::Config => (
                2,
                "check command and credentials: backup create --with-blobs needs a read-only BYPASSRLS login, deep verification and restore need provisioning credentials"
                    .to_owned(),
            ),
            Error::Database if args.starts_with(&["backup", "create"]) => (
                1,
                "database operation failed; check PostgreSQL tools, credentials and the free \
                 space at the backup destination"
                    .to_owned(),
            ),
            Error::Database => (
                1,
                "database operation failed; check PostgreSQL tools and credentials".to_owned(),
            ),
            Error::Storage(e) => (1, format!("storage unavailable: {e}")),
            Error::Newer { made_by, migration } => (
                2,
                newer::message(&made_by, env!("CARGO_PKG_VERSION"), &migration),
            ),
            Error::Upgrade(message) => (2, message),
            Error::KeepFiles => (
                2,
                "this set holds the database only, made before an update. Restore it onto \
                 the file store it was made with: add --keep-files (the files are not \
                 changed). Nothing was changed"
                    .to_owned(),
            ),
            Error::NoFiles => (
                2,
                format!(
                    "--keep-files found no file store at {}: mount the one this server \
                     used before, or restore a full set. Nothing was changed",
                    data().display()
                ),
            ),
            Error::Missing { count, first } => (
                3,
                format!(
                    "the restore finished, but the content of {count} stored files is missing \
                     from the file store or has a different size (for example because it was \
                     removed after the copy was made). The first: {}",
                    first.join(", ")
                ),
            ),
            Error::Integrity(what) => (
                3,
                format!("missing data, checksum mismatch or inconsistent restore: {what}"),
            ),
            Error::Unreadable(path) => (
                1,
                format!(
                    "cannot read {path}: permission denied. Nothing is known to be damaged. \
                     Files and folders must be readable by the user Stube runs as (10001 in \
                     the Compose setup); a copy made by another user changes their owner"
                ),
            ),
        }
}

/// The set, the separate key file and `--keep-files` of a `restore` command line.
fn restore_arguments<'a>(args: &[&'a str]) -> Option<(&'a str, Option<&'a str>, bool)> {
    let (mut set, mut key_file, mut keep_files) = (None, None, false);
    let mut rest = args.iter();
    while let Some(&arg) = rest.next() {
        match arg {
            "--from" if set.is_none() => set = Some(*rest.next()?),
            "--key-file" if key_file.is_none() => key_file = Some(*rest.next()?),
            "--keep-files" if !keep_files => keep_files = true,
            _ => return None,
        }
    }
    Some((set?, key_file, keep_files))
}

fn setting(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name).map_or_else(|| PathBuf::from(default), PathBuf::from)
}

fn root() -> PathBuf {
    setting("STUBE_BACKUP__DIR", "/backups")
}
fn data() -> PathBuf {
    setting("STUBE_SERVER__DATA_DIR", "/data").join("blobs")
}

fn private(path: &Path) -> Result<File> {
    Ok(File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?)
}

fn directory(path: &Path, recursive: bool) -> Result<()> {
    Ok(fs::DirBuilder::new()
        .mode(0o700)
        .recursive(recursive)
        .create(path)?)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn checksum(path: &Path) -> Result<String> {
    let mut sha = Sha256::new();
    let mut file = regular(path)?;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    Ok(hex(&sha.finalize()))
}

#[derive(Serialize, Deserialize)]
struct Object {
    household: Uuid,
    hash: String,
    size: u64,
}

impl Object {
    fn path(&self) -> Result<PathBuf> {
        if self.hash.len() != 64 || !self.hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Integrity(
                "an object hash in manifest.json".to_owned(),
            ));
        }
        Ok(Path::new("v1")
            .join(self.household.to_string())
            .join(&self.hash[..2])
            .join(&self.hash[2..4])
            .join(&self.hash))
    }

    fn check(&self, path: &Path) -> Result<()> {
        let mut hash = blake3::Hasher::new();
        let size = io::copy(&mut regular(path)?, &mut hash)?;
        if size != self.size || hash.finalize().to_hex().as_str() != self.hash {
            return Err(damaged(path));
        }
        Ok(())
    }
}

// A server-writable path must never resolve to the scheduler's secrets.
fn regular(path: &Path) -> Result<File> {
    use rustix::fs::{Mode, OFlags, openat};
    use rustix::io::Errno;
    use std::path::Component;
    let mut file = File::open(if path.is_absolute() { "/" } else { "." })?;
    for part in path.components() {
        let name = match part {
            Component::Normal(name) => name,
            Component::RootDir | Component::CurDir => continue,
            _ => return Err(damaged(path)),
        };
        file = openat(
            &file,
            name,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|error| match error {
            Errno::ACCESS | Errno::PERM => Error::Unreadable(path.display().to_string()),
            _ => damaged(path),
        })?
        .into();
    }
    if !file.metadata()?.is_file() {
        return Err(damaged(path));
    }
    Ok(file)
}

fn copy(src: &Path, dest: &Path) -> Result<()> {
    directory(dest.parent().ok_or(Error::Config)?, true)?;
    let mut file = private(dest)?;
    io::copy(&mut regular(src)?, &mut file)?;
    file.sync_all()?;
    Ok(())
}

/// A temporary folder that `regular` accepts: macOS keeps its own behind a symbolic link.
#[cfg(test)]
fn temp() -> io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir())?)
}
