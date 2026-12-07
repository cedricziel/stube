//! The `[scratch]` section (music design D16): where per-module scratch directories
//! live and how many bytes each module may store.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{self, Deserializer};

/// `[scratch]`. Unknown keys fail startup through the server's section registry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct ScratchConfig {
    /// The root of every module's directory; defaults to `<server.data_dir>/scratch`.
    pub(crate) dir: Option<PathBuf>,
    /// The quota of a module without its own.
    pub(crate) default_quota: Size,
    /// Per-module quotas, by module id.
    pub(crate) quotas: BTreeMap<String, Size>,
}

impl Default for ScratchConfig {
    fn default() -> Self {
        Self {
            dir: None,
            default_quota: Size(2 << 30),
            quotas: BTreeMap::new(),
        }
    }
}

impl ScratchConfig {
    /// The section path.
    pub(crate) const SECTION: &'static str = "scratch";

    /// The root directory: `scratch.dir` (a relative one resolved against `data_dir`),
    /// by default `<data_dir>/scratch`.
    pub(crate) fn dir(&self, data_dir: &Path) -> PathBuf {
        data_dir.join(self.dir.as_deref().unwrap_or(Path::new("scratch")))
    }

    /// `module`'s quota: its own entry, or `default_quota`.
    pub(crate) fn quota(&self, module: &str) -> u64 {
        self.quotas
            .get(module)
            .map_or(self.default_quota.0, |size| size.0)
    }

    /// Checks what types alone cannot: every `quotas` key names a module that declares
    /// `scratch`, and `scratch.dir` is not a symlink.
    ///
    /// # Errors
    ///
    /// [`ScratchConfigError`] naming the key.
    pub(crate) fn validate(
        &self,
        scratch_modules: &[&'static str],
        data_dir: &Path,
    ) -> Result<(), ScratchConfigError> {
        for module in self.quotas.keys() {
            if !scratch_modules.contains(&module.as_str()) {
                return Err(ScratchConfigError {
                    key: format!("{}.quotas.{module}", Self::SECTION),
                    reason: format!(
                        "`{module}` is not a module that declares the `scratch` capability"
                    ),
                });
            }
        }
        let dir = self.dir(data_dir);
        match std::fs::symlink_metadata(&dir) {
            Ok(metadata) if metadata.file_type().is_symlink() => Err(ScratchConfigError {
                key: format!("{}.dir", Self::SECTION),
                reason: format!("{} is a symlink", dir.display()),
            }),
            Ok(metadata) if !metadata.is_dir() => Err(ScratchConfigError {
                key: format!("{}.dir", Self::SECTION),
                reason: format!("{} is not a directory", dir.display()),
            }),
            _ => Ok(()),
        }
    }
}

/// A `[scratch]` key the server refuses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{key}`: {reason}")]
pub(crate) struct ScratchConfigError {
    /// The dotted key.
    pub(crate) key: String,
    /// What is wrong.
    pub(crate) reason: String,
}

/// A byte count, written as an integer or `<number><unit>` with `B`, `KiB`, `MiB`, `GiB`,
/// `TiB` or the decimal `KB`, `MB`, `GB`, `TB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Size(pub(crate) u64);

impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = Size;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a size such as 2GiB")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Size, E> {
                parse_size(text).map(Size).ok_or_else(|| {
                    de::Error::invalid_value(de::Unexpected::Str(text), &"a size such as 2GiB")
                })
            }

            fn visit_u64<E: de::Error>(self, bytes: u64) -> Result<Size, E> {
                Ok(Size(bytes))
            }

            fn visit_i64<E: de::Error>(self, bytes: i64) -> Result<Size, E> {
                u64::try_from(bytes).map(Size).map_err(|_| {
                    de::Error::invalid_value(de::Unexpected::Signed(bytes), &"a non-negative size")
                })
            }
        }
        deserializer.deserialize_any(Visitor)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_module_in_quotas_fails_startup() {
        let config = ScratchConfig {
            quotas: BTreeMap::from([("nosuch".to_owned(), Size(1 << 30))]),
            ..ScratchConfig::default()
        };
        let data_dir = tempfile::tempdir().unwrap();

        let error = config.validate(&["music"], data_dir.path()).unwrap_err();

        assert_eq!(error.key, "scratch.quotas.nosuch");
        assert!(error.to_string().contains("nosuch"), "{error}");
        assert_eq!(
            ScratchConfig {
                quotas: BTreeMap::from([("music".to_owned(), Size(8 << 30))]),
                ..ScratchConfig::default()
            }
            .validate(&["music"], data_dir.path()),
            Ok(())
        );
    }

    #[test]
    fn symlinked_dir_fails_startup() {
        let data_dir = tempfile::tempdir().unwrap();
        let target = data_dir.path().join("elsewhere");
        std::fs::create_dir(&target).unwrap();
        let link = data_dir.path().join("scratch");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let config = ScratchConfig {
            dir: Some(link),
            ..ScratchConfig::default()
        };

        let error = config.validate(&[], data_dir.path()).unwrap_err();

        assert_eq!(error.key, "scratch.dir");
        assert!(error.to_string().contains("symlink"), "{error}");
    }

    #[test]
    fn sizes_parse_from_numbers_and_units() {
        assert_eq!(parse_size("8GiB"), Some(8 << 30));
        assert_eq!(parse_size("512"), Some(512));
        assert_eq!(parse_size("2GB"), Some(2_000_000_000));
        assert_eq!(parse_size("2Gb"), None);
        assert_eq!(
            ScratchConfig::default().quota("music"),
            ScratchConfig::default().default_quota.0
        );
    }
}
