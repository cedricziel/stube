//! Redirect URI rules (RFC 8252, the `oidc-provider` spec): registered
//! redirects are `https` URLs, private-use scheme URIs in reverse-domain
//! form, or `http` loopback URIs on `127.0.0.1` or `[::1]`, never with a
//! fragment. At authorization a redirect must equal a registered one
//! exactly, except that a loopback redirect's port may differ (RFC 8252
//! §7.3).

use webauthn_rs::prelude::Url;

/// Why a redirect URI cannot be registered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidRedirect {
    /// Not an absolute URI.
    #[error("the redirect URI is not an absolute URI")]
    NotAbsolute,
    /// It has a fragment.
    #[error("a redirect URI cannot have a fragment")]
    Fragment,
    /// `http` on a host other than `127.0.0.1` or `[::1]` (including
    /// `localhost`, which can resolve elsewhere).
    #[error("http redirect URIs must use 127.0.0.1 or [::1]")]
    PlainHttp,
    /// Userinfo in the URI.
    #[error("a redirect URI cannot contain user information")]
    UserInfo,
    /// A scheme that is neither `https`, loopback `http` nor a
    /// reverse-domain private-use scheme.
    #[error("private-use schemes must be reverse domain names, such as com.example.app")]
    Scheme,
}

/// Checks that `uri` may be registered as a redirect URI.
///
/// # Errors
///
/// [`InvalidRedirect`] naming the rule it breaks.
pub fn validate(uri: &str) -> Result<(), InvalidRedirect> {
    let url = Url::parse(uri).map_err(|_| InvalidRedirect::NotAbsolute)?;
    if url.fragment().is_some() || uri.contains('#') {
        return Err(InvalidRedirect::Fragment);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(InvalidRedirect::UserInfo);
    }
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_loopback(uri) => Ok(()),
        "http" => Err(InvalidRedirect::PlainHttp),
        scheme if is_reverse_domain(scheme) => Ok(()),
        _ => Err(InvalidRedirect::Scheme),
    }
}

/// A private-use scheme in reverse-domain form (RFC 8252 §7.1): at least
/// two dot-separated labels of letters, digits and `-`.
fn is_reverse_domain(scheme: &str) -> bool {
    let labels: Vec<&str> = scheme.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// Whether `uri` is an `http` loopback URI on `127.0.0.1` or `[::1]`.
#[must_use]
pub fn is_loopback(uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|url| {
        url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
    })
}

/// Whether the redirect `requested` at authorization matches the
/// `registered` one: equal strings, or two loopback URIs that differ only
/// in the port. Both loopback URIs must be in canonical form, so parsing
/// cannot make two different strings equal (`/a/../cb` and `/cb`).
#[must_use]
pub fn matches(registered: &str, requested: &str) -> bool {
    registered == requested
        || (is_loopback(registered)
            && is_loopback(requested)
            && without_port(registered).is_some_and(|r| without_port(requested) == Some(r)))
}

/// A canonical URI with its port removed; `None` when `uri` is not in the
/// form the parser would print.
fn without_port(uri: &str) -> Option<String> {
    let mut url = Url::parse(uri).ok()?;
    if url.as_str() != uri {
        return None;
    }
    url.set_port(None).ok()?;
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_slash_does_not_match() {
        assert!(matches("https://app.example/cb", "https://app.example/cb"));
        for requested in [
            "https://app.example/cb/",
            "https://app.example/cb?x=1",
            "https://APP.example/cb",
            "https://app.example:443/cb",
            "https://app.example/CB",
            "http://app.example/cb",
        ] {
            assert!(!matches("https://app.example/cb", requested), "{requested}");
        }
    }

    #[test]
    fn loopback_port_may_differ() {
        assert!(matches("http://127.0.0.1/cb", "http://127.0.0.1:51234/cb"));
        assert!(matches(
            "http://127.0.0.1:8000/cb",
            "http://127.0.0.1:51234/cb"
        ));
        assert!(matches("http://[::1]/cb", "http://[::1]:4000/cb"));
        for requested in [
            "http://127.0.0.1:51234/other",
            "http://127.0.0.1:51234/cb?x=1",
            "http://[::1]:51234/cb",
            "http://localhost:51234/cb",
            "https://127.0.0.1:51234/cb",
            "http://127.0.0.1:51234/x/../cb",
            "http://127.0.0.1:51234/%63b",
        ] {
            assert!(!matches("http://127.0.0.1/cb", requested), "{requested}");
        }
        // Only loopback URIs get the exemption.
        assert!(!matches(
            "https://app.example/cb",
            "https://app.example:8443/cb"
        ));
    }

    #[test]
    fn registration_rules() {
        for ok in [
            "https://app.example/cb",
            "http://127.0.0.1/cb",
            "http://127.0.0.1:33418/cb",
            "http://[::1]:8000/cb",
            "com.example.app:/oauth/callback",
            "dev.stube.app:/oauth/callback",
        ] {
            assert_eq!(validate(ok), Ok(()), "{ok}");
        }
        for (bad, why) in [
            ("http://app.example/cb", InvalidRedirect::PlainHttp),
            ("http://localhost:8000/cb", InvalidRedirect::PlainHttp),
            ("https://app.example/cb#frag", InvalidRedirect::Fragment),
            ("/relative/cb", InvalidRedirect::NotAbsolute),
            ("myapp:/cb", InvalidRedirect::Scheme),
            ("javascript:alert(1)", InvalidRedirect::Scheme),
            ("data:text/html,x", InvalidRedirect::Scheme),
            ("https://user:pw@app.example/cb", InvalidRedirect::UserInfo),
        ] {
            assert_eq!(validate(bad), Err(why), "{bad}");
        }
    }
}
