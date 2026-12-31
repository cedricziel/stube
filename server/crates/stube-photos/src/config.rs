//! The `[modules.photos]` section (design D19).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use stube_ml_proto::catalog::ModelKey;
use stube_sandbox::{executable, executable_file};
use stube_sdk::ModuleError;

/// The key prefix every error and warning names.
const PREFIX: &str = "modules.photos";

/// The header bytes a parser reads, and the range it may be configured in.
const HEADER_BYTES_TEXT: (&str, &str) = ("64KiB", "64MiB");
const HEADER_BYTES: std::ops::RangeInclusive<u64> = 64 * 1024..=64 * 1024 * 1024;

/// The largest visible library a request may list, and its range.
const MAX_LIBRARY_SET_TEXT: (&str, &str) = ("1000", "10000000");
const MAX_LIBRARY_SET: std::ops::RangeInclusive<u32> = 1_000..=10_000_000;

/// How long a hidden-view re-authentication stays valid, and its range.
const HIDDEN_REAUTH_TEXT: (&str, &str) = ("1m", "24h");
const HIDDEN_REAUTH: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(24 * 3600);

/// How long one decode may run, and its range.
const DECODE_TIMEOUT_TEXT: (&str, &str) = ("1s", "1h");
const DECODE_TIMEOUT: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3600);

/// The address-space cap of one decode, and its range.
const DECODE_MEMORY_TEXT: (&str, &str) = ("64MiB", "64GiB");
const DECODE_MEMORY: std::ops::RangeInclusive<u64> = 64 * 1024 * 1024..=64 * 1024 * 1024 * 1024;

/// The pixel cap checked from the header before a decode, and its range.
const MAX_PIXELS_TEXT: (&str, &str) = ("1000000", "1000000000");
const MAX_PIXELS: std::ops::RangeInclusive<u64> = 1_000_000..=1_000_000_000;

/// How long one call to the photo worker may take, and its range.
const ML_TIMEOUT_TEXT: (&str, &str) = ("1s", "10m");
const ML_TIMEOUT: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(600);

/// The fewest bytes of the photo worker's token; the worker refuses a shorter one too.
const MIN_ML_TOKEN_BYTES: usize = 32;

/// What `clip_model` may name, with the catalog key of the model photos are read with.
const CLIP_MODELS: [(&str, Option<&str>); 2] =
    [("clip-xlmr-b32", Some("clip-xlmr-b32@1")), ("none", None)];

/// What `face_model` may name. Another model needs every photo read again (task 11.1).
const FACE_MODELS: [(&str, Option<&str>); 2] = [
    ("faces-yunet-sface", Some("faces-yunet-sface@1")),
    ("none", None),
];

/// The formats `extra_formats` may add (design D6).
const EXTRA_FORMATS: [&str; 3] = ["avif", "webp", "jpeg"];

/// `[modules.photos]` without `enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct PhotosConfig {
    /// The most bytes of an original a metadata parser reads.
    pub header_bytes: u64,
    /// The largest set of visible assets a timeline request lists.
    pub max_library_set: u32,
    /// How recent the authentication of a hidden-view request must be.
    #[serde(deserialize_with = "duration")]
    pub hidden_reauth: Duration,
    /// How long one decode may run before the child is killed.
    #[serde(deserialize_with = "duration")]
    pub decode_timeout: Duration,
    /// The address-space cap of one decode, written as `1GiB`.
    #[serde(deserialize_with = "size")]
    pub decode_memory: u64,
    /// Whether decoding may run without Landlock (design D6); reported by `GET /status`.
    pub allow_weak_sandbox: bool,
    /// The pixel cap checked from the header before a decode.
    pub max_pixels: u64,
    /// Whether the `photos.pair` job may write Live Photo pairs (design D3). On by default:
    /// a still and its clip are one item. Turning it off lets every pair go (SA-7) and turning
    /// it on again pairs them again; an explicit `false` in a configuration stays `false`.
    pub live_photos_pairing: bool,
    /// The `libvips` toolchain; `None` looks it up on `PATH`.
    pub vips_path: Option<PathBuf>,
    /// The `ffmpeg` binary; `None` looks it up on `PATH`.
    pub ffmpeg_path: Option<PathBuf>,
    /// The `ffprobe` binary; `None` looks it up on `PATH`.
    pub ffprobe_path: Option<PathBuf>,
    /// The restricted launcher that applies resource and OS sandbox limits.
    pub sandbox_runner_path: Option<PathBuf>,
    /// `[modules.photos.derivatives]`.
    pub derivatives: DerivativesConfig,
    /// The `[modules.photos.geocoding]` section of an older configuration. The place data is
    /// part of the server now and nothing here is read: it is accepted so that a server that
    /// still has the section starts.
    #[doc(hidden)]
    pub geocoding: Option<serde_json::Value>,
    /// `[modules.photos.map]`.
    pub map: MapConfig,
    /// The photo worker's address; `None` or an empty value means there is no worker.
    #[serde(deserialize_with = "optional_text")]
    pub ml_url: Option<String>,
    /// The token the photo worker asks for.
    pub ml_token: Option<MlToken>,
    /// How long one call to the photo worker may take.
    #[serde(deserialize_with = "duration")]
    pub ml_timeout: Duration,
    /// The model photos are read with, or `none`.
    pub clip_model: String,
    /// The model that finds faces, or `none`. It is used only for households that switched
    /// `face_recognition` on.
    pub face_model: String,
}

/// The photo worker's token. Neither `Debug` nor an error of parsing it shows its value.
#[derive(Clone, PartialEq, Eq)]
pub struct MlToken(String);

impl MlToken {
    /// The token itself, for the client that sends it.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for MlToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MlToken")
    }
}

impl<'de> Deserialize<'de> for MlToken {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match serde_json::Value::deserialize(deserializer) {
            Ok(serde_json::Value::String(token)) => Ok(Self(token)),
            _ => Err(serde::de::Error::custom("must be a text")),
        }
    }
}

impl Default for PhotosConfig {
    fn default() -> Self {
        Self {
            header_bytes: 4 * 1024 * 1024,
            max_library_set: 200_000,
            hidden_reauth: Duration::from_secs(600),
            decode_timeout: Duration::from_secs(120),
            decode_memory: 1 << 30,
            allow_weak_sandbox: false,
            max_pixels: 200_000_000,
            live_photos_pairing: true,
            vips_path: None,
            ffmpeg_path: None,
            ffprobe_path: None,
            sandbox_runner_path: None,
            derivatives: DerivativesConfig::default(),
            geocoding: None,
            map: MapConfig::default(),
            ml_url: None,
            ml_token: None,
            ml_timeout: Duration::from_secs(60),
            clip_model: CLIP_MODELS[0].0.to_owned(),
            face_model: FACE_MODELS[0].0.to_owned(),
        }
    }
}

/// `[modules.photos.derivatives]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct DerivativesConfig {
    /// Formats `thumb` and `preview` are additionally stored in (design D6).
    pub extra_formats: Vec<String>,
}

/// `[modules.photos.map]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct MapConfig {
    /// An XYZ raster or style URL the UI may fetch tiles from; `None` keeps the map
    /// offline (design D10).
    pub tile_url: Option<String>,
    /// The text the tile host requires next to its tiles.
    pub attribution: Option<String>,
}

impl PhotosConfig {
    /// Deserializes the section.
    ///
    /// # Errors
    ///
    /// A key is unknown or has the wrong type; the error names it.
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

    /// Checks the ranges and the tool paths that are set (design D19).
    ///
    /// # Errors
    ///
    /// The first out-of-range value or unusable tool path, naming its key.
    pub fn validate(&self) -> Result<(), ModuleError> {
        check_range(
            "header_bytes",
            HEADER_BYTES.contains(&self.header_bytes),
            HEADER_BYTES_TEXT,
        )?;
        check_range(
            "max_library_set",
            MAX_LIBRARY_SET.contains(&self.max_library_set),
            MAX_LIBRARY_SET_TEXT,
        )?;
        check_range(
            "hidden_reauth",
            HIDDEN_REAUTH.contains(&self.hidden_reauth),
            HIDDEN_REAUTH_TEXT,
        )?;
        check_range(
            "decode_timeout",
            DECODE_TIMEOUT.contains(&self.decode_timeout),
            DECODE_TIMEOUT_TEXT,
        )?;
        check_range(
            "decode_memory",
            DECODE_MEMORY.contains(&self.decode_memory),
            DECODE_MEMORY_TEXT,
        )?;
        check_range(
            "max_pixels",
            MAX_PIXELS.contains(&self.max_pixels),
            MAX_PIXELS_TEXT,
        )?;
        for (key, path) in [
            ("vips_path", &self.vips_path),
            ("ffmpeg_path", &self.ffmpeg_path),
            ("ffprobe_path", &self.ffprobe_path),
            ("sandbox_runner_path", &self.sandbox_runner_path),
        ] {
            if let Some(path) = path {
                check_executable(&format!("{PREFIX}.{key}"), path)?;
            }
        }
        if let Some(format) = self
            .derivatives
            .extra_formats
            .iter()
            .find(|format| !EXTRA_FORMATS.contains(&format.as_str()))
        {
            return Err(ModuleError(format!(
                "{PREFIX}.derivatives.extra_formats: `{format}` is not one of {}",
                EXTRA_FORMATS.join(", ")
            )));
        }
        if let Some(url) = &self.map.tile_url
            && !(url.starts_with("http://") || url.starts_with("https://"))
        {
            return Err(ModuleError(format!(
                "{PREFIX}.map.tile_url: must be an http:// or https:// URL"
            )));
        }
        self.validate_worker()
    }

    /// The catalog key of the model photos are read with; `None` when they are not read.
    pub(crate) fn clip_key(&self) -> Result<Option<ModelKey>, ModuleError> {
        model_key("clip_model", &self.clip_model, &CLIP_MODELS)
    }

    /// The catalog key of the model that finds faces; `None` when none are looked for.
    pub(crate) fn face_key(&self) -> Result<Option<ModelKey>, ModuleError> {
        model_key("face_model", &self.face_model, &FACE_MODELS)
    }

    /// The catalog keys of every model that `clip_model` may name.
    pub(crate) fn clip_keys() -> impl Iterator<Item = &'static str> {
        CLIP_MODELS.iter().filter_map(|(_, key)| *key)
    }

    fn validate_worker(&self) -> Result<(), ModuleError> {
        check_range(
            "ml_timeout",
            ML_TIMEOUT.contains(&self.ml_timeout),
            ML_TIMEOUT_TEXT,
        )?;
        self.clip_key()?;
        self.face_key()?;
        let Some(url) = &self.ml_url else {
            return Ok(());
        };
        let plain = url::Url::parse(url).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        });
        if !plain {
            return Err(ModuleError(format!(
                "{PREFIX}.ml_url: must be an http:// or https:// URL without a user, query or fragment"
            )));
        }
        if self
            .ml_token
            .as_ref()
            .is_none_or(|token| token.0.len() < MIN_ML_TOKEN_BYTES)
        {
            return Err(ModuleError(format!(
                "{PREFIX}.ml_token: must have at least {MIN_ML_TOKEN_BYTES} bytes when ml_url is set"
            )));
        }
        Ok(())
    }

    pub(crate) async fn validate_decoder_formats(&self) -> Result<(), ModuleError> {
        if self.allow_weak_sandbox {
            return Ok(());
        }
        let runner =
            resolve_sandbox_runner(self.sandbox_runner_path.as_deref()).ok_or_else(|| {
                ModuleError(format!("{PREFIX}.sandbox_runner_path: helper unavailable"))
            })?;
        for (setting, configured, name) in [
            ("vips_path", self.vips_path.as_deref(), "vips"),
            ("ffmpeg_path", self.ffmpeg_path.as_deref(), "ffmpeg"),
            ("ffprobe_path", self.ffprobe_path.as_deref(), "ffprobe"),
        ] {
            let path = resolve_tool_path(configured, name)
                .ok_or_else(|| ModuleError(format!("{PREFIX}.{setting}: decoder unavailable")))?;
            let mut probe = tokio::process::Command::new(&runner);
            probe
                .env_clear()
                .arg("--check-decoder")
                .arg(path)
                .kill_on_drop(true);
            if !matches!(tokio::time::timeout(Duration::from_secs(5), probe.status()).await, Ok(Ok(status)) if status.success())
            {
                return Err(ModuleError(format!(
                    "{PREFIX}.{setting}: sandbox could not validate the decoder executable"
                )));
            }
        }
        Ok(())
    }

    /// Missing media tools required by the derivative worker, naming the configuration key.
    ///
    /// Startup checks the installed tools. The helper checks kernel confinement for each job
    /// and reports `sandbox-unavailable` before launching a decoder if enforcement fails.
    #[must_use]
    pub fn tool_errors(&self) -> Vec<String> {
        [
            ("vips_path", self.vips_path.as_deref(), "vips"),
            ("ffmpeg_path", self.ffmpeg_path.as_deref(), "ffmpeg"),
            ("ffprobe_path", self.ffprobe_path.as_deref(), "ffprobe"),
        ]
        .into_iter()
        .filter(|(_, path, tool)| resolve_tool_path(*path, tool).is_none())
        .map(|(key, _, tool)| {
            format!(
                "{PREFIX}.{key}: `{tool}` is unavailable; install it or set this path"
            )
        })
        .chain(
            resolve_sandbox_runner(self.sandbox_runner_path.as_deref())
                .is_none()
                .then(|| {
            format!(
                "{PREFIX}.sandbox_runner_path: `stube-photos-sandbox` is unavailable; install it, set this path, or set STUBE_PHOTOS_SANDBOX"
            )
                }),
        )
        .collect()
    }
}

/// The catalog key of the model `name` among those that `setting` may name.
fn model_key(
    setting: &str,
    name: &str,
    models: &[(&str, Option<&str>)],
) -> Result<Option<ModelKey>, ModuleError> {
    let Some((_, key)) = models.iter().find(|(known, _)| *known == name) else {
        let names: Vec<_> = models.iter().map(|(known, _)| *known).collect();
        return Err(ModuleError(format!(
            "{PREFIX}.{setting}: must be one of {}",
            names.join(", ")
        )));
    };
    key.map(str::parse)
        .transpose()
        .map_err(|error| ModuleError(format!("{PREFIX}.{setting}: {error}")))
}

/// That `value` lies in `bounds`, naming `key` otherwise.
fn check_range(key: &str, within: bool, (min, max): (&str, &str)) -> Result<(), ModuleError> {
    if within {
        Ok(())
    } else {
        Err(ModuleError(format!(
            "{PREFIX}.{key}: must be between {min} and {max}"
        )))
    }
}

/// That `path` names an executable file.
fn check_executable(key: &str, path: &Path) -> Result<(), ModuleError> {
    let invalid = |reason: &str| ModuleError(format!("{key}: {reason}"));
    let metadata = path
        .metadata()
        .map_err(|_| invalid(&format!("{} does not exist", path.display())))?;
    if !metadata.is_file() {
        return Err(invalid(&format!("{} is not a file", path.display())));
    }
    if !executable(&metadata) {
        return Err(invalid(&format!("{} is not executable", path.display())));
    }
    Ok(())
}

/// Whether `tool` is an executable file on `PATH`.
pub(crate) fn resolve_tool_path(configured: Option<&Path>, tool: &str) -> Option<PathBuf> {
    let path = configured.map_or_else(
        || {
            let path = std::env::var_os("PATH")?;
            std::env::split_paths(&path)
                .map(|directory| directory.join(tool))
                .find(|path| executable_file(path))
        },
        |path| executable_file(path).then(|| path.to_path_buf()),
    )?;
    path.canonicalize()
        .ok()
        .filter(|path| executable_file(path))
}

pub(crate) fn resolve_sandbox_runner(configured: Option<&Path>) -> Option<PathBuf> {
    stube_sandbox::resolve_runner(configured)
}

/// A text of which an empty one counts as not set, so that Compose can always pass it.
fn optional_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.filter(|text| !text.is_empty()))
}

/// A duration written as `<integer><unit>` with `s`, `m`, `h` or `d`.
fn duration<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_duration(&text).ok_or_else(|| {
        serde::de::Error::invalid_value(
            serde::de::Unexpected::Str(&text),
            &"a duration such as 120s, 10m or 1h",
        )
    })
}

/// A byte size written as `<integer><unit>` with `KiB`, `MiB` or `GiB`.
fn size<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_size(&text).ok_or_else(|| {
        serde::de::Error::invalid_value(
            serde::de::Unexpected::Str(&text),
            &"a size such as 64MiB, 1GiB or 4GiB",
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

fn parse_size(text: &str) -> Option<u64> {
    let split = text.find(|c: char| !c.is_ascii_digit())?;
    let (number, unit) = text.split_at(split);
    let factor: u64 = match unit {
        "KiB" => 1 << 10,
        "MiB" => 1 << 20,
        "GiB" => 1 << 30,
        _ => return None,
    };
    number.parse::<u64>().ok()?.checked_mul(factor)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn error(config: &PhotosConfig) -> String {
        config.validate().unwrap_err().0
    }

    #[test]
    fn defaults_apply() {
        let config = PhotosConfig::parse(&json!({})).unwrap();

        assert_eq!(config, PhotosConfig::default());
        assert_eq!(config.header_bytes, 4 * 1024 * 1024);
        assert_eq!(config.max_library_set, 200_000);
        assert_eq!(config.hidden_reauth, Duration::from_secs(600));
        assert_eq!(config.decode_timeout, Duration::from_secs(120));
        assert_eq!(config.decode_memory, 1 << 30);
        assert!(!config.allow_weak_sandbox);
        assert_eq!(config.max_pixels, 200_000_000);
        assert!(config.live_photos_pairing);
        assert_eq!(config.vips_path, None);
        assert_eq!(config.ffmpeg_path, None);
        assert_eq!(config.ffprobe_path, None);
        assert_eq!(config.sandbox_runner_path, None);
        assert_eq!(config.derivatives.extra_formats, Vec::<String>::new());
        assert_eq!(config.geocoding, None);
        assert_eq!(config.map.tile_url, None);
        assert_eq!(config.map.attribution, None);
        assert_eq!(config.validate(), Ok(()));

        let config = PhotosConfig::parse(&json!({
            "header_bytes": 8 * 1024 * 1024,
            "decod_memory": "2GiB",
        }));
        let message = config.unwrap_err().0;
        assert!(message.starts_with(PREFIX), "{message}");
    }

    #[test]
    fn live_photos_pairing_defaults_on_and_an_explicit_false_stays_off() {
        assert!(PhotosConfig::parse(&json!({})).unwrap().live_photos_pairing);
        assert!(PhotosConfig::default().live_photos_pairing);
        let off = PhotosConfig::parse(&json!({"live_photos_pairing": false})).unwrap();
        assert!(!off.live_photos_pairing);
    }

    #[test]
    fn live_photos_pairing_parses() {
        let config = PhotosConfig::parse(&json!({"live_photos_pairing": true})).unwrap();
        assert!(config.live_photos_pairing);
        assert!(PhotosConfig::parse(&json!({"live_photo_pairing": true})).is_err());
    }

    #[test]
    fn decode_memory_out_of_range_is_rejected() {
        for memory in ["32MiB", "65GiB"] {
            let config = PhotosConfig::parse(&json!({"decode_memory": memory})).unwrap();
            let message = error(&config);
            assert!(
                message.starts_with("modules.photos.decode_memory:"),
                "{memory}: {message}"
            );
            assert!(message.contains("between 64MiB and 64GiB"), "{message}");
        }
        let config = PhotosConfig::parse(&json!({"decode_memory": "1GiB"})).unwrap();
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn missing_ffmpeg_fails_naming_key() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("ffmpeg");
        let config = PhotosConfig::parse(&json!({"ffmpeg_path": missing})).unwrap();

        let message = error(&config);

        assert!(
            message.starts_with("modules.photos.ffmpeg_path:"),
            "{message}"
        );
        assert!(message.contains("does not exist"), "{message}");
    }

    #[test]
    fn missing_required_media_tools_are_startup_errors() {
        let dir = tempfile::tempdir().unwrap();
        let config = PhotosConfig {
            vips_path: Some(dir.path().join("vips")),
            ffmpeg_path: Some(dir.path().join("ffmpeg")),
            ffprobe_path: Some(dir.path().join("ffprobe")),
            sandbox_runner_path: Some(dir.path().join("stube-photos-sandbox")),
            ..PhotosConfig::default()
        };

        let errors = config.tool_errors();

        for key in [
            "vips_path",
            "ffmpeg_path",
            "ffprobe_path",
            "sandbox_runner_path",
        ] {
            assert!(
                errors
                    .iter()
                    .any(|error| error.starts_with(&format!("modules.photos.{key}:"))),
                "missing startup error for {key}: {errors:?}"
            );
        }
    }

    #[test]
    fn an_old_geocoding_section_is_accepted_and_ignored() {
        // The place data is part of the server now; a configuration that still names a
        // dataset starts as it did, and the directory is not read.
        let config =
            PhotosConfig::parse(&json!({"geocoding": {"dataset": "/data/photos/geonames"}}))
                .unwrap();
        assert_eq!(config.validate(), Ok(()));
        assert_eq!(
            PhotosConfig::parse(&json!({})).unwrap(),
            PhotosConfig::default()
        );
        // Another section is still a typo.
        assert!(PhotosConfig::parse(&json!({"geocode": {}})).is_err());
    }

    #[test]
    fn unknown_key_fails_startup() {
        let message = PhotosConfig::parse(&json!({"decode_memori": "1GiB"}))
            .unwrap_err()
            .0;
        assert!(message.contains("decode_memori"), "{message}");
        assert!(message.starts_with(PREFIX), "{message}");

        let message = PhotosConfig::parse(&json!({"hidden_reauth": "ten minutes"}))
            .unwrap_err()
            .0;
        assert!(
            message.starts_with("modules.photos.hidden_reauth:"),
            "{message}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_tool_fails_naming_key() {
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("vips");
        std::fs::write(&tool, b"").unwrap();
        let config = PhotosConfig::parse(&json!({"vips_path": tool})).unwrap();

        let message = error(&config);

        assert!(
            message.starts_with("modules.photos.vips_path:"),
            "{message}"
        );
        assert!(message.contains("not executable"), "{message}");
    }

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn no_worker_is_the_default() {
        let config = PhotosConfig::parse(&json!({})).unwrap();

        assert_eq!(config.ml_url, None);
        assert_eq!(config.ml_token, None);
        assert_eq!(config.ml_timeout, Duration::from_secs(60));
        assert_eq!(config.clip_model, "clip-xlmr-b32");
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn empty_url_is_no_worker() {
        let config = PhotosConfig::parse(&json!({"ml_url": "", "ml_token": "short"})).unwrap();

        assert_eq!(config.ml_url, None);
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn token_required_with_a_url() {
        let with = |token: serde_json::Value| {
            PhotosConfig::parse(&json!({"ml_url": "http://ml:8091", "ml_token": token})).unwrap()
        };
        assert_eq!(with(json!(TOKEN)).validate(), Ok(()));

        for token in [json!(null), json!(""), json!(&TOKEN[1..])] {
            let message = error(&with(token));
            assert!(message.starts_with("modules.photos.ml_token:"), "{message}");
            assert!(!message.contains(&TOKEN[1..]), "{message}");
        }
    }

    #[test]
    fn the_token_is_never_printed() {
        let config = PhotosConfig::parse(&json!({"ml_token": TOKEN})).unwrap();
        assert!(!format!("{config:?}").contains(TOKEN));

        let message = PhotosConfig::parse(&json!({"ml_token": 123_456_789}))
            .unwrap_err()
            .0;
        assert!(message.starts_with("modules.photos.ml_token:"), "{message}");
        assert!(!message.contains("123456789"), "{message}");
    }

    #[test]
    fn a_worker_address_is_a_plain_http_url() {
        for url in [
            "ml:8091",
            "ftp://ml:8091",
            "http://user:secret@ml:8091",
            "http://ml:8091/?a=secret",
            "http://ml:8091/#secret",
        ] {
            let config = PhotosConfig::parse(&json!({"ml_url": url, "ml_token": TOKEN})).unwrap();
            let message = error(&config);
            assert!(message.starts_with("modules.photos.ml_url:"), "{message}");
            assert!(!message.contains("secret"), "{message}");
        }
    }

    #[test]
    fn unknown_clip_model_names_key() {
        let none = PhotosConfig::parse(&json!({"clip_model": "none"})).unwrap();
        assert_eq!(none.validate(), Ok(()));

        let config = PhotosConfig::parse(&json!({"clip_model": "siglip2-b16"})).unwrap();
        let message = error(&config);
        assert!(
            message.starts_with("modules.photos.clip_model:"),
            "{message}"
        );
        assert!(message.contains("clip-xlmr-b32"), "{message}");
    }

    #[test]
    fn unknown_face_model_names_key() {
        assert_eq!(PhotosConfig::default().face_model, "faces-yunet-sface");
        let none = PhotosConfig::parse(&json!({"face_model": "none"})).unwrap();
        assert_eq!(none.validate(), Ok(()));

        let config = PhotosConfig::parse(&json!({"face_model": "clip-xlmr-b32"})).unwrap();
        let message = error(&config);
        assert!(
            message.starts_with("modules.photos.face_model:"),
            "{message}"
        );
        assert!(message.contains("faces-yunet-sface"), "{message}");
    }

    #[test]
    fn a_worker_call_ends_within_its_range() {
        for text in ["0s", "11m"] {
            let config = PhotosConfig::parse(&json!({"ml_timeout": text})).unwrap();
            assert!(error(&config).starts_with("modules.photos.ml_timeout:"));
        }
    }

    #[test]
    fn unknown_extra_format_is_rejected() {
        let config =
            PhotosConfig::parse(&json!({"derivatives": {"extra_formats": ["avif", "gif"]}}))
                .unwrap();

        let message = error(&config);

        assert!(
            message.starts_with("modules.photos.derivatives.extra_formats:"),
            "{message}"
        );
        assert!(message.contains("gif"), "{message}");
    }
}
