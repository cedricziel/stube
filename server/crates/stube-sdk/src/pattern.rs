//! [`TypePattern`]: which event types a subscriber receives.

use std::fmt;
use std::str::FromStr;

/// An event type pattern: dot-separated segments where `*` matches exactly one segment
/// and a trailing `**` matches one or more. Literal segments match `[a-z][a-z0-9_-]*`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TypePattern {
    raw: String,
    segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Segment {
    Literal(String),
    One,
    Rest,
}

/// A pattern that does not parse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid type pattern `{pattern}`: {reason}")]
pub struct InvalidPattern {
    /// The pattern.
    pub pattern: String,
    /// What is wrong.
    pub reason: &'static str,
}

impl TypePattern {
    /// Parses `pattern`.
    ///
    /// # Errors
    ///
    /// [`InvalidPattern`] for an empty segment, a segment outside `[a-z][a-z0-9_-]*`, or a
    /// `**` that is not the last segment.
    pub fn parse(pattern: &str) -> Result<Self, InvalidPattern> {
        let invalid = |reason| InvalidPattern {
            pattern: pattern.to_owned(),
            reason,
        };
        let parts: Vec<&str> = pattern.split('.').collect();
        let last = parts.len() - 1;
        let segments = parts
            .iter()
            .enumerate()
            .map(|(i, part)| match *part {
                "*" => Ok(Segment::One),
                "**" if i == last => Ok(Segment::Rest),
                "**" => Err(invalid("`**` is allowed only as the last segment")),
                literal if is_segment(literal) => Ok(Segment::Literal(literal.to_owned())),
                _ => Err(invalid(
                    "segments must be `*`, `**` or match `[a-z][a-z0-9_-]*`",
                )),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            raw: pattern.to_owned(),
            segments,
        })
    }

    /// Whether `event_type` matches.
    #[must_use]
    pub fn matches(&self, event_type: &str) -> bool {
        let mut parts = event_type.split('.');
        for segment in &self.segments {
            match segment {
                Segment::Rest => return parts.next().is_some(),
                Segment::One => {
                    if parts.next().is_none() {
                        return false;
                    }
                }
                Segment::Literal(literal) => {
                    if parts.next() != Some(literal.as_str()) {
                        return false;
                    }
                }
            }
        }
        parts.next().is_none()
    }

    /// The pattern as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }
}

impl FromStr for TypePattern {
    type Err = InvalidPattern;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for TypePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

/// Whether `segment` is a literal event type segment, `[a-z][a-z0-9_-]*`.
pub(crate) fn is_segment(segment: &str) -> bool {
    segment
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_lowercase)
        && segment
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pattern: &str) -> TypePattern {
        TypePattern::parse(pattern).unwrap()
    }

    #[test]
    fn star_matches_exactly_one_segment() {
        let created = p("dev.stube.files.*.created");
        assert!(created.matches("dev.stube.files.file.created"));
        assert!(!created.matches("dev.stube.files.file.deleted"));
        assert!(!created.matches("dev.stube.files.created"));
        assert!(!created.matches("dev.stube.files.a.b.created"));

        let exact = p("dev.stube.files.file.created");
        assert!(exact.matches("dev.stube.files.file.created"));
        assert!(!exact.matches("dev.stube.files.file.created.extra"));
    }

    #[test]
    fn double_star_only_valid_as_last_segment() {
        let all = p("dev.stube.files.**");
        assert!(all.matches("dev.stube.files.file.created"));
        assert!(all.matches("dev.stube.files.x"));
        assert!(!all.matches("dev.stube.files"));
        assert!(!all.matches("dev.stube.photos.asset.created"));

        for bad in ["dev.**.created", "**.created", "dev.stube.**.**"] {
            let error = TypePattern::parse(bad).unwrap_err();
            assert_eq!(
                error.reason, "`**` is allowed only as the last segment",
                "{bad}"
            );
        }
    }

    #[test]
    fn pattern_rejects_uppercase() {
        for bad in [
            "dev.stube.Files.*",
            "dev.stube.files.FILE.created",
            "",
            "dev..x",
            "dev.stube.*x",
            "dev.stube.1file",
        ] {
            assert!(TypePattern::parse(bad).is_err(), "{bad:?}");
        }
    }
}
