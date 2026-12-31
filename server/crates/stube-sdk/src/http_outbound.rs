//! Guarded outbound HTTP (change `calendar-ics-subscriptions`, design decision 1).
//!
//! A module reads one public document through [`HttpOutbound`] when its manifest declares
//! `HttpOutbound`. The request names the URL as text; every other detail of the guard lives
//! behind the host service. No `Debug` or `Display` of a request or error prints the URL.
//!
//! # WIT
//!
//! `wit/http-outbound.wit` maps [`HttpOutbound`] to the host interface `http-outbound`.

use std::fmt;
use std::time::Duration;

use bytes::Bytes;

use crate::BoxFuture;

/// Why a URL was refused before a request was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// The scheme is not allowed.
    Scheme,
    /// The port is not allowed.
    Port,
    /// The host is not allowed by the manifest.
    Host,
    /// The host is, or resolves only to, a non-global address.
    Address,
    /// The URL carries a user name or password.
    UserInfo,
    /// A redirect left the allowed scheme or host.
    Redirect,
    /// A request header may not be set by a caller.
    Header,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Scheme => "scheme",
            Self::Port => "port",
            Self::Host => "host",
            Self::Address => "address",
            Self::UserInfo => "userinfo",
            Self::Redirect => "redirect",
            Self::Header => "header",
        })
    }
}

/// A request to read one public document. New fields may arrive as additions.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutboundRequest {
    /// The absolute URL to read.
    pub url: String,
    /// The value of the `Accept` header.
    pub accept: &'static str,
    /// Lowers the instance timeout when set.
    pub timeout: Option<Duration>,
    /// Lowers the instance response-size limit when set.
    pub max_response_bytes: Option<u64>,
}

impl OutboundRequest {
    /// A `GET` request for `url` that asks for `accept`.
    #[must_use]
    pub fn get(url: impl Into<String>, accept: &'static str) -> Self {
        Self {
            url: url.into(),
            accept,
            timeout: None,
            max_response_bytes: None,
        }
    }
}

impl fmt::Debug for OutboundRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundRequest")
            .field("url", &"<redacted>")
            .field("accept", &self.accept)
            .field("timeout", &self.timeout)
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

impl fmt::Display for OutboundRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GET <redacted> (accept {})", self.accept)
    }
}

/// The answer to one request. New fields may arrive as additions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutboundResponse {
    /// The final HTTP status after any redirects.
    pub status: u16,
    /// The response body, within the effective size limit.
    pub body: Bytes,
}

impl OutboundResponse {
    /// A response with `status` and `body`.
    #[must_use]
    pub fn new(status: u16, body: impl Into<Bytes>) -> Self {
        Self {
            status,
            body: body.into(),
        }
    }
}

/// A request was refused or failed. No variant carries a URL.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EgressError {
    /// The destination did not pass the address, host or request rules.
    #[error("the destination is not allowed ({0})")]
    DestinationNotAllowed(Reason),
    /// DNS, connect, TLS or protocol failed.
    #[error("the upstream request failed")]
    UpstreamFailed,
    /// The whole call exceeded its timeout.
    #[error("the upstream request timed out")]
    UpstreamTimeout,
    /// The response exceeded the size limit.
    #[error("the response was too large")]
    ResponseTooLarge,
    /// The response exceeded the redirect limit.
    #[error("too many redirects")]
    TooManyRedirects,
}

/// Guarded outbound HTTP, bound on the host to the calling module's manifest.
pub trait HttpOutbound: Send + Sync {
    /// Checks `url` against the rules without sending a request.
    ///
    /// # Errors
    ///
    /// [`EgressError::DestinationNotAllowed`] when the rules refuse `url`.
    fn check(&self, url: &str) -> Result<(), EgressError>;

    /// Sends `req` under the rules and limits.
    ///
    /// # Errors
    ///
    /// [`EgressError`] describing the refusal or failure, without the URL.
    fn send(&self, req: OutboundRequest) -> BoxFuture<'_, Result<OutboundResponse, EgressError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outbound_types_show_no_url() {
        const URL: &str = "https://example.org/private/feed.ics?token=secret-value";
        let request = OutboundRequest::get(URL, "text/calendar");
        assert_eq!(request.url, URL);
        assert_eq!(request.accept, "text/calendar");
        assert_eq!(request.timeout, None);
        assert_eq!(request.max_response_bytes, None);
        for rendered in [format!("{request:?}"), format!("{request}")] {
            assert!(!rendered.contains("example.org"), "{rendered}");
            assert!(!rendered.contains("private"), "{rendered}");
            assert!(!rendered.contains("secret-value"), "{rendered}");
        }

        let errors = [
            EgressError::DestinationNotAllowed(Reason::Scheme),
            EgressError::DestinationNotAllowed(Reason::Port),
            EgressError::DestinationNotAllowed(Reason::Host),
            EgressError::DestinationNotAllowed(Reason::Address),
            EgressError::DestinationNotAllowed(Reason::UserInfo),
            EgressError::DestinationNotAllowed(Reason::Redirect),
            EgressError::DestinationNotAllowed(Reason::Header),
            EgressError::UpstreamFailed,
            EgressError::UpstreamTimeout,
            EgressError::ResponseTooLarge,
            EgressError::TooManyRedirects,
        ];
        for error in &errors {
            for rendered in [format!("{error:?}"), format!("{error}")] {
                assert!(!rendered.contains("example.org"), "{rendered}");
                assert!(!rendered.contains("private"), "{rendered}");
                assert!(!rendered.contains("secret-value"), "{rendered}");
                assert!(!rendered.contains("https://"), "{rendered}");
            }
        }
    }
}
