//! Guarded outbound HTTP (change `calendar-ics-subscriptions`, design decision 1).
//!
//! A module reads one public document through [`HttpOutbound`] when its manifest declares
//! `HttpOutbound`. The request names the URL and media type as text; every other detail of
//! the guard lives behind the host service. No `Debug` or `Display` of a request, answer or
//! error prints the URL, the `Accept` value, the body or the answering host.
//!
//! Every hop is checked before that hop is sent. A later refusal therefore means earlier
//! hops may already have received a request; nothing is sent to the refused hop.
//!
//! A complete HTTP response within the limits, including a `4xx` or `5xx` status, is a
//! final answer and names its server in [`OutboundResponse::host`]. An aborted, oversized
//! or timed-out transfer yields [`EgressError`] and no new host; consumers retain the
//! earlier answering name.
//!
//! # WIT
//!
//! `wit/http-outbound.wit` maps [`HttpOutbound`] to the host interface `http-outbound`.

use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

use bytes::Bytes;

use crate::BoxFuture;

/// Why a URL or hop was refused before it was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// The scheme is not allowed.
    Scheme,
    /// The port is not allowed.
    Port,
    /// The host is not allowed by the manifest.
    Host,
    /// The host is, or resolves only to, a non-global address; this includes a redirect
    /// destination.
    Address,
    /// The URL carries a user name or password.
    UserInfo,
    /// A redirect has a missing or malformed `Location`.
    Redirect,
    /// A request header may not be set by a caller.
    Header,
    /// The URL is malformed or has no host.
    Invalid,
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
            Self::Invalid => "invalid",
        })
    }
}

/// A request to read one public document. New fields may arrive as additions.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutboundRequest {
    /// The absolute URL to read.
    pub url: String,
    /// The value of the `Accept` header. An owned value maps WIT guests without a leak.
    pub accept: Cow<'static, str>,
    /// Lowers the instance timeout when set.
    pub timeout: Option<Duration>,
    /// Lowers the instance response-size limit when set.
    pub max_response_bytes: Option<u64>,
}

impl OutboundRequest {
    /// A `GET` request for `url` that asks for `accept`.
    #[must_use]
    pub fn get(url: impl Into<String>, accept: impl Into<Cow<'static, str>>) -> Self {
        Self {
            url: url.into(),
            accept: accept.into(),
            timeout: None,
            max_response_bytes: None,
        }
    }
}

impl fmt::Debug for OutboundRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundRequest")
            .field("url", &"<redacted>")
            .field("accept", &"<redacted>")
            .field("timeout", &self.timeout)
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

impl fmt::Display for OutboundRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GET <redacted> (accept <redacted>)")
    }
}

/// A complete HTTP answer within the limits, including an HTTP error status. New fields
/// may arrive as additions.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutboundResponse {
    /// The final HTTP status after any redirects.
    pub status: u16,
    /// The response body, within the effective size limit.
    pub body: Bytes,
    /// The answering server's host name, in ASCII form, of the last complete response
    /// within the limits, including a `4xx` or `5xx` status. An aborted, oversized or
    /// timed-out transfer gives no new host, so consumers keep the earlier name.
    pub host: String,
}

impl OutboundResponse {
    /// A complete response with `status`, `body` and the answering `host` in ASCII form.
    #[must_use]
    pub fn new(status: u16, body: impl Into<Bytes>, host: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            host: host.into(),
        }
    }
}

impl fmt::Debug for OutboundResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundResponse")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Display for OutboundResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HTTP {} <redacted>", self.status)
    }
}

/// A request was refused or failed. No variant carries a URL.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EgressError {
    /// The destination did not pass the address, host or request rules.
    #[error("the destination is not allowed ({0})")]
    DestinationNotAllowed(Reason),
    /// DNS, connect, TLS or protocol failed, or the transfer was aborted.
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
    /// Checks `url` against the URL and static rules without sending a request.
    ///
    /// # Errors
    ///
    /// [`EgressError::DestinationNotAllowed`] with [`Reason::Invalid`] for a malformed or
    /// hostless URL, or the rule that refuses it.
    fn check(&self, url: &str) -> Result<(), EgressError>;

    /// Sends `req` under the rules and limits. Each hop is checked before that hop is sent,
    /// so a later refusal leaves earlier hops already sent and nothing goes to the refused
    /// one. A private redirect destination fails with [`Reason::Address`], and a missing or
    /// malformed redirect `Location` with [`Reason::Redirect`].
    ///
    /// A complete response within the limits, including an HTTP error status such as `4xx`
    /// or `5xx`, returns [`OutboundResponse`] with the answering server in `host`. An
    /// aborted, oversized or timed-out transfer returns [`EgressError`] with no new host;
    /// callers retain the earlier answering name. No error carries a URL.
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
        let request = OutboundRequest::get(URL, String::from("application/secret-accept"));
        assert_eq!(request.url, URL);
        assert_eq!(request.accept.as_ref(), "application/secret-accept");
        assert_eq!(request.timeout, None);
        assert_eq!(request.max_response_bytes, None);
        let static_accept = OutboundRequest::get(URL, "text/calendar");
        assert_eq!(static_accept.accept.as_ref(), "text/calendar");
        for rendered in [format!("{request:?}"), format!("{request}")] {
            assert!(!rendered.contains("example.org"), "{rendered}");
            assert!(!rendered.contains("private"), "{rendered}");
            assert!(!rendered.contains("secret-value"), "{rendered}");
            assert!(!rendered.contains("secret-accept"), "{rendered}");
            assert!(!rendered.contains("application"), "{rendered}");
        }

        let answer = OutboundResponse::new(200, "private body secret-body", "secret-host.example");
        assert_eq!(answer.status, 200);
        assert_eq!(answer.body.as_ref(), b"private body secret-body");
        assert_eq!(answer.host, "secret-host.example");
        for rendered in [format!("{answer:?}"), format!("{answer}")] {
            assert!(!rendered.contains("secret-host"), "{rendered}");
            assert!(!rendered.contains("example"), "{rendered}");
            assert!(!rendered.contains("secret-body"), "{rendered}");
            assert!(!rendered.contains("private body"), "{rendered}");
        }

        let errors = [
            EgressError::DestinationNotAllowed(Reason::Scheme),
            EgressError::DestinationNotAllowed(Reason::Port),
            EgressError::DestinationNotAllowed(Reason::Host),
            EgressError::DestinationNotAllowed(Reason::Address),
            EgressError::DestinationNotAllowed(Reason::UserInfo),
            EgressError::DestinationNotAllowed(Reason::Redirect),
            EgressError::DestinationNotAllowed(Reason::Header),
            EgressError::DestinationNotAllowed(Reason::Invalid),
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

    #[test]
    fn response_host_is_available_and_redacted_for_http_errors() {
        const BODY: &str = "secret-body-content";
        for status in [200_u16, 404, 500] {
            let answer = OutboundResponse::new(status, BODY, "secret-host.example");
            assert_eq!(answer.status, status);
            assert_eq!(answer.body.as_ref(), BODY.as_bytes());
            assert_eq!(answer.host, "secret-host.example");

            let shown = format!("{answer:?}");
            assert!(shown.contains(&format!("status: {status}")), "{shown}");
            assert!(
                shown.contains(&format!("body_len: {}", BODY.len())),
                "{shown}"
            );
            assert!(!shown.contains("host"), "{shown}");
            for rendered in [shown, format!("{answer}")] {
                assert!(!rendered.contains("secret"), "{rendered}");
                assert!(!rendered.contains("example"), "{rendered}");
                assert!(!rendered.contains("body-content"), "{rendered}");
            }
        }
    }
}
