//! The REST request fingerprint (design §8): equal for retries of one request only.

use std::borrow::Cow;

use http::header::{CONTENT_TYPE, IF_MATCH};
use http::request::Parts;
use sha2::{Digest, Sha256};

/// SHA-256 over length-prefixed fields (u32 big-endian length, then the bytes):
/// method, percent-decoded path, raw query, lowercased `Content-Type`, `If-Match`
/// (empty when absent) and the body. Every other header, `User-Agent` and
/// `Accept-Encoding` among them, is left out, so a retry from a new connection or
/// client version still matches.
#[must_use]
pub fn rest_fingerprint(parts: &Parts, body: &[u8]) -> [u8; 32] {
    // Borrows the path unless it has escapes.
    let path: Cow<'_, [u8]> = percent_encoding::percent_decode_str(parts.uri.path()).into();
    let query = parts.uri.query().unwrap_or_default();
    // Every value of a repeated header, joined as one field line would carry them.
    let header = |name| {
        let mut joined = Vec::new();
        for (i, value) in parts.headers.get_all(name).iter().enumerate() {
            if i > 0 {
                joined.extend_from_slice(b", ");
            }
            joined.extend_from_slice(value.as_bytes());
        }
        joined
    };
    let mut content_type = header(CONTENT_TYPE);
    content_type.make_ascii_lowercase();
    let if_match = header(IF_MATCH);

    let mut hash = Sha256::new();
    for field in [
        parts.method.as_str().as_bytes(),
        &path,
        query.as_bytes(),
        &content_type,
        &if_match,
        body,
    ] {
        // A body over 4 GiB never reaches here: the body limit is far lower.
        let len = u32::try_from(field.len()).unwrap_or(u32::MAX);
        hash.update(len.to_be_bytes());
        hash.update(field);
    }
    hash.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(uri: &str, headers: &[(&str, &str)]) -> Parts {
        let mut request = http::Request::post(uri);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.body(()).unwrap().into_parts().0
    }

    #[test]
    fn fingerprint_ignores_user_agent() {
        let original = parts(
            "/api/files/v1/folders",
            &[
                ("content-type", "application/json"),
                ("user-agent", "app/1.0"),
            ],
        );
        let retry = parts(
            "/api/files/v1/folders",
            &[
                ("content-type", "Application/JSON"),
                ("user-agent", "app/1.1"),
                ("accept-encoding", "gzip"),
            ],
        );

        assert_eq!(
            rest_fingerprint(&original, b"{}"),
            rest_fingerprint(&retry, b"{}")
        );
    }

    #[test]
    fn fingerprint_changes_with_one_body_byte() {
        let request = parts("/api/files/v1/folders", &[]);

        assert_ne!(
            rest_fingerprint(&request, br#"{"name":"a"}"#),
            rest_fingerprint(&request, br#"{"name":"b"}"#)
        );
    }

    #[test]
    fn fingerprint_fields_are_length_prefixed() {
        // Without length prefixes both would hash "…/xab": a query byte moved into
        // the content type must not produce the same fingerprint.
        let a = parts("/api/x?ab", &[]);
        let b = parts("/api/x?a", &[("content-type", "b")]);

        assert_ne!(rest_fingerprint(&a, b""), rest_fingerprint(&b, b""));
    }

    #[test]
    fn fingerprint_decodes_the_path_and_reads_if_match() {
        assert_eq!(
            rest_fingerprint(&parts("/api/x/%61", &[]), b""),
            rest_fingerprint(&parts("/api/x/a", &[]), b"")
        );

        let matched = parts("/api/x", &[("if-match", "\"v1\"")]);
        let both = parts("/api/x", &[("if-match", "\"v1\""), ("if-match", "\"v2\"")]);
        assert_ne!(
            rest_fingerprint(&matched, b""),
            rest_fingerprint(&both, b"")
        );
        assert_ne!(
            rest_fingerprint(&matched, b""),
            rest_fingerprint(&parts("/api/x", &[]), b"")
        );
    }
}
