//! The `[modules.files]` section (files design D14 and "Configuration").

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use stube_sdk::ModuleError;

use crate::root_look::PATIENCE;

/// The key prefix every error and warning names.
const PREFIX: &str = "modules.files";

/// The shortest and longest `scan_interval`, as written in errors and in seconds.
const SCAN_INTERVAL_TEXT: (&str, &str) = ("15m", "7d");
const SCAN_INTERVAL: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(15 * 60)..=Duration::from_secs(7 * 86_400);

/// The longest mount id (`^[a-z0-9][a-z0-9-]{0,23}$`, mvp-reconciliation F14).
const MAX_MOUNT_ID: usize = 24;

/// `[modules.files]` without `enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct FilesConfig {
    /// Host directories shown read-only inside Files, by mount id.
    pub external_mounts: BTreeMap<String, MountConfig>,
    /// Host directories inside which a server admin may add folders, by id.
    pub mount_roots: BTreeMap<String, MountRootConfig>,
    /// The most bytes of a text file the search index reads.
    pub max_text_index_bytes: u64,
    /// Folder copies above this many nodes run as a job.
    pub copy_sync_limit: u32,
    /// The sandbox launcher that confines `pdftotext`, `pdftoppm`, `tesseract` and
    /// `stube-document-text`; found beside the server by default.
    pub sandbox_runner_path: Option<PathBuf>,
    /// `pdftotext` (poppler); found in the usual places by default.
    pub pdftotext_path: Option<PathBuf>,
    /// `pdftoppm` (poppler), which renders a scanned page; found in the usual places by
    /// default.
    pub pdftoppm_path: Option<PathBuf>,
    /// `tesseract`, which reads a rendered page; found in the usual places by default.
    pub tesseract_path: Option<PathBuf>,
    /// `stube-document-text`, which reads office documents; found beside the launcher by default.
    pub document_text_path: Option<PathBuf>,
    /// Run these programs unconfined when the kernel cannot confine them (development only).
    pub allow_weak_sandbox: bool,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self {
            external_mounts: BTreeMap::new(),
            mount_roots: BTreeMap::new(),
            max_text_index_bytes: 1 << 20,
            copy_sync_limit: 500,
            sandbox_runner_path: None,
            pdftotext_path: None,
            pdftoppm_path: None,
            tesseract_path: None,
            document_text_path: None,
            allow_weak_sandbox: false,
        }
    }
}

/// `[modules.files.external_mounts.<id>]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MountConfig {
    /// Absolute, canonical host path as the server process sees it.
    pub path: PathBuf,
    /// Must be `true`: writable mounts are not supported.
    pub read_only: bool,
    /// Households that may attach the mount: household UUIDs, or `["*"]` for all.
    #[serde(default)]
    pub households: Vec<String>,
    /// How often a full scan runs.
    #[serde(default = "default_scan_interval", deserialize_with = "duration")]
    pub scan_interval: Duration,
    /// Whether to watch the tree with inotify where available.
    #[serde(default = "yes")]
    pub watch: bool,
    /// Whether a scan stays on the root's filesystem.
    #[serde(default = "yes")]
    pub one_filesystem: bool,
    /// The top folder of a folder a server admin added: nothing on the way from there to
    /// `path` may be a link or another filesystem.
    #[serde(skip)]
    pub inside: Option<PathBuf>,
    /// What people read for an added folder; the id serves for the others.
    #[serde(skip)]
    pub label: Option<String>,
}

/// `[modules.files.mount_roots.<id>]`: a top folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MountRootConfig {
    /// Absolute, canonical host path as the server process sees it.
    pub path: PathBuf,
}

/// A host path the core uses, which no mount may equal, contain or lie inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedPath {
    /// The configuration key that sets it, or the path itself for fixed system paths.
    pub key: &'static str,
    /// The path, canonical where it exists.
    pub path: PathBuf,
}

impl ProtectedPath {
    /// A protected `path` set by configuration `key`.
    #[must_use]
    pub fn new(key: &'static str, path: impl Into<PathBuf>) -> Self {
        Self {
            key,
            path: path.into(),
        }
    }
}

/// What was at a configured path when the server started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// A directory.
    Present,
    /// Nothing.
    Missing,
    /// The disk gave no answer in time.
    Unreadable,
}

impl Presence {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
        }
    }
}

/// What [`FilesConfig::check`] found out about a section without unsafe mounts.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// What to log, each naming its key.
    pub warnings: Vec<String>,
    /// Each configured path.
    pub paths: BTreeMap<PathBuf, Presence>,
}

/// Whether there is a directory at a path, or why it is no safe mount.
type Found = Result<Presence, String>;

/// The system directories no mount may overlap. The core's own directories (`server.data_dir`,
/// `blobs.path`, `blobs.staging_dir`, the master key's directory) join them once the core
/// hands them to modules (files design, "Cross-change needs", core-foundation).
#[must_use]
pub fn system_paths() -> Vec<ProtectedPath> {
    ["/proc", "/sys", "/dev"]
        .into_iter()
        .map(|path| ProtectedPath::new(path, path))
        .collect()
}

impl FilesConfig {
    /// Deserializes the section.
    ///
    /// # Errors
    ///
    /// A key has the wrong type or is unknown; the error names it.
    pub fn parse(section: &serde_json::Value) -> Result<Self, ModuleError> {
        serde_path_to_error::deserialize(section).map_err(|error| {
            let path = error.path().to_string();
            let key = if path == "." {
                PREFIX.to_owned()
            } else {
                format!("{PREFIX}.{path}")
            };
            ModuleError(format!("{key}: {}", error.into_inner()))
        })
    }

    /// The warnings of [`Self::check`].
    ///
    /// # Errors
    ///
    /// As [`Self::check`].
    pub fn validate(&self, protected: &[ProtectedPath]) -> Result<Vec<String>, ModuleError> {
        Ok(self.check(protected)?.warnings)
    }

    /// Checks every mount against the rules of design D14, with `protected` as the paths no
    /// mount may overlap. A path that does not exist, or whose disk gives no answer, only
    /// warns (the mount starts `unavailable`). Blocks for [`PATIENCE`] at most.
    ///
    /// # Errors
    ///
    /// The first unsafe mount, naming its key.
    pub fn check(&self, protected: &[ProtectedPath]) -> Result<Checked, ModuleError> {
        let on_disk = {
            let protected = protected.to_vec();
            move |path: &Path| find(path, &protected)
        };
        self.check_with(protected, PATIENCE, on_disk)
    }

    fn check_with(
        &self,
        protected: &[ProtectedPath],
        patience: Duration,
        find: impl Fn(&Path) -> Found + Clone + Send + 'static,
    ) -> Result<Checked, ModuleError> {
        let mut paths = Vec::new();
        for (id, mount) in &self.external_mounts {
            let key = format!("{PREFIX}.external_mounts.{id}");
            if !valid_mount_id(id) {
                return Err(ModuleError(format!(
                    "{key}: mount ids match ^[a-z0-9][a-z0-9-]{{0,23}}$"
                )));
            }
            if !mount.read_only {
                return Err(ModuleError(format!(
                    "{key}.read_only: writable mounts are not supported; set it to true"
                )));
            }
            if !valid_households(&mount.households) {
                return Err(ModuleError(format!(
                    "{key}.households: must be [\"*\"] or lowercase hyphenated household UUIDs"
                )));
            }
            if !SCAN_INTERVAL.contains(&mount.scan_interval) {
                let (min, max) = SCAN_INTERVAL_TEXT;
                return Err(ModuleError(format!(
                    "{key}.scan_interval: must be between {min} and {max}"
                )));
            }
            check_path(&key, &mount.path, protected)?;
            paths.push((key, &mount.path));
        }
        for (id, top) in &self.mount_roots {
            let key = format!("{PREFIX}.mount_roots.{id}");
            if !valid_mount_id(id) {
                return Err(ModuleError(format!(
                    "{key}: ids of top folders match ^[a-z0-9][a-z0-9-]{{0,23}}$"
                )));
            }
            check_path(&key, &top.path, protected)?;
            paths.push((key, &top.path));
        }
        let found = find_all(paths.iter().map(|(_, path)| *path), patience, find);
        let mut checked = Checked::default();
        for (key, path) in paths {
            let presence = match found.get(path) {
                Some(Ok(presence)) => *presence,
                Some(Err(reason)) => return Err(invalid_path(&key, reason)),
                None => Presence::Unreadable,
            };
            let warning = match presence {
                Presence::Present => None,
                Presence::Missing => Some("does not exist; it stays unavailable until it appears"),
                Presence::Unreadable => {
                    Some("gives no answer; it stays unavailable until its disk answers")
                }
            };
            if let Some(warning) = warning {
                let path = path.display();
                checked
                    .warnings
                    .push(format!("{key}.path: {path} {warning}"));
            }
            checked.paths.insert(path.clone(), presence);
        }
        Ok(checked)
    }
}

/// What `find` says about each path that answers within `patience`, which all share. Each
/// has its own thread, because a call on a hung disk may never return.
fn find_all<'a>(
    paths: impl Iterator<Item = &'a PathBuf>,
    patience: Duration,
    find: impl Fn(&Path) -> Found + Clone + Send + 'static,
) -> BTreeMap<PathBuf, Found> {
    let (tell, answers) = mpsc::channel();
    for path in paths.cloned().collect::<BTreeSet<_>>() {
        let (tell, find) = (tell.clone(), find.clone());
        // Without a thread there is no answer, and the path counts as unreadable.
        let _ = std::thread::Builder::new()
            .name("mount-check".to_owned())
            .spawn(move || {
                let found = find(&path);
                let _ = tell.send((path, found));
            });
    }
    drop(tell);
    let end = Instant::now() + patience;
    let next = || answers.recv_timeout(end.saturating_duration_since(Instant::now()));
    std::iter::from_fn(|| next().ok()).collect()
}

fn invalid_path(key: &str, reason: &str) -> ModuleError {
    ModuleError(format!("{key}.path: {reason}"))
}

/// Checks what `path` itself says, without its disk: that it is absolute and canonical and
/// overlaps no `protected` path.
fn check_path(key: &str, path: &Path, protected: &[ProtectedPath]) -> Result<(), ModuleError> {
    let invalid = |reason: &str| invalid_path(key, reason);
    if !path.is_absolute() {
        return Err(invalid("must be an absolute path"));
    }
    let normal: PathBuf = path.components().collect();
    if normal.as_os_str() != path.as_os_str()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(invalid(
            "must be canonical: no `.`, `..`, repeated or trailing `/`",
        ));
    }
    let overlapped = protected.iter().find(|other| overlap(path, &other.path));
    overlapped.map_or(Ok(()), |other| Err(invalid(&overlaps(other))))
}

fn overlap(path: &Path, other: &Path) -> bool {
    path.starts_with(other) || other.starts_with(path)
}

fn overlaps(other: &ProtectedPath) -> String {
    format!(
        "overlaps `{}` ({}); a mount must not equal, contain or lie inside it",
        other.key,
        other.path.display()
    )
}

/// Asks the disk whether `path` is a directory without symlink components that overlaps no
/// `protected` path. Of a missing path, the longest existing prefix has to pass the same
/// checks.
fn find(path: &Path, protected: &[ProtectedPath]) -> Found {
    // `symlink_metadata` sees a dangling symlink, which then fails to resolve below.
    let existing = path
        .ancestors()
        .find(|p| p.symlink_metadata().is_ok())
        .unwrap_or(path);
    let real = existing
        .canonicalize()
        .map_err(|error| format!("cannot be resolved: {error}"))?;
    if real.as_os_str() != existing.as_os_str() {
        return Err(format!(
            "must not contain symlinks; {} resolves to {}",
            existing.display(),
            real.display()
        ));
    }
    if let Some(other) = protected.iter().find(|p| {
        let other = p.path.canonicalize().unwrap_or_else(|_| p.path.clone());
        overlap(path, &other)
    }) {
        return Err(overlaps(other));
    }
    if existing != path {
        return Ok(Presence::Missing);
    }
    if !path.is_dir() {
        return Err("must be a directory".to_owned());
    }
    Ok(Presence::Present)
}

/// `["*"]`, or household UUIDs in the form household ids render in.
pub(crate) fn valid_households(households: &[String]) -> bool {
    households == ["*"]
        || households
            .iter()
            .all(|h| uuid::Uuid::try_parse(h).is_ok_and(|id| id.hyphenated().to_string() == *h))
}

fn valid_mount_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    let allowed = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    !bytes.is_empty()
        && bytes.len() <= MAX_MOUNT_ID
        && allowed(&bytes[0])
        && bytes[1..].iter().all(|b| allowed(b) || *b == b'-')
}

pub(crate) const fn default_scan_interval() -> Duration {
    Duration::from_secs(6 * 3600)
}

const fn yes() -> bool {
    true
}

/// A duration written as `<integer><unit>` with `s`, `m`, `h` or `d`.
fn duration<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_duration(&text).ok_or_else(|| {
        serde::de::Error::invalid_value(
            serde::de::Unexpected::Str(&text),
            &"a duration such as 15m, 6h or 7d",
        )
    })
}

fn parse_duration(text: &str) -> Option<Duration> {
    let split = text.find(|c: char| !c.is_ascii_digit())?;
    let (number, unit) = text.split_at(split);
    let seconds = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return None,
    };
    number
        .parse::<u64>()
        .ok()?
        .checked_mul(seconds)
        .map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn mounts(mounts: &serde_json::Value) -> FilesConfig {
        FilesConfig::parse(&json!({ "external_mounts": mounts })).unwrap()
    }

    fn real_dir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        (dir, path)
    }

    fn error(config: &FilesConfig, protected: &[ProtectedPath]) -> String {
        config.validate(protected).unwrap_err().0
    }

    #[test]
    fn defaults_apply() {
        let config = FilesConfig::parse(&json!({})).unwrap();
        assert_eq!(config, FilesConfig::default());
        assert_eq!(config.max_text_index_bytes, 1 << 20);
        assert_eq!(config.copy_sync_limit, 500);

        let (_dir, path) = real_dir();
        let config = mounts(&json!({"media": {"path": path, "read_only": true}}));
        let media = &config.external_mounts["media"];
        assert_eq!(media.scan_interval, Duration::from_secs(6 * 3600));
        assert!(media.watch && media.one_filesystem && media.households.is_empty());
        assert_eq!(config.validate(&system_paths()), Ok(Vec::new()));
    }

    #[test]
    fn writable_mount_fails_validation_naming_key() {
        let (_dir, path) = real_dir();
        let config = mounts(&json!({"media": {"path": path, "read_only": false}}));

        let message = error(&config, &[]);

        assert!(
            message.starts_with("modules.files.external_mounts.media.read_only:"),
            "{message}"
        );
        assert!(message.contains("writable mounts are not supported"));
    }

    #[test]
    fn mount_inside_blob_path_fails_validation() {
        let (_dir, root) = real_dir();
        let blobs = ProtectedPath::new("blobs.path", root.join("blobs"));
        std::fs::create_dir_all(root.join("blobs/inner")).unwrap();

        for path in [root.clone(), root.join("blobs"), root.join("blobs/inner")] {
            let config = mounts(&json!({"media": {"path": path, "read_only": true}}));
            let message = error(&config, std::slice::from_ref(&blobs));
            assert!(
                message.starts_with("modules.files.external_mounts.media.path:"),
                "{message}"
            );
            assert!(message.contains("`blobs.path`"), "{message}");
        }

        let sibling = root.join("media");
        std::fs::create_dir(&sibling).unwrap();
        let config = mounts(&json!({"media": {"path": sibling, "read_only": true}}));
        assert_eq!(config.validate(&[blobs]), Ok(Vec::new()));
    }

    #[test]
    fn mount_of_system_directory_fails_validation() {
        let config = mounts(&json!({"proc": {"path": "/proc/sys", "read_only": true}}));
        assert!(error(&config, &system_paths()).contains("`/proc`"));
        let config = mounts(&json!({"root": {"path": "/", "read_only": true}}));
        assert!(error(&config, &system_paths()).contains("overlaps"));
    }

    #[test]
    fn relative_mount_path_fails_validation() {
        for path in [
            "media",
            "./media",
            "/srv/../etc",
            "/srv/./media",
            "/srv//media",
            "/srv/",
        ] {
            let config = mounts(&json!({"media": {"path": path, "read_only": true}}));
            let message = error(&config, &[]);
            assert!(
                message.starts_with("modules.files.external_mounts.media.path:"),
                "{path}: {message}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_mount_path_fails_validation() {
        let (_dir, root) = real_dir();
        std::fs::create_dir(root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        let config = mounts(&json!({"media": {"path": root.join("link"), "read_only": true}}));
        assert!(error(&config, &[]).contains("must not contain symlinks"));
    }

    #[cfg(unix)]
    #[test]
    fn missing_mount_below_symlink_fails_validation() {
        let (_dir, root) = real_dir();
        std::fs::create_dir(root.join("blobs")).unwrap();
        std::os::unix::fs::symlink(root.join("blobs"), root.join("link")).unwrap();
        std::os::unix::fs::symlink(root.join("gone"), root.join("dangling")).unwrap();

        for path in [root.join("link/later"), root.join("dangling")] {
            let config = mounts(&json!({"media": {"path": path, "read_only": true}}));
            assert!(error(&config, &[]).contains(".path:"), "{}", path.display());
        }
    }

    #[test]
    fn file_mount_path_fails_validation() {
        let (_dir, root) = real_dir();
        std::fs::write(root.join("media.tar"), b"").unwrap();
        let config = mounts(&json!({"media": {"path": root.join("media.tar"), "read_only": true}}));
        assert!(error(&config, &[]).contains("must be a directory"));
    }

    /// Disks that answer nothing below `/hung` until the sender is dropped.
    fn hung() -> (
        mpsc::Sender<()>,
        impl Fn(&Path) -> Found + Clone + Send + 'static,
    ) {
        let (release, held) = mpsc::channel::<()>();
        let held = std::sync::Arc::new(std::sync::Mutex::new(held));
        let find = move |path: &Path| {
            if path.starts_with("/hung") {
                let _ = held.lock().unwrap().recv();
            }
            Ok(Presence::Present)
        };
        (release, find)
    }

    #[test]
    fn a_disk_that_gives_no_answer_only_warns() {
        let (_release, find) = hung();
        let config = FilesConfig::parse(&json!({
            "external_mounts": {
                "films": {"path": "/hung/films", "read_only": true},
                "media": {"path": "/media", "read_only": true},
                "music": {"path": "/hung/music", "read_only": true},
            },
            "mount_roots": {"disk": {"path": "/hung"}},
        }))
        .unwrap();
        let patience = Duration::from_millis(300);
        let started = Instant::now();

        let checked = config.check_with(&[], patience, find).unwrap();

        assert!(started.elapsed() < 2 * patience, "they share one wait");
        let hung = ["/hung", "/hung/films", "/hung/music"].map(|p| (p, Presence::Unreadable));
        let all = hung.into_iter().chain([("/media", Presence::Present)]);
        assert_eq!(
            checked.paths,
            all.map(|(path, was)| (path.into(), was)).collect()
        );
        assert_eq!(
            checked.warnings,
            [
                "external_mounts.films.path: /hung/films",
                "external_mounts.music.path: /hung/music",
                "mount_roots.disk.path: /hung",
            ]
            .map(|what| format!(
                "modules.files.{what} gives no answer; it stays unavailable until its disk answers"
            ))
        );
    }

    #[test]
    fn a_disk_that_gives_no_answer_excuses_no_unsafe_mount() {
        let own = [ProtectedPath::new("blobs.path", "/hung/blobs")];
        let wrong = [
            (json!({"path": "/hung", "read_only": false}), "read_only"),
            (
                json!({"path": "/hung/../etc", "read_only": true}),
                "canonical",
            ),
            (json!({"path": "/hung", "read_only": true}), "`blobs.path`"),
        ];
        for (mount, reason) in wrong {
            let (_release, find) = hung();
            let config = mounts(&json!({ "media": mount }));
            let refused = config.check_with(&own, Duration::from_millis(50), find);
            assert!(refused.unwrap_err().0.contains(reason), "{reason}");
        }
    }

    #[test]
    fn missing_mount_path_only_warns() {
        let (_dir, root) = real_dir();
        let config = mounts(&json!({"media": {"path": root.join("gone"), "read_only": true}}));

        let warnings = config.validate(&system_paths()).unwrap();

        assert_eq!(warnings.len(), 1);
        let warning = &warnings[0];
        assert!(
            warning.starts_with("modules.files.external_mounts.media.path:"),
            "{warning}"
        );
        assert!(warning.contains("does not exist"));
    }

    #[test]
    fn mount_ids_follow_the_distribution_rule() {
        let (_dir, path) = real_dir();
        for id in ["media", "a", "nas-2", "a23456789012345678901234"] {
            let config = mounts(&json!({ id: {"path": path, "read_only": true}}));
            assert_eq!(config.validate(&[]), Ok(Vec::new()), "{id}");
        }
        for id in ["Media", "-a", "a_b", "a234567890123456789012345", ""] {
            let config = mounts(&json!({ id: {"path": path, "read_only": true}}));
            assert!(error(&config, &[]).contains("mount ids match"), "{id}");
        }
    }

    #[test]
    fn mount_id_longer_than_24_fails_validation() {
        let (_dir, path) = real_dir();
        let longest = "a".repeat(24);
        let too_long = "a".repeat(25);

        let config = mounts(&json!({ longest.clone(): {"path": path, "read_only": true}}));
        assert_eq!(config.validate(&[]), Ok(Vec::new()), "{longest}");

        let config = mounts(&json!({ too_long.clone(): {"path": path, "read_only": true}}));
        let message = error(&config, &[]);
        assert!(message.contains("mount ids match"), "{too_long}: {message}");
        assert!(
            message.contains(&format!("external_mounts.{too_long}")),
            "{message}"
        );
    }

    #[test]
    fn mount_without_households_is_allowed_for_nobody() {
        let (_dir, path) = real_dir();
        let config = mounts(&json!({"media": {"path": path, "read_only": true}}));

        assert_eq!(config.validate(&[]), Ok(Vec::new()));
        let media = &config.external_mounts["media"];
        assert_eq!(media.households, Vec::<String>::new());
        let household = stube_sdk::HouseholdId::new();
        assert!(!crate::mounts::allows(household, &media.households));
    }

    #[test]
    fn households_and_scan_interval_are_checked() {
        let (_dir, path) = real_dir();
        for households in [
            json!(["*"]),
            json!(["0190f0a2-6c1e-7b3a-9f00-4d2c1a7e5b10"]),
        ] {
            let config = mounts(&json!({"media": {
                "path": path, "read_only": true, "households": households, "scan_interval": "15m"
            }}));
            assert_eq!(config.validate(&[]), Ok(Vec::new()), "{households}");
        }
        for households in [
            json!(["family"]),
            json!(["*", "0190f0a2-6c1e-7b3a-9f00-4d2c1a7e5b10"]),
            json!(["0190F0A2-6C1E-7B3A-9F00-4D2C1A7E5B10"]),
            json!(["0190f0a26c1e7b3a9f004d2c1a7e5b10"]),
        ] {
            let config = mounts(&json!({"media": {
                "path": path, "read_only": true, "households": households
            }}));
            assert!(
                error(&config, &[]).starts_with("modules.files.external_mounts.media.households:"),
                "{households}"
            );
        }

        for interval in ["14m", "8d"] {
            let config = mounts(&json!({"media": {
                "path": path, "read_only": true, "scan_interval": interval
            }}));
            assert!(
                error(&config, &[]).contains(".scan_interval:"),
                "{interval}"
            );
        }
    }

    #[test]
    fn unknown_or_mistyped_key_is_named() {
        let error = FilesConfig::parse(&json!({"external_mounts": {"media": {
            "path": "/srv", "read_only": true, "scan_interval": "soon"
        }}}))
        .unwrap_err()
        .0;
        assert!(
            error.starts_with("modules.files.external_mounts.media.scan_interval:"),
            "{error}"
        );

        let error = FilesConfig::parse(&json!({"copy_limit": 3})).unwrap_err().0;
        assert!(error.contains("copy_limit"), "{error}");

        let error = FilesConfig::parse(&json!({"external_mounts": {"media": {"path": "/srv"}}}))
            .unwrap_err()
            .0;
        assert!(error.contains("read_only"), "{error}");
    }
}
