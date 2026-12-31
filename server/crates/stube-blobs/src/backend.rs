//! The storage backend, chosen once at startup and probed with a write and a delete
//! (design decision 3), so a misconfiguration stops startup instead of the first upload.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(any(test, feature = "testing"))]
use std::sync::atomic::AtomicU64;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::space::Space;
use object_store::aws::{AmazonS3Builder, AmazonS3ConfigKey};
use object_store::local::LocalFileSystem;
use object_store::path::Path as ObjectPath;
use object_store::prefix::PrefixStore;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};

use crate::config::{BackendKind, BlobsConfig, S3Config, ServerSideEncryption};
use crate::layout;

/// How long the startup probe may take. `object_store` retries a request for up to
/// three minutes, so an endpoint that drops packets would otherwise hold startup that long.
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// The blob backend and the local staging directory.
#[derive(Clone)]
pub struct Backend {
    store: Arc<dyn ObjectStore>,
    staging_dir: PathBuf,
    /// The local backend's root; `None` for any other.
    local_root: Option<PathBuf>,
    /// How much room there is to write.
    space: Space,
    /// Whether the storage has to carry this server's marker.
    marked: bool,
}

/// Leaves out the store: the S3 store's `Debug` prints the access key id, a secret.
impl fmt::Debug for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Backend")
            .field("staging_dir", &self.staging_dir)
            .finish_non_exhaustive()
    }
}

/// Why the backend cannot be used, naming the setting to fix.
#[derive(Debug, thiserror::Error)]
#[error("`{key}`: {reason}")]
pub struct BackendError {
    /// The dotted configuration key.
    pub key: &'static str,
    /// What failed.
    pub reason: String,
}

impl BackendError {
    fn new(key: &'static str, reason: impl fmt::Display) -> Self {
        Self {
            key,
            reason: reason.to_string(),
        }
    }
}

impl Backend {
    /// Builds the backend `config` names, creating local directories under `data_dir`
    /// as needed, and probes it: it writes `v1/README.txt`, writes and deletes a probe
    /// object, and checks that the staging directory is writable.
    ///
    /// # Errors
    ///
    /// [`BackendError`] naming `blobs.path`, `blobs.staging_dir`, `blobs.s3.bucket`
    /// (when unset) or `blobs.s3` (when the bucket cannot be reached or used).
    pub async fn open(config: &BlobsConfig, data_dir: &Path) -> Result<Self, BackendError> {
        Self::open_with_timeout(config, data_dir, PROBE_TIMEOUT).await
    }

    async fn open_with_timeout(
        config: &BlobsConfig,
        data_dir: &Path,
        timeout: Duration,
    ) -> Result<Self, BackendError> {
        let mut local_root = None;
        let (store, key): (Arc<dyn ObjectStore>, _) = match config.backend {
            BackendKind::S3 => (s3(config.s3.as_ref())?, "blobs.s3"),
            BackendKind::Local => {
                let path = config.path(data_dir);
                tokio::fs::create_dir_all(&path)
                    .await
                    .map_err(|e| BackendError::new("blobs.path", e))?;
                let local = LocalFileSystem::new_with_prefix(&path)
                    .map_err(|e| BackendError::new("blobs.path", e))?
                    // Off by default. The staging file goes once the database says the blob
                    // is stored, so the copy has to be on the disk before that.
                    .with_fsync(true);
                local_root = Some(path);
                (Arc::new(local), "blobs.path")
            }
        };
        tokio::time::timeout(timeout, probe(store.as_ref()))
            .await
            .map_err(|_| BackendError::new(key, format!("did not answer within {timeout:?}")))?
            .map_err(|e| BackendError::new(key, e))?;
        let staging_dir = config.staging_dir(data_dir);
        probe_staging(&staging_dir)
            .await
            .map_err(|e| BackendError::new("blobs.staging_dir", e))?;
        let volumes = std::iter::once(staging_dir.clone())
            .chain(local_root.clone())
            .collect();
        Ok(Self {
            store,
            staging_dir,
            local_root,
            space: Space::Volumes(volumes),
            marked: true,
        })
    }

    /// A backend over `store` with staging in `staging_dir`, without the startup probe;
    /// and without a marker, for tests that wrap a store.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn from_parts(store: Arc<dyn ObjectStore>, staging_dir: PathBuf) -> Self {
        Self {
            store,
            staging_dir,
            local_root: None,
            // A wrapped store in a test has no real volume behind it.
            space: Space::Fixed(Arc::new(AtomicU64::new(u64::MAX))),
            marked: false,
        }
    }

    /// The same backend, reporting `available` free bytes; for tests that need a full
    /// disk.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn with_available_space(self, available: u64) -> Self {
        self.with_free_space(Arc::new(AtomicU64::new(available)))
    }

    /// The same backend, reading its free bytes from `free`; for tests in which the
    /// disk fills up.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_free_space(mut self, free: Arc<AtomicU64>) -> Self {
        self.space = Space::Fixed(free);
        self
    }

    /// The same backend on a disk of `bytes`, of which the staged files take their
    /// share.
    #[cfg(test)]
    pub(crate) fn with_capacity(mut self, bytes: u64) -> Self {
        self.space = Space::Capacity(bytes, self.staging_dir.clone());
        self
    }

    /// The same backend, whose storage has to carry this server's marker.
    #[cfg(test)]
    pub(crate) fn with_marker(mut self) -> Self {
        self.marked = true;
        self
    }

    /// The same backend, treating its store as a local one, which keeps a second copy
    /// of what it publishes.
    #[cfg(test)]
    pub(crate) fn with_local_copies(mut self) -> Self {
        self.local_root = Some(self.staging_dir.clone());
        self
    }

    /// Whether the storage has to carry this server's marker.
    pub(crate) const fn is_marked(&self) -> bool {
        self.marked
    }

    /// Whether publishing writes a second copy to a local disk.
    pub(crate) const fn keeps_a_copy(&self) -> bool {
        self.local_root.is_some()
    }

    /// Whether a staged file of `len` bytes can be published: a local store's copy has
    /// to fit beside it.
    pub(crate) fn can_publish(&self, len: u64) -> bool {
        !self.keeps_a_copy() || len <= self.staging_available()
    }

    /// The bytes blobs may still write now.
    #[must_use]
    pub fn staging_available(&self) -> u64 {
        self.space.available()
    }

    /// The bytes work in the background may still write now; it leaves room to uploads.
    pub(crate) fn background_available(&self) -> u64 {
        self.space.available_in_background()
    }

    /// A backend keeping objects in memory, for tests of code that uses the store.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn in_memory(staging_dir: PathBuf) -> Self {
        Self::from_parts(Arc::new(object_store::memory::InMemory::new()), staging_dir)
    }

    /// The object store, rooted at the layout root (`blobs.path` or `blobs.s3.prefix`).
    #[must_use]
    pub fn store(&self) -> &Arc<dyn ObjectStore> {
        &self.store
    }

    /// The directory the local backend keeps its objects in.
    pub(crate) fn local_root(&self) -> Option<&Path> {
        self.local_root.as_deref()
    }

    /// The local staging directory.
    #[must_use]
    pub fn staging_dir(&self) -> &Path {
        &self.staging_dir
    }
}

fn s3(config: Option<&S3Config>) -> Result<Arc<dyn ObjectStore>, BackendError> {
    let bucket_missing = || BackendError::new("blobs.s3.bucket", "`blobs.backend` is `s3`");
    let config = config.ok_or_else(bucket_missing)?;
    let bucket = config.bucket.as_ref().ok_or_else(bucket_missing)?;
    install_tls_provider();
    let mut builder = AmazonS3Builder::new()
        .with_bucket_name(bucket)
        .with_allow_http(config.allow_http);
    if let Some(region) = &config.region {
        builder = builder.with_region(region);
    }
    if let Some(endpoint) = &config.endpoint {
        builder = builder.with_endpoint(endpoint);
    }
    if let Some(key) = &config.access_key_id {
        builder = builder.with_access_key_id(key.expose());
    }
    if let Some(secret) = &config.secret_access_key {
        builder = builder.with_secret_access_key(secret.expose());
    }
    let sse = match config.server_side_encryption {
        ServerSideEncryption::Aes256 => Some("AES256"),
        ServerSideEncryption::Kms => Some("aws:kms"),
        ServerSideEncryption::None => None,
    };
    if let Some(sse) = sse {
        // The encryption key enum is not exported; its config name is stable.
        let key: AmazonS3ConfigKey = "aws_server_side_encryption"
            .parse()
            .map_err(|e| BackendError::new("blobs.s3.server_side_encryption", e))?;
        builder = builder.with_config(key, sse);
    }
    let store = builder
        .build()
        .map_err(|e| BackendError::new("blobs.s3", e))?;
    if config.prefix.is_empty() {
        Ok(Arc::new(store))
    } else {
        Ok(Arc::new(PrefixStore::new(
            store,
            ObjectPath::from(config.prefix.as_str()),
        )))
    }
}

/// Makes ring the process's TLS provider unless one is installed already: the S3
/// client's reqwest is built without a provider of its own.
fn install_tls_provider() {
    #[expect(
        deprecated,
        reason = "ring, as for sqlx and identity: aws-lc-rs needs a C toolchain"
    )]
    let provider = rustls::crypto::ring::default_provider();
    // An error means another part of the server installed one first, which is fine.
    let _ = provider.install_default();
}

/// Writes the README, then writes and deletes a probe object.
async fn probe(store: &dyn ObjectStore) -> Result<(), object_store::Error> {
    store
        .put(
            &ObjectPath::from(layout::README),
            PutPayload::from_static(layout::README_TEXT.as_bytes()),
        )
        .await?;
    let probe = ObjectPath::from(format!("{}/{}", layout::VERSION, probe_name()));
    store.put(&probe, PutPayload::from_static(b"probe")).await?;
    store.delete(&probe).await
}

async fn probe_staging(dir: &Path) -> std::io::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let probe = dir.join(probe_name());
    tokio::fs::write(&probe, b"probe").await?;
    tokio::fs::remove_file(probe).await
}

/// A probe object name unique to this start, so instances that share a backend and a
/// process id (PID 1 in containers) do not delete each other's probe.
fn probe_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(".probe-{}-{nanos}", std::process::id())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn local(path: &Path) -> BlobsConfig {
        BlobsConfig {
            path: Some(path.to_path_buf()),
            ..BlobsConfig::default()
        }
    }

    #[tokio::test]
    async fn startup_probe_writes_readme_and_removes_probe_object() {
        let data = tempfile::TempDir::new().unwrap();

        let backend = Backend::open(&BlobsConfig::default(), data.path())
            .await
            .unwrap();

        let root = data.path().join("blobs");
        let readme = std::fs::read_to_string(root.join("v1/README.txt")).unwrap();
        assert!(
            readme.contains("v1/<household_id>/<aa>/<bb>/<blake3>"),
            "{readme}"
        );
        let entries: Vec<_> = std::fs::read_dir(root.join("v1"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries, ["README.txt"]);
        assert_eq!(backend.staging_dir(), data.path().join("staging"));
        assert_eq!(std::fs::read_dir(backend.staging_dir()).unwrap().count(), 0);

        // A second start finds its README and probes again.
        Backend::open(&BlobsConfig::default(), data.path())
            .await
            .unwrap();
    }

    /// Nothing but a power cut shows that a sync is missing, so this reads the setting.
    #[tokio::test]
    async fn a_local_store_syncs_what_it_publishes() {
        let data = tempfile::TempDir::new().unwrap();

        let backend = Backend::open(&BlobsConfig::default(), data.path())
            .await
            .unwrap();

        let store = format!("{:?}", backend.store());
        assert!(store.contains("fsync: true"), "{store}");
    }

    #[tokio::test]
    async fn startup_fails_when_local_path_not_writable() {
        let data = tempfile::TempDir::new().unwrap();
        let read_only = data.path().join("read-only");
        std::fs::create_dir(&read_only).unwrap();
        std::fs::set_permissions(&read_only, std::fs::Permissions::from_mode(0o555)).unwrap();
        let file = data.path().join("file");
        std::fs::write(&file, b"").unwrap();

        // A directory without write permission (root ignores it, so only checked
        // when the process cannot write there), and a path below a regular file.
        let writable_anyway = std::fs::write(read_only.join("x"), b"").is_ok();
        let mut paths = vec![file.join("blobs")];
        if !writable_anyway {
            paths.push(read_only.clone());
            paths.push(read_only.join("blobs"));
        }
        for path in paths {
            let error = Backend::open(&local(&path), data.path()).await.unwrap_err();

            assert_eq!(error.key, "blobs.path", "{path:?}: {error}");
            assert!(error.to_string().contains("blobs.path"), "{error}");
        }

        let config = BlobsConfig {
            staging_dir: Some(file.join("staging")),
            ..BlobsConfig::default()
        };
        let error = Backend::open(&config, data.path()).await.unwrap_err();
        assert_eq!(error.key, "blobs.staging_dir", "{error}");
    }

    #[tokio::test]
    async fn startup_fails_when_s3_endpoint_is_unreachable() {
        let data = tempfile::TempDir::new().unwrap();
        let config = BlobsConfig {
            backend: BackendKind::S3,
            s3: Some(S3Config {
                bucket: Some("stube".into()),
                region: Some("us-east-1".into()),
                // Port 9 (discard) on loopback: nothing answers.
                endpoint: Some("http://127.0.0.1:9".into()),
                allow_http: true,
                server_side_encryption: ServerSideEncryption::Aes256,
                ..S3Config::default()
            }),
            ..BlobsConfig::default()
        };

        let error = Backend::open(&config, data.path()).await.unwrap_err();

        assert_eq!(error.key, "blobs.s3", "{error}");
    }

    #[tokio::test]
    async fn startup_fails_promptly_when_s3_endpoint_never_answers() {
        let data = tempfile::TempDir::new().unwrap();
        // The kernel accepts connections into the backlog, but nothing ever replies.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let config = BlobsConfig {
            backend: BackendKind::S3,
            s3: Some(S3Config {
                bucket: Some("stube".into()),
                region: Some("us-east-1".into()),
                endpoint: Some(format!("http://{}", silent.local_addr().unwrap())),
                allow_http: true,
                access_key_id: Some(serde_json::from_value(serde_json::json!("id")).unwrap()),
                secret_access_key: Some(
                    serde_json::from_value(serde_json::json!("secret")).unwrap(),
                ),
                ..S3Config::default()
            }),
            ..BlobsConfig::default()
        };

        let started = std::time::Instant::now();
        let error = Backend::open_with_timeout(&config, data.path(), Duration::from_millis(300))
            .await
            .unwrap_err();

        assert_eq!(error.key, "blobs.s3", "{error}");
        assert!(error.reason.contains("did not answer"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn debug_output_leaves_out_the_store() {
        let backend = Backend {
            store: Arc::new(object_store::memory::InMemory::new()),
            staging_dir: PathBuf::from("/s"),
            local_root: None,
            space: Space::Fixed(Arc::default()),
            marked: false,
        };

        assert_eq!(
            format!("{backend:?}"),
            r#"Backend { staging_dir: "/s", .. }"#
        );
    }
}
