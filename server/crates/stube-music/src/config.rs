//! The `[modules.music]` section (music design D17).

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};
use stube_sdk::ModuleError;

/// The key prefix every error names.
const PREFIX: &str = "modules.music";

/// `[modules.music]` without `enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct MusicConfig {
    /// The ffmpeg binary, looked up on `PATH` when it has no separator.
    pub ffmpeg_path: PathBuf,
    /// ffmpeg processes per instance; `0` means half the CPUs, at least one.
    pub max_concurrent_transcodes: u32,
    /// ffmpeg processes one account may run at once.
    pub per_account_transcodes: u32,
    /// How long one transcode may run before it is killed.
    #[serde(deserialize_with = "duration")]
    pub transcode_timeout: Duration,
    /// The budget of the transcode cache below the module's scratch directory.
    pub transcode_cache_bytes: Size,
    /// Separators that split one artist tag into several artists, e.g. `[";", " / "]`.
    pub artist_separators: Vec<String>,
    /// Artist names that mark a compilation, compared after case folding.
    pub various_artists_names: Vec<String>,
    /// Articles ignored when sorting by title or artist, e.g. `["The", "A", "An"]`.
    pub ignored_articles: Vec<String>,
}

impl Default for MusicConfig {
    fn default() -> Self {
        Self {
            ffmpeg_path: PathBuf::from("ffmpeg"),
            max_concurrent_transcodes: 0,
            per_account_transcodes: 2,
            transcode_timeout: Duration::from_secs(30 * 60),
            transcode_cache_bytes: Size::default(),
            artist_separators: Vec::new(),
            various_artists_names: ["various artists", "various", "va"]
                .map(str::to_owned)
                .to_vec(),
            ignored_articles: ["The", "A", "An"].map(str::to_owned).to_vec(),
        }
    }
}

impl MusicConfig {
    /// Reads the section, naming the offending key on a type error.
    ///
    /// # Errors
    ///
    /// [`ModuleError`] naming the dotted key and the value serde refused.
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

    /// Checks what the types and defaults cannot: a process budget, a usable timeout and
    /// non-empty strings where a separator or an artist name is expected.
    ///
    /// # Errors
    ///
    /// [`ModuleError`] naming the first offending key.
    pub fn validate(&self) -> Result<(), ModuleError> {
        if self.ffmpeg_path.as_os_str().is_empty() {
            return Err(ModuleError(format!(
                "{PREFIX}.ffmpeg_path: must name a binary"
            )));
        }
        if self.per_account_transcodes == 0 {
            return Err(ModuleError(format!(
                "{PREFIX}.per_account_transcodes: must be at least 1"
            )));
        }
        if self.transcode_timeout.is_zero() {
            return Err(ModuleError(format!(
                "{PREFIX}.transcode_timeout: must be at least 1s"
            )));
        }
        for (key, separators) in [
            ("artist_separators", &self.artist_separators),
            ("various_artists_names", &self.various_artists_names),
            ("ignored_articles", &self.ignored_articles),
        ] {
            if separators.iter().any(|value| value.trim().is_empty()) {
                return Err(ModuleError(format!(
                    "{PREFIX}.{key}: entries must not be empty"
                )));
            }
        }
        Ok(())
    }

    /// Checks the transcode cache fits the module's scratch quota (design D17): the cache
    /// lives in scratch, so a budget above it could never be filled and eviction would
    /// fight the quota.
    ///
    /// # Errors
    ///
    /// [`ModuleError`] naming `transcode_cache_bytes` and the quota.
    pub fn check_scratch_quota(&self, quota: u64) -> Result<(), ModuleError> {
        let cache = self.transcode_cache_bytes.bytes();
        if cache > quota {
            return Err(ModuleError(format!(
                "{PREFIX}.transcode_cache_bytes: {cache} bytes exceed the module's scratch \
                 quota of {quota} bytes; raise [scratch] quotas.music or lower it"
            )));
        }
        Ok(())
    }
}

/// A byte count, written as an integer or as `<number><unit>` with the binary `KiB` to
/// `TiB` or the decimal `KB` to `TB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Size(u64);

impl Size {
    /// `bytes` bytes.
    #[must_use]
    pub const fn from_bytes(bytes: u64) -> Self {
        Self(bytes)
    }

    /// The byte count.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.0
    }
}

impl Default for Size {
    /// The 2 GiB default of design D17.
    fn default() -> Self {
        Self::from_bytes(2 << 30)
    }
}

/// The units [`parse_size`] accepts, largest first; the empty unit is a bare byte count.
const UNITS: &[(&str, u64)] = &[
    ("KiB", 1 << 10),
    ("MiB", 1 << 20),
    ("GiB", 1 << 30),
    ("TiB", 1 << 40),
    ("KB", 1_000),
    ("MB", 1_000_000),
    ("GB", 1_000_000_000),
    ("TB", 1_000_000_000_000),
    ("B", 1),
    ("", 1),
];

impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SizeVisitor;
        impl Visitor<'_> for SizeVisitor {
            type Value = Size;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a size such as 2GiB")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Size, E> {
                parse_size(text).map(Size).ok_or_else(|| {
                    de::Error::invalid_value(
                        de::Unexpected::Str(text),
                        &"a size such as 2GiB or 2147483648",
                    )
                })
            }

            fn visit_u64<E: de::Error>(self, bytes: u64) -> Result<Size, E> {
                Ok(Size(bytes))
            }

            fn visit_i64<E: de::Error>(self, bytes: i64) -> Result<Size, E> {
                u64::try_from(bytes).map(Size).map_err(|_| {
                    de::Error::invalid_value(
                        de::Unexpected::Signed(bytes),
                        &"a non-negative byte count",
                    )
                })
            }
        }
        deserializer.deserialize_any(SizeVisitor)
    }
}

fn parse_size(text: &str) -> Option<u64> {
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let multiplier = UNITS
        .iter()
        .find_map(|(name, multiplier)| (*name == unit).then_some(*multiplier))?;
    number.parse::<u64>().ok()?.checked_mul(multiplier)
}

fn duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_duration(&text).ok_or_else(|| {
        de::Error::invalid_value(
            de::Unexpected::Str(&text),
            &"a duration such as 90s, 30m, 6h or 1d",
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

    fn config(section: &serde_json::Value) -> MusicConfig {
        MusicConfig::parse(section).expect("the section parses")
    }

    #[test]
    fn defaults_match_d17() {
        let config = config(&json!({}));

        assert_eq!(config, MusicConfig::default());
        assert_eq!(config.ffmpeg_path, PathBuf::from("ffmpeg"));
        assert_eq!(config.max_concurrent_transcodes, 0);
        assert_eq!(config.per_account_transcodes, 2);
        assert_eq!(config.transcode_timeout, Duration::from_secs(30 * 60));
        assert_eq!(config.transcode_cache_bytes.bytes(), 2 << 30);
        assert!(
            config.artist_separators.is_empty(),
            "{:?}",
            config.artist_separators
        );
        assert_eq!(
            config.various_artists_names,
            ["various artists", "various", "va"]
        );
        assert_eq!(config.ignored_articles, ["The", "A", "An"]);
    }

    #[test]
    fn unknown_key_names_the_section() {
        let error = MusicConfig::parse(&json!({ "transcode_cache": "1GiB" })).unwrap_err();

        assert!(error.0.starts_with("modules.music."), "{}", error.0);
        assert!(error.0.contains("transcode_cache"), "{}", error.0);
    }

    #[test]
    fn cache_larger_than_scratch_quota_is_rejected() {
        let config = config(&json!({ "transcode_cache_bytes": "4GiB" }));

        let error = config
            .check_scratch_quota(1 << 30)
            .expect_err("a 4 GiB cache under a 1 GiB quota was accepted");

        assert!(
            error.0.contains("modules.music.transcode_cache_bytes"),
            "{}",
            error.0
        );
        assert!(error.0.contains("scratch"), "{}", error.0);
    }

    #[test]
    fn cache_within_scratch_quota_is_accepted() {
        let config = config(&json!({ "transcode_cache_bytes": "2GiB" }));

        assert_eq!(config.check_scratch_quota(4 << 30), Ok(()));
    }

    #[test]
    fn sizes_accept_binary_decimal_and_integer_forms() {
        assert_eq!(
            config(&json!({ "transcode_cache_bytes": "512MiB" }))
                .transcode_cache_bytes
                .bytes(),
            512 << 20
        );
        assert_eq!(
            config(&json!({ "transcode_cache_bytes": "2GB" }))
                .transcode_cache_bytes
                .bytes(),
            2_000_000_000
        );
        assert_eq!(
            config(&json!({ "transcode_cache_bytes": 1024 }))
                .transcode_cache_bytes
                .bytes(),
            1024
        );
        assert!(MusicConfig::parse(&json!({ "transcode_cache_bytes": "2GBh" })).is_err());
    }

    #[test]
    fn a_size_may_be_written_as_a_bare_byte_count() {
        let digits = config(&json!({ "transcode_cache_bytes": "2147483648" }));
        let integer = config(&json!({ "transcode_cache_bytes": 2_147_483_648_u64 }));

        assert_eq!(digits, integer);
        assert_eq!(digits.transcode_cache_bytes.bytes(), 2 << 30);
        assert!(MusicConfig::parse(&json!({ "transcode_cache_bytes": -1 })).is_err());
    }

    #[test]
    fn a_zero_timeout_is_refused() {
        let error = config(&json!({ "transcode_timeout": "0s" }))
            .validate()
            .unwrap_err();

        assert!(error.0.contains("transcode_timeout"), "{}", error.0);
    }

    #[test]
    fn an_empty_ffmpeg_path_is_refused() {
        let error = config(&json!({ "ffmpeg_path": "" }))
            .validate()
            .unwrap_err();

        assert!(error.0.contains("ffmpeg_path"), "{}", error.0);
    }

    #[test]
    fn a_zero_process_budget_is_refused() {
        let error = config(&json!({ "per_account_transcodes": 0 }))
            .validate()
            .unwrap_err();

        assert!(error.0.contains("per_account_transcodes"), "{}", error.0);
    }

    #[test]
    fn an_empty_separator_is_refused() {
        let error = config(&json!({ "artist_separators": [";", " "] }))
            .validate()
            .unwrap_err();

        assert!(error.0.contains("artist_separators"), "{}", error.0);
    }
}
