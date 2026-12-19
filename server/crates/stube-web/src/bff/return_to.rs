//! `validate_return_to` (design D16): the one check every BFF redirect uses.
//!
//! The redirect `Location` is the validated string itself, never decoded or
//! rebuilt, so what the browser resolves is what was checked.

/// The longest accepted return target, in bytes.
const MAX_LEN: usize = 2048;

/// Where a refused return target sends the browser.
pub(crate) const DEFAULT: &str = "/";

/// The static page the General app watches for once a handoff is redeemed.
pub(crate) const HANDOFF_DONE: &str = "/bff/handoff/done";

/// [`validate_return_to`], which a handoff also lets name [`HANDOFF_DONE`],
/// exactly and nothing else outside the shell.
pub(crate) fn validate_handoff_return_to(candidate: &str) -> &str {
    if candidate == HANDOFF_DONE {
        candidate
    } else {
        validate_return_to(candidate)
    }
}

/// `candidate` if it is a same-origin path into the shell, else `/`.
pub(crate) fn validate_return_to(candidate: &str) -> &str {
    if is_valid(candidate) {
        candidate
    } else {
        DEFAULT
    }
}

fn is_valid(candidate: &str) -> bool {
    // Printable ASCII only: no control characters, spaces or non-ASCII.
    if candidate.len() > MAX_LEN
        || !candidate.bytes().all(|b| b.is_ascii_graphic())
        || candidate.contains('\\')
    {
        return false;
    }
    let path = candidate.split(['?', '#']).next().unwrap_or_default();
    if !path.starts_with('/') || path.contains("//") {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    if ["%2e", "%2f", "%5c"].iter().any(|e| lower.contains(e)) {
        return false;
    }
    if path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return false;
    }
    // A second guard: resolving dot-segments must change nothing.
    if remove_dot_segments(path) != path {
        return false;
    }
    path == "/" || path == "/app" || path.starts_with("/app/")
}

/// RFC 3986 §5.2.4.
fn remove_dot_segments(path: &str) -> String {
    let mut input = path.to_owned();
    let mut output = String::with_capacity(path.len());
    while !input.is_empty() {
        if let Some(rest) = input.strip_prefix("../") {
            input = rest.to_owned();
        } else if let Some(rest) = input.strip_prefix("./") {
            input = rest.to_owned();
        } else if input.starts_with("/./") {
            input.replace_range(..3, "/");
        } else if input == "/." {
            "/".clone_into(&mut input);
        } else if input.starts_with("/../") || input == "/.." {
            let len = if input == "/.." { 3 } else { 4 };
            input.replace_range(..len, "/");
            let cut = output.rfind('/').unwrap_or(0);
            output.truncate(cut);
        } else if input == "." || input == ".." {
            input.clear();
        } else {
            let start = usize::from(input.starts_with('/'));
            let end = input[start..].find('/').map_or(input.len(), |i| i + start);
            output.push_str(&input[..end]);
            input.replace_range(..end, "");
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_to_rejects_protocol_relative_and_backslash() {
        for bad in [
            "//evil.example/app",
            "/\\evil.example",
            "\\\\evil.example",
            "/app//evil",
            "https://evil.example/app",
            "app/files",
            "",
        ] {
            assert_eq!(validate_return_to(bad), "/", "{bad:?}");
        }
    }

    #[test]
    fn return_to_rejects_dot_segments() {
        for bad in [
            "/app/../bff/logout",
            "/app/./files",
            "/app/..",
            "/app/.",
            "/..",
        ] {
            assert_eq!(validate_return_to(bad), "/", "{bad:?}");
        }
    }

    #[test]
    fn return_to_rejects_encoded_dot_segments_and_separators() {
        for bad in [
            "/app/%2e%2e/bff/logout",
            "/app/%2E%2E/x",
            "/app/%2fevil",
            "/app%2F..%2Fbff",
            "/app/%5cevil",
            "/app/%5C",
        ] {
            assert_eq!(validate_return_to(bad), "/", "{bad:?}");
        }
    }

    #[test]
    fn return_to_rejects_control_characters() {
        for bad in [
            "/app/files\r\nSet-Cookie: x=1",
            "/app/\tfiles",
            "/app/files\u{0}",
            "/app/files with space",
            "/app/f\u{e9}",
            "/app/\u{7f}",
        ] {
            assert_eq!(validate_return_to(bad), "/", "{bad:?}");
        }
        assert_eq!(
            validate_return_to(&format!("/app/{}", "a".repeat(2048))),
            "/"
        );
    }

    #[test]
    fn return_to_keeps_valid_deep_link_with_query() {
        for good in [
            "/",
            "/app",
            "/app/",
            "/app/files/folder/stube:files:folder:01J?sort=name&dir=asc",
            "/app/files#section",
            "/app/music?q=a%20b",
            // A query may hold what the path may not.
            "/app/files?next=//x/../%2e",
        ] {
            assert_eq!(validate_return_to(good), good, "{good:?}");
        }
        // Outside the shell.
        for other in [
            "/bff/logout",
            "/apps",
            "/application",
            "/login",
            "/oauth/authorize",
        ] {
            assert_eq!(validate_return_to(other), "/", "{other:?}");
        }
    }

    #[test]
    fn only_a_handoff_may_return_to_its_done_page() {
        assert_eq!(validate_return_to(HANDOFF_DONE), "/");
        assert_eq!(validate_handoff_return_to(HANDOFF_DONE), HANDOFF_DONE);
        for other in [
            "/bff/handoff/done/",
            "/bff/handoff/done?x=1",
            "/bff/handoff/done/../logout",
            "/bff/handoff",
            "//bff/handoff/done",
        ] {
            assert_eq!(validate_handoff_return_to(other), "/", "{other:?}");
        }
        assert_eq!(validate_handoff_return_to("/app/files"), "/app/files");
    }

    #[test]
    fn remove_dot_segments_follows_rfc_3986() {
        assert_eq!(remove_dot_segments("/a/b/c/./../../g"), "/a/g");
        assert_eq!(remove_dot_segments("mid/content=5/../6"), "mid/6");
        assert_eq!(remove_dot_segments("/app/files"), "/app/files");
    }
}
