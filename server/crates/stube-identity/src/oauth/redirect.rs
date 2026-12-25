//! Redirect URI rules (RFC 8252, the `oidc-provider` spec): registered
//! redirects are `https` URLs, private-use scheme URIs in reverse-domain
//! form, or `http` loopback URIs on `127.0.0.1`, `[::1]` or `localhost`,
//! never with a fragment. `localhost` is what MCP clients register; PKCE
//! makes a code that ends up elsewhere useless. At authorization a redirect must equal a registered one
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
    /// `http` on a host other than `127.0.0.1`, `[::1]` or `localhost`.
    #[error("http redirect URIs must use 127.0.0.1, [::1] or localhost")]
    PlainHttp,
    /// A loopback URI not in the canonical form (such as `/a/../cb`).
    #[error("loopback redirect URIs must be in canonical form")]
    NotCanonical,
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
    if url.fragment().is_some() {
        return Err(InvalidRedirect::Fragment);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(InvalidRedirect::UserInfo);
    }
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_loopback_host(&url) => {
            // The port exemption compares canonical forms only.
            if is_canonical(&url, uri) {
                Ok(())
            } else {
                Err(InvalidRedirect::NotCanonical)
            }
        }
        "http" => Err(InvalidRedirect::PlainHttp),
        scheme if is_reverse_domain(scheme) => Ok(()),
        _ => Err(InvalidRedirect::Scheme),
    }
}

/// A private-use scheme in reverse-domain form (RFC 8252 §7.1): at least
/// two dot-separated labels of letters, digits and `-`.
fn is_reverse_domain(scheme: &str) -> bool {
    scheme.contains('.')
        && scheme.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// Whether `uri` is the form the parser prints for `url`, allowing an
/// omitted root path (`http://127.0.0.1:8000`).
fn is_canonical(url: &Url, uri: &str) -> bool {
    let printed = url.as_str();
    printed == uri || (url.path() == "/" && printed.strip_suffix('/') == Some(uri))
}

fn is_loopback_host(url: &Url) -> bool {
    url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
}

/// Whether `uri` is an `http` loopback URI on `127.0.0.1`, `[::1]` or
/// `localhost`.
#[must_use]
pub fn is_loopback(uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|url| is_loopback_host(&url))
}

/// Whether the redirect `requested` at authorization matches the
/// `registered` one: equal strings, or two loopback URIs that differ only
/// in the port. Both loopback URIs must be in canonical form, so parsing
/// cannot make two different strings equal (`/a/../cb` and `/cb`).
#[must_use]
pub fn matches(registered: &str, requested: &str) -> bool {
    registered == requested
        || loopback_without_port(registered)
            .is_some_and(|r| loopback_without_port(requested) == Some(r))
}

/// A canonical loopback URI with its port removed; `None` for any other
/// URI, including one not in the form the parser would print.
/// The result keeps an omitted root path omitted, so `http://127.0.0.1:1`
/// and `http://127.0.0.1:2/` stay different strings.
fn loopback_without_port(uri: &str) -> Option<String> {
    if !uri.starts_with("http://") {
        return None;
    }
    let mut url = Url::parse(uri).ok()?;
    if !is_loopback_host(&url) || !is_canonical(&url, uri) {
        return None;
    }
    // Whether the URI has no `/` between its authority and its query or
    // fragment (or end): the parser adds one, which must not be kept.
    let after_scheme = &uri["http://".len()..];
    let root_omitted = after_scheme
        .find(['/', '?', '#'])
        .is_none_or(|i| after_scheme.as_bytes()[i] != b'/');
    url.set_port(None).ok()?;
    let mut bare = String::from(url);
    if root_omitted {
        let root = "http://".len() + bare["http://".len()..].find('/')?;
        bare.remove(root);
    }
    Some(bare)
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
        assert!(matches("http://localhost/cb", "http://localhost:4000/cb"));
        assert!(!matches("http://localhost/cb", "http://127.0.0.1:4000/cb"));
        assert!(matches("http://127.0.0.1:33418", "http://127.0.0.1:5000"));
        assert!(!matches("http://127.0.0.1:33418", "http://127.0.0.1:5000/"));
        // The query of a root redirect is kept whole.
        assert!(matches(
            "http://127.0.0.1:1/?x=1",
            "http://127.0.0.1:2/?x=1"
        ));
        assert!(!matches(
            "http://127.0.0.1:1/?x=1",
            "http://127.0.0.1:2/?x=2"
        ));
        assert!(!matches(
            "http://127.0.0.1:1/?x=1",
            "http://127.0.0.1:2/?x="
        ));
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
            "http://127.0.0.1:33418",
            "http://localhost:8000/cb",
            "com.example.app:/oauth/callback",
            "dev.stube.app:/oauth/callback",
        ] {
            assert_eq!(validate(ok), Ok(()), "{ok}");
        }
        for (bad, why) in [
            ("http://app.example/cb", InvalidRedirect::PlainHttp),
            ("http://localhost.example/cb", InvalidRedirect::PlainHttp),
            ("https://app.example/cb#frag", InvalidRedirect::Fragment),
            ("/relative/cb", InvalidRedirect::NotAbsolute),
            ("myapp:/cb", InvalidRedirect::Scheme),
            ("javascript:alert(1)", InvalidRedirect::Scheme),
            ("data:text/html,x", InvalidRedirect::Scheme),
            ("https://user:pw@app.example/cb", InvalidRedirect::UserInfo),
            ("http://127.0.0.1/a/../cb", InvalidRedirect::NotCanonical),
        ] {
            assert_eq!(validate(bad), Err(why), "{bad}");
        }
    }
}
