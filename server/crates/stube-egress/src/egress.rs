//! Request rules shared by the guarded GET client.

use stube_sdk::{EgressError, Reason};
use url::{Host, Url};

use crate::address::{AddressPolicy, PolicyError};

/// Most bytes a module-supplied `Accept` value may have.
pub(crate) const MAX_ACCEPT_BYTES: usize = 1024;

pub(crate) fn check_initial(policy: &AddressPolicy, url: &str) -> Result<(), EgressError> {
    let parsed = parse_initial(url)?;
    check_url(policy, &parsed, false)
}

pub(crate) fn validate_accept(accept: &str) -> Result<(), EgressError> {
    if accept.len() > MAX_ACCEPT_BYTES || accept.bytes().any(|byte| !(0x20..=0x7e).contains(&byte))
    {
        return Err(EgressError::DestinationNotAllowed(Reason::Header));
    }
    Ok(())
}

pub(crate) fn parse_initial(url: &str) -> Result<Url, EgressError> {
    let parsed =
        Url::parse(url).map_err(|_| EgressError::DestinationNotAllowed(Reason::Invalid))?;
    if parsed.host_str().is_none() {
        return Err(EgressError::DestinationNotAllowed(Reason::Invalid));
    }
    Ok(parsed)
}

pub(crate) fn check_url(
    policy: &AddressPolicy,
    url: &Url,
    redirect: bool,
) -> Result<(), EgressError> {
    let refused = |reason: Reason| EgressError::DestinationNotAllowed(reason);
    if url.host().is_none() {
        return Err(refused(if redirect {
            Reason::Redirect
        } else {
            Reason::Invalid
        }));
    }
    if url.scheme() != "https" {
        return Err(refused(Reason::Scheme));
    }
    if url.port_or_known_default() != Some(443) {
        return Err(refused(Reason::Port));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(refused(Reason::UserInfo));
    }
    let literal = match url.host() {
        Some(Host::Domain(_)) => None,
        Some(Host::Ipv4(ip)) => Some(std::net::IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => Some(std::net::IpAddr::V6(ip)),
        None => unreachable!("host checked above"),
    };
    if let Some(ip) = literal {
        let allowed = policy.allows(ip).map_err(policy_failure)?;
        if !allowed {
            return Err(refused(Reason::Address));
        }
    }
    Ok(())
}

fn policy_failure(_: PolicyError) -> EgressError {
    EgressError::UpstreamFailed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> AddressPolicy {
        AddressPolicy::for_test(Vec::new(), &[], false)
    }

    #[test]
    fn only_https_on_443_without_user_name() {
        let policy = policy();
        assert!(check_initial(&policy, "https://example.org/feed.ics").is_ok());
        for (url, reason) in [
            ("http://example.org/feed.ics", Reason::Scheme),
            ("https://example.org:8443/feed.ics", Reason::Port),
            ("https://user:pass@example.org/feed.ics", Reason::UserInfo),
            ("not a url", Reason::Invalid),
            ("file:///tmp/feed.ics", Reason::Invalid),
        ] {
            assert_eq!(
                check_initial(&policy, url),
                Err(EgressError::DestinationNotAllowed(reason)),
                "{url}"
            );
        }
    }

    #[test]
    fn encoded_loopback_is_refused() {
        let policy = policy();
        for url in [
            "https://2130706433/",
            "https://0x7f.1/",
            "https://0177.0.0.1/",
            "https://127.1/",
            "https://[::ffff:127.0.0.1]/",
            "https://[::1]/",
        ] {
            assert_eq!(
                check_initial(&policy, url),
                Err(EgressError::DestinationNotAllowed(Reason::Address)),
                "{url}"
            );
        }
    }

    #[test]
    fn accept_is_printable_ascii_and_bounded() {
        let boundary = "a".repeat(MAX_ACCEPT_BYTES);
        assert!(validate_accept("text/calendar").is_ok());
        assert!(validate_accept(&boundary).is_ok());
        let overlong = format!("{}a", "a".repeat(MAX_ACCEPT_BYTES));
        for accept in [
            overlong,
            "text/calendar\t".to_owned(),
            "text/calendar\r\nX-Injected: 1".to_owned(),
            "text/cal\u{1}endar".to_owned(),
            "text/cal\u{7f}endar".to_owned(),
            "text/cal\u{80}endar".to_owned(),
            "text/cal\u{9f}endar".to_owned(),
            "text/cálendar".to_owned(),
        ] {
            assert_eq!(
                validate_accept(&accept),
                Err(EgressError::DestinationNotAllowed(Reason::Header)),
                "{accept:?}"
            );
        }
    }
}
