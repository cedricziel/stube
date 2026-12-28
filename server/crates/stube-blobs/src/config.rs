//! The `[blobs]` configuration section (design decision 3).

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::{self, Deserializer};

/// `[blobs]`. Unknown keys fail startup through the server's section registry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct BlobsConfig {
    /// Where blobs are stored.
    pub backend: BackendKind,
    /// The local backend's root; defaults to `<server.data_dir>/blobs`.
    pub path: Option<PathBuf>,
    /// Where uploads are staged, always on local disk; defaults to
    /// `<server.data_dir>/staging`.
    pub staging_dir: Option<PathBuf>,
    /// The largest upload accepted.
    pub max_upload_size: Size,
    /// How long an idle incomplete upload lives.
    #[serde(deserialize_with = "deserialize_duration")]
    pub upload_expiry: Duration,
    /// How long an upload's or check's claim protects a blob.
    #[serde(deserialize_with = "deserialize_duration")]
    pub claim_ttl: Duration,
    /// How long an unreferenced blob is kept before collection.
    #[serde(deserialize_with = "deserialize_duration")]
    pub gc_grace: Duration,
    /// Whether collection removes what it finds. Off, it only reports how much it would free.
    pub gc_delete: bool,
    /// How often every blob is re-hashed; zero disables scrubbing.
    #[serde(deserialize_with = "deserialize_duration")]
    pub scrub_interval: Duration,
    /// How fast scrubbing reads, in bytes per second (`50MiB/s`).
    pub scrub_rate: Rate,
    /// The quota of a household without its own.
    pub default_household_quota: Quota,
    /// The quota of an account in a household without its own.
    pub default_account_quota: Quota,
    /// `[blobs.s3]`, for `backend = "s3"`.
    pub s3: Option<S3Config>,
}

impl BlobsConfig {
    /// The section path.
    pub const SECTION: &'static str = "blobs";
    /// The secret keys, relative to the section.
    pub const SECRET_KEYS: &'static [&'static str] = &["s3.access_key_id", "s3.secret_access_key"];

    /// The local backend's root: `blobs.path` (a relative one resolved against
    /// `data_dir`), by default `<data_dir>/blobs`.
    #[must_use]
    pub fn path(&self, data_dir: &Path) -> PathBuf {
        data_dir.join(self.path.as_deref().unwrap_or(Path::new("blobs")))
    }

    /// The staging directory: `blobs.staging_dir` (a relative one resolved against
    /// `data_dir`), by default `<data_dir>/staging`.
    #[must_use]
    pub fn staging_dir(&self, data_dir: &Path) -> PathBuf {
        data_dir.join(self.staging_dir.as_deref().unwrap_or(Path::new("staging")))
    }

    /// Checks what types alone cannot: an S3 backend needs a bucket.
    ///
    /// # Errors
    ///
    /// [`BlobsConfigError`] naming the key.
    pub fn validate(&self) -> Result<(), BlobsConfigError> {
        if self.backend == BackendKind::S3
            && self.s3.as_ref().and_then(|s3| s3.bucket.as_ref()).is_none()
        {
            return Err(BlobsConfigError {
                key: "blobs.s3.bucket",
                var: "STUBE_BLOBS__S3__BUCKET",
                reason: "`blobs.backend` is `s3`",
            });
        }
        Ok(())
    }
}

impl Default for BlobsConfig {
    fn default() -> Self {
        const DAY: u64 = 86_400;
        Self {
            backend: BackendKind::Local,
            path: None,
            staging_dir: None,
            max_upload_size: Size(64 << 30),
            upload_expiry: Duration::from_secs(DAY),
            claim_ttl: Duration::from_secs(DAY),
            gc_grace: Duration::from_secs(7 * DAY),
            gc_delete: false,
            scrub_interval: Duration::from_secs(30 * DAY),
            scrub_rate: Rate {
                bytes_per_second: 50 << 20,
            },
            default_household_quota: Quota::Unlimited,
            default_account_quota: Quota::Unlimited,
            s3: None,
        }
    }
}

/// A required `[blobs]` key that is not set.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{key}` is required: {reason}; set it in the configuration file or with {var}")]
pub struct BlobsConfigError {
    /// The dotted key.
    pub key: &'static str,
    /// The environment variable that sets it.
    pub var: &'static str,
    /// Why it is required.
    pub reason: &'static str,
}

/// The storage backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum BackendKind {
    /// A directory on the local file system.
    #[default]
    Local,
    /// An S3-compatible bucket.
    S3,
}

/// `[blobs.s3]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct S3Config {
    /// The bucket; required.
    #[serde(deserialize_with = "optional_text")]
    pub bucket: Option<String>,
    /// The region; the SDK default when unset.
    #[serde(deserialize_with = "optional_text")]
    pub region: Option<String>,
    /// A custom endpoint, such as a `MinIO` server.
    #[serde(deserialize_with = "optional_text")]
    pub endpoint: Option<String>,
    /// The key prefix inside the bucket.
    #[serde(deserialize_with = "text")]
    pub prefix: String,
    /// The access key id; with `_FILE` read from a file.
    pub access_key_id: Option<Secret>,
    /// The secret access key; with `_FILE` read from a file.
    pub secret_access_key: Option<Secret>,
    /// Whether a plain `http://` endpoint is allowed.
    pub allow_http: bool,
    /// Server-side encryption: empty, `AES256` or `aws:kms`.
    pub server_side_encryption: ServerSideEncryption,
}

/// S3 server-side encryption.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub enum ServerSideEncryption {
    /// The bucket's default.
    #[default]
    #[serde(rename = "")]
    None,
    /// SSE-S3.
    #[serde(rename = "AES256")]
    Aes256,
    /// SSE-KMS with the bucket's key.
    #[serde(rename = "aws:kms")]
    Kms,
}

/// A secret value; `Debug` prints `[redacted]`. Like the server's own secrets it reads
/// any scalar, so a numeric-looking key from the environment stays a string.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        TextOrInt::deserialize(deserializer).map(|text| Self(text.0))
    }
}

impl Secret {
    /// The value; keep it out of logs and errors.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// A byte count, written as an integer or `<number><unit>` with `B`, `KiB`, `MiB`, `GiB`,
/// `TiB` or the decimal `KB`, `MB`, `GB`, `TB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Size(pub u64);

impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = TextOrInt::deserialize(deserializer)?.0;
        parse_size(&text).map(Size).ok_or_else(|| {
            de::Error::invalid_value(de::Unexpected::Str(&text), &"a size such as 64GiB")
        })
    }
}

/// A storage quota: `unlimited` or a [`Size`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quota {
    /// No limit.
    Unlimited,
    /// At most this many bytes.
    Bytes(u64),
}

impl<'de> Deserialize<'de> for Quota {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = TextOrInt::deserialize(deserializer)?.0;
        if text == "unlimited" {
            return Ok(Self::Unlimited);
        }
        parse_size(&text).map(Quota::Bytes).ok_or_else(|| {
            de::Error::invalid_value(de::Unexpected::Str(&text), &"`unlimited` or a size")
        })
    }
}

/// A transfer rate, written as `<size>/s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    /// Bytes per second.
    pub bytes_per_second: u64,
}

impl<'de> Deserialize<'de> for Rate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.strip_suffix("/s")
            .and_then(parse_size)
            .filter(|bytes| *bytes > 0)
            .map(|bytes_per_second| Self { bytes_per_second })
            .ok_or_else(|| {
                de::Error::invalid_value(de::Unexpected::Str(&text), &"a rate such as 50MiB/s")
            })
    }
}

/// A string, or an integer read as its decimal text (TOML allows both for sizes).
struct TextOrInt(String);

impl<'de> Deserialize<'de> for TextOrInt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = String;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string or a non-negative integer")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
                Ok(v.into())
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
                Ok(v.to_string())
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
                u64::try_from(v)
                    .map(|v| v.to_string())
                    .map_err(|_| E::invalid_value(de::Unexpected::Signed(v), &self))
            }
        }
        deserializer.deserialize_any(Visitor).map(TextOrInt)
    }
}

/// A string that the environment layer may have parsed as an integer.
fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    TextOrInt::deserialize(deserializer).map(|text| text.0)
}

fn optional_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    text(deserializer).map(Some)
}

fn parse_size(text: &str) -> Option<u64> {
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: u64 = number.parse().ok()?;
    let factor: u64 = match unit {
        "" | "B" => 1,
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        "KiB" => 1 << 10,
        "MiB" => 1 << 20,
        "GiB" => 1 << 30,
        "TiB" => 1 << 40,
        _ => return None,
    };
    number.checked_mul(factor)
}

/// Durations written as `0` or `<integer><unit>` with `s`, `m`, `h` or `d`.
fn deserialize_duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = TextOrInt::deserialize(deserializer)?.0;
    parse_duration(&text).ok_or_else(|| {
        de::Error::invalid_value(
            de::Unexpected::Str(&text),
            &"a duration such as 30s, 24h or 7d",
        )
    })
}

fn parse_duration(text: &str) -> Option<Duration> {
    if text == "0" {
        return Some(Duration::ZERO);
    }
    let split = text.find(|c: char| !c.is_ascii_digit())?;
    let (number, unit) = text.split_at(split);
    let number: u64 = number.parse().ok()?;
    let seconds = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return None,
    };
    number.checked_mul(seconds).map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: serde_json::Value) -> BlobsConfig {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn config_defaults_match_design() {
        let config = parse(serde_json::json!({}));

        assert_eq!(config, BlobsConfig::default());
        assert_eq!(config.backend, BackendKind::Local);
        let data = Path::new("/data");
        assert_eq!(config.path(data), Path::new("/data/blobs"));
        assert_eq!(config.staging_dir(data), Path::new("/data/staging"));
        assert_eq!(config.max_upload_size, Size(64 << 30));
        assert_eq!(config.upload_expiry, Duration::from_secs(24 * 3600));
        assert_eq!(config.claim_ttl, Duration::from_secs(24 * 3600));
        assert_eq!(config.gc_grace, Duration::from_secs(7 * 86_400));
        assert_eq!(config.scrub_interval, Duration::from_secs(30 * 86_400));
        assert_eq!(config.scrub_rate.bytes_per_second, 50 << 20);
        assert_eq!(config.default_household_quota, Quota::Unlimited);
        assert_eq!(config.default_account_quota, Quota::Unlimited);
        assert_eq!(config.s3, None);
        config.validate().unwrap();
    }

    #[test]
    fn config_parses_sizes_durations_quotas_and_s3() {
        let config = parse(serde_json::json!({
            "backend": "s3",
            "path": "/srv/blobs",
            "max_upload_size": "512MiB",
            "upload_expiry": "90m",
            "scrub_interval": "0",
            "scrub_rate": "10MB/s",
            "default_household_quota": "1TB",
            "default_account_quota": 4096,
            "s3": {
                "bucket": "stube",
                "endpoint": "https://minio.lan:9000",
                "access_key_id": "AKIA0123456789",
                "server_side_encryption": "aws:kms",
            },
        }));

        assert_eq!(config.path(Path::new("/data")), Path::new("/srv/blobs"));
        assert_eq!(config.max_upload_size, Size(512 << 20));
        assert_eq!(config.upload_expiry, Duration::from_secs(5400));
        assert_eq!(config.scrub_interval, Duration::ZERO);
        assert_eq!(config.scrub_rate.bytes_per_second, 10_000_000);
        assert_eq!(
            config.default_household_quota,
            Quota::Bytes(1_000_000_000_000)
        );
        assert_eq!(config.default_account_quota, Quota::Bytes(4096));
        let s3 = config.s3.clone().unwrap();
        assert_eq!(s3.server_side_encryption, ServerSideEncryption::Kms);
        assert_eq!(
            s3.access_key_id.as_ref().unwrap().expose(),
            "AKIA0123456789"
        );
        assert!(!format!("{config:?}").contains("AKIA"));
        // A numeric-looking secret, as the environment may give it, stays a string.
        let numeric: S3Config =
            serde_json::from_value(serde_json::json!({ "secret_access_key": 123_456 })).unwrap();
        assert_eq!(numeric.secret_access_key.unwrap().expose(), "123456");
        config.validate().unwrap();
    }

    #[test]
    fn config_reads_numeric_s3_names_from_the_environment_as_text() {
        // The environment layer parses `STUBE_BLOBS__S3__BUCKET=20240101` as an integer;
        // S3 allows all-digit bucket names.
        let s3: S3Config = serde_json::from_value(serde_json::json!({
            "bucket": 20_240_101,
            "region": 1,
            "endpoint": 2,
            "prefix": 2024,
        }))
        .unwrap();

        assert_eq!(s3.bucket.as_deref(), Some("20240101"));
        assert_eq!(s3.region.as_deref(), Some("1"));
        assert_eq!(s3.endpoint.as_deref(), Some("2"));
        assert_eq!(s3.prefix, "2024");
    }

    #[test]
    fn config_resolves_relative_paths_against_data_dir() {
        let config = parse(serde_json::json!({ "path": "b", "staging_dir": "s" }));

        let data = Path::new("/var/lib/stube");
        assert_eq!(config.path(data), Path::new("/var/lib/stube/b"));
        assert_eq!(config.staging_dir(data), Path::new("/var/lib/stube/s"));

        for (key, bad) in [
            ("max_upload_size", "64Gb"),
            ("gc_grace", "7w"),
            ("scrub_rate", "50MiB"),
            ("scrub_rate", "0/s"),
            ("default_account_quota", "none"),
            ("max_upload_size", "99999999999TiB"),
        ] {
            let error = serde_json::from_value::<BlobsConfig>(serde_json::json!({ key: bad }));
            assert!(error.is_err(), "{key} = {bad}");
        }
    }

    #[test]
    fn config_rejects_s3_without_bucket_naming_blobs_s3_bucket() {
        for config in [
            serde_json::json!({ "backend": "s3" }),
            serde_json::json!({ "backend": "s3", "s3": { "region": "eu-central-1" } }),
        ] {
            let error = parse(config).validate().unwrap_err();

            assert!(error.to_string().contains("blobs.s3.bucket"), "{error}");
            assert!(
                error.to_string().contains("STUBE_BLOBS__S3__BUCKET"),
                "{error}"
            );
        }
    }
}
