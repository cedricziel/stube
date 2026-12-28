//! The shell build: `index.html` and the share page's `share.html`, with their one import
//! map, and the files under `assets/`.

use std::collections::BTreeMap;

use base64::Engine as _;
use sha2::{Digest as _, Sha256};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/shell.rs"));
}

/// The document served while the shell is not built (a Rust-only build).
const UNBUILT: &str = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Stube</title></head>\n<body><p>The Stube web desktop is not part of this build. Build it with <code>make web</code> and rebuild the server.</p></body></html>\n";

const IMPORT_MAP_OPEN: &str = r#"<script type="importmap">"#;

/// A shell build, checked when the server starts.
#[derive(Debug)]
pub struct Shell {
    index: &'static [u8],
    share: &'static [u8],
    import_map: Option<&'static str>,
    files: BTreeMap<&'static str, &'static [u8]>,
}

impl Shell {
    /// The shell compiled into this binary, or a placeholder document when it was not
    /// built.
    ///
    /// # Errors
    ///
    /// A build without `index.html` or with other than exactly one import map, or without
    /// a `share.html` carrying the same one.
    pub fn embedded() -> Result<Self, ShellError> {
        match embedded::FILES {
            Some(files) => Self::from_files(files),
            None => Ok(Self {
                index: UNBUILT.as_bytes(),
                share: UNBUILT.as_bytes(),
                import_map: None,
                files: BTreeMap::new(),
            }),
        }
    }

    /// A shell from its build files, paths relative to the build directory.
    ///
    /// # Errors
    ///
    /// As [`Shell::embedded`].
    pub fn from_files(files: &'static [(&'static str, &'static [u8])]) -> Result<Self, ShellError> {
        let files: BTreeMap<_, _> = files.iter().copied().collect();
        let index = *files.get("index.html").ok_or(ShellError::NoIndex)?;
        let document = std::str::from_utf8(index).map_err(|_| ShellError::NotUtf8)?;
        let import_map = import_map(document)?;
        let share = files
            .get("share.html")
            .copied()
            .filter(|page| {
                std::str::from_utf8(page).is_ok_and(|page| self::import_map(page) == Ok(import_map))
            })
            .ok_or(ShellError::SharePage)?;
        Ok(Self {
            index,
            share,
            import_map: Some(import_map),
            files,
        })
    }

    /// Whether this is a real shell build rather than the placeholder.
    #[must_use]
    pub fn built(&self) -> bool {
        self.import_map.is_some()
    }

    /// The import map exactly as `index.html` carries it; `None` for the placeholder.
    #[must_use]
    pub fn import_map(&self) -> Option<&'static str> {
        self.import_map
    }

    /// The CSP source for the import map, `'sha256-…'`.
    pub(crate) fn import_map_source(&self) -> Option<String> {
        self.import_map.map(|map| {
            let digest = Sha256::digest(map.as_bytes());
            format!(
                "'sha256-{}'",
                base64::engine::general_purpose::STANDARD.encode(digest)
            )
        })
    }

    pub(crate) fn index(&self) -> &'static [u8] {
        self.index
    }

    pub(crate) fn share(&self) -> &'static [u8] {
        self.share
    }

    /// A file of the build by its path, such as `assets/index-3f9a2b1c.js`.
    pub(crate) fn file(&self, path: &str) -> Option<&'static [u8]> {
        self.files.get(path).copied()
    }
}

/// The text of the one `<script type="importmap">` in `document`.
fn import_map(document: &str) -> Result<&str, ShellError> {
    let mut parts = document.split(IMPORT_MAP_OPEN);
    parts.next();
    let (Some(rest), None) = (parts.next(), parts.next()) else {
        return Err(ShellError::ImportMaps(
            document.matches(IMPORT_MAP_OPEN).count(),
        ));
    };
    let (map, _) = rest
        .split_once("</script>")
        .ok_or(ShellError::ImportMaps(0))?;
    // A browser turns CR and CRLF into LF before hashing; the CSP hash would not match.
    if map.contains('\r') {
        return Err(ShellError::CarriageReturn);
    }
    // The UI manifest repeats it as JSON (design D6).
    if serde_json::from_str::<&serde_json::value::RawValue>(map).is_err() {
        return Err(ShellError::ImportMapNotJson);
    }
    Ok(map)
}

/// A shell build the server refuses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ShellError {
    /// The build has no `index.html`.
    #[error("the shell build has no index.html")]
    NoIndex,
    /// `index.html` is not UTF-8.
    #[error("the shell's index.html is not UTF-8")]
    NotUtf8,
    /// The import map contains a carriage return, so its CSP hash would not match the
    /// browser's.
    #[error("the shell's import map contains a carriage return; build with LF line endings")]
    CarriageReturn,
    /// `index.html` must carry exactly one complete import map.
    #[error("the shell's index.html must contain exactly one complete import map, found {0}")]
    ImportMaps(usize),
    /// The import map is not a JSON value.
    #[error("the shell's import map is not JSON")]
    ImportMapNotJson,
    /// The share page is missing, or the one CSP hash would not cover its import map.
    #[error("the shell build needs a share.html with the same import map as index.html")]
    SharePage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_import_map_is_required() {
        let one = r#"<head><script type="importmap">{"imports":{}}</script></head>"#;
        assert_eq!(import_map(one), Ok(r#"{"imports":{}}"#));
        assert_eq!(import_map("<head></head>"), Err(ShellError::ImportMaps(0)));
        let two = format!("{one}{one}");
        assert_eq!(import_map(&two), Err(ShellError::ImportMaps(2)));
        assert_eq!(
            import_map(r#"<script type="importmap">{}"#),
            Err(ShellError::ImportMaps(0))
        );
        assert_eq!(
            import_map("<script type=\"importmap\">{\r\n}</script>"),
            Err(ShellError::CarriageReturn)
        );
        assert_eq!(
            import_map(r#"<script type="importmap">{"imports":</script>"#),
            Err(ShellError::ImportMapNotJson)
        );
    }

    #[test]
    fn embedded_shell_is_accepted() {
        // The real build when `web/shell/dist` existed at compile time, else the placeholder.
        let shell = Shell::embedded().unwrap();
        assert_eq!(shell.built(), embedded::FILES.is_some());
        assert_eq!(shell.import_map_source().is_some(), shell.built());
    }

    #[test]
    fn import_map_source_is_sha256_of_its_text() {
        static FILES: &[(&str, &[u8])] = &[
            ("index.html", b"<script type=\"importmap\">{}</script>"),
            ("share.html", b"<script type=\"importmap\">{}</script>"),
        ];
        let shell = Shell::from_files(FILES).unwrap();
        // printf '{}' | openssl dgst -sha256 -binary | base64
        assert_eq!(
            shell.import_map_source().as_deref(),
            Some("'sha256-RBNvo1WzZ4oRRq0W9+hknpT7T8If536DEMBg9hyq/4o='")
        );
    }
}
