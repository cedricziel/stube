//! The master key file at startup (design D10): created once, never
//! silently replaced, and checked against `core.sealing_keys`.

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::sealer::{KeyFileError, KeyRing};
use crate::{Db, DbError};

/// The configuration key naming the file, for error messages.
const KEY: &str = "server.master_key_file";

/// The master key cannot be used; messages never contain key material.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MasterKeyError {
    /// The file is missing but values were sealed with it.
    #[error(
        "the master key file {} ({KEY}) is missing, but data was sealed with it; restore the \
         file from backup (a new key cannot open that data)",
        path.display()
    )]
    MissingAfterUse {
        /// The key file.
        path: PathBuf,
    },
    /// A key in the file differs from the one recorded for its version.
    #[error(
        "key version {version} in {} ({KEY}) is not the key this instance recorded at first use",
        path.display()
    )]
    Foreign {
        /// The key file.
        path: PathBuf,
        /// The mismatching version.
        version: u32,
    },
    /// The file no longer holds the newest recorded version.
    #[error(
        "{} ({KEY}) no longer holds key version {version}, the newest one recorded; restore it",
        path.display()
    )]
    NewestMissing {
        /// The key file.
        path: PathBuf,
        /// The newest recorded version.
        version: u32,
    },
    /// The file is readable or writable by others than its owner, or owned
    /// by another user.
    #[error("{} ({KEY}) must be owned by the server's user with mode 0600; {problem}", path.display())]
    Permissions {
        /// The key file.
        path: PathBuf,
        /// What is wrong.
        problem: String,
    },
    /// The file is malformed.
    #[error("{} ({KEY}): {source}", path.display())]
    Malformed {
        /// The key file.
        path: PathBuf,
        /// What is wrong, without key material.
        source: KeyFileError,
    },
    /// The file cannot be read or created.
    #[error("{} ({KEY}): {reason}", path.display())]
    Io {
        /// The key file.
        path: PathBuf,
        /// The I/O error kind.
        reason: String,
    },
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for MasterKeyError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// Opens the master key ring at `path`, checking it against the versions
/// recorded in `core.sealing_keys`:
///
/// - no file and nothing recorded: generates version 1, writes the file
///   with mode 0600 and records its key check (the first start);
/// - no file but versions recorded: refuses, the key must be restored;
/// - otherwise every version in the file must match its recorded check,
///   new versions are recorded, and the newest recorded version must still
///   be in the file (older ones may be retired).
///
/// # Errors
///
/// [`MasterKeyError`] naming the file, never a key.
pub async fn open_key_ring(db: &Db, path: &Path) -> Result<KeyRing, MasterKeyError> {
    let io = |e: std::io::Error| MasterKeyError::Io {
        path: path.to_owned(),
        reason: e.kind().to_string(),
    };
    // Read the file before locking the table; only a first start writes
    // under the lock. An unreadable path is an error, never "missing".
    let existing = if path.try_exists().map_err(io)? {
        check_permissions(path)?;
        let text = zeroize::Zeroizing::new(std::fs::read_to_string(path).map_err(io)?);
        Some(
            KeyRing::parse(&text).map_err(|source| MasterKeyError::Malformed {
                path: path.to_owned(),
                source,
            })?,
        )
    } else {
        None
    };
    let mut tx = db.instance_tx().await?;
    // Serialize concurrent first starts of several instances.
    sqlx::query("LOCK TABLE core.sealing_keys IN SHARE ROW EXCLUSIVE MODE")
        .execute(tx.conn())
        .await?;
    let recorded: BTreeMap<i32, Vec<u8>> =
        sqlx::query_as("SELECT version, key_check FROM core.sealing_keys")
            .fetch_all(tx.conn())
            .await?
            .into_iter()
            .collect();

    let ring = if let Some(ring) = existing {
        ring
    } else if recorded.is_empty() {
        let (ring, text) = KeyRing::generate(1).map_err(|_| MasterKeyError::Io {
            path: path.to_owned(),
            reason: "no randomness available".into(),
        })?;
        write_owner_only(path, &text).map_err(io)?;
        tracing::info!(path = %path.display(), "created the master key file; back it up separately from the database");
        ring
    } else {
        return Err(MasterKeyError::MissingAfterUse {
            path: path.to_owned(),
        });
    };

    for version in ring.versions() {
        let check = ring.key_check(version).unwrap_or_default();
        let db_version = i32::try_from(version).unwrap_or(i32::MAX);
        match recorded.get(&db_version) {
            Some(recorded) if *recorded == check => {}
            Some(_) => {
                return Err(MasterKeyError::Foreign {
                    path: path.to_owned(),
                    version,
                });
            }
            None => {
                sqlx::query("INSERT INTO core.sealing_keys (version, key_check) VALUES ($1, $2)")
                    .bind(db_version)
                    .bind(check)
                    .execute(tx.conn())
                    .await?;
            }
        }
    }
    if let Some((&newest, _)) = recorded.last_key_value() {
        let newest = u32::try_from(newest).unwrap_or_default();
        if !ring.versions().contains(&newest) {
            return Err(MasterKeyError::NewestMissing {
                path: path.to_owned(),
                version: newest,
            });
        }
    }
    tx.commit().await?;
    Ok(ring)
}

fn check_permissions(path: &Path) -> Result<(), MasterKeyError> {
    let problem = |problem: String| MasterKeyError::Permissions {
        path: path.to_owned(),
        problem,
    };
    let metadata = std::fs::metadata(path).map_err(|e| problem(e.kind().to_string()))?;
    let mode = metadata.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        return Err(problem(format!("it has mode {mode:04o}")));
    }
    let euid = rustix::process::geteuid().as_raw();
    if metadata.uid() != euid {
        return Err(problem(format!(
            "it is owned by uid {}, the server runs as uid {euid}",
            metadata.uid()
        )));
    }
    Ok(())
}

/// Creates `path` (and its directory) with mode 0600, durably and never
/// overwriting: the key goes to a temporary file that is synced and then
/// hard-linked into place, and the directory is synced, so a crash leaves
/// either no key file or a complete one.
fn write_owner_only(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".master.key.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::hard_link(&temp, path)
    })();
    let _ = std::fs::remove_file(&temp);
    written?;
    std::fs::File::open(dir)?.sync_all()?;
    if let Some(grandparent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::File::open(grandparent)?.sync_all()?;
    }
    Ok(())
}
