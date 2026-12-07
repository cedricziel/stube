//! The worker's bearer token (photo-intelligence design D3 and the `ml-worker` spec):
//! read once from a file only its owner may read, compared in constant time.

use std::path::{Path, PathBuf};

use axum::extract::Request;
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use subtle::ConstantTimeEq as _;

/// The fewest bytes a token file may hold.
pub const MIN_TOKEN_BYTES: usize = 32;

/// The worker's token.
#[derive(Clone)]
pub struct Token(Vec<u8>);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Token").finish_non_exhaustive()
    }
}

impl Token {
    /// The token in `path`, refusing a short or group/other-readable file.
    ///
    /// # Errors
    ///
    /// [`TokenError::Read`] when the file cannot be read, [`TokenError::Permissions`]
    /// when group or others may read it, and [`TokenError::Short`] below
    /// [`MIN_TOKEN_BYTES`].
    pub fn read(path: &Path) -> Result<Self, TokenError> {
        use std::os::unix::fs::PermissionsExt as _;

        let metadata =
            std::fs::metadata(path).map_err(|error| TokenError::Read(path.to_path_buf(), error))?;
        let mode = metadata.permissions().mode();
        if mode & 0o077 != 0 {
            return Err(TokenError::Permissions(path.to_path_buf(), mode & 0o777));
        }
        let bytes =
            std::fs::read(path).map_err(|error| TokenError::Read(path.to_path_buf(), error))?;
        // One trailing newline (and an optional carriage return) is stripped.
        let mut token = bytes.as_slice();
        if let Some(stripped) = token.strip_suffix(b"\n") {
            token = stripped.strip_suffix(b"\r").unwrap_or(stripped);
        }
        if token.len() < MIN_TOKEN_BYTES {
            return Err(TokenError::Short(path.to_path_buf(), token.len()));
        }
        Ok(Self(token.to_vec()))
    }

    /// A token of `bytes`, for tests and the embedded harness.
    #[doc(hidden)]
    #[must_use]
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self(bytes.into())
    }

    /// Whether `presented` is the token, in constant time.
    #[must_use]
    pub fn matches(&self, presented: &[u8]) -> bool {
        self.0.len() == presented.len() && bool::from(self.0.ct_eq(presented))
    }
}

/// The middleware that requires the token on the `/v1` routes.
pub async fn require_bearer(
    axum::extract::State(app): axum::extract::State<std::sync::Arc<crate::http::App>>,
    request: Request,
    next: Next,
) -> Response {
    let presented = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    match presented {
        Some(presented) if app.token.matches(presented.as_bytes()) => next.run(request).await,
        _ => {
            let mut response = (
                StatusCode::UNAUTHORIZED,
                axum::Json(stube_ml_proto::wire::Problem {
                    type_uri: stube_ml_proto::wire::WorkerProblem::Unauthenticated.type_uri(),
                    title: "Unauthenticated".to_owned(),
                    status: 401,
                    detail: None,
                    models: None,
                    max_batch: None,
                }),
            )
                .into_response();
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            response
        }
    }
}

/// Why a token file cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// The file could not be read.
    #[error("could not read the token file {path}: {error}", path = .0.display(), error = .1)]
    Read(PathBuf, #[source] std::io::Error),
    /// Group or others can read it.
    #[error("the token file {} is mode {:o}; only the owner may read it (0600 or 0400)", .0.display(), .1)]
    Permissions(PathBuf, u32),
    /// It holds fewer than [`MIN_TOKEN_BYTES`] bytes.
    #[error("the token file {} holds {} bytes; at least {MIN_TOKEN_BYTES} are required", .0.display(), .1)]
    Short(PathBuf, usize),
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    fn write(dir: &Path, bytes: &[u8], mode: u32) -> PathBuf {
        let path = dir.join("token");
        std::fs::write(&path, bytes).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    #[test]
    fn short_token_file_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), b"only-sixteen-by", 0o600);

        let error = Token::read(&path).unwrap_err();

        assert!(matches!(error, TokenError::Short(_, 15)), "{error}");
    }

    #[test]
    fn group_readable_token_file_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), &[b'x'; 32], 0o644);

        let error = Token::read(&path).unwrap_err();

        assert!(
            matches!(error, TokenError::Permissions(_, 0o644)),
            "{error}"
        );
    }

    #[test]
    fn one_trailing_newline_is_stripped() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), b"a-token-long-enough-for-the-worker\n", 0o600);

        let token = Token::read(&path).unwrap();

        assert!(token.matches(b"a-token-long-enough-for-the-worker"));
    }
}
