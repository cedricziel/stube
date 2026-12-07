//! Node names and their comparison keys (files design D4).

use stube_sdk::{FieldError, Problem};
use unicode_normalization::UnicodeNormalization;

/// The longest name in bytes of UTF-8.
pub const MAX_NAME_BYTES: usize = 255;

/// A validated node name, stored in NFC, with its sibling comparison key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    name: String,
    key: String,
}

impl Name {
    /// Normalizes `input` to NFC and validates it: 1–255 bytes, no `/`, `\`, NUL or control
    /// characters, not `.` or `..`, no leading or trailing whitespace.
    ///
    /// # Errors
    ///
    /// `400 validation` with a field error at `pointer`.
    pub fn parse(input: &str, pointer: &str) -> Result<Self, Problem> {
        let name: String = input.nfc().collect();
        let invalid = |detail: &str| Problem::validation([FieldError::new(pointer, detail)]);
        if name.is_empty() || name.len() > MAX_NAME_BYTES {
            return Err(invalid("must be 1 to 255 bytes long"));
        }
        if name == "." || name == ".." {
            return Err(invalid("must not be `.` or `..`"));
        }
        if name
            .chars()
            .any(|c| matches!(c, '/' | '\\') || c.is_control())
        {
            return Err(invalid(
                "must not contain `/`, `\\`, NUL or control characters",
            ));
        }
        if name.starts_with(char::is_whitespace) || name.ends_with(char::is_whitespace) {
            return Err(invalid("must not start or end with whitespace"));
        }
        let key = name_key(&name);
        Ok(Self { name, key })
    }

    /// The name in NFC.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.name
    }

    /// The comparison key: managed siblings are unique by it.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// NFC of the default case folding of NFC(`name`): equal for names that differ only in
/// case or normalization.
#[must_use]
pub fn name_key(name: &str) -> String {
    let nfc: String = name.nfc().collect();
    caseless::default_case_fold_str(&nfc).nfc().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejected(input: &str) -> bool {
        Name::parse(input, "/name").is_err()
    }

    #[test]
    fn name_rejects_slash_nul_control_dot_dotdot_and_edge_whitespace() {
        for input in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "a\0b",
            "a\nb",
            "a\u{7f}b",
            "a\u{85}b",
            " a",
            "a ",
            "\ta",
            "a\u{3000}",
        ] {
            assert!(rejected(input), "{input:?}");
        }
        assert!(rejected(&"a".repeat(256)));
        // 255 bytes of three-byte characters plus one more.
        assert!(rejected(&"€".repeat(86)));

        for input in ["a", "...", ".hidden", "a b", "Ünïcödé.txt", "IMG_1 (1).jpg"] {
            assert_eq!(Name::parse(input, "/name").unwrap().as_str(), input);
        }
        assert!(!rejected(&"a".repeat(255)));

        let problem = Name::parse("a/b", "/name").unwrap_err();
        assert_eq!(problem.type_uri(), "urn:stube:problem:validation");
    }

    #[test]
    fn nfd_input_is_stored_nfc() {
        let nfd = "Cafe\u{301}";
        let name = Name::parse(nfd, "/name").unwrap();
        assert_eq!(name.as_str(), "Caf\u{e9}");
        assert_eq!(name.key(), Name::parse("Caf\u{e9}", "/name").unwrap().key());
    }

    #[test]
    fn name_key_folds_case_and_normalization() {
        assert_eq!(name_key("Report.PDF"), name_key("report.pdf"));
        assert_eq!(name_key("Stra\u{df}e"), name_key("STRASSE"));
        assert_eq!(name_key("CAFE\u{301}"), name_key("caf\u{e9}"));
        assert_ne!(name_key("a"), name_key("b"));
    }
}
