//! `stube-ml fetch-models` (photo-intelligence design D6): downloads each configured
//! model's files with a streamed SHA-256, resumes a `.partial`, verifies size and digest,
//! `fsync`s and renames. Verified files are skipped without a request.

use std::path::{Path, PathBuf};

use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use stube_ml_proto::catalog::{CatalogEntry, ModelKey};
use tokio::fs;
use tokio::io::AsyncWriteExt as _;

use crate::models::hex;
use crate::state::ModelSet;

/// The file recording which models are fully installed.
pub const INSTALLED: &str = "installed.json";

/// What `installed.json` holds.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    /// The keys of the models whose files are all verified.
    pub models: Vec<ModelKey>,
}

/// Downloads and verifies `selected` into `model_dir`, returning the models now installed.
///
/// # Errors
///
/// One [`FetchError`] per model that could not be installed; the others stay in place.
pub async fn fetch(
    selected: &[&CatalogEntry],
    model_dir: &Path,
) -> Result<Installed, Vec<FetchError>> {
    install_tls_provider();
    let client = reqwest::Client::builder()
        .build()
        .map_err(|error| vec![FetchError::new(None, None, error.to_string())])?;
    let mut installed = read_installed(model_dir).await;
    let mut errors = Vec::new();
    for entry in selected {
        match fetch_entry(&client, model_dir, entry).await {
            Ok(()) => {
                if !installed.models.contains(&entry.key) {
                    installed.models.push(entry.key.clone());
                }
                if let Err(error) = write_installed(model_dir, &installed).await {
                    errors.push(FetchError::new(
                        Some(entry.key.clone()),
                        None,
                        error.to_string(),
                    ));
                }
            }
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(installed)
    } else {
        Err(errors)
    }
}

/// Fetches every file of `entry`.
async fn fetch_entry(
    client: &reqwest::Client,
    model_dir: &Path,
    entry: &CatalogEntry,
) -> Result<(), FetchError> {
    for file in &entry.files {
        ensure_file(client, model_dir, &entry.key, file).await?;
    }
    Ok(())
}

/// Fetches `file` of `key` unless the installed file already matches.
async fn ensure_file(
    client: &reqwest::Client,
    model_dir: &Path,
    key: &ModelKey,
    file: &stube_ml_proto::catalog::ModelFile,
) -> Result<(), FetchError> {
    let named =
        |message: String| FetchError::new(Some(key.clone()), Some(file.name.clone()), message);
    let path = ModelSet::model_file(model_dir, key, &file.name);
    if let Ok(metadata) = fs::metadata(&path).await
        && metadata.len() == file.size
        && digest(&path).await.as_deref() == Some(&file.sha256)
    {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|error| named(error.to_string()))?;
    }
    let partial = partial_path(&path);
    let mut hasher = Sha256::new();
    let mut offset = 0u64;
    if let Ok(existing) = fs::read(&partial).await {
        hasher.update(&existing);
        offset = existing.len() as u64;
    }
    let mut request = client.get(&file.url);
    if offset > 0 {
        request = request.header(RANGE, format!("bytes={offset}-"));
    }
    let response = request
        .send()
        .await
        .map_err(|error| named(error.to_string()))?;
    let status = response.status();
    let resume = status == reqwest::StatusCode::PARTIAL_CONTENT && offset > 0;
    if !status.is_success() {
        return Err(named(format!("the download answered {status}")));
    }
    if !resume {
        offset = 0;
        hasher = Sha256::new();
    }
    let mut out = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resume)
        .truncate(!resume)
        .open(&partial)
        .await
        .map_err(|error| named(error.to_string()))?;
    let mut response = response;
    let mut received = 0u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| named(error.to_string()))?
    {
        hasher.update(&chunk);
        out.write_all(&chunk)
            .await
            .map_err(|error| named(error.to_string()))?;
        received += chunk.len() as u64;
    }
    out.flush()
        .await
        .map_err(|error| named(error.to_string()))?;
    out.sync_all()
        .await
        .map_err(|error| named(error.to_string()))?;
    drop(out);
    let total = offset + received;
    if total != file.size {
        remove(&partial).await;
        return Err(named(format!(
            "expected {} bytes, received {total}",
            file.size
        )));
    }
    let actual = hex(&hasher.finalize());
    if actual != file.sha256 {
        remove(&partial).await;
        return Err(named(format!(
            "expected sha256 {}, received {actual}",
            file.sha256
        )));
    }
    fs::rename(&partial, &path)
        .await
        .map_err(|error| named(error.to_string()))?;
    Ok(())
}

/// The `.partial` path of `path`.
fn partial_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".partial");
    path.with_file_name(name)
}

/// Removes `path` if it exists.
async fn remove(path: &Path) {
    let _ = fs::remove_file(path).await;
}

/// The SHA-256 of `path`, if it can be read.
async fn digest(path: &Path) -> Option<String> {
    let bytes = fs::read(path).await.ok()?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Some(hex(&hasher.finalize()))
}

/// The models `model_dir` records as installed; empty when the file is absent or broken.
async fn read_installed(model_dir: &Path) -> Installed {
    match fs::read(model_dir.join(INSTALLED)).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Installed::default(),
    }
}

/// Records `installed` in `model_dir`.
async fn write_installed(model_dir: &Path, installed: &Installed) -> std::io::Result<()> {
    fs::create_dir_all(model_dir).await?;
    let bytes = serde_json::to_vec_pretty(installed).unwrap_or_default();
    fs::write(model_dir.join(INSTALLED), bytes).await
}

/// Makes ring the process's TLS provider unless one is installed already.
fn install_tls_provider() {
    static PROVIDER: std::sync::Once = std::sync::Once::new();
    PROVIDER.call_once(|| {
        #[expect(
            deprecated,
            reason = "ring, as for the server: aws-lc-rs needs a C toolchain and these are public artefacts"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
    });
}

/// One model (or one of its files) that could not be installed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct FetchError {
    /// Its key, when known.
    pub key: Option<ModelKey>,
    /// The file, when the failure is per file.
    pub file: Option<String>,
    /// What went wrong.
    pub message: String,
}

impl FetchError {
    fn new(key: Option<ModelKey>, file: Option<String>, message: String) -> Self {
        Self { key, file, message }
    }
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.key, &self.file) {
            (Some(key), Some(file)) => write!(f, "{key} {file}: {}", self.message),
            (Some(key), None) => write!(f, "{key}: {}", self.message),
            _ => f.write_str(&self.message),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use std::sync::Arc;

    use tokio::io::AsyncReadExt as _;
    use tokio::net::TcpListener;

    use super::*;
    use crate::models::verify;
    use stube_ml_proto::catalog::Catalog;
    use stube_ml_proto::wire::ModelState;

    /// A stub HTTP server answering path → bytes and counting requests.
    struct Stub {
        url: String,
        hits: Arc<AtomicUsize>,
    }

    async fn stub(bodies: HashMap<String, Vec<u8>>) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&hits);
        let bodies = Arc::new(bodies);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&request[..read]);
                let path = head
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let body = bodies.get(path).cloned().unwrap_or_default();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.write_all(&body).await;
                let _ = stream.shutdown().await;
            }
        });
        Stub {
            url: format!("http://{addr}"),
            hits,
        }
    }

    fn sha(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        hex(&hasher.finalize())
    }

    fn catalog(entries: &[(&str, &str, &[u8], &str)]) -> Catalog {
        use std::fmt::Write as _;

        let mut models = String::new();
        for (key, name, bytes, url) in entries {
            let _ = write!(
                models,
                "[[model]]\nkey = \"{key}\"\ntask = \"image-text\"\ndimension = 16\ninput = 32\nmax_distance = 0.9\nlicence = \"MIT\"\nmemory_estimate_mib = 1\nprofiles = [\"default\"]\nfiles = [{{ name = \"{name}\", url = \"{url}/{name}\", size = {}, sha256 = \"{}\" }}]\n",
                bytes.len(),
                sha(bytes)
            );
        }
        Catalog::parse(&models).unwrap()
    }

    fn entries(catalog: &Catalog) -> Vec<&CatalogEntry> {
        catalog.models.iter().collect()
    }

    #[tokio::test]
    async fn truncated_download_leaves_no_final_file() {
        let body = b"12345".to_vec();
        let stub = stub(HashMap::from([("/weights.onnx".to_owned(), body.clone())])).await;
        let catalog = catalog(&[("demo@1", "weights.onnx", b"1234567890", &stub.url)]);
        let dir = tempfile::tempdir().unwrap();

        let errors = fetch(&entries(&catalog), dir.path()).await.unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].to_string().contains("expected 10 bytes"),
            "{errors:?}"
        );
        assert!(
            !ModelSet::model_file(dir.path(), &"demo@1".parse().unwrap(), "weights.onnx").exists()
        );
        assert!(
            !partial_path(&ModelSet::model_file(
                dir.path(),
                &"demo@1".parse().unwrap(),
                "weights.onnx"
            ))
            .exists()
        );
    }

    #[tokio::test]
    async fn hash_mismatch_names_file() {
        let expected = b"goodbytes";
        let stub = stub(HashMap::from([(
            "/weights.onnx".to_owned(),
            b"evilbytes".to_vec(),
        )]))
        .await;
        let catalog = Catalog::parse(&format!(
            "[[model]]\nkey = \"demo@1\"\ntask = \"image-text\"\ndimension = 16\ninput = 32\nmax_distance = 0.9\nlicence = \"MIT\"\nmemory_estimate_mib = 1\nprofiles = [\"default\"]\nfiles = [{{ name = \"weights.onnx\", url = \"{}/weights.onnx\", size = 9, sha256 = \"{}\" }}]\n",
            stub.url,
            sha(expected)
        ))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();

        let errors = fetch(&entries(&catalog), dir.path()).await.unwrap_err();

        assert!(errors[0].to_string().contains("weights.onnx"), "{errors:?}");
        assert!(
            errors[0].to_string().contains("expected sha256"),
            "{errors:?}"
        );
    }

    #[tokio::test]
    async fn verified_files_are_skipped_without_network() {
        let bytes = b"installed".to_vec();
        let stub = stub(HashMap::from([("/weights.onnx".to_owned(), bytes.clone())])).await;
        let catalog = catalog(&[("demo@1", "weights.onnx", &bytes, &stub.url)]);
        let dir = tempfile::tempdir().unwrap();
        let key = "demo@1".parse().unwrap();
        let path = ModelSet::model_file(dir.path(), &key, "weights.onnx");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();

        let installed = fetch(&entries(&catalog), dir.path()).await.unwrap();

        assert_eq!(
            stub.hits.load(Ordering::SeqCst),
            0,
            "the file was fetched again"
        );
        assert_eq!(installed.models.len(), 1);
    }

    #[tokio::test]
    async fn earlier_verified_models_survive_a_failure() {
        let good = b"first".to_vec();
        let stub = stub(HashMap::from([
            ("/one.onnx".to_owned(), good.clone()),
            ("/two.onnx".to_owned(), b"partial".to_vec()),
        ]))
        .await;
        let catalog = catalog(&[
            ("one@1", "one.onnx", &good, &stub.url),
            ("two@1", "two.onnx", b"second", &stub.url),
        ]);
        let dir = tempfile::tempdir().unwrap();

        let errors = fetch(&entries(&catalog), dir.path()).await.unwrap_err();

        assert_ne!(errors, Vec::new());
        let one = ModelSet::model_file(dir.path(), &"one@1".parse().unwrap(), "one.onnx");
        assert!(one.exists(), "the earlier verified model is gone");
        let verified = verify(dir.path(), &entries(&catalog));
        assert_eq!(verified.state(&"one@1".parse().unwrap()), ModelState::Ready);
        assert_ne!(verified.state(&"two@1".parse().unwrap()), ModelState::Ready);
    }
}
